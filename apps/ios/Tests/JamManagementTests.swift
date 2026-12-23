import XCTest
@testable import Ritmiq

final class JamManagementTests: XCTestCase {
    private func queue(_ positions: [Double]) -> [JamEntry] {
        positions.enumerated().map { index, value in
            JamEntry(id: "song\(index)", suggested_by: "friend", track: SharedTrack(ytId: "video\(index)",
                title: "Sol", artist: nil, coverUrl: nil, durationSeconds: 100), position: value)
        }
    }

    func testReorderPreservesEveryEntryAndHandlesTies() throws {
        for positions in [[0.0, 1, 2, 3], [0, 0, 0, 0], [-4, 1, 1, 1.1], [1, 1.nextUp, 3, 5]] {
            let original = queue(positions)
            for from in original.indices {
                for to in original.indices where from != to {
                    let move = try XCTUnwrap(JamMove(original, id: original[from].id, to: to))
                    var expected = original.map(\.id)
                    let entry = expected.remove(at: from)
                    expected.insert(entry, at: to)
                    XCTAssertEqual(move.ordered.map(\.id), expected)
                    XCTAssertEqual(move.ordered.map(\.position), move.ordered.map(\.position).sorted())
                    if positions == [0, 1, 2, 3] { XCTAssertEqual(move.changes.count, 1) }
                }
            }
        }
        XCTAssertNil(JamMove(queue([0, 1]), id: "song0", to: 0))
        XCTAssertNil(JamMove(queue([0, 1]), id: "song0", to: -1))
        XCTAssertNil(JamMove(queue([0, 1]), id: "gone", to: 1))
    }

    #if targetEnvironment(simulator)
    @MainActor func testHostWritesStayInRoomAndHandleStaleRows() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [HostAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "owner")
        var room = JamRoom(id: "room", host_id: "owner", code: "MUSIC2", kind: .sync,
                           position_seconds: 0, is_playing: false)
        let newCode = try await client.rotateJamCode(room, owner: "owner")
        XCTAssertNotEqual(newCode, room.code)
        XCTAssertEqual(JamRoom.normalize(newCode), newCode)
        try await client.cancelOldJamInvitations(room, owner: "owner")
        try await client.removeJamParticipant("friend", room: room, owner: "owner")
        let move = try XCTUnwrap(JamMove(queue([0, 1, 2]), id: "song0", to: 1))
        try await client.reorderJam(move, room: room, owner: "owner")
        let stale = try XCTUnwrap(JamMove(queue([0, 1, 2]), id: "song1", to: 0))
        do {
            try await client.reorderJam(stale, room: room, owner: "owner")
            XCTFail("No se confirmó la actualización de la fila")
        } catch JamError.changed {}
        try await client.transferJam(room, to: "friend", owner: "owner")
        do {
            try await client.removeJamParticipant("owner", room: room, owner: "owner")
            XCTFail("El anfitrión no puede expulsarse")
        } catch JamError.changed {}
        room.host_id = "friend"
        do {
            try await client.transferJam(room, to: "other", owner: "owner")
            XCTFail("Los invitados no pueden transferir la Jam")
        } catch JamError.changed {}
        do {
            try await client.reorderJam(move, room: room, owner: "owner")
            XCTFail("Los invitados no pueden ordenar")
        } catch JamError.changed {}
    }

    @MainActor func testRemoteCannotManageSameAccountTV() {
        let store = JamStore(owner: "demo", client: Client(testSession: .shared, owner: "demo"))
        store.connectSpeaker(JamRoom(id: "tv", host_id: "demo", code: "MUSIC2", kind: .speaker,
                                     position_seconds: 0, is_playing: false))
        defer { store.stop() }
        XCTAssertTrue(store.remote)
        XCTAssertFalse(store.canManage)
        store.rotateCode()
        store.transfer(to: "someone")
        store.expel("demo")
        XCTAssertFalse(store.busy)
        XCTAssertEqual(store.room?.code, "MUSIC2")
    }

    @MainActor func testTakingControlDoesNotExposePersonalQueue() {
        let player = Player()
        defer { player.clear() }
        player.start(Library.demo.songs, at: 1)
        player.pause()
        let saved = player.queue.snapshot
        let track = SharedTrack(ytId: "remote", title: "Jam", artist: nil, coverUrl: nil, durationSeconds: 180)
        player.beginRemote(JamRoom(id: "tv", host_id: "friend", code: "TV1234", kind: .speaker,
                                   current_track: track, position_seconds: 24, is_playing: true))
        player.becomeJamHost()
        XCTAssertFalse(player.controllingTV)
        XCTAssertFalse(player.playing)
        XCTAssertEqual(player.queue.current?.title, "Jam")
        XCTAssertEqual(player.progress.seconds, 24)
        player.endFollowing()
        XCTAssertEqual(player.queue.snapshot.ids, saved.ids)
        XCTAssertEqual(player.queue.index, saved.index)
    }
    #endif
}

#if targetEnvironment(simulator)
private final class HostAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url, url.host == "ritmiq.invalid" else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL)); return
        }
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func query(_ name: String) -> String? { items.first { $0.name == name }?.value }
        var data = request.httpBody ?? Data()
        if let stream = request.httpBodyStream {
            stream.open()
            defer { stream.close() }
            var bytes = [UInt8](repeating: 0, count: 1024)
            while stream.hasBytesAvailable {
                let count = stream.read(&bytes, maxLength: 1024)
                guard count > 0 else { break }
                data.append(contentsOf: bytes.prefix(count))
            }
        }
        let body = (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer test")
        var reply = Data()
        switch (request.httpMethod, url.path) {
        case ("POST", "/rest/v1/rpc/jam_transfer_host"):
            XCTAssertEqual(body["p_session_id"] as? String, "room")
            XCTAssertEqual(body["p_new_host_id"] as? String, "friend")
        case ("POST", "/rest/v1/jam_bans"):
            XCTAssertEqual(body["session_id"] as? String, "room")
            XCTAssertEqual(body["user_id"] as? String, "friend")
            XCTAssertEqual(query("on_conflict"), "session_id,user_id")
        case ("DELETE", "/rest/v1/jam_participants"):
            XCTAssertEqual(query("session_id"), "eq.room")
            XCTAssertEqual(query("user_id"), "eq.friend")
        case ("PATCH", "/rest/v1/jam_sessions"):
            XCTAssertEqual(query("id"), "eq.room")
            XCTAssertEqual(query("host_id"), "eq.owner")
            XCTAssertEqual(query("code"), "eq.MUSIC2")
            reply = (try? JSONSerialization.data(withJSONObject: [["id": "room", "code": body["code"] as? String ?? ""]])) ?? Data()
        case ("PATCH", "/rest/v1/jam_invites"):
            XCTAssertEqual(query("session_id"), "eq.room")
            XCTAssertEqual(query("sender_id"), "eq.owner")
            XCTAssertEqual(query("status"), "eq.pending")
            XCTAssertEqual(query("code"), "eq.MUSIC2")
            XCTAssertEqual(body["status"] as? String, "cancelled")
        case ("PATCH", "/rest/v1/jam_queue"):
            XCTAssertEqual(query("session_id"), "eq.room")
            XCTAssertEqual(query("played_at"), "is.null")
            if query("id") == "eq.song0" {
                XCTAssertEqual(query("position"), "eq.0.0")
                XCTAssertEqual(body["position"] as? Double, 1.5)
                reply = Data(#"[{"id":"song0"}]"#.utf8)
            } else { reply = Data("[]".utf8) }
        default: client?.urlProtocol(self, didFailWithError: URLError(.unsupportedURL)); return
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: reply)
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
