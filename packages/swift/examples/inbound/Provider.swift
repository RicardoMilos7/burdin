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

private struct Reading: Codable {
    let label: String
    let values: [Int]
    let trusted: Bool
}

private struct Summary: Codable {
    let label: String
    let values: [Int]
    let sum: Int
    let trusted: Bool
}

private enum FixtureError: Error { case overflow, invalidText }

private func summarize(_ request: Reading) throws -> Summary {
    var sum = 0
    for value in request.values {
        let (next, overflow) = sum.addingReportingOverflow(value)
        if overflow { throw FixtureError.overflow }
        sum = next
    }
    return Summary(label: request.label, values: request.values, sum: sum, trusted: request.trusted)
}

private struct Query: Codable { let text: String }

private func uppercase(_ query: Query) throws -> String {
    if query.text.isEmpty { throw FixtureError.invalidText }
    return query.text.uppercased()
}

private let dispatcher: CarrotDispatch = {
    var table = CarrotDispatch()
    precondition(table.add("summarize", summarize))
    precondition(table.add("uppercase", uppercase))
    return table
}()

@_cdecl("carrot_swift_json_v1")
public func carrotSwiftJSONV1(
    _ input: UnsafePointer<UInt8>?, _ count: UInt,
    _ output: UnsafeMutablePointer<UInt8>?, _ capacity: UInt,
    _ written: UnsafeMutablePointer<UInt>?
) -> Int32 {
    dispatcher.call(input, count, output, capacity, written)
}
