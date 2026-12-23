import SwiftUI

@MainActor
final class JamStore: ObservableObject {
    let owner: String
    private let client: Client
    private weak var player: Player?
    private var channel: LiveChannel?
    private var heartbeat: Task<Void, Never>?
    private var reload: Task<Void, Never>?
    private var startTask: Task<Void, Never>?
    private var prepareTask: Task<Void, Never>?
    private var writes: Task<Void, Never>?
    private var nextPlay = 0
    private var resumePosition: Double?
    private var revision = 0
    private var pendingReload = false
    @Published private(set) var room: JamRoom?
    @Published private(set) var roster = JamRoster()
    @Published private(set) var hosting = false
    @Published private(set) var connected = false
    @Published private(set) var busy = false
    @Published private(set) var invited = Set<String>()
    @Published private(set) var round: JamRound?
    @Published var warning: String?
    @Published var presented = false
    var following: Bool { room?.kind == .sync && !hosting }
    var remote: Bool { room?.kind == .speaker && !hosting }
    var demo: Bool { owner == "demo" }

    init(owner: String, client: Client) {
        self.owner = owner
        self.client = client
    }

    func attach(_ player: Player) {
        self.player = player
        player.jam = self
        if room != nil { scheduleReload() }
    }

    func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        warning = nil
        Task {
            defer { busy = false }
            do { try await action() }
            catch is CancellationError {}
            catch { warning = (error as? JamError ?? .connection).localizedDescription }
        }
    }

    func create(_ kind: JamKind) {
        guard room == nil else { return }
        let current = revision
        perform {
            #if targetEnvironment(simulator)
            if self.demo {
                self.room = JamRoom(id: "fixture", host_id: self.owner, code: "MUSIC2", kind: kind,
                                    position_seconds: 0, is_playing: false)
                self.roster.members = [JamMember(user_id: self.owner, role: "host")]
                self.hosting = true
                self.connected = true
                return
            }
            #endif
            let room = try await self.client.createJam(kind: kind, owner: self.owner)
            guard current == self.revision else { return }
            self.open(room, hosting: true)
        }
    }

    func join(_ code: String, invite: JamInvite? = nil, completion: (() -> Void)? = nil) {
        guard room == nil else { return }
        let current = revision
        perform {
            let room = try await self.client.jamRoom(code: code, owner: self.owner)
            guard current == self.revision else { return }
            if let invite, invite.session_id != room.id { throw JamError.missing }
            try await self.client.enterJam(room, hosting: false, owner: self.owner)
            guard current == self.revision else { return }
            self.open(room, hosting: false)
            self.presented = true
            if let invite {
                try await self.client.jamInvitation(invite, accept: true, owner: self.owner)
                completion?()
            }
        }
    }
    func decline(_ invite: JamInvite, completion: @escaping () -> Void) {
        perform {
            try await self.client.jamInvitation(invite, accept: false, owner: self.owner)
            completion()
        }
    }
    func invite(_ id: String) {
        guard let room, hosting, !invited.contains(id), id != owner else { return }
        perform {
            if !self.demo {
                try await self.client.live("functions/v1/send-jam-invite", owner: self.owner,
                    body: ["receiverId": id, "sessionId": room.id])
            }
            if self.room?.id == room.id { self.invited.insert(id) }
        }
    }
    func leave() {
        guard let room else { return }
        perform {
            if !self.demo { try await self.client.exitJam(room, hosting: self.hosting, owner: self.owner) }
            self.stop()
        }
    }
    func stop() {
        let restore = following
        revision += 1
        heartbeat?.cancel()
        reload?.cancel()
        reload = nil
        pendingReload = false
        startTask?.cancel()
        prepareTask?.cancel()
        writes?.cancel()
        writes = nil
        channel?.stop()
        channel = nil
        connected = false
        room = nil
        hosting = false
        roster = JamRoster()
        invited.removeAll()
        round = nil
        resumePosition = nil
        if restore { player?.endFollowing() }
    }

    private func open(_ session: JamRoom, hosting: Bool) {
        guard client.owner == owner else { return }
        room = session
        self.hosting = hosting
        if following { player?.beginFollowing() }
        if remote { player?.pause() }
        let socket = LiveChannel(client: client, owner: owner, name: "jam:\(session.id)", subscriptions: [
            .init(table: "jam_sessions", filter: "id=eq.\(session.id)"),
            .init(table: "jam_participants", filter: "session_id=eq.\(session.id)"),
            .init(table: "jam_queue", filter: "session_id=eq.\(session.id)")
        ])
        socket.connection = { [weak self] value in
            guard let self else { return }
            connected = value
            if value {
                scheduleReload(resume: true)
                if self.hosting, let player, player.playing, let song = player.queue.current, song.yt_id != nil {
                    if session.kind == .sync {
                        let position = player.progress.seconds
                        player.pause()
                        player.start(player.queue.songs, at: player.queue.index)
                        resumePosition = position
                    } else { didControl("play") }
                }
            } else {
                startTask?.cancel()
                prepareTask?.cancel()
                round = nil
                if following { player?.pause() }
            }
        }
        socket.change = { [weak self] table, type, record in
            if table == "jam_sessions", type == "DELETE", record["id"] as? String == session.id {
                self?.stop()
                self?.warning = "La Jam ha terminado."
            } else if table != "jam_sessions" || record["host_id"] as? String != self?.room?.host_id {
                self?.scheduleReload()
            }
        }
        socket.broadcast = { [weak self] event, fields in self?.receive(event, fields) }
        channel = socket
        socket.start()
        heartbeat = Task { [weak self] in
            var ticks = 0
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(3)) } catch { return }
                guard let self, let current = room, current.id == session.id else { return }
                ticks += 1
                if self.hosting && current.kind == .speaker { speakerState() }
                guard ticks % 10 == 0 else { continue }
                if self.hosting || current.host_id != owner {
                    _ = try? await client.live("jam_participants", owner: owner,
                        params: ["user_id": "eq.\(owner)", "session_id": "eq.\(current.id)"],
                        body: ["last_seen_at": ISO8601DateFormatter().string(from: Date())], method: "PATCH", prefer: "return=minimal")
                }
                if self.hosting { persist() }
                scheduleReload()
            }
        }
    }

    func scheduleReload(resume: Bool = false) {
        guard !demo, let room else { return }
        pendingReload = true
        guard reload == nil else { return }
        let version = revision
        reload = Task {
            defer { if revision == version { reload = nil } }
            var catchUp = resume
            while pendingReload, !Task.isCancelled {
                pendingReload = false
                do {
                    let latest = try await client.jamRoom(id: room.id, owner: owner)
                    let members = try await client.roster(latest, owner: owner)
                    guard version == revision, !Task.isCancelled else { return }
                    roster = members
                    if latest.host_id != self.room?.host_id {
                        let wasFollowing = following
                        hosting = latest.host_id == owner
                        self.room = latest
                        if wasFollowing && hosting { player?.endFollowing() }
                        if !wasFollowing && following { player?.beginFollowing() }
                        catchUp = true
                    }
                    if catchUp, !hosting, round == nil {
                        self.room = latest
                        if following, let song = latest.current_track?.song {
                            player?.prepareGuest(song, position: latest.position_seconds)
                            if latest.is_playing { player?.play() }
                        }
                    }
                    catchUp = false
                } catch let error as JamError {
                    guard revision == version else { return }
                    if error == .removed || error == .missing { stop() }
                    warning = error.localizedDescription
                } catch {
                    if !Task.isCancelled { warning = JamError.connection.localizedDescription }
                }
            }
        }
    }

    func suggest(_ song: Song) {
        guard let room, song.yt_id != nil, song.demoFile == nil else { return }
        let position = (roster.queue.map(\.position).max() ?? -1) + 1
        perform {
            try await self.client.live("jam_queue", owner: self.owner, body: ["session_id": room.id,
                "suggested_by": self.owner, "position": position, "track": SharedTrack(song).jamFields])
            self.scheduleReload()
        }
    }

    func use(_ entry: JamEntry, play: Bool) {
        guard let room, hosting || (!play && entry.suggested_by == owner),
              roster.queue.contains(where: { $0.id == entry.id }) else { return }
        perform {
            let rows: [JamEntry] = try await self.client.liveRows("jam_queue", owner: self.owner, params: [
                "session_id": "eq.\(room.id)", "id": "eq.\(entry.id)", "played_at": "is.null"
            ], body: play ? ["played_at": ISO8601DateFormatter().string(from: Date())] : nil, method: play ? "PATCH" : "DELETE")
            guard self.room?.id == room.id, let confirmed = rows.first else { throw JamError.connection }
            self.roster.queue.removeAll { $0.id == entry.id }
            if play, self.hosting, let song = confirmed.track.song { self.player?.start([song], at: 0) }
        }
    }

    private func send(_ event: String, _ fields: [String: Any]) {
        guard let channel, !demo else { return }
        Task { [weak self] in
            do { try await channel.send(event, fields) }
            catch { if self?.channel === channel { self?.warning = JamError.connection.localizedDescription } }
        }
    }
    private func persist() {
        guard hosting, !demo, let room, let player else { return }
        let track = player.queue.current.flatMap { $0.yt_id == nil ? nil : SharedTrack($0) }
        let previous = writes
        let fields: [String: Any] = ["current_track": track.map { $0.jamFields as Any } ?? NSNull(),
            "position_seconds": player.progress.seconds, "is_playing": player.playing && track != nil,
            "updated_at": ISO8601DateFormatter().string(from: Date())]
        writes = Task { [weak self] in
            await previous?.value
            guard let self, self.room?.id == room.id, self.hosting, !Task.isCancelled else { return }
            do {
                try await client.live("jam_sessions", owner: owner, params: ["id": "eq.\(room.id)", "host_id": "eq.\(owner)"],
                                      body: fields, method: "PATCH", prefer: "return=minimal")
            } catch { if !Task.isCancelled { warning = JamError.connection.localizedDescription } }
        }
    }

    // Called after AVPlayer has installed the item, before starting its audio.
    func coordinate(_ song: Song) -> Bool {
        guard hosting, room?.kind == .sync, !demo, connected, song.yt_id != nil else { return false }
        resumePosition = nil
        nextPlay += 1
        let id = nextPlay
        startTask?.cancel()
        prepareTask?.cancel()
        round = JamRound(id: id, waiting: Set(roster.members.map(\.id)).union([owner]))
        room?.current_track = SharedTrack(song)
        room?.is_playing = false
        persist()
        send("prepare", ["playId": id, "track": SharedTrack(song).jamFields])
        prepareTask = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(12)) } catch { return }
            guard let self, round?.id == id, round?.started == false else { return }
            warning = "Aún hay participantes cargando. Puedes iniciar la reproducción desde Jam."
        }
        return true
    }
    func ready() {
        guard let round, !round.started else { return }
        if hosting {
            self.round?.ready(owner, for: round.id)
            startIfReady()
        } else if following { send("ready", ["userId": owner, "playId": round.id]) }
    }
    func prepareResume(_ song: Song, position: Double) -> Bool {
        guard room?.current_track?.ytId != song.yt_id, coordinate(song) else { return false }
        resumePosition = position
        return true
    }
    func startIfReady(force: Bool = false) {
        guard hosting, let id = round?.id, round?.start(id, force: force) == true else { return }
        prepareTask?.cancel()
        send("start", ["playId": id, "startInMs": 300])
        startAfter(300, id: id)
    }
    private func startAfter(_ ms: Int, id: Int) {
        startTask?.cancel()
        startTask = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(max(0, min(ms, 3000)))) } catch { return }
            guard let self, round?.id == id, room != nil else { return }
            round = nil
            player?.play(coordinated: true)
            room?.is_playing = true
            if hosting, let seconds = resumePosition, seconds > 0 { player?.seek(seconds) }
            resumePosition = nil
            if hosting { persist() }
        }
    }
    func didControl(_ action: String, seconds: Double? = nil) {
        guard hosting, !demo else { return }
        if action == "pause" {
            startTask?.cancel()
            prepareTask?.cancel()
            round = nil
            resumePosition = nil
        }
        if room?.kind == .speaker { speakerState() }
        else if connected {
            var fields: [String: Any] = ["action": action]
            fields["seconds"] = seconds
            send("control", fields)
        }
        persist()
    }
    private func speakerState() {
        guard let player, connected, !demo else { return }
        let track = player.queue.current.flatMap { $0.yt_id == nil ? nil : SharedTrack($0) }
        send("speaker-state", ["currentTrack": track.map { $0.jamFields as Any } ?? NSNull(),
            "isPlaying": player.playing, "positionSeconds": player.progress.seconds])
    }
    func control(_ action: String, seconds: Double? = nil, song: Song? = nil) {
        if remote {
            var fields: [String: Any] = ["action": action, "speaker": true]
            fields["seconds"] = seconds
            if let song, song.yt_id != nil { fields["track"] = SharedTrack(song).jamFields }
            send("control", fields)
        } else if hosting {
            switch action {
            case "play": player?.play()
            case "pause": player?.pause()
            case "next":
                if let entry = roster.queue.first { use(entry, play: true) } else { player?.step() }
            case "prev": player?.step(back: true)
            case "seek": if let seconds { player?.seek(seconds) }
            default: break
            }
        }
    }

    private func receive(_ event: String, _ fields: [String: Any]) {
        guard room != nil, let player else { return }
        let id = fields["playId"] as? Int
        switch event {
        case "prepare" where following:
            guard let id, let track = SharedTrack.fromBroadcast(fields["track"]), let song = track.song else { return }
            startTask?.cancel()
            round = JamRound(id: id, waiting: [])
            room?.current_track = track
            room?.is_playing = false
            player.prepareGuest(song, position: 0)
        case "ready" where hosting:
            guard let id, let user = fields["userId"] as? String, user != owner else { return }
            round?.ready(user, for: id)
            startIfReady()
        case "start" where following:
            guard let id, round?.start(id) == true else { return }
            startAfter(fields["startInMs"] as? Int ?? 300, id: id)
        case "speaker-state" where remote:
            room?.current_track = SharedTrack.fromBroadcast(fields["currentTrack"])
            room?.is_playing = fields["isPlaying"] as? Bool ?? false
            room?.position_seconds = fields["positionSeconds"] as? Double ?? 0
        case "control":
            guard let action = fields["action"] as? String else { return }
            let seconds = fields["seconds"] as? Double
            if hosting && room?.kind == .speaker && fields["speaker"] as? Bool == true {
                if action == "play-now", let song = SharedTrack.fromBroadcast(fields["track"])?.song {
                    player.start([song], at: 0)
                } else { control(action, seconds: seconds) }
            } else if following {
                if action == "pause" { startTask?.cancel(); round = nil; player.pause() }
                if action == "play" { player.play() }
                if action == "seek", let seconds { player.seek(seconds) }
            }
        default: break
        }
    }
}
