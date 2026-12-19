@_cdecl("carrot_swift_bytes_v1")
public func carrotSwiftBytesV1(
    _ input: UnsafePointer<UInt8>?,
    _ output: UnsafeMutablePointer<UInt8>?,
    _ byteCount: UInt
) -> Int32 {
    guard byteCount <= 1_048_576 else { return 1 }
    guard byteCount > 0 else { return 0 }
    guard let input, let output else { return 1 }
    if input[0] == 255 { return 2 }
    let count = Int(byteCount)
    for i in 0..<count { output[i] = input[count - 1 - i] }
    return 0
}
