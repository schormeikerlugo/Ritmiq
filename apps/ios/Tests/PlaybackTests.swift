import XCTest
@testable import Ritmiq

final class PlaybackTests: XCTestCase {
    func testRecommendationUsesLibraryAndSkipsDuplicate() throws {
        let data = Data(#"{"tracks":[{"ytId":"a","title":"One"},{"ytId":"a","title":"One"},{"ytId":"b","title":"Two","duration":120}]}"#.utf8)
        let saved = Song(id: "saved", title: "One", artist: nil, cover_url: nil, yt_id: "a", duration_seconds: 90)
        let response = try JSONDecoder().decode(RecommendationResponse.self, from: data)
        XCTAssertEqual(response.songs(in: Library(songs: [saved], playlists: [])).map(\.id), ["saved", "yt:b"])
    }
    func testHomeGreetingBoundaries() {
        XCTAssertEqual([5, 6, 11, 12, 19, 20].map(HomeScreen.greeting),
                       ["Buenas noches", "Buenos días", "Buenos días", "Buenas tardes", "Buenas tardes", "Buenas noches"])
    }

    func testHistoryKeepsOnlyPartialTracksAndRanksRecentListens() {
        let date = Date()
        let iso = ISO8601DateFormatter()
        func event(_ id: String, _ seconds: Double, days: Int = 0) -> ListeningEvent {
            ListeningEvent(track_id: id, yt_id: nil, title: nil, artist: nil, cover_url: nil,
                           duration_seconds: 100, duration_played_seconds: seconds,
                           played_at: iso.string(from: date.addingTimeInterval(-Double(days) * 86400)))
        }
        let summary = ListeningSummary([event("demo0", 25), event("demo1", 30), event("demo1", 50),
            event("demo2", 80, days: 31)], library: .demo, now: date)
        XCTAssertEqual(summary.unfinished.map(\.id), ["demo1"])
        XCTAssertEqual(summary.top.map(\.id), ["demo1", "demo0"])
    }

    func testLyricTimeAndMismatchedDuration() {
        let song = Library.demo.songs[0]
        let lines = Lyrics(synced: "[00:04.25]Inicio\n[00:10.50]Fin", plain: nil, duration: 16, instrumental: nil)
        XCTAssertEqual(lines.lines(for: song).compactMap(\.seconds), [4.25, 10.5])
        let other = Lyrics(synced: lines.synced, plain: "Otra versión", duration: 40, instrumental: nil)
        XCTAssertNil(other.lines(for: song).first?.seconds)
        XCTAssertEqual(other.lines(for: song).first?.text, "Otra versión")
    }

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
