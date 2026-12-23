import XCTest
@testable import Ritmiq

final class PlaybackTests: XCTestCase {
    func testNativeBridgeAndResume() throws {
        let library = Library.demo
        let songs = library.playlists[0].songs(in: library.lookup)
        var q = PlaybackQueue()
        q.replace(songs, at: 0)
        XCTAssertTrue(q.advance(back: false))
        q.update(4.5)
        XCTAssertTrue(q.advance(back: true))
        XCTAssertEqual(q.index, 1)
        q.update(8.25)
        let snapshot = try JSONEncoder().encode(q.snapshot)
        var restored = PlaybackQueue()
        restored.restore(try JSONDecoder().decode(PlaybackQueue.Snapshot.self, from: snapshot), from: library)
        XCTAssertEqual(restored.current?.title, "Prisma")
        XCTAssertEqual(restored.seconds, 8.25)
        XCTAssertTrue(restored.advance(back: false))
        XCTAssertFalse(restored.advance(back: false))
        restored.cycleRepeat()
        XCTAssertTrue(restored.advance(back: false))
        XCTAssertEqual(restored.index, 0)
    }

    @MainActor func testDemoAudioIsLocal() async throws {
        let client = Client()
        for song in Library.demo.songs {
            let url = try XCTUnwrap(client.source(song))
            XCTAssertTrue(url.isFileURL)
            XCTAssertEqual(try Data(contentsOf: url).prefix(4), Data("RIFF".utf8))
        }
    }
}
