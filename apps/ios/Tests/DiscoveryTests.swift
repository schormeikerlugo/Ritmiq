import XCTest
@testable import Ritmiq

final class DiscoveryTests: XCTestCase {
    func testImportSelectionPreservesOrderAndSkipsMissingAndDuplicateVideos() {
        let tracks = ["Aurora", "Prisma", "Otra versión", "Falta", "Órbita"].map {
            SpotifyPlaylist.Track(title: $0, artist: "Ritmiq", durationMs: 16000)
        }
        let songs = Library.demo.songs
        let list = SpotifyPlaylist(name: "Pulso", coverUrl: nil, tracks: tracks)
        let review = SpotifyReview(list, matches: [tracks[0]: songs[0], tracks[1]: songs[1],
            tracks[2]: songs[0], tracks[4]: songs[2]])
        XCTAssertEqual(review.missing, 1)
        XCTAssertEqual(review.duplicates, [2])
        XCTAssertEqual(review.chosen(excluding: [songs[1].identity]).map(\.title), ["Aurora", "Órbita"])
        XCTAssertTrue(review.chosen(excluding: Set(songs.map(\.identity))).isEmpty)
    }

    func testCanonicalSpotifyLinksDiscardTrackingAndRejectOtherHosts() throws {
        let id = "0123456789abcdefghijAB"
        let source = try XCTUnwrap(SpotifySource(" https://open.spotify.com/intl-es/playlist/\(id)?si=tracking#foo "))
        XCTAssertEqual(source.link, "https://open.spotify.com/playlist/\(id)")
        XCTAssertEqual(SpotifySource("spotify:playlist:\(id)"), source)
        for invalid in ["http://open.spotify.com/playlist/\(id)", "https://open.spotify.com.invalid/playlist/\(id)",
                        "https://open.spotify.com/track/\(id)", "spotify:playlist:x", "https://elsewhere@open.spotify.com/playlist/\(id)"] {
            XCTAssertNil(SpotifySource(invalid))
        }
    }

    func testConsensusRankingAndLimit() {
        func song(_ index: Int) -> Song {
            Song(id: "yt:\(index)", title: "Luz", artist: nil, cover_url: nil, yt_id: String(index), duration_seconds: 90)
        }
        let result = RecommendationResponse.ranked(lastFM: [song(1), song(2), song(3)],
            youtube: [song(4), song(2), song(2), song(5)], excluding: "4")
        XCTAssertEqual(result.map(\.id), ["yt:2", "yt:1", "yt:3", "yt:5"])
        XCTAssertEqual(RecommendationResponse.ranked(lastFM: [], youtube: (1...42).map(song), excluding: nil).count, 20)
    }

    func testDownloadProgressLimitsMainActorUpdates() {
        let ticks = (1...10000).compactMap { DownloadProgress.step(bytes: 1, total: Int64($0), expected: 10000) }
        XCTAssertEqual(ticks.count, 20)
        XCTAssertEqual(ticks.last, 1)
        XCTAssertNil(DownloadProgress.step(bytes: 1, total: 1, expected: -1))
        XCTAssertEqual(DownloadProgress.step(bytes: 50, total: 101, expected: 100), 1)
    }

    #if targetEnvironment(simulator)
    @MainActor func testMusicServicesAndDeviceIsolation() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [DiscoveryAPI.self]
        let owner = UUID().uuidString
        let client = Client(testSession: URLSession(configuration: config), owner: owner)
        let catalog = Catalog(Library(songs: [], playlists: []), owner: owner, client: client)
        let source = try XCTUnwrap(SpotifySource("spotify:playlist:0123456789abcdefghijAB"))
        let preview = try await client.spotify(source, owner: owner)
        let track = try XCTUnwrap(preview.tracks.first)
        let results = try await client.search("\(track.artist) \(track.title) Topic")
        let song = try XCTUnwrap(track.match(results))
        XCTAssertEqual(song.artist, "A+B")
        XCTAssertEqual(song.yt_id, "official001")
        XCTAssertEqual(song.duration_seconds, 180)
        XCTAssertNil(track.match(SearchResponse(items: [])))
        let artist = try await catalog.artistProfile("A+B")
        let top = DiscoveryTrack.playable(artist.topTracks, artist: artist.name, library: catalog.library)
        XCTAssertEqual(top.map(\.id), ["yt:official001"])
        let detail = try await catalog.resolveAlbum(artist: artist.name, title: artist.albums[0].title)
        XCTAssertEqual(catalog.albumSongs(detail).first?.artist, "A+B")
        let mix = await client.hybridMix(song, owner: owner, library: catalog.library)
        XCTAssertEqual(mix.map(\.id), ["yt:related0001"])
        try await client.pushSubscription(Data(repeating: 1, count: 32), environment: "development", owner: owner)
        try await client.pushSubscription(nil, environment: "development", owner: owner)
        do {
            _ = try await client.spotify(source, owner: "other")
            XCTFail("No debe usarse el token de otro usuario")
        } catch is CancellationError {}
        XCTAssertFalse(PushRegistration.shared.supported)
    }
    #endif
}

#if targetEnvironment(simulator)
private final class DiscoveryAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url else { return }
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func query(_ name: String) -> String? { items.first { $0.name == name }?.value }
        let music = url.path == "/spotify/playlist" || url.path == "/yt/search"
        XCTAssertEqual(url.host, music ? "music.ritmiq.invalid" : "ritmiq.invalid")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), music ? "Bearer device-test" : "Bearer test")
        XCTAssertEqual(request.value(forHTTPHeaderField: "apikey"), music ? nil : "test")
        var status = 200
        let json: String
        switch url.path {
        case "/spotify/playlist":
            XCTAssertEqual(query("url"), "https://open.spotify.com/playlist/0123456789abcdefghijAB")
            json = #"{"name":"Pulso","tracks":[{"title":"Mar","artist":"A+B","durationMs":180000}]}"#
        case "/yt/search":
            XCTAssertEqual(query("q"), "A+B Mar Topic")
            XCTAssertTrue(url.absoluteString.contains("%2B"))
            json = #"{"items":[{"id":"other","uploader":"Fans"},{"id":"official001","uploader":"A+B - Topic"}]}"#
        case "/functions/v1/artist-detail":
            XCTAssertEqual(query("name"), "A+B")
            json = #"{"name":"A+B","tags":["soul"],"topTracks":[{"title":"Mar","ytId":"official001"},{"title":"Otro","ytId":null}],"albums":[{"title":"Ola"}]}"#
        case "/functions/v1/album-resolve":
            XCTAssertEqual(query("album"), "Ola")
            XCTAssertEqual(query("artist"), "A+B")
            json = #"{"artist":"A+B","album":"Ola","tracks":[{"title":"Mar","ytId":"official001"}]}"#
        case "/functions/v1/recommendations":
            XCTAssertEqual(query("seed"), "A+B::Mar")
            status = 502
            json = "{}"
        case "/functions/v1/yt-recs":
            XCTAssertEqual(query("seed"), "official001")
            json = #"{"seed":"official001","tracks":[{"ytId":"related0001","title":"Luna"}]}"#
        case "/rest/v1/rpc/set_ios_push":
            XCTAssertEqual(request.httpMethod, "POST")
            json = ""
        default: XCTFail("Ruta inesperada"); json = "{}"
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(json.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
