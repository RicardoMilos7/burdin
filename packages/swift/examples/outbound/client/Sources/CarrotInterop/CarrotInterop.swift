import CarrotBytes

public enum CarrotError: Error, Equatable {
    case limit
    case foreign(Int32)
}

public let maxTransformBytes = 1_048_576

/// The caller owns both buffers. Carrot borrows them only for this call.
public func transform(_ input: [UInt8]) -> Result<[UInt8], CarrotError> {
    guard input.count <= maxTransformBytes else { return .failure(.limit) }
    var output = [UInt8](repeating: 0, count: input.count)
    // The generated C declaration takes mutable pointers, but the provider's
    // v1 contract documents that it never updates input.
    var sourceBytes = input
    let status = sourceBytes.withUnsafeMutableBufferPointer { source in
        output.withUnsafeMutableBufferPointer { destination in
            carrot_bytes_v1(source.baseAddress, destination.baseAddress, source.count)
        }
    }
    return status == 0 ? .success(output) : .failure(.foreign(status))
}
