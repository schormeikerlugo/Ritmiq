import XCTest
@testable import Ritmiq

final class PlaybackTests: XCTestCase {
    func testSearchPrefersOwnedTrackAndDeduplicatesByVideo() throws {
        let song = Song(id: "own", title: "Luz", artist: "Sol", cover_url: nil, yt_id: "abc", duration_seconds: 90)
        let library = Library(songs: [song], playlists: [])
        let json = Data(#"{"items":[{"id":"abc"},{"id":"abc"},{"id":"xyz","title":"Mar","duration":130.5}]}"#.utf8)
        let found = try JSONDecoder().decode(SearchResponse.self, from: json).songs(in: library)
        XCTAssertEqual(found.map(\.id), ["own", "yt:xyz"])
        XCTAssertEqual(found.last?.duration_seconds, 130.5)
        let snapshot = LibrarySnapshot(owner: "A", songs: found, playlists: [])
        XCTAssertNil(snapshot.restore(for: "B"))
        XCTAssertEqual(snapshot.restore(for: "A")?.songs.count, 2)
    }

    func testPlayNextKeepsPositionAndUpdatesRustQueue() {
        let songs = Library.demo.songs
        var q = PlaybackQueue()
        q.replace([songs[0]], at: 0)
        q.update(6.75)
        q.enqueue(songs[2], next: false)
        q.enqueue(songs[1], next: true)
        XCTAssertEqual(q.seconds, 6.75)
        XCTAssertTrue(q.advance(back: false))
        XCTAssertEqual(q.current, songs[1])
        XCTAssertTrue(q.advance(back: false))
        XCTAssertEqual(q.current, songs[2])
    }

    func testDownloadedAudioIsScopedAndIncompleteTransfersRejected() throws {
        let account = UUID().uuidString
        defer { try? FileManager.default.removeItem(at: LocalMusic.folder(account)) }
        let song = Song(id: "one", title: "Luz", artist: nil, cover_url: nil, yt_id: "abc", duration_seconds: 16)
        let source = try XCTUnwrap(Bundle.main.url(forResource: "demo0", withExtension: "wav"))
        let temp = FileManager.default.temporaryDirectory.appending(component: UUID().uuidString + ".tmp")
        try FileManager.default.copyItem(at: source, to: temp)
        defer { try? FileManager.default.removeItem(at: temp) }
        let truncated = HTTPURLResponse(url: source, statusCode: 200, httpVersion: nil,
                                        headerFields: ["Content-Length": "99999999"])
        XCTAssertThrowsError(try LocalMusic.commit(temp, response: truncated, song: song, owner: account))
        XCTAssertNil(LocalMusic.existing(song, owner: account))
        let response = HTTPURLResponse(url: source, statusCode: 200, httpVersion: nil, headerFields: nil)
        try LocalMusic.commit(temp, response: response, song: song, owner: account)
        XCTAssertNotNil(LocalMusic.existing(song, owner: account))
        XCTAssertNil(LocalMusic.existing(song, owner: UUID().uuidString))
    }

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
