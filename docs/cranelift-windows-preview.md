# Native Windows Cranelift AOT preview

A feature-enabled driver can explicitly compile the existing standalone scalar subset on native
Windows x86-64 MSVC with `carrot build --backend cranelift` or `carrot run --backend cranelift`.
This does not change automatic selection, release builds, packages, JIT, cross-compilation, or Windows ARM64. The optional canonical process
runtime is described below.

The object uses the Windows x64 calling convention and the ordinary native MSVC link path and
static CRT libraries. The adapter declares `_write(int, const void *, unsigned int) -> int`, clips
chunks to 1 GiB, and sign-extends returned progress before updating a 64-bit pointer/count. The CRT
entry takes `argc, argv`, switches descriptors 0 through 2 into binary mode, and suppresses duplicate
CRT abort reporting before an explicit abort. Large stack frames use inline page probes rather than
an unprovided `__cranelift_probestack` function. This preview still lacks native unwind/backtrace
parity, owned values, broad runtime integration, and the rest of the LLVM language surface.

The pinned object writer handles AMD64 COFF GOT/PLT-like relocations through stubs. Its ARM64 PIC
GOT relocations do not support COFF, so Windows ARM64 remains explicitly outside this preview.
Do not infer ARM64 support from a 64-bit pointer or a successfully parsed target triple.

The Linux x64 COFF object check passed. Native Windows execution remains pending CI.

```sh
# Native Windows x64 MSVC, also wired to the existing windows-latest unit lane:
cargo test --locked --profile ci -p carrot_driver --features cranelift --test cranelift_native_windows_aot
# Linux x64 object-only proof (no foreign linker or execution):
cargo test --locked --profile ci -p carrot_codegen --features cranelift --lib windows_x64_coff_has_typed_crt_symbols_and_real_relocations
```

The native test checks the actual PE64 AMD64 image and raw stdout/stderr (UTF-8, NUL, and LF bytes)
against LLVM, plus explicit rejection of JIT, and rejection of an unsupported owned
value without replacing an existing output. The object-only test is not a native Windows execution
or SDK/linker proof. No native test result or performance gain is claimed by this document.

## Optional canonical process runtime

With `CARROT_CRANELIFT_RUNTIME_EXPERIMENT=1` and explicit `--backend cranelift`, the
native MSVC x64 preview can link an additional companion object. Cranelift still emits
all user program code; LLVM emits only the existing Windows runtime helpers. The shared
helpers supply binary `_setmode`, buffered output, native stack exception registration,
and canonical explicit and bounds-error reporting. In this mode, dynamic local scalar
array indices follow the same unsigned checked path as the Linux probe.

This path intentionally does not walk Windows stack frames or print a backtrace. The
pinned Cranelift COFF writer does not emit Windows unwind records for the generated
program; attempting `RtlCaptureStackBackTrace` across those nonleaf frames is not a
verified parity path. The existing vectored stack-overflow handler is retained separately
because it reports and exits rather than walking frames. Bare AOT and ordinary LLVM
behavior are unchanged; no success or speed claim is made before native CI runs.

The existing Windows unit step also compares explicit runtime-mode builds against LLVM
on dynamic read/write/borrow, raw binary stdout/stderr and explicit/bounds panic
headers, flushes, and exit status. A source-only unit test checks the Windows runtime
helper declarations and absence of frame capture before native linking:

```sh
cargo test --locked --profile ci -p carrot_codegen --features cranelift --lib windows_canonical_process_support_uses_crt_and_stack_guard_without_frame_capture
```
