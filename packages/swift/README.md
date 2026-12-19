# Swift ↔ Carrot

A small, local Swift/C ABI bridge. It supports both calling an explicitly
trusted Swift library from Carrot and importing a Carrot archive into Swift.
It does not interpret Swift source, resolve modules over a network, or marshal
Swift object layouts.

## Call Swift from Carrot

Compile the supplied provider yourself. Supply the absolute library path to
the Carrot example; no ambient library lookup is used:

```sh
cd packages/swift
swiftc -emit-library examples/inbound/Provider.swift -o /tmp/libCarrotSwift.dylib
carrot run --offline examples/inbound -- /tmp/libCarrotSwift.dylib
```

With a Linux Swift toolchain, use a `.so` suffix instead. Your own package can
depend on the official `swift` package and call
`swift.transform(absolute_library, bytes)`, or retain a `swift.Bridge` for repeated calls:

```carrot
use swift.Bridge

fn transform_twice(provider: str, input: [u8]): Result<List<u8>> {
    let bridge = Bridge.open(provider)?
    let first = bridge.call(input)?
    Result.Ok(bridge.call(first.as_slice())?)
}
```

A bridge resolves the versioned export once, rejects a missing or null export,
and keeps the native library alive until the value is dropped. Each successful
call returns its own byte buffer. Providers must be synchronous and must not
retain buffers, launch detached work or require use after library unload. The provider's
`@_cdecl("carrot_swift_bytes_v1")` function receives input and output buffers
of equal byte length; return 0 after writing the output or a nonzero error
status. Both buffers are caller-owned, must not overlap, and must not be
retained. A zero-length call passes null pointers; providers must not
dereference them. Data is bytes, not a C string: embedded NUL is kept.
The adapter bounds the allocation to 1 MiB and retains the loaded library
until the call finishes. **Loading a native library executes trusted code**;
never pass a downloaded or untrusted library.

## Call Carrot from SwiftPM

Run from `packages/swift`. Use a fresh scratch copy of the SwiftPM client so
generated headers and build products stay outside the checkout:

```sh
scratch="$(mktemp -d)"
cp -R examples/outbound/client "$scratch/client"
cp -R examples/outbound/carrot "$scratch/carrot"
carrot build --offline "$scratch/carrot" -o "$scratch/libCarrotBytes.a"
cp "$scratch/carrot/CarrotBytes.h" "$scratch/client/Sources/CarrotBytes/"
swift run --package-path "$scratch/client" -Xlinker "$scratch/libCarrotBytes.a" Demo
```

The generated header is imported through a modulemap. The example’s reusable
`CarrotInterop` SwiftPM target exposes `transform([UInt8])` as a typed `Result`; Swift owns both
arrays and borrows their buffers only for the synchronous call. No Swift code
frees Carrot allocations, and no library retains a pointer across the ABI.

## Package both Mac architectures

With Xcode installed and the Carrot cross toolchain available, run
`bash examples/outbound/build-xcframework.sh /absolute/new-directory`.
It builds Intel and Apple Silicon static slices, checks their generated headers
match, combines them into a universal **macOS** archive, and uses
[`xcodebuild -create-xcframework`](https://developer.apple.com/documentation/xcode/creating-a-multiplatform-binary-framework-bundle).
Use `xcrun lipo -info /absolute/new-directory/libCarrotBytes.a` to verify both
slices. Run the SwiftPM demo on each architecture before distribution. This
does not build iOS slices, sign, or publish anything.

## Run the offline tests

Run `bash packages/swift/smoke-local.sh` from the repository root with Carrot,
Swift/SwiftPM, a C compiler and the checkout packages available. `CARROT`,
`SWIFT`, `SWIFTC`, and `CC` can select tools explicitly. The runner compiles
the real Swift provider and uses the real Carrot-generated header and static
archive. It also checks a library without the expected symbol. It requires no
SwiftPM dependencies or package installation.

Verified on Linux x86-64 with Swift 6.4.4: both directions, including embedded
NUL, empty input, 1 MiB and oversized payloads, typed failures, caller-owned
results, and repeated calls. The reverse bridge has four XCTest cases. The
existing C stand-in is also usable for low-level ABI checks on hosts without
Swift. Native macOS execution, Intel/Apple Silicon slices, and XCFramework
assembly still require macOS/Xcode verification.
