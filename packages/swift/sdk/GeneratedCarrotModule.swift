import Foundation

/// Calls a compiled, trusted runner emitted by `carrot interop --lang swift`.
/// The caller supplies a Codable argument record whose keys are the exported
/// parameter names. No shell is used and the executable is never discovered
/// via PATH. Invocations are synchronous.
public struct GeneratedCarrotModule {
    public enum Failure: Error, Equatable {
        case configuration
        case requestTooLarge
        case failed(Int32)
        case invalidResponse
        case responseTooLarge
    }

    private let executable: URL
    private static let limit = 1_048_576

    public init(executable url: URL) throws {
        guard url.isFileURL, url.path.hasPrefix("/") else { throw Failure.configuration }
        self.executable = url
    }

    public func invoke<Arguments: Encodable, Reply: Decodable>(
        _ operation: String, _ arguments: Arguments, as replyType: Reply.Type = Reply.self
    ) throws -> Reply {
        guard !operation.isEmpty, operation.utf8.count <= 128,
              operation.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 95 })
        else { throw Failure.configuration }
        let request = try JSONEncoder().encode(arguments)
        guard request.count <= Self.limit else { throw Failure.requestTooLarge }

        let fs = FileManager.default
        let work = fs.temporaryDirectory.appendingPathComponent("carrot-exports-" + UUID().uuidString)
        try fs.createDirectory(at: work, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        defer { try? fs.removeItem(at: work) }
        let input = work.appendingPathComponent("request.json")
        let output = work.appendingPathComponent("response.json")
        try request.write(to: input, options: .withoutOverwriting)

        let process = Process()
        process.executableURL = executable
        process.arguments = [operation, input.path, output.path]
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        process.waitUntilExit()
        guard process.terminationReason == .exit, process.terminationStatus == 0 else {
            throw Failure.failed(process.terminationStatus)
        }

        guard let values = try? output.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey]),
              values.isRegularFile == true, values.isSymbolicLink != true
        else { throw Failure.invalidResponse }
        let file = try FileHandle(forReadingFrom: output)
        defer { try? file.close() }
        var response = Data()
        while response.count <= Self.limit {
            let count = min(65_536, Self.limit + 1 - response.count)
            guard let chunk = try file.read(upToCount: count), !chunk.isEmpty else { break }
            response.append(chunk)
        }
        guard response.count <= Self.limit else { throw Failure.responseTooLarge }
        return try JSONDecoder().decode(replyType, from: response)
    }
}
