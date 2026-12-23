import XCTest
@testable import Ritmiq

final class DashDurationTests: XCTestCase {
    func testFallbackOnlyForDuplicateTimeline() {
        XCTAssertEqual(DashDuration.effective(459.38, catalog: 230), 229.69, accuracy: 0.001)
        XCTAssertEqual(DashDuration.effective(459.38, catalog: 459), 459.38)
        XCTAssertEqual(DashDuration.effective(490, catalog: 230), 490)
        XCTAssertEqual(DashDuration.effective(459, catalog: nil), 459)
        XCTAssertEqual(DashDuration.effective(.nan, catalog: 230), 230)
    }

    func testFragmentIndexAndIdempotence() throws {
        func word(_ value: Int) -> Data {
            withUnsafeBytes(of: UInt32(value).bigEndian) { Data($0) }
        }
        func box(_ type: String, _ body: Data) -> Data {
            word(body.count+8) + Data(type.utf8) + body
        }
        let header = box("mdhd", Data(count: 12) + word(44100) + word(88200) + word(0))
        let handler = box("hdlr", Data(count: 8) + Data("soun".utf8) + word(0))
        let info = box("minf", box("stbl", box("stts", Data(count: 8))))
        let track = box("trak", box("mdia", header + handler + info))
        let movie = box("moov", box("mvex", box("trex", Data())) + track)
        let segment = box("moof", Data(count: 4096))
        let index = box("sidx", [0, 1, 44100, 0, 0, 1, segment.count, 88200, 0].reduce(Data()) { $0 + word($1) })
        let data = box("ftyp", Data("dash".utf8) + word(0)) + movie + index + segment
        let size = UInt64(data.count)
        let offset = try XCTUnwrap(DashDuration.correction(data, size: size))
        XCTAssertEqual(offset, try XCTUnwrap(data.range(of: Data("mdhd".utf8))).lowerBound + 20)
        XCTAssertNil(DashDuration.correction(data, size: size + 1))
        for n in 0..<(data.count - segment.count + 8) {
            XCTAssertNil(DashDuration.correction(data.prefix(n), size: size))
        }
        let file = FileManager.default.temporaryDirectory.appending(component: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        try data.write(to: file)
        try DashDuration.normalizeDownload(file)
        try DashDuration.normalizeDownload(file)
        var expected = data
        expected.replaceSubrange(offset..<offset+4, with: word(0))
        XCTAssertEqual(try Data(contentsOf: file), expected)
        XCTAssertNil(DashDuration.correction(expected, size: size))
    }
}
