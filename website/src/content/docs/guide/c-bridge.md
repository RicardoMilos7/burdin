---
title: Calling C and loading shared libraries
description: Typed callbacks, C records, foreign threads, and owned shared-library handles.
---

Carrot calls the platform C ABI inside `unsafe`. Use `c { ... }` to group declarations, a bodyless `c fn` for one declaration, or `c fn` with a body to export a function to C. Use `c fn(A): R`
for a nullable C function pointer. These pointers are Copy and occupy one machine
word. A named C declaration or definition can be assigned to one. Capturing
closures and generic functions cannot cross this boundary.

```carrot
type Callback = c fn(i32): i32
c fn abs(value: i32): i32
c fn increment(value: i32): i32 { value + 1 }
fn main() {
    unsafe {
        let callback: Callback = increment
        assert_eq(callback(41), 42)
        let native: Callback = abs
        assert_eq(native(-7), 7)
        let missing = CPtr<CVoid>.null() as Callback
        assert((missing as CPtr<CVoid>).is_null())
    }
}
```

Check for null before calling a pointer returned by C. An unsafe cast between
`CPtr<CVoid>` and a function pointer preserves the address; it does not check the
signature. A trailing `...` declares a variadic signature. Extra `f32` arguments
promote to `f64`, and integers narrower than 32 bits promote to `i32`.
The constant interpreter reports C calls as operations requiring native execution.

C-compatible `: C` records can be passed and returned by value. Fields may be
C scalars, pointers, nested C records, or arrays of these. Records with `Drop`,
non-C records, and owning Carrot types remain E0162. The compiler handles register
classification, homogeneous floating aggregates, and indirect results for each
of the six supported targets.

A union initializes one Copy field. Reading a field requires `unsafe` and valid
bytes for that interpretation. Writing a field changes the stored interpretation.
Packed records cap field alignment: `packed` means one byte, and `packed(N)` accepts
1, 2, 4, 8, or 16. Packed fields must be C-compatible and have no destructor. Copy a packed or union field into a local before borrowing it;
references into those fields are E0162.

```carrot
union Number: C { integer: u32, real: f32 }
struct Packed: C repr(packed) { tag: u8, value: i32 }
fn main() {
    let number = Number { real: 1.0 }
    assert_eq(unsafe { number.integer }, 1065353216)
    let mut record = Packed { tag: 1, value: 41 }
    record.value = record.value + 1
    let copied = record.value
    assert_eq(copied, 42)
    assert_eq(Packed.size(), 5)
}
```

`carrot bindgen` preserves typed function pointers, unions, packed records, and
functions taking records by value. It still checks generated sizes and alignments.
Bit-fields and unsupported anonymous layouts retain their byte representation.
`carrot bindgen --export` writes callback declarators and the matching C layouts.

## Generate bindings from a package build script

For a package with a C header, put the request in `build.ct`. The generated
declarations are an ordinary Carrot module, not a loaded library:

```carrot no_run
fn main(): Result<()> {
    build.Bindgen.new("c/strings.h").module("bindings").generate()?
    Result.Ok(())
}
```

Import the generated module in the package with `use bindings`. The helper
tracks the included headers so an edit reruns generation, and accepts include
directories, defines, or extra clang arguments. It needs libclang on the build
machine. Compile generated C wrappers and configure native library linking
separately. For a single-file program, generate the module with `carrot bindgen`
instead; there is no implicit build script.

## Load an existing shared library

Load a native library with `std.dylib.Library`. `open` requires an absolute path;
`open_system` accepts a basename. Windows system-name lookup searches System32,
excluding the current directory. Unix uses the configured system loader path.
Loading a library executes its initializers, so load trusted code.

```carrot
use std.dylib.Library
use std.target
fn main() {
    let name = if target.os == target.Os.Windows { "ucrtbase.dll" }
        else if target.os == target.Os.MacOs { "libSystem.B.dylib" }
        else { "libc.so.6" }
    let library = Library.open_system(name).unwrap()
    unsafe {
        let abs_fn = library.symbol("abs").unwrap() as c fn(i32): i32
        assert_eq(abs_fn(-42), 42)
        assert(library.symbol("carrot_missing_symbol_1768").is_err())
    }
}
```

`symbol` is unsafe because the caller states the symbol's type. Errors retain the
library name, symbol name where applicable, and system message. Dropping the handle
closes its loader reference. Every symbol, callback, and object destructor from
the library must finish before that happens. `keep_loaded(&mut self)` retains the
reference until process exit. The checker cannot track this lifetime through a raw pointer.

C may call Carrot on a foreign OS thread. Allocation, printing, atomics, mutexes,
channels, thread-local storage, and spawning or joining tasks are supported. A wait
outside a Carrot task blocks the calling OS thread. A panic aborts and never unwinds
into C. Sending through a channel can safely wake a Carrot task.

Pass callback state through a separate userdata pointer. Keep it alive until C has
stopped and joined every callback. The integration must provide `Send` when moving
state between threads, `Sync` when sharing it, and exclusive access for mutation;
raw pointers erase these properties. Reentrant callbacks must also preserve
reference exclusivity, and locks are not recursive.

Foreign-thread TLS persists across callbacks. Its owner drops retained values,
or the integration calls `unsafe std.thread.foreign_thread_exit()` after the final
callback and before the thread exits, with no active TLS borrows. Real-time
callbacks must preallocate their state and avoid allocation, printing, locks,
waits, TLS initialization, and scheduler operations; the compiler does not enforce
a timing guarantee.
