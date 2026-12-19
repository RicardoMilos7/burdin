using System;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using System.Text.Json.Serialization;
using Carrot.Interop;
using Microsoft.Win32.SafeHandles;

[StructLayout(LayoutKind.Sequential)]
struct Pair { public int Left, Right; }

enum NativeStatus : int { Ok = 0, InvalidBuffer = 1 }

sealed class Counter : SafeHandleZeroOrMinusOneIsInvalid
{
    internal static int Live;
    internal Counter(int value) : base(true) { SetHandle(Native.Create(value)); if (!IsInvalid) Interlocked.Increment(ref Live); }
    protected override bool ReleaseHandle() { Native.Free(handle); Interlocked.Decrement(ref Live); return true; }
    internal int Value => IsClosed || IsInvalid
        ? throw new ObjectDisposedException(nameof(Counter)) : Native.Get(this);
}

static partial class Native
{
    internal const string Library = "carrot_csharp_example";
    [LibraryImport(Library, EntryPoint = "carrot_demo_swap")]
    internal static partial Pair Swap(Pair pair);
    [LibraryImport(Library, EntryPoint = "carrot_demo_create")]
    internal static partial nint Create(int value);
    [LibraryImport(Library, EntryPoint = "carrot_demo_get")]
    internal static partial int Get(Counter handle);
    [LibraryImport(Library, EntryPoint = "carrot_demo_free")]
    internal static partial void Free(nint handle);
    [LibraryImport(Library, EntryPoint = "carrot_demo_reverse")]
    internal static unsafe partial NativeStatus Reverse(byte* source, byte* destination, nuint length);
}

record ProfileArgs([property: JsonRequired] string Name, [property: JsonRequired] int[] Values,
    [property: JsonRequired] bool IncludeNegative);
record Profile(string Name, int Total, bool IncludedNegative, int[] Values);
record LabelArgs([property: JsonRequired] string Text);

static class Program
{
    static void Check(bool value) { if (!value) throw new InvalidOperationException("interop assertion failed"); }

    [MethodImpl(MethodImplOptions.NoInlining)]
    static void AbandonHandle() { var handle = new Counter(17); Check(handle.Value == 17); }

    static Profile ProfileFor(ProfileArgs args)
    {
        if (args is null || string.IsNullOrWhiteSpace(args.Name) || args.Values is null)
            throw new RemoteFault("bad_profile", "A name and values are required.");
        int[] values = Array.FindAll(args.Values, x => args.IncludeNegative || x >= 0);
        int total = 0;
        try { foreach (int value in values) total = checked(total + value); }
        catch (OverflowException) { throw new RemoteFault("total_overflow", "The total exceeds i32 range."); }
        return new Profile(args.Name, total, args.IncludeNegative, values);
    }

    static unsafe int Main(string[] args)
    {
        if (args.Length == 3)
        {
            switch (args[0])
            {
                case "missing-response": return 0;
                case "directory-response": Directory.CreateDirectory(args[2]); return 0;
                case "oversize-response":
                    using (var oversized = new FileStream(args[2], FileMode.CreateNew))
                        oversized.SetLength(1_048_577);
                    return 0;
                case "sleep":
                    // Too long for the fixture's timeout; a broken deadline fails the test.
                    Thread.Sleep(TimeSpan.FromSeconds(15));
                    return 0;
                case "reverse":
                case "quote \" and space": break;
                case "malformed-json":
                    File.WriteAllText(args[2], "{\"broken\":");
                    return 0;
                case "unknown": return 7;
                default:
                    return new Dispatcher()
                        .Add<ProfileArgs, Profile>("profile", ProfileFor)
                        .Add<LabelArgs, string?>("nullable-label", label => label.Text == "" ? null : label.Text)
                        .Run(args);
            }
            using var input = File.OpenRead(args[1]);
            if (input.Length > 1_048_576) return 8;
            var bytes = new byte[(int)input.Length];
            input.ReadExactly(bytes);
            Array.Reverse(bytes);
            using var output = new FileStream(args[2], FileMode.CreateNew);
            output.Write(bytes);
            return 0;
        }
        if (args.Length == 2 && args[0] == "--typed-carrot")
        {
            var carrot = new CarrotModule(args[1], TimeSpan.FromSeconds(10));
            var request = new ProfileArgs("naïve 栗", [5, -2, 100000], true);
            var report = carrot.Invoke<ProfileArgs, Profile>("profile", request);
            Check(report.Name == request.Name && report.Total == 100003 && report.IncludedNegative);
            Check(report.Values.AsSpan().SequenceEqual(request.Values));
            Check(carrot.Invoke<LabelArgs, string>("echo-label", new("é")) == "é");
            try
            {
                carrot.Invoke<ProfileArgs, Profile>("missing", request);
                throw new InvalidOperationException("missing method was accepted");
            }
            catch (CarrotMethodException e) when (e.Status == 7 && e.Method == "missing") { }
            Console.WriteLine("C# → Carrot named typed calls passed");
            return 0;
        }
        if (args.Length != 1 || !Path.IsPathFullyQualified(args[0])) return 2;
        NativeLibrary.SetDllImportResolver(Assembly.GetExecutingAssembly(),
            (name, _, _) => name == Native.Library ? NativeLibrary.Load(args[0]) : IntPtr.Zero);
        var pair = Native.Swap(new Pair { Left = 7, Right = -9 });
        Check(pair.Left == -9 && pair.Right == 7);
        var counter = new Counter(42);
        using (counter)
        {
            Check(counter.Value == 42 && Counter.Live == 1);
            using var distinct = new Counter(-15);
            Check(distinct.Value == -15 && counter.Value == 42 && Counter.Live == 2);
        }
        counter.Dispose();
        try { _ = counter.Value; throw new InvalidOperationException("closed handle was accepted"); }
        catch (ObjectDisposedException) { }
        Check(Counter.Live == 0);
        AbandonHandle();
        GC.Collect(); GC.WaitForPendingFinalizers();
        Check(Counter.Live == 0);
        byte[] source = { 1, 0, 255 }, destination = new byte[3];
        fixed (byte* src = source, dst = destination)
            Check(Native.Reverse(src, dst, 3) == NativeStatus.Ok);
        Check(destination[0] == 255 && destination[1] == 0 && destination[2] == 1);
        Check(Native.Reverse(null, null, 0) == NativeStatus.Ok);
        Check(Native.Reverse(null, null, 1) == NativeStatus.InvalidBuffer);
        fixed (byte* src = source, dst = destination)
        {
            Check(Native.Reverse(src, dst, 1_048_577) == NativeStatus.InvalidBuffer);
            Check(Native.Reverse(src, null, 3) == NativeStatus.InvalidBuffer);
            Check(Native.Reverse(null, dst, 3) == NativeStatus.InvalidBuffer);
        }
        Check(destination[0] == 255 && destination[1] == 0 && destination[2] == 1);
        Console.WriteLine("C# → Carrot record, handle, binary and status checks passed");
        return 0;
    }
}
