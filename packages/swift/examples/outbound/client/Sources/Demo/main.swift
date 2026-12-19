import CarrotBytes

enum CarrotError: Error, Equatable {
    case limit
    case foreign(Int32)
}

func transform(_ input: [UInt8]) -> Result<[UInt8], CarrotError> {
    guard input.count <= 1_048_576 else { return .failure(.limit) }
    var output = [UInt8](repeating: 0, count: input.count)
    var sourceBytes = input
    let status = sourceBytes.withUnsafeMutableBufferPointer { source in
        output.withUnsafeMutableBufferPointer { destination in
            carrot_bytes_v1(source.baseAddress, destination.baseAddress, source.count)
        }
    }
    return status == 0 ? .success(output) : .failure(.foreign(status))
}

precondition(transform([0, 1, 255]) == .success([255, 1, 0]))
precondition(transform([]) == .success([]))
precondition(transform([255]) == .failure(.foreign(2)))
print("Swift → Carrot byte and status checks passed")
