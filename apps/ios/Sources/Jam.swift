import Foundation

enum JamKind: String, Codable { case sync, speaker }

struct JamRoom: Decodable, Identifiable {
    let id: String
    var host_id: String
    var code: String
    let kind: JamKind
    var current_track: SharedTrack?
    var position_seconds: Double
    var is_playing: Bool
    var updated_at: String? = nil

    func isMySpeaker(owner: String, hostedHere: Set<String>, now: Date) -> Bool {
        guard kind == .speaker, host_id == owner, !hostedHere.contains(id), Self.normalize(code) != nil,
              let updated_at else { return false }
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions.insert(.withFractionalSeconds)
        let date = formatter.date(from: updated_at) ?? ISO8601DateFormatter().date(from: updated_at)
        guard let date else { return false }
        return date > now.addingTimeInterval(-180)
    }

    static func normalize(_ value: String) -> String? {
        var text = value.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("https://ritmiq.app/jam/") { text.removeFirst("https://ritmiq.app/jam/".count) }
        guard text.utf8.count == 6, text.utf8.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) })
        else { return nil }
        return text.uppercased()
    }

    static func newCode() -> String {
        String((0..<6).map { _ in "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".randomElement()! })
    }
}

struct JamMember: Decodable, Identifiable {
    let user_id: String
    let role: String
    var id: String { user_id }
}

struct JamEntry: Decodable, Identifiable {
    let id: String
    let suggested_by: String
    let track: SharedTrack
    var position: Double
}

struct JamRoster {
    var members = [JamMember]()
    var queue = [JamEntry]()
    var profiles = [String: Profile]()
}

struct JamRound {
    let id: Int
    var waiting: Set<String>
    var started = false
    mutating func ready(_ user: String, for play: Int) {
        if play == id && !started { waiting.remove(user) }
    }
    mutating func start(_ play: Int, force: Bool = false) -> Bool {
        guard !started, id == play, force || waiting.isEmpty else { return false }
        started = true
        waiting.removeAll()
        return true
    }
}

extension SharedTrack {
    init(_ song: Song) {
        self.init(ytId: song.yt_id, title: song.title, artist: song.artist, coverUrl: song.cover_url,
                  durationSeconds: song.duration_seconds)
    }
    var jamFields: [String: Any] {
        var fields: [String: Any] = [:]
        fields["id"] = ytId.map { "yt:" + $0 }
        fields["ytId"] = ytId
        fields["title"] = title
        fields["artist"] = artist
        fields["coverUrl"] = coverUrl
        fields["durationSeconds"] = durationSeconds
        return fields
    }
    static func fromBroadcast(_ value: Any?) -> SharedTrack? {
        guard let fields = value as? [String: Any], let data = try? JSONSerialization.data(withJSONObject: fields),
              let track = try? JSONDecoder().decode(Self.self, from: data), track.song != nil else { return nil }
        return track
    }
}

enum JamError: String, LocalizedError {
    case code = "Introduce los seis caracteres del código de la Jam."
    case missing = "La Jam ya no está disponible. Comprueba el código."
    case removed = "Ya no formas parte de esta Jam."
    case connection = "No se pudo confirmar la operación. Comprueba tu conexión y actualiza la sala."
    case unavailable = "La canción no está disponible para compartir en una Jam."
    case changed = "La sala cambió. Actualiza la Jam antes de volver a intentarlo."
    case pendingRemoval = "El veto se guardó, pero no se pudo confirmar la salida. Actualiza la sala y vuelve a expulsar a la persona si sigue en ella."
    case blocked = "No puedes volver a entrar en esta Jam con el código actual."
    var errorDescription: String? { rawValue }
}

extension Client {
    func mySpeakers(owner: String, hostedHere: Set<String>, now: Date = Date()) async throws -> [JamRoom] {
        let since = ISO8601DateFormatter().string(from: now.addingTimeInterval(-180))
        let rows: [JamRoom] = try await liveRows("jam_sessions", owner: owner, params: [
            "select": "id,code,host_id,kind,current_track,position_seconds,is_playing,updated_at",
            "host_id": "eq.\(owner)", "kind": "eq.speaker", "updated_at": "gt.\(since)",
            "order": "updated_at.desc"
        ])
        return rows.filter { $0.isMySpeaker(owner: owner, hostedHere: hostedHere, now: now) }
    }

    func createJam(kind: JamKind, owner: String) async throws -> JamRoom {
        for _ in 0..<5 {
            do {
                let result: [JamRoom] = try await liveRows("jam_sessions", owner: owner,
                    body: ["host_id": owner, "code": JamRoom.newCode(), "kind": kind.rawValue])
                guard let room = result.first else { throw JamError.connection }
                do { try await enterJam(room, hosting: true, owner: owner) }
                catch {
                    try? await exitJam(room, hosting: true, owner: owner)
                    throw JamError.connection
                }
                return room
            } catch ClientError.conflict { continue }
        }
        throw JamError.connection
    }

    func jamRoom(code: String? = nil, id: String? = nil, owner: String) async throws -> JamRoom {
        var filter = ["limit": "1"]
        if let code, let valid = JamRoom.normalize(code) { filter["code"] = "eq.\(valid)" }
        else if let id { filter["id"] = "eq.\(id)" }
        else { throw JamError.code }
        let rows: [JamRoom] = try await liveRows("jam_sessions", owner: owner, params: filter)
        guard let room = rows.first else { throw JamError.missing }
        return room
    }

    func enterJam(_ room: JamRoom, hosting: Bool, owner: String) async throws {
        // A TV and its remote can use the same account. Keep the TV's host row intact.
        if room.host_id == owner && !hosting { return }
        do {
            try await live("jam_participants", owner: owner, params: ["on_conflict": "session_id,user_id"],
                body: ["user_id": owner, "session_id": room.id, "role": hosting ? "host" : "guest",
                       "last_seen_at": ISO8601DateFormatter().string(from: Date())],
                prefer: "resolution=merge-duplicates,return=minimal")
        } catch {
            guard !hosting && !Task.isCancelled else { throw error }
            let bans: [[String: String]]? = try? await liveRows("jam_bans", owner: owner, params: [
                "select": "session_id", "session_id": "eq.\(room.id)", "user_id": "eq.\(owner)", "limit": "1"
            ])
            if bans?.isEmpty == false { throw JamError.blocked }
            throw error
        }
    }

    func exitJam(_ room: JamRoom, hosting: Bool, owner: String) async throws {
        if hosting {
            try await live("jam_sessions", owner: owner, params: ["id": "eq.\(room.id)", "host_id": "eq.\(owner)"],
                           method: "DELETE", prefer: "return=minimal")
        } else if room.host_id != owner {
            try await live("jam_participants", owner: owner,
                params: ["session_id": "eq.\(room.id)", "user_id": "eq.\(owner)", "role": "eq.guest"],
                method: "DELETE", prefer: "return=minimal")
        }
    }

    func roster(_ room: JamRoom, owner: String) async throws -> JamRoster {
        let filter = "eq.\(room.id)"
        async let participants: [JamMember] = liveRows("jam_participants", owner: owner,
            params: ["session_id": filter, "select": "user_id,role", "order": "joined_at.asc"])
        async let entries: [JamEntry] = liveRows("jam_queue", owner: owner, params: [
            "session_id": filter, "select": "id,suggested_by,track,position", "played_at": "is.null",
            "order": "position.asc,created_at.asc,id.asc"
        ])
        var roster = try await JamRoster(members: participants, queue: entries)
        guard roster.members.contains(where: { $0.id == owner }) else { throw JamError.removed }
        roster.profiles = try await people(Set(roster.members.map(\.id)), owner: owner)
        return roster
    }

    func jamInvitation(_ invite: JamInvite, accept: Bool, owner: String) async throws {
        struct Reply: Decodable {
            struct Result: Decodable { let id: String; let status: String }
            let invite: Result
        }
        let reply: Reply = try await liveRows("functions/v1/respond-jam-invite", owner: owner,
            body: ["inviteId": invite.id, "action": accept ? "accept" : "reject"])
        guard reply.invite.id == invite.id, reply.invite.status == (accept ? "accepted" : "rejected")
        else { throw JamError.connection }
    }
}
