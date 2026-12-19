using System;
using System.IO;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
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

static class Program
{
    static void Check(bool value) { if (!value) throw new InvalidOperationException("interop assertion failed"); }

    [MethodImpl(MethodImplOptions.NoInlining)]
    static void AbandonHandle() { var handle = new Counter(17); Check(handle.Value == 17); }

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
                default: return 7;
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
