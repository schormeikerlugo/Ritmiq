import Combine
import XCTest
@testable import Ritmiq

final class PlaylistOrderTests: XCTestCase {
    func testOrderMustPreserveEveryTrackExactlyOnce() throws {
        let list = Library.demo.playlists[0]
        XCTAssertThrowsError(try list.reordered(["demo0", "demo1"]))
        XCTAssertThrowsError(try list.reordered(["demo0", "demo0", "demo2"]))
        XCTAssertThrowsError(try list.reordered(["demo0", "demo1", "unknown"]))
        let result = try list.reordered(["demo2", "demo0", "demo1"])
        XCTAssertEqual(result.playlist_tracks.map(\.position), [0, 1, 2])
        XCTAssertEqual(result.songs(in: Library.demo.lookup).map(\.title), ["Órbita", "Aurora", "Prisma"])
    }

    #if targetEnvironment(simulator)
    @MainActor func testMoveFavoritesPreservesMembershipAndOtherLists() {
        let music = Library.demo
        let favorites = Playlist(id: "fav", name: "Favoritas", cover_url: nil, is_favorites: true,
                                 playlist_tracks: [.init(track_id: "demo1", position: 9),
                                                   .init(track_id: "demo0", position: 3)])
        let catalog = Catalog(Library(songs: music.songs, playlists: [favorites] + music.playlists),
                              owner: "demo", client: Client(testSession: .shared, owner: "demo"))
        catalog.moveTracks(in: favorites, songs: favorites.songs(in: music.lookup), from: [0], to: 2)
        XCTAssertEqual(catalog.library.playlists[0].playlist_tracks.map(\.track_id), ["demo1", "demo0"])
        XCTAssertEqual(catalog.library.favorites, ["demo0", "demo1"])
        XCTAssertEqual(catalog.library.playlists[1], music.playlists[0])
        catalog.moveTracks(in: favorites, songs: favorites.songs(in: music.lookup), from: [0], to: 2)
        XCTAssertEqual(catalog.message, ClientError.conflict.localizedDescription)
    }

    @MainActor func testSaveSendsPWAOrderAndRejectsAnotherAccount() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [OrderAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "owner")
        let list = Library.demo.playlists[0]
        let order = ["demo2", "demo0", "demo1"]
        try await client.saveOrder(order, in: list, owner: "owner")
        do {
            try await client.saveOrder(order, in: list, owner: "another")
            XCTFail("Cuenta incorrecta")
        } catch is CancellationError {}
    }

    @MainActor func testFailedWriteAndStaleRemoteRestoreOriginalOrder() async throws {
        for scenario in ["failed", "stale"] {
            let config = URLSessionConfiguration.ephemeral
            config.protocolClasses = [FailedOrderAPI.self]
            let owner = scenario + "-" + UUID().uuidString
            let catalog = Catalog(.demo, owner: owner, client: Client(testSession: URLSession(configuration: config), owner: owner))
            let list = catalog.library.playlists[0]
            catalog.moveTracks(in: list, songs: catalog.library.songs, from: [2], to: 0)
            XCTAssertEqual(catalog.library.playlists.first?.playlist_tracks.first?.track_id, "demo2")
            let finished = expectation(description: "Se confirmó o se revirtió el cambio")
            let observation = catalog.$working.sink { if !$0 { finished.fulfill() } }
            await fulfillment(of: [finished], timeout: 4)
            observation.cancel()
            XCTAssertEqual(catalog.library.playlists.first, list)
            XCTAssertEqual(catalog.message, (scenario == "stale" ? ClientError.conflict : .connection).localizedDescription)
        }
    }
    #endif
}

#if targetEnvironment(simulator)
private final class FailedOrderAPI: OrderAPI {
    override var writeStatus: Int { 503 }
}

private class OrderAPI: URLProtocol {
    var writeStatus: Int { 201 }
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        guard let url = request.url else { return }
        let params = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func query(_ name: String) -> String? { params.first { $0.name == name }?.value }
        XCTAssertEqual(url.host, "ritmiq.invalid")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer test")
        var data = Data()
        var status = 200
        switch (request.httpMethod, url.path) {
        case ("GET", "/rest/v1/playlists"):
            XCTAssertEqual(query("id"), "eq.local")
            let owner = query("user_id") ?? ""
            XCTAssertTrue(owner == "eq.owner" || owner.hasPrefix("eq.failed-") || owner.hasPrefix("eq.stale-"))
            var list = Library.demo.playlists[0]
            list.playlist_tracks.reverse()
            if owner.hasPrefix("eq.stale-") { list.playlist_tracks.removeLast() }
            data = try! JSONEncoder().encode([list])
        case ("POST", "/rest/v1/playlist_tracks"):
            XCTAssertEqual(query("on_conflict"), "playlist_id,track_id")
            XCTAssertEqual(request.value(forHTTPHeaderField: "Prefer"), "resolution=merge-duplicates,return=minimal")
            var body = request.httpBody ?? Data()
            if let stream = request.httpBodyStream {
                stream.open()
                defer { stream.close() }
                var bytes = [UInt8](repeating: 0, count: 1024)
                while stream.hasBytesAvailable {
                    let n = stream.read(&bytes, maxLength: bytes.count)
                    guard n > 0 else { break }
                    body.append(contentsOf: bytes.prefix(n))
                }
            }
            let rows = try? JSONSerialization.jsonObject(with: body) as? [[String: Any]]
            XCTAssertEqual(rows?.compactMap { $0["playlist_id"] as? String }, ["local", "local", "local"])
            XCTAssertEqual(rows?.compactMap { $0["track_id"] as? String }, ["demo2", "demo0", "demo1"])
            XCTAssertEqual(rows?.compactMap { $0["position"] as? Int }, [0, 1, 2])
            status = writeStatus
        default: XCTFail("Ruta inesperada"); status = 404
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
