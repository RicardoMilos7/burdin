import CarrotBytes
import CarrotInterop
import XCTest

final class CarrotInteropTests: XCTestCase {
    func testBytesAndEmptyInput() {
        let bytes = (0...255).map(UInt8.init)
        XCTAssertEqual(transform(bytes), .success(Array(bytes.reversed())))
        XCTAssertEqual(transform([]), .success([]))
    }

    func testExactLimitAndOversizedInput() {
        let atLimit = (0..<maxTransformBytes).map { UInt8(truncatingIfNeeded: $0) }
        XCTAssertEqual(transform(atLimit), .success(Array(atLimit.reversed())))
        XCTAssertEqual(transform(atLimit + [0]), .failure(.limit))
    }

    func testTypedFailureAndRepeatedCalls() throws {
        let kept = try transform([0, 10, 255]).get()
        for iteration in 0..<128 {
            XCTAssertEqual(transform([255]), .failure(.foreign(2)))
            XCTAssertEqual(transform([0, UInt8(iteration)]), .success([UInt8(iteration), 0]))
        }
        XCTAssertEqual(kept, [255, 10, 0])
    }

    func testRawABIRejectsMissingPointersBeforeAccess() {
        XCTAssertEqual(carrot_bytes_v1(nil, nil, 1), 1)
        XCTAssertEqual(carrot_bytes_v1(nil, nil, maxTransformBytes + 1), 1)
        XCTAssertEqual(carrot_bytes_v1(nil, nil, 0), 0)
    }
}
