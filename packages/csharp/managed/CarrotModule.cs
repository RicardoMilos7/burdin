using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Carrot.Interop;

/// <summary>Call a trusted compiled Carrot export runner using typed .NET request and result records.</summary>
public sealed class CarrotModule
{
    private const int Limit = 1_048_576;
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        PropertyNameCaseInsensitive = false,
        NumberHandling = JsonNumberHandling.Strict,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        MaxDepth = 64,
    };
    private readonly string executable;
    private readonly int timeoutMs;

    public CarrotModule(string executable, TimeSpan? timeout = null)
    {
        if (!Path.IsPathFullyQualified(executable)) throw new ArgumentException("Expected an absolute runner path.", nameof(executable));
        double milliseconds = (timeout ?? TimeSpan.FromSeconds(30)).TotalMilliseconds;
        if (milliseconds <= 0 || milliseconds > int.MaxValue) throw new ArgumentOutOfRangeException(nameof(timeout));
        this.executable = executable;
        timeoutMs = (int)Math.Ceiling(milliseconds);
    }

    /// <summary>Invoke an explicitly exported Carrot function. Argument records match its named parameters.</summary>
    public TResult Invoke<TArgs, TResult>(string method, TArgs args)
    {
        ArgumentNullException.ThrowIfNull(method);
        if (method.Length == 0 || Encoding.UTF8.GetByteCount(method) > 64 || method.Contains('\0'))
            throw new ArgumentException("Expected a method name of 1–64 UTF-8 bytes without NUL.", nameof(method));

        byte[] payload = JsonSerializer.SerializeToUtf8Bytes(args, Json);
        if (payload.Length > Limit) throw new InvalidDataException("Carrot request exceeds 1 MiB.");
        using var requestData = JsonDocument.Parse(payload);
        if (requestData.RootElement.ValueKind != JsonValueKind.Object)
            throw new ArgumentException("Carrot argument fields must be in a JSON object.", nameof(args));

        string directory = Directory.CreateTempSubdirectory("carrot-interop-").FullName;
        try
        {
            string request = Path.Combine(directory, "request.json");
            string response = Path.Combine(directory, "response.json");
            File.WriteAllBytes(request, payload);
            var info = new ProcessStartInfo { FileName = executable, UseShellExecute = false };
            info.ArgumentList.Add(method);
            info.ArgumentList.Add(request);
            info.ArgumentList.Add(response);
            using var child = Process.Start(info) ?? throw new InvalidOperationException("The Carrot export runner did not start.");
            if (!child.WaitForExit(timeoutMs))
            {
                try { child.Kill(entireProcessTree: true); }
                catch (InvalidOperationException) when (child.HasExited) { }
                child.WaitForExit();
                throw new TimeoutException("The Carrot export runner exceeded its execution deadline.");
            }
            if (child.ExitCode != 0) throw new CarrotMethodException(method, child.ExitCode);
            if (!File.Exists(response) || (File.GetAttributes(response) & FileAttributes.ReparsePoint) != 0)
                throw new InvalidDataException("The Carrot export runner did not write a regular response file.");
            using var file = File.OpenRead(response);
            if (file.Length > Limit) throw new InvalidDataException("Carrot response exceeds 1 MiB.");
            byte[] result = new byte[(int)file.Length];
            file.ReadExactly(result);
            if (file.ReadByte() != -1) throw new InvalidDataException("Carrot response changed while reading.");
            return JsonSerializer.Deserialize<TResult>(result, Json)!;
        }
        finally
        {
            // Do not hide a method/transport error if another local process owns an open file.
            try { Directory.Delete(directory, recursive: true); }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
        }
    }
}

/// <summary>The runner returned a nonzero application or dispatch status.</summary>
public sealed class CarrotMethodException(string method, int status)
    : Exception($"Carrot method '{method}' failed with exit status {status}.")
{
    public string Method { get; } = method;
    public int Status { get; } = status;
}
