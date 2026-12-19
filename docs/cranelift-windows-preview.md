# Native Windows Cranelift AOT preview

A feature-enabled driver can explicitly compile the existing standalone scalar subset on native
Windows x86-64 MSVC with `carrot build --backend cranelift` or `carrot run --backend cranelift`.
This does not change automatic selection, release builds, packages, the canonical-runtime probe,
JIT, cross-compilation, or Windows ARM64.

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

Verification: the Linux x64 COFF object check passed. Native Windows execution is pending CI.

```sh
# Native Windows x64 MSVC, also wired to the existing windows-latest unit lane:
cargo test --locked --profile ci -p carrot_driver --features cranelift --test cranelift_native_windows_aot
# Linux x64 object-only proof (no foreign linker or execution):
cargo test --locked --profile ci -p carrot_codegen --features cranelift --lib windows_x64_coff_has_typed_crt_symbols_and_real_relocations
```

The native test checks the actual PE64 AMD64 image and raw stdout/stderr (UTF-8, NUL, and LF bytes)
against LLVM, plus explicit rejection of JIT, the Linux canonical runtime, and an unsupported owned
value without replacing an existing output. The object-only test is not a native Windows execution
or SDK/linker proof. No native test result or performance gain is claimed by this document.
