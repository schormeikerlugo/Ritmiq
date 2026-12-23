import Foundation

struct PersonResult: Decodable, Identifiable {
    let userId: String
    let username: String?
    let displayName: String?
    let avatarUrl: String?
    var friendshipStatus: String
    var id: String { userId }
    var profile: Profile {
        Profile(user_id: userId, username: username, display_name: displayName, avatar_url: avatarUrl, show_activity: nil)
    }
    var canInvite: Bool { friendshipStatus == "none" || friendshipStatus == "rejected" }
}

struct Invitation: Decodable, Identifiable {
    let id: String
    let requester: String
    let addressee: String
}

enum FriendshipAction {
    case invite(Profile), accept(Invitation), reject(Invitation), cancel(Invitation), remove(Profile)

    func allowed(in state: CommunityState, owner: String) -> Bool {
        switch self {
        case .accept(let row), .reject(let row):
            return row.addressee == owner && state.incoming.contains { $0.id == row.id && $0.requester == row.requester }
        case .cancel(let row):
            return row.requester == owner && state.outgoing.contains { $0.id == row.id && $0.addressee == row.addressee }
        case .remove(let person): return person.id != owner && state.friends.contains { $0.id == person.id }
        case .invite(let person):
            return person.id != owner && !state.friends.contains { $0.id == person.id } &&
                !state.incoming.contains { $0.requester == person.id } && !state.outgoing.contains { $0.addressee == person.id }
        }
    }
}

struct SharedTrack: Codable {
    let ytId: String?
    let title: String?
    let artist: String?
    let coverUrl: String?
    let durationSeconds: Double?

    var song: Song? {
        guard let ytId, !ytId.isEmpty else { return nil }
        return Song(id: "yt:" + ytId, title: title ?? "Sin título", artist: artist, cover_url: coverUrl,
                    yt_id: ytId, duration_seconds: durationSeconds.flatMap { (0...86400000).contains($0) ? $0 : nil })
    }
}

struct SharedPlaylist: Decodable {
    let coverUrl: String?
    let tracks: [SharedTrack]
}

struct SharedItem: Decodable, Identifiable {
    let id: String
    let sender_id: String
    let kind: String
    let title: String?
    let artist: String?
    let yt_id: String?
    let cover_url: String?
    let duration_seconds: Double?
    let playlist_name: String?
    let playlist_snapshot: SharedPlaylist?
    let message: String?
    var read_at: String?
    var saved_at: String?

    var isPlaylist: Bool { kind == "playlist" }
    var name: String { isPlaylist ? playlist_name ?? "Playlist compartida" : title ?? "Canción compartida" }
    var cover: String? { playlist_snapshot?.coverUrl ?? cover_url ?? playlist_snapshot?.tracks.first?.coverUrl }
    var songs: [Song] {
        if isPlaylist { return playlist_snapshot?.tracks.compactMap(\.song) ?? [] }
        let track = SharedTrack(ytId: yt_id, title: title, artist: artist, coverUrl: cover_url, durationSeconds: duration_seconds)
        return [track.song].compactMap { $0 }
    }
}

struct MusicShare: Identifiable {
    let id = UUID()
    let playlist: Playlist?
    let songs: [Song]
    var name: String { playlist?.name ?? songs.first?.title ?? "Música" }
    var cover: String? { playlist?.cover_url ?? songs.first?.cover_url }
    var playable: [Song] { songs.filter { $0.yt_id?.isEmpty == false && $0.demoFile == nil } }

    func payload(to receiver: String, message: String) throws -> [String: Any] {
        let tracks: [[String: Any]] = playable.map { song in
            var row: [String: Any] = ["title": song.title]
            row["ytId"] = song.yt_id
            row["artist"] = song.artist
            row["coverUrl"] = song.cover_url
            if let d = song.duration_seconds, (0...86400000).contains(d) { row["durationSeconds"] = Int(d.rounded()) }
            return row
        }
        let note = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let first = tracks.first, note.utf16.count <= 280 else { throw ClientError.social }
        var body: [String: Any]
        if let playlist {
            var snapshot: [String: Any] = ["playlistId": playlist.id, "tracks": tracks]
            snapshot["coverUrl"] = playlist.cover_url
            body = ["kind": "playlist", "playlistName": playlist.name, "playlistSnapshot": snapshot]
        } else {
            body = first
            body["kind"] = "track"
        }
        body["receiverId"] = receiver
        if !note.isEmpty { body["message"] = note }
        return body
    }
}

struct CommunityState {
    var friends: [Profile] = []
    var incoming: [Invitation] = []
    var outgoing: [Invitation] = []
    var profiles: [String: Profile] = [:]
    var inbox: [SharedItem] = []
    var activity: [Presence] = []
    var badge: Int { incoming.count + inbox.filter { $0.read_at == nil }.count }

    func person(_ id: String) -> Profile {
        profiles[id] ?? Profile(user_id: id, username: nil, display_name: "Usuario de Ritmiq", avatar_url: nil, show_activity: nil)
    }

    mutating func apply(_ action: FriendshipAction, owner: String, receipt: String) {
        switch action {
        case .invite(let person):
            profiles[person.id] = person
            outgoing.insert(Invitation(id: receipt, requester: owner, addressee: person.id), at: 0)
        case .accept(let row):
            incoming.removeAll { $0.id == row.id }
            if !friends.contains(where: { $0.id == row.requester }) { friends.append(person(row.requester)) }
        case .reject(let row): incoming.removeAll { $0.id == row.id }
        case .cancel(let row): outgoing.removeAll { $0.id == row.id }
        case .remove(let person):
            friends.removeAll { $0.id == person.id }
            activity.removeAll { $0.user_id == person.id }
        }
    }
}

#if targetEnvironment(simulator)
extension CommunityState {
    static let directory = [
        PersonResult(userId: "luna", username: "luna", displayName: "Luna", avatarUrl: nil, friendshipStatus: "none")
    ]
    static var fixture: Self {
        let alex = Profile(user_id: "alex", username: "alex", display_name: "Alex", avatar_url: nil, show_activity: nil)
        let sol = Profile(user_id: "sol", username: "sol", display_name: "Sol", avatar_url: nil, show_activity: nil)
        let tracks = [SharedTrack(ytId: "demo0", title: "Aurora", artist: "Ritmiq", coverUrl: nil, durationSeconds: 16)]
        let item = SharedItem(id: "mix", sender_id: "alex", kind: "playlist", title: nil, artist: nil, yt_id: nil,
            cover_url: nil, duration_seconds: nil, playlist_name: "Atardecer", playlist_snapshot: .init(coverUrl: nil, tracks: tracks),
            message: "Para el camino", read_at: nil, saved_at: nil)
        return Self(friends: [alex], incoming: [.init(id: "in", requester: "sol", addressee: "demo")],
                    profiles: ["alex": alex, "sol": sol], inbox: [item])
    }
}
#endif
