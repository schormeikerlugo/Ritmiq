import XCTest
@testable import Ritmiq

final class DownloadQueueTests: XCTestCase {
    func testPriorityCacheAndBoundedMisses() throws {
        let songs = (0..<9).map { Song(id: "track\($0)", title: "Música", artist: nil, cover_url: nil,
                                        yt_id: "v\($0)", duration_seconds: 30) }
        var queue = DownloadQueue(songs: songs)
        queue.checked = Set(songs.map(\.identity))
        queue.cached = ["yt:v7", "yt:v8"]
        XCTAssertEqual(queue.next(running: [], limit: 6), songs[7])
        XCTAssertEqual(queue.next(running: ["yt:v7"], limit: 6), songs[8])
        XCTAssertNil(queue.next(running: ["yt:v7","yt:v8","yt:v0","yt:v2"], limit: 6))
        queue.priority = songs[5].identity
        XCTAssertEqual(queue.next(running: [], limit: 2), songs[5])
        XCTAssertEqual(queue.next(running: ["yt:v0", "yt:v2"], limit: 6), songs[7])
        XCTAssertNil(queue.next(running: ["yt:v7","yt:v8"], limit: 2))
        queue.discard(songs[5].identity)
        XCTAssertNil(queue.priority)
        queue.paused = true
        let restored = try JSONDecoder().decode(DownloadQueue.self, from: JSONEncoder().encode(queue))
        XCTAssertNil(restored.next(running: [], limit: 6))
        XCTAssertEqual(restored.songs.count, 8)
        XCTAssertEqual(restored.cached, queue.cached)
    }

    func testAdaptiveLimitsAndEstimates() {
        XCTAssertEqual(DownloadQueue.limit(local: true, cellular: false, lowPower: false), 6)
        XCTAssertEqual(DownloadQueue.limit(local: false, cellular: false, lowPower: false), 4)
        XCTAssertEqual(DownloadQueue.limit(local: false, cellular: true, lowPower: false), 2)
        XCTAssertEqual(DownloadQueue.limit(local: true, cellular: false, lowPower: true), 2)
        XCTAssertEqual(DownloadQueue.limit(local: false, cellular: true, lowPower: true), 1)
        let rate = TransferRate()
        rate.resetWindow(now: 0)
        rate.observe("one", total: 500, expected: 1000, now: 0.25)
        XCTAssertNil(rate.remaining(4))
        rate.observe("one", total: 1000, expected: 1000, done: true, now: 1)
        XCTAssertEqual(rate.bytesPerSecond, 1000)
        XCTAssertEqual(rate.remaining(4), 4)
        rate.observe("two", total: 300, expected: 500, now: 1.1)
        rate.observe("three", total: 200, expected: 500, now: 1.5)
        XCTAssertEqual(rate.bytesPerSecond, 1000)
        XCTAssertEqual(rate.remaining(2), 1)
        rate.resetWindow(now: 30)
        XCTAssertNil(rate.remaining(2))
    }

    #if targetEnvironment(simulator)
    @MainActor func testHomeNetworkWhenRequested() async throws {
        // Opt in on the home Mac. Never contact the LAN from normal CI runs.
        try XCTSkipUnless(ProcessInfo.processInfo.environment["RITMIQ_TEST_HOME"] == "1")
        let routes = MusicRoutes(http: URLSession(configuration: .ephemeral))
        let remote = MusicEndpoint(url: URL(string: "https://ritmiq.org")!, token: "")
        routes.configure(server: remote, link: nil)
        for mode in [MusicRoutes.Mode.local, .remote] {
            routes.select(mode)
            let response = await routes.probe()
            XCTAssertNotNil(response)
            let endpoint = try XCTUnwrap(routes.current)
            XCTAssertEqual(endpoint.isHome, mode == .local)
            let ids = (0..<100).map { String(format: "fixture%04d", $0) }
            let cached = try await routes.cachedIDs(ids, at: endpoint)
            XCTAssertTrue(cached.isEmpty)
        }
    }

    @MainActor func testDirectRouteSkipsCredentialsAndReactsToNetworkChanges() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [HomeRouteAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "fixture")
        let routes = client.routes
        let remote = MusicEndpoint(url: URL(string: "https://ritmiq.org")!, token: "test-only")
        routes.configure(server: remote, link: nil)
        routes.select(.auto)
        await routes.prepare()
        XCTAssertEqual(routes.current, MusicEndpoint.home)
        let song = Song(id: "track", title: "Música", artist: nil, cover_url: nil, yt_id: "one", duration_seconds: 30)
        let request = try client.downloadRequest(song)
        XCTAssertFalse(request.allowsCellularAccess)
        XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
        XCTAssertNil(request.value(forHTTPHeaderField: "apikey"))
        XCTAssertEqual(request.url?.absoluteString, "http://192.168.50.10:3939/download/track?yt=one")
        XCTAssertEqual(client.source(song)?.absoluteString, "http://192.168.50.10:3939/stream/track?yt=one")
        let cached = try await routes.cachedIDs(["one","two"], at: .home)
        XCTAssertEqual(cached, ["one"])
        for _ in 0..<6 { XCTAssertTrue(routes.retryAfterFailure(try XCTUnwrap(request.url))) }
        XCTAssertEqual(routes.current, remote)
        XCTAssertFalse(routes.retryAfterFailure(remote.url))
        XCTAssertEqual(try client.downloadRequest(song).value(forHTTPHeaderField: "Authorization"), "Bearer test-only")
        routes.networkChanged(wifi: false, cellular: true, connected: true)
        await routes.prepare()
        XCTAssertEqual(routes.current, remote)
        routes.select(.local)
        await routes.prepare()
        XCTAssertNil(routes.current)
        XCTAssertNil(routes.alternate)
        routes.networkChanged(wifi: true, cellular: false, connected: true)
        await routes.prepare()
        XCTAssertEqual(routes.current, .home)
        routes.select(.remote)
        await routes.prepare()
        XCTAssertEqual(routes.current, remote)
        XCTAssertNil(routes.alternate)
    }
    #endif
}

#if targetEnvironment(simulator)
private final class HomeRouteAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        XCTAssertEqual(url.host, "192.168.50.10")
        XCTAssertNil(request.value(forHTTPHeaderField: "Authorization"))
        XCTAssertNil(request.value(forHTTPHeaderField: "apikey"))
        XCTAssertTrue(["/health", "/shared-cache/check"].contains(url.path))
        let text = url.path == "/health" ? #"{"ok":true,"service":"ritmiq"}"# : #"{"cached":["one","extra"]}"#
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(text.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
