using System;
using System.Collections.Generic;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Carrot.Interop;

/// <summary>A bounded, explicitly registered dispatch table for trusted local Carrot callers.</summary>
public sealed class Dispatcher
{
    private const int Limit = 1_048_576;
    private static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        PropertyNameCaseInsensitive = false,
        NumberHandling = JsonNumberHandling.Strict,
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        MaxDepth = 64,
    };

    private readonly Dictionary<string, Action<ReadOnlyMemory<byte>, Stream>> methods = new(StringComparer.Ordinal);

    /// <summary>Register one named method. RemoteFault reports an expected application failure.</summary>
    public Dispatcher Add<TArgs, TResult>(string name, Func<TArgs, TResult> method)
    {
        ArgumentNullException.ThrowIfNull(name);
        ArgumentNullException.ThrowIfNull(method);
        if (name.Length == 0 || Encoding.UTF8.GetByteCount(name) > 64 || name.Contains('\0'))
            throw new ArgumentException("Expected a method name of 1–64 UTF-8 bytes without NUL.", nameof(name));

        methods.Add(name, (bytes, output) =>
        {
            TArgs args;
            try { args = JsonSerializer.Deserialize<TArgs>(bytes.Span, Json)!; }
            catch (JsonException)
            {
                WriteError(output, "invalid_arguments", "Request does not match the method arguments.");
                return;
            }

            TResult result;
            try { result = method(args); }
            catch (RemoteFault fault)
            {
                WriteError(output, fault.Code, fault.Message);
                return;
            }

            JsonSerializer.Serialize(output, new Reply<TResult>(new Payload<TResult>(result), null), Json);
        });
        return this;
    }

    /// <summary>Serve one call using only the two paths and method name supplied by the caller.</summary>
    public int Run(string[] args)
    {
        if (args.Length != 3 || !Path.IsPathFullyQualified(args[1]) || !Path.IsPathFullyQualified(args[2])) return 2;
        using var input = File.OpenRead(args[1]);
        if (input.Length > Limit) return 8;
        var request = new byte[(int)input.Length];
        input.ReadExactly(request);
        if (input.ReadByte() != -1) return 8;
        using var output = new FileStream(args[2], FileMode.CreateNew);
        if (!methods.TryGetValue(args[0], out var method))
        {
            WriteError(output, "unknown_method", "The requested method is not registered.");
            return 0;
        }
        method(request, output);
        return 0;
    }

    private static void WriteError(Stream output, string code, string message) =>
        JsonSerializer.Serialize(output, new Reply<object>(null, new Failure(code, message)), Json);

    private sealed record Payload<T>(T Value);
    private sealed record Failure(string Code, string Message);
    private sealed record Reply<T>(Payload<T>? Result, Failure? Fault);
}

/// <summary>An expected application problem with a stable code and a caller-safe message.</summary>
public sealed class RemoteFault(string code, string message) : Exception(message)
{
    public string Code { get; } = code;
}
