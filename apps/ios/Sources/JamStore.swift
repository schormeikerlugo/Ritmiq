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
    private var commands: Task<Void, Never>?
    private var hasSpeakerUpdate = false
    private var speakerRevision = 0
    private var nextPlay = 0
    private var resumePosition: Double?
    private var revision = 0
    private var rosterVersion = 0
    private var pendingReload = false
    @Published private(set) var room: JamRoom? {
        didSet { if oldValue == nil, room != nil { player?.enteringJam() } }
    }
    @Published private(set) var roster = JamRoster()
    @Published private(set) var hosting = false
    @Published private(set) var connected = false
    @Published private(set) var busy = false
    @Published private(set) var invited = Set<String>()
    @Published private(set) var round: JamRound?
    @Published var warning: String?
    @Published private(set) var lockControls = false
    let tvActivity = TVLiveControls()
    @Published private(set) var speakers = [JamRoom]()
    @Published private(set) var discoveryFailed = false
    private var hostedKey: String { "ritmiq.ios.hostedSpeakers.\(owner)" }
    private var hostedHere: [String] { UserDefaults.standard.stringArray(forKey: hostedKey) ?? [] }
    @Published var presented = false
    var following: Bool { room?.kind == .sync && !hosting }
    var remote: Bool { room?.kind == .speaker && !hosting }
    var demo: Bool { owner == "demo" }
    // A same-account TV remote shares the host's user ID but is still a guest.
    var canManage: Bool { hosting && room?.host_id == owner }
    func canManageMember(_ id: String) -> Bool {
        canManage && id != owner && roster.members.contains { $0.id == id }
    }

    init(owner: String, client: Client) {
        self.owner = owner
        self.client = client
    }

    func attach(_ player: Player) {
        self.player = player
        player.jam = self
        if remote && tvActivity.status != .dismissed && !lockControls { tvActivity.begin(self) }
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
                if ProcessInfo.processInfo.arguments.contains("-ritmiq-host-test") {
                    self.roster.members += ["alex", "sol"].map { JamMember(user_id: $0, role: "guest") }
                    self.roster.profiles = CommunityState.fixture.profiles
                    self.roster.queue = ["Aurora", "Prisma", "Horizonte"].enumerated().map { i, title in
                        JamEntry(id: "song\(i)", suggested_by: "alex",
                            track: SharedTrack(ytId: "demo\(i)", title: title, artist: "Ritmiq", coverUrl: nil, durationSeconds: 16),
                            position: Double(i))
                    }
                }
                self.hosting = true
                self.connected = true
                return
            }
            #endif
            let room = try await self.client.createJam(kind: kind, owner: self.owner)
            guard current == self.revision else { return }
            if kind == .speaker { UserDefaults.standard.set(Array(([room.id] + self.hostedHere).prefix(12)), forKey: self.hostedKey) }
            self.open(room, hosting: true)
        }
    }

    func discoverSpeakers() async {
        guard room == nil else { return }
        #if targetEnvironment(simulator)
        if demo, ProcessInfo.processInfo.arguments.contains("-ritmiq-tv-test") {
            let track = SharedTrack(ytId: "television", title: "Luz de noche", artist: "Ritmiq", coverUrl: nil, durationSeconds: 240)
            speakers = [JamRoom(id: "sim-tv", host_id: owner, code: "TV1234", kind: .speaker, current_track: track,
                                position_seconds: 45, is_playing: true)]
            return
        }
        #endif
        guard !demo else { return }
        do {
            let result = try await client.mySpeakers(owner: owner, hostedHere: Set(hostedHere))
            guard !Task.isCancelled, room == nil else { return }
            discoveryFailed = false
            speakers = result
        } catch {
            if !Task.isCancelled && room == nil { discoveryFailed = true; speakers = [] }
        }
    }

    func connectSpeaker(_ speaker: JamRoom) {
        guard room == nil, !busy, speaker.host_id == owner, speaker.kind == .speaker else { return }
        #if targetEnvironment(simulator)
        if demo {
            room = speaker
            connected = true
            roster.members = [JamMember(user_id: owner, role: "host")]
            player?.beginRemote(speaker)
            tvActivity.begin(self)
            return
        }
        #endif
        let current = revision
        perform {
            let latest = try await self.client.jamRoom(id: speaker.id, owner: self.owner)
            guard current == self.revision else { return }
            guard latest.id == speaker.id, latest.code == speaker.code,
                  latest.isMySpeaker(owner: self.owner, hostedHere: Set(self.hostedHere), now: Date())
            else { throw JamError.missing }
            self.open(latest, hosting: false)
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

    func transfer(to id: String) {
        guard let room, canManageMember(id), round == nil else { return }
        perform {
            guard self.room?.id == room.id, self.canManageMember(id), self.round == nil else { throw JamError.changed }
            if !self.demo {
                self.persist()
                await self.writes?.value
                guard self.room?.id == room.id, self.canManageMember(id) else { throw JamError.changed }
                try await self.client.transferJam(room, to: id, owner: self.owner)
            }
            guard var latest = self.room, latest.id == room.id else { return }
            if self.hosting && latest.host_id == self.owner {
                latest.host_id = id
                latest.current_track = self.player?.queue.current.map(SharedTrack.init)
                latest.position_seconds = self.player?.progress.seconds ?? 0
                latest.is_playing = self.player?.playing == true
                self.changeHost(latest)
            }
            self.scheduleReload()
        }
    }

    private func changeHost(_ latest: JamRoom) {
        let wasHost = hosting
        rosterVersion += 1
        room = latest
        hosting = latest.host_id == owner
        roster.members = roster.members.map {
            JamMember(user_id: $0.id, role: $0.id == latest.host_id ? "host" : "guest")
        }
        invited.removeAll()
        startTask?.cancel()
        prepareTask?.cancel()
        round = nil
        resumePosition = nil
        if hosting {
            commands?.cancel()
            tvActivity.stop()
            TVLockControls.shared.clear()
            lockControls = false
            player?.becomeJamHost()
            if latest.kind == .speaker {
                if !demo { UserDefaults.standard.set(Array(([latest.id] + hostedHere).prefix(12)), forKey: hostedKey) }
                speakerState()
            }
        } else if wasHost {
            writes?.cancel()
            hasSpeakerUpdate = false
            if following { player?.followAfterTransfer() }
            if remote {
                player?.beginRemote(latest)
                tvActivity.begin(self)
            }
        }
    }

    func expel(_ id: String) {
        guard let room, canManageMember(id) else { return }
        perform {
            guard self.room?.id == room.id, self.canManageMember(id) else { throw JamError.changed }
            defer { self.scheduleReload() }
            if !self.demo { try await self.client.removeJamParticipant(id, room: room, owner: self.owner) }
            guard self.room?.id == room.id else { return }
            self.rosterVersion += 1
            self.roster.members.removeAll { $0.id == id }
            self.reconcileWaiting()
        }
    }

    private func reconcileWaiting() {
        guard hosting, round?.started == false else { return }
        round?.waiting.formIntersection(Set(roster.members.map(\.id)).union([owner]))
        startIfReady()
    }

    func rotateCode() {
        guard let room, canManage else { return }
        perform {
            guard self.room?.id == room.id, self.room?.code == room.code, self.canManage else { throw JamError.changed }
            let code = self.demo ? JamRoom.newCode() : try await self.client.rotateJamCode(room, owner: self.owner)
            guard self.room?.id == room.id else { return }
            self.rosterVersion += 1
            self.room?.code = code
            self.invited.removeAll()
            if !self.demo {
                do { try await self.client.cancelOldJamInvitations(room, owner: self.owner) }
                catch { self.warning = "El código cambió. Puede que sigan apareciendo invitaciones con el código anterior." }
            }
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
    func toggleLockControls() async {
        if lockControls {
            TVLockControls.shared.clear()
            lockControls = false
        } else {
            lockControls = await TVLockControls.shared.enable(self)
            if !lockControls && remote { warning = "Activa los avisos de Ritmiq en Ajustes para usar el mando en el bloqueo." }
        }
    }
    func stop() {
        commands?.cancel()
        commands = nil
        hasSpeakerUpdate = false
        tvActivity.stop()
        TVLockControls.shared.clear()
        lockControls = false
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
        speakers = []
        hosting = false
        roster = JamRoster()
        invited.removeAll()
        round = nil
        resumePosition = nil
        player?.endFollowing()
    }

    private func open(_ session: JamRoom, hosting: Bool) {
        guard client.owner == owner else { return }
        room = session
        self.hosting = hosting
        if following { player?.beginFollowing() }
        if remote {
            player?.beginRemote(session)
            tvActivity.begin(self)
        }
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
            } else if table != "jam_sessions" || record["host_id"] as? String != self?.room?.host_id ||
                        record["code"] as? String != self?.room?.code {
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
                let snapshot = rosterVersion
                do {
                    let latest = try await client.jamRoom(id: room.id, owner: owner)
                    let members = try await client.roster(latest, owner: owner)
                    guard version == revision, !Task.isCancelled else { return }
                    if rosterVersion != snapshot { pendingReload = true; continue }
                    roster = members
                    if latest.host_id != self.room?.host_id {
                        changeHost(latest)
                        catchUp = false
                    } else if self.room?.code != latest.code {
                        self.room?.code = latest.code
                        invited.removeAll()
                    }
                    reconcileWaiting()
                    // The TV persists track changes but only broadcasts pause and seek.
                    // A slower REST snapshot must not undo newer broadcast controls.
                    if catchUp, !hosting, round == nil, !remote || !hasSpeakerUpdate {
                        self.room = latest
                        if remote { player?.mirror(latest); tvActivity.update(latest) }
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

    func move(_ entry: JamEntry, to destination: Int) {
        guard canManage, let room, let move = JamMove(roster.queue, id: entry.id, to: destination) else { return }
        perform {
            guard self.room?.id == room.id, self.canManage else { throw JamError.changed }
            defer { self.scheduleReload() }
            if !self.demo { try await self.client.reorderJam(move, room: room, owner: self.owner) }
            guard self.room?.id == room.id, self.canManage else { return }
            self.rosterVersion += 1
            if Set(self.roster.queue.map(\.id)) == Set(move.ordered.map(\.id)) {
                self.roster.queue = move.ordered
            }
        }
    }

    func use(_ entry: JamEntry, play: Bool) {
        guard let room, hosting || (!play && entry.suggested_by == owner),
              roster.queue.contains(where: { $0.id == entry.id }) else { return }
        perform {
            if self.demo {
                self.roster.queue.removeAll { $0.id == entry.id }
                return
            }
            let rows: [JamEntry] = try await self.client.liveRows("jam_queue", owner: self.owner, params: [
                "session_id": "eq.\(room.id)", "id": "eq.\(entry.id)", "played_at": "is.null"
            ], body: play ? ["played_at": ISO8601DateFormatter().string(from: Date())] : nil, method: play ? "PATCH" : "DELETE")
            guard self.room?.id == room.id, let confirmed = rows.first else { throw JamError.connection }
            self.rosterVersion += 1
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
    func control(_ action: String, seconds: Double? = nil, song: Song? = nil, fromLockScreen: Bool = false) {
        if remote, let room {
            var fields: [String: Any] = ["action": action, "speaker": true]
            fields["seconds"] = seconds
            if action == "play-now" {
                guard let song, song.yt_id?.isEmpty == false else { warning = JamError.unavailable.localizedDescription; return }
                fields["track"] = SharedTrack(song).jamFields
            }
            sendRemote(fields, room: room, fromLockScreen: fromLockScreen)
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

    private func sendRemote(_ fields: [String: Any], room: JamRoom, fromLockScreen: Bool) {
        let previous = commands
        let version = revision
        let action = fields["action"] as? String ?? ""
        #if targetEnvironment(simulator)
        if demo, action == "next" || action == "prev" {
            let next = action == "next"
            receive("speaker-state", ["currentTrack": ["title": next ? "Horizonte" : "Luz de noche",
                "ytId": next ? "television2" : "television", "artist": "Ritmiq", "durationSeconds": 240],
                "isPlaying": true, "positionSeconds": 0.0])
            return
        }
        #endif
        let repeatable = ["play", "pause", "seek"].contains(action)
        let expected = repeatable || action == "play-now" ? speakerRevision + 1 : nil
        let background = fromLockScreen || UIApplication.shared.applicationState != .active
        let taskID = background ? UIApplication.shared.beginBackgroundTask(withName: "Ritmiq TV") : .invalid
        commands = Task { [weak self] in
            defer { if taskID != .invalid { UIApplication.shared.endBackgroundTask(taskID) } }
            await previous?.value
            guard let self, revision == version, remote, self.room?.id == room.id, !Task.isCancelled else { return }
            do {
                if !demo {
                    if !background, let channel, channel.joined {
                        do { try await channel.send("control", fields) }
                        catch {
                            // A socket may still look joined just after unlocking.
                            // Only retry absolute commands; never skip twice.
                            guard repeatable, revision == version, remote else { throw error }
                            try await client.broadcastToSpeaker(id: room.id, owner: owner, fields: fields)
                        }
                    } else {
                        try await client.broadcastToSpeaker(id: room.id, owner: owner, fields: fields)
                    }
                }
            } catch {
                guard revision == version, remote else { return }
                if speakerRevision == expected { updateSpeaker(room) }
                warning = "No se pudo enviar la orden a la TV. Comprueba la conexión."
            }
        }
        // Paused hosts do not send periodic updates. Show the requested state
        // immediately; the next speaker-state always takes precedence.
        var next = room
        next.position_seconds = player?.progress.seconds ?? room.position_seconds
        switch action {
        case "play-now":
            next.current_track = SharedTrack.fromBroadcast(fields["track"])
            next.is_playing = true
            next.position_seconds = 0
        case "play": next.is_playing = true
        case "pause": next.is_playing = false
        case "seek": next.position_seconds = fields["seconds"] as? Double ?? next.position_seconds
        default: return
        }
        updateSpeaker(next)
    }

    func finishCommands() async { await commands?.value }

    private func updateSpeaker(_ state: JamRoom) {
        speakerRevision += 1
        hasSpeakerUpdate = true
        room = state
        player?.mirror(state)
        tvActivity.update(state)
    }

    func receive(_ event: String, _ fields: [String: Any]) {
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
            guard var state = room else { return }
            if let value = fields["currentTrack"] {
                if value is NSNull { state.current_track = nil }
                else if let track = SharedTrack.fromBroadcast(value) { state.current_track = track }
                else { return }
            }
            if let playing = fields["isPlaying"] as? Bool { state.is_playing = playing }
            if let seconds = fields["positionSeconds"] as? Double, seconds.isFinite { state.position_seconds = max(0, seconds) }
            updateSpeaker(state)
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
