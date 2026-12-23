import XCTest
import Network
import MediaPlayer
@testable import Ritmiq

final class LiveTests: XCTestCase {
    func testPresenceRequiresConsentAndAudio() {
        let song = Song(id: "yt:one", title: "Sol", artist: nil, cover_url: nil, yt_id: "one", duration_seconds: 90)
        XCTAssertEqual(PresenceUpdate(allowed: true, playing: true, buffering: false, song: song).song, song)
        XCTAssertNil(PresenceUpdate(allowed: nil, playing: true, buffering: false, song: song).song)
        XCTAssertNil(PresenceUpdate(allowed: false, playing: true, buffering: false, song: song).song)
        XCTAssertNil(PresenceUpdate(allowed: true, playing: false, buffering: false, song: song).song)
        XCTAssertNil(PresenceUpdate(allowed: true, playing: true, buffering: true, song: song).song)
        XCTAssertNil(PresenceUpdate(allowed: true, playing: true, buffering: false, song: Library.demo.songs[0]).song)
    }

    func testJamCodeAndTrackCompatibility() throws {
        XCTAssertEqual(JamRoom.normalize(" ab23xy\n"), "AB23XY")
        XCTAssertEqual(JamRoom.normalize("https://ritmiq.app/jam/ab23xy"), "AB23XY")
        XCTAssertNil(JamRoom.normalize("AB123"))
        XCTAssertNil(JamRoom.normalize("abc&fg"))
        XCTAssertNil(JamRoom.normalize("https://other.invalid/jam/ABC123"))
        XCTAssertNotNil(JamRoom.normalize(JamRoom.newCode()))
        let raw: [String: Any] = ["ytId": "abc", "title": "Canción", "artist": "Sol", "durationSeconds": 123.5]
        let track = try XCTUnwrap(SharedTrack.fromBroadcast(raw))
        XCTAssertEqual(track.song?.id, "yt:abc")
        XCTAssertEqual(SharedTrack.fromBroadcast(track.jamFields)?.song, track.song)
        XCTAssertNil(SharedTrack.fromBroadcast(["id": "local"]))
    }

    func testReadyIgnoresOldTrackAndDuplicateStart() {
        var round = JamRound(id: 5, waiting: ["a", "b"])
        round.ready("a", for: 5)
        round.ready("b", for: 4)
        XCTAssertFalse(round.start(5))
        round.ready("b", for: 5)
        XCTAssertFalse(round.start(4))
        XCTAssertTrue(round.start(5))
        XCTAssertFalse(round.start(5, force: true))
        var forced = JamRound(id: 6, waiting: ["b"])
        XCTAssertTrue(forced.start(6, force: true))
    }

    #if targetEnvironment(simulator)
    @MainActor func testTVControlsMirrorAndRestoreLocalPlayback() async throws {
        let player = Player()
        let store = JamStore(owner: "demo", client: Client(testSession: .shared, owner: "demo"))
        store.attach(player)
        defer { store.stop(); player.clear() }
        player.start(Library.demo.songs, at: 1)
        player.pause()
        player.seek(4)
        let personal = player.queue.snapshot
        let room = JamRoom(id: "speaker", host_id: "demo", code: "TV1234", kind: .speaker,
                           position_seconds: 0, is_playing: false)
        store.connectSpeaker(room)
        XCTAssertTrue(player.controllingTV)
        XCTAssertNil(player.queue.current)
        let song = Song(id: "me", title: "Luz", artist: "Sol", cover_url: nil, yt_id: "a1", duration_seconds: 130)
        player.start([song], at: 0)
        XCTAssertEqual(player.queue.current?.title, "Luz")
        XCTAssertTrue(player.playing)
        store.receive("speaker-state", ["currentTrack": ["ytId": "b2", "title": "Noche", "artist": "Azul",
                              "durationSeconds": 200], "positionSeconds": 28.5, "isPlaying": true])
        XCTAssertEqual(player.nowPlayingMetadata?[MPMediaItemPropertyTitle] as? String, "Noche")
        XCTAssertEqual(player.nowPlayingMetadata?[MPMediaItemPropertyArtist] as? String, "Azul")
        XCTAssertEqual(player.nowPlayingMetadata?[MPMediaItemPropertyPlaybackDuration] as? Double, 200)
        XCTAssertEqual(player.nowPlayingMetadata?[MPNowPlayingInfoPropertyElapsedPlaybackTime] as? Double, 28.5)
        player.toggle()
        XCTAssertFalse(player.playing)
        XCTAssertEqual(store.room?.is_playing, false)
        XCTAssertEqual(player.nowPlayingMetadata?[MPNowPlayingInfoPropertyPlaybackRate] as? Double, 0)
        player.play()
        XCTAssertTrue(player.playing)
        player.seek(250)
        XCTAssertEqual(store.room?.position_seconds, 200)
        player.pause()
        store.receive("speaker-state", ["positionSeconds": 34.0, "isPlaying": false])
        XCTAssertEqual(player.progress.seconds, 34)
        XCTAssertEqual(player.queue.current?.yt_id, "b2")
        store.receive("speaker-state", ["currentTrack": NSNull(), "isPlaying": false])
        XCTAssertNil(player.nowPlayingMetadata)
        await store.finishCommands()
        store.stop()
        XCTAssertFalse(player.playing)
        XCTAssertFalse(player.controllingTV)
        XCTAssertEqual(player.queue.snapshot.ids, personal.ids)
        XCTAssertEqual(player.queue.index, personal.index)
        XCTAssertEqual(player.progress.seconds, personal.seconds)
    }

    @MainActor func testSpeakerDiscoveryAndBackgroundControl() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [RoomAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "me")
        let now = try XCTUnwrap(ISO8601DateFormatter().date(from: "2026-12-23T12:00:00Z"))
        let devices = try await client.mySpeakers(owner: "me", hostedHere: ["here"], now: now)
        XCTAssertEqual(devices.map(\.id), ["tv"])
        try await client.broadcastToSpeaker(id: "tv", owner: "me", fields: ["action": "pause", "speaker": true])
        do {
            try await client.broadcastToSpeaker(id: "tv", owner: "other", fields: [:])
            XCTFail("No debe usarse otra cuenta")
        } catch is CancellationError {}
    }

    @MainActor func testJamRESTAndNotifications() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [RoomAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "me")
        let feed = try await client.socialFeed(owner: "me")
        XCTAssertEqual(feed.unread, 2)
        XCTAssertEqual(feed.people["alex"]?.name, "Alex")
        XCTAssertEqual(feed.notices.first?.data?.playlistId, "list")
        let room = try await client.createJam(kind: .sync, owner: "me")
        XCTAssertEqual(room.host_id, "me")
        let roster = try await client.roster(room, owner: "me")
        XCTAssertEqual(roster.queue.first?.track.song?.id, "yt:abc")
        try await client.exitJam(room, hosting: true, owner: "me")
        let otherDevice = try await client.jamRoom(code: "MUSIC2", owner: "me")
        XCTAssertEqual(otherDevice.kind, .speaker)
        // The mock rejects participant writes to the TV's session.
        try await client.enterJam(otherDevice, hosting: false, owner: "me")
        try await client.exitJam(otherDevice, hosting: false, owner: "me")
        try await client.jamInvitation(XCTUnwrap(feed.invitations.first), accept: true, owner: "me")
    }

    @MainActor func testLoopbackRealtimeJoinAndBroadcast() async throws {
        let server = try TestSocket()
        defer { server.stop() }
        let listening = expectation(description: "Loopback listening")
        server.start { listening.fulfill() }
        await fulfillment(of: [listening], timeout: 4)
        let port = try XCTUnwrap(server.listener.port?.rawValue)
        let client = Client(testSession: URLSession(configuration: .ephemeral), owner: "me")
        let channel = LiveChannel(client: client, owner: "me", name: "jam:local",
                                  subscriptions: [.init(table: "jam_sessions", filter: "id=eq.local")])
        defer { channel.stop() }
        let update = expectation(description: "Postgres change")
        let start = expectation(description: "Broadcast start")
        channel.testPort = port
        channel.connection = { connected in
            if connected { Task { try await channel.send("ready", ["userId": "me", "playId": 2]) } }
        }
        channel.change = { table, type, record in
            XCTAssertEqual(table, "jam_sessions")
            XCTAssertEqual(type, "UPDATE")
            XCTAssertEqual(record["id"] as? String, "local")
            update.fulfill()
        }
        channel.broadcast = { name, fields in
            XCTAssertEqual(name, "start")
            XCTAssertEqual(fields["playId"] as? Int, 2)
            start.fulfill()
        }
        channel.start()
        await fulfillment(of: [update, start], timeout: 7)
        XCTAssertTrue(channel.joined)
        channel.connection = { _ in }
    }
    #endif
}

#if targetEnvironment(simulator)
private final class TestSocket {
    let listener: NWListener
    private let queue = DispatchQueue(label: "org.ritmiq.test.loopback")
    private var connection: NWConnection?
    init() throws {
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        let options = NWProtocolWebSocket.Options()
        options.autoReplyPing = true
        params.defaultProtocolStack.applicationProtocols.insert(options, at: 0)
        listener = try NWListener(using: params)
    }
    func start(_ ready: @escaping () -> Void) {
        listener.stateUpdateHandler = { state in if case .ready = state { ready() } }
        listener.newConnectionHandler = { [weak self] connection in
            guard let self else { return }
            self.connection = connection
            connection.start(queue: self.queue)
            self.receive(connection)
        }
        listener.start(queue: queue)
    }
    func stop() { listener.cancel(); queue.async { self.connection?.cancel() } }
    private func receive(_ connection: NWConnection) {
        connection.receiveMessage { [weak self] data, _, _, error in
            guard let self, error == nil, let data, let frame = LiveFrame(data) else { return }
            XCTAssertEqual(frame.topic, "realtime:jam:local")
            if frame.event == "phx_join" {
                XCTAssertEqual(frame.payload["access_token"] as? String, "test")
                self.reply(connection, #"{"topic":"realtime:jam:local","event":"phx_reply","payload":{"status":"ok","response":{}},"ref":"1"}"#)
                self.reply(connection, #"{"topic":"realtime:jam:local","event":"postgres_changes","payload":{"data":{"type":"UPDATE","table":"jam_sessions","record":{"id":"local"}}}}"#)
                self.receive(connection)
            } else {
                XCTAssertEqual(frame.event, "broadcast")
                XCTAssertEqual(frame.payload["event"] as? String, "ready")
                self.reply(connection, #"{"topic":"realtime:jam:local","event":"broadcast","payload":{"event":"start","payload":{"playId":2,"startInMs":300}}}"#)
            }
        }
    }
    private func reply(_ connection: NWConnection, _ message: String) {
        let context = NWConnection.ContentContext(identifier: "text", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
        connection.send(content: Data(message.utf8), contentContext: context, isComplete: true, completion: .idempotent)
    }
}

private final class RoomAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url, url.host == "ritmiq.invalid" else { client?.urlProtocol(self, didFailWithError: URLError(.badURL)); return }
        let json: String
        switch (request.httpMethod, url.path) {
        case ("GET", "/rest/v1/notifications"):
            json = #"[{"id":"note","actor_id":"alex","type":"playlist_pulled","data":{"playlistId":"list"},"created_at":"2026-12-23"}]"#
        case ("GET", "/rest/v1/jam_invites"):
            json = #"[{"id":"invite","session_id":"tv","sender_id":"alex","code":"MUSIC2"}]"#
        case ("GET", "/rest/v1/profiles"): json = #"[{"user_id":"alex","display_name":"Alex"}]"#
        case ("POST", "/rest/v1/jam_sessions"):
            json = #"[{"id":"room","host_id":"me","code":"ABC123","kind":"sync","position_seconds":0,"is_playing":false}]"#
        case ("GET", "/rest/v1/jam_sessions") where url.query?.contains("kind=eq.speaker") == true:
            XCTAssertTrue(url.query?.contains("host_id=eq.me") == true)
            XCTAssertTrue(url.query?.contains("updated_at=gt.") == true)
            json = """
            [
              {"id":"tv","host_id":"me","code":"ABC123","kind":"speaker","position_seconds":0,"is_playing":true,"updated_at":"2026-12-23T11:59:30.123+00:00"},
              {"id":"here","host_id":"me","code":"ABC124","kind":"speaker","position_seconds":0,"is_playing":true,"updated_at":"2026-12-23T11:59:30Z"},
              {"id":"other","host_id":"alex","code":"ABC125","kind":"speaker","position_seconds":0,"is_playing":true,"updated_at":"2026-12-23T11:59:30Z"},
              {"id":"old","host_id":"me","code":"ABC126","kind":"speaker","position_seconds":0,"is_playing":true,"updated_at":"2026-12-23T11:57:00Z"},
              {"id":"sync","host_id":"me","code":"ABC127","kind":"sync","position_seconds":0,"is_playing":true,"updated_at":"2026-12-23T11:59:30Z"}
            ]
            """
        case ("POST", "/realtime/v1/api/broadcast"):
            XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer test")
            var data = request.httpBody ?? Data()
            if let stream = request.httpBodyStream {
                stream.open()
                defer { stream.close() }
                var buffer = [UInt8](repeating: 0, count: 1024)
                while stream.hasBytesAvailable {
                    let length = stream.read(&buffer, maxLength: 1024)
                    if length <= 0 { break }
                    data.append(contentsOf: buffer.prefix(length))
                }
            }
            let body = try? JSONSerialization.jsonObject(with: data) as? [String: [[String: Any]]]
            let message = body?["messages"]?.first
            XCTAssertEqual(message?["event"] as? String, "control")
            XCTAssertEqual(message?["topic"] as? String, "jam:tv")
            let payload = message?["payload"] as? [String: Any]
            XCTAssertEqual(payload?["speaker"] as? Bool, true)
            XCTAssertEqual(payload?["action"] as? String, "pause")
            json = "{}"
        case ("GET", "/rest/v1/jam_sessions"):
            json = #"[{"id":"tv","host_id":"me","code":"MUSIC2","kind":"speaker","position_seconds":18,"is_playing":true}]"#
        case ("POST", "/rest/v1/jam_participants"): json = ""
        case ("GET", "/rest/v1/jam_participants"): json = #"[{"user_id":"me","role":"host"}]"#
        case ("GET", "/rest/v1/jam_queue"):
            json = #"[{"id":"one","track":{"ytId":"abc"},"suggested_by":"me","position":0}]"#
        case ("DELETE", "/rest/v1/jam_sessions"):
            XCTAssertTrue(url.query?.contains("host_id=eq.me") == true)
            json = ""
        case ("POST", "/functions/v1/respond-jam-invite"): json = #"{"invite":{"id":"invite","status":"accepted"}}"#
        default: client?.urlProtocol(self, didFailWithError: URLError(.unsupportedURL)); return
        }
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(json.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
