import Foundation

/// A table of normal Codable Swift methods for a trusted Carrot host.
public struct CarrotDispatch {
    private struct Route: Decodable { let operation: String }
    private struct Envelope<Request: Decodable>: Decodable {
        let arguments: Request
    }
    private enum Fault: Error {
        case malformed
        case method
    }

    private typealias Handler = (Data) throws -> Data
    private var handlers: [String: Handler] = [:]
    private static let limit = 1_048_576

    public init() {}

    /// Returns false for a duplicate or invalid operation name.
    @discardableResult
    public mutating func add<Request: Decodable, Response: Encodable>(
        _ name: String,
        _ method: @escaping (Request) throws -> Response
    ) -> Bool {
        guard !name.isEmpty, name.utf8.count <= 128,
              name.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 95 }),
              handlers[name] == nil else { return false }
        handlers[name] = { packet in
            let request: Request
            do {
                request = try JSONDecoder().decode(Envelope<Request>.self, from: packet).arguments
            } catch {
                throw Fault.malformed
            }
            do {
                return try JSONEncoder().encode(method(request))
            } catch {
                throw Fault.method
            }
        }
        return true
    }

    /// Implements the v1 buffer protocol. Callers own all pointers and must
    /// provide valid memory for the declared lengths. No pointer is retained.
    public func call(
        _ input: UnsafePointer<UInt8>?, _ count: UInt,
        _ output: UnsafeMutablePointer<UInt8>?, _ capacity: UInt,
        _ written: UnsafeMutablePointer<UInt>?
    ) -> Int32 {
        guard let written else { return 1 }
        written.pointee = 0
        guard count > 0, count <= UInt(Self.limit),
              capacity > 0, capacity <= UInt(Self.limit),
              let input, let output else { return 1 }
        let packet = Data(bytes: input, count: Int(count))
        guard let route = try? JSONDecoder().decode(Route.self, from: packet) else { return 2 }
        guard let method = handlers[route.operation] else { return 3 }
        do {
            let response = try method(packet)
            guard response.count <= Int(capacity) else { return 5 }
            response.copyBytes(to: output, count: response.count)
            written.pointee = UInt(response.count)
            return 0
        } catch Fault.malformed {
            return 2
        } catch {
            return 4
        }
    }
}
