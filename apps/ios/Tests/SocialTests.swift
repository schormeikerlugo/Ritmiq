import XCTest
@testable import Ritmiq

final class SocialTests: XCTestCase {
    func testSnapshotRoundTripPreservesOrderAndOmitsLocalFiles() throws {
        let tracks = ["two", "one"].map {
            Song(id: "yt:\($0)", title: $0, artist: "Sol", cover_url: nil, yt_id: $0, duration_seconds: 18.6)
        }
        let share = MusicShare(playlist: Library.demo.playlists[0], songs: tracks + Library.demo.songs)
        let body = try share.payload(to: "sol", message: "  Para ti ")
        XCTAssertEqual(body["message"] as? String, "Para ti")
        XCTAssertEqual(body["receiverId"] as? String, "sol")
        let snapshot = try XCTUnwrap(body["playlistSnapshot"])
        let data = try JSONSerialization.data(withJSONObject: snapshot)
        let playlist = try JSONDecoder().decode(SharedPlaylist.self, from: data)
        XCTAssertEqual(playlist.tracks.compactMap { $0.song?.id }, ["yt:two", "yt:one"])
        XCTAssertEqual(playlist.tracks.first?.durationSeconds, 19)
        XCTAssertThrowsError(try share.payload(to: "sol", message: String(repeating: "🎵", count: 141)))
        XCTAssertThrowsError(try MusicShare(playlist: nil, songs: Library.demo.songs).payload(to: "sol", message: ""))
    }

    func testSharedTrackIsTemporaryAndReusesSavedVideo() throws {
        let json = #"{"id":"item","kind":"track","sender_id":"sol","title":"Luz","yt_id":"video","duration_seconds":99}"#
        let item = try JSONDecoder().decode(SharedItem.self, from: Data(json.utf8))
        let song = try XCTUnwrap(item.songs.first)
        XCTAssertTrue(song.temporary)
        let row = Song(id: "saved", title: "Luz", artist: nil, cover_url: nil, yt_id: "video", duration_seconds: 99)
        XCTAssertEqual(Library(songs: [row], playlists: []).saved(song)?.id, "saved")
        let payload = try MusicShare(playlist: nil, songs: [song]).payload(to: "sol", message: "")
        XCTAssertNil(payload["message"])
        XCTAssertEqual(payload["kind"] as? String, "track")
        XCTAssertEqual(payload["ytId"] as? String, "video")
    }

    #if targetEnvironment(simulator)
    func testInvitationDirectionAndBadge() throws {
        var state = CommunityState.fixture
        let incoming = try XCTUnwrap(state.incoming.first)
        XCTAssertEqual(state.badge, 2)
        XCTAssertFalse(FriendshipAction.cancel(incoming).allowed(in: state, owner: "demo"))
        XCTAssertFalse(FriendshipAction.accept(incoming).allowed(in: state, owner: "other"))
        XCTAssertTrue(FriendshipAction.reject(incoming).allowed(in: state, owner: "demo"))
        state.apply(.accept(incoming), owner: "demo", receipt: incoming.id)
        XCTAssertEqual(state.badge, 1)
        XCTAssertFalse(FriendshipAction.accept(incoming).allowed(in: state, owner: "demo"))
        XCTAssertFalse(FriendshipAction.invite(state.person("sol")).allowed(in: state, owner: "demo"))
        let person = CommunityState.directory[0].profile
        state.apply(.invite(person), owner: "demo", receipt: "out")
        XCTAssertFalse(FriendshipAction.invite(person).allowed(in: state, owner: "demo"))
        let outgoing = try XCTUnwrap(state.outgoing.first)
        XCTAssertTrue(FriendshipAction.cancel(outgoing).allowed(in: state, owner: "demo"))
        XCTAssertFalse(FriendshipAction.reject(outgoing).allowed(in: state, owner: "demo"))
        state.apply(.cancel(outgoing), owner: "demo", receipt: outgoing.id)
        XCTAssertTrue(state.outgoing.isEmpty)
    }

    @MainActor func testSocialRequestsWithIsolatedTransport() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [LocalSocialAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "me")
        let state = try await client.community(owner: "me")
        XCTAssertEqual(state.friends.first?.id, "alex")
        XCTAssertEqual(state.activity.map(\.id), ["alex"])
        XCTAssertEqual(state.person("sol").name, "Sol")
        let results = try await client.searchPeople("@luna", owner: "me")
        XCTAssertEqual(results.map(\.id), ["luna"])
        _ = try await client.searchPeople("sol+music@example.org", owner: "me")
        let sent = try await client.friendship(.invite(results[0].profile), owner: "me")
        XCTAssertEqual(sent, "out")
        let cancelled = try await client.friendship(.cancel(.init(id: "out", requester: "me", addressee: "luna")), owner: "me")
        XCTAssertEqual(cancelled, "out")
        let accepted = try await client.friendship(.accept(XCTUnwrap(state.incoming.first)), owner: "me")
        XCTAssertEqual(accepted, "in")
        let item = try XCTUnwrap(state.inbox.first)
        try await client.markShared(item, saved: true, owner: "me")
        try await client.share(.init(playlist: nil, songs: item.songs), to: "alex", message: "Hola", owner: "me")
        let track = Song(id: "saved", title: "Luz", artist: nil, cover_url: nil, yt_id: "abc", duration_seconds: 12)
        let list = try await client.importPlaylist(name: "Sol", id: "copy", tracks: [track], owner: "me")
        XCTAssertEqual(list.playlist_tracks.first?.track_id, "saved")
        do {
            _ = try await client.searchPeople("@luna", owner: "other")
            XCTFail("No debe usarse la sesión de otra cuenta")
        } catch is CancellationError {}
    }
    #endif
}

#if targetEnvironment(simulator)
private final class LocalSocialAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url, url.host == "ritmiq.invalid", request.value(forHTTPHeaderField: "Authorization") == "Bearer test"
        else { client?.urlProtocol(self, didFailWithError: URLError(.badURL)); return }
        let json: String
        switch (request.httpMethod, url.path) {
        case ("POST", "/rest/v1/rpc/friend_changes"): json = #"{"changed":[{"user_id":"alex","username":"alex"}]}"#
        case ("GET", "/rest/v1/presence"): json = #"[{"user_id":"alex","expires_at":"later"},{"user_id":"stranger","expires_at":"later"}]"#
        case ("GET", "/rest/v1/friendships"): json = #"[{"id":"in","requester":"sol","addressee":"me"}]"#
        case ("GET", "/rest/v1/profiles"): json = #"[{"user_id":"sol","display_name":"Sol"}]"#
        case ("DELETE", "/rest/v1/friendships"):
            XCTAssertTrue(url.query?.contains("status=eq.pending") == true)
            XCTAssertTrue(url.query?.contains("id=eq.out") == true)
            XCTAssertTrue(url.query?.contains("requester=eq.me") == true)
            json = #"[{"id":"out","status":"pending"}]"#
        case ("GET", "/rest/v1/shared_items"): json = #"[{"kind":"playlist","playlist_snapshot":42},{"id":"item","kind":"track","sender_id":"alex","title":"Luz","yt_id":"abc"}]"#
        case ("PATCH", "/rest/v1/shared_items"):
            XCTAssertTrue(url.query?.contains("receiver_id=eq.me") == true)
            json = #"[{"id":"item"}]"#
        case ("GET", "/functions/v1/search-users"):
            if url.query?.contains("sol") == true { XCTAssertTrue(url.absoluteString.contains("sol%2Bmusic")) }
            json = #"{"users":[{"userId":"me","friendshipStatus":"none"},{"userId":"x","friendshipStatus":"blocked"},{"userId":"luna","username":"luna","friendshipStatus":"none"}]}"#
        case ("POST", "/functions/v1/send-friend-request"): json = #"{"friendship":{"id":"out","status":"pending"}}"#
        case ("POST", "/functions/v1/respond-friend-request"): json = #"{"friendship":{"id":"in","status":"accepted"}}"#
        case ("POST", "/functions/v1/send-share"): json = #"{"item":{"id":"00000000-0000-0000-0000-000000000001"}}"#
        case ("POST", "/rest/v1/playlists"), ("POST", "/rest/v1/playlist_tracks"):
            XCTAssertTrue(request.value(forHTTPHeaderField: "Prefer")?.contains("ignore-duplicates") == true)
            json = ""
        case ("GET", "/rest/v1/playlists"): json = #"[{"id":"copy","name":"Sol","is_favorites":false,"playlist_tracks":[{"track_id":"saved","position":0}]}]"#
        default: client?.urlProtocol(self, didFailWithError: URLError(.unsupportedURL)); return
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(json.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
