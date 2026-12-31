import Foundation

struct MusicArtwork: Decodable {
    let title: String?
    let artist: String?
    let cover: String?
    let portrait: String?
    func decorate(_ song: Song, server: URL? = nil) -> Song {
        guard let artist, !artist.isEmpty, let performer = song.artist,
              ArtistName.key(performer) == ArtistName.key(artist) else { return song }
        var result = song
        func image(_ value: String?, kind: String) -> String? {
            guard let server, server.scheme == "https", let id = LocalMusic.key(song),
                  let value, URL(string: value)?.host?.hasSuffix(".dzcdn.net") == true else { return value }
            return server.appending(path: "art/\(kind)").appending(component: id).absoluteString
        }
        result.portrait = image(portrait, kind: "artist")
        if song.metadata_edited != true || title?.localizedCaseInsensitiveCompare(song.title) == .orderedSame {
            result.officialCover = image(cover, kind: "track")
        }
        return result
    }
}

struct MetadataAccess: Decodable {
    let version: String
    let can_edit: Bool
    let can_restore: Bool
    let title: String
    let artist: String?
    let album: String?
    let cover_url: String?
}

struct MetadataDraft {
    var title: String
    var artist: String
    var album: String
    var cover: String?
    init(_ song: Song) {
        title = song.title
        artist = song.artist ?? ""
        album = song.album ?? ""
        cover = song.cover_url
    }
    var cleanTitle: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }
    var cleanArtist: String { artist.trimmingCharacters(in: .whitespacesAndNewlines) }
    var cleanAlbum: String { album.trimmingCharacters(in: .whitespacesAndNewlines) }
    var valid: Bool { !cleanTitle.isEmpty && [cleanTitle, cleanArtist, cleanAlbum].allSatisfy { $0.count <= 500 } }
    func changed(_ song: Song) -> Bool {
        cleanTitle != song.title || cleanArtist != (song.artist ?? "") || cleanAlbum != (song.album ?? "") || cover != song.cover_url
    }
}

struct MusicCandidate: Decodable {
    let title: String
    let artist: String
    let album: String?
    let cover: String
    let coverSmall: String?
    let durationSeconds: Double?
    let score: Double
}

struct MusicAnalysis: Decodable {
    struct Change: Decodable, Identifiable {
        let id: String
        let updated_at: String
        let title: String
        let artist: String?
        let proposed: String
        let performer: String?
        let kind: String
        var payload: [String:Any] {
            ["id": id, "updated_at": updated_at, "proposed": proposed, "performer": (performer as Any?) ?? NSNull()]
        }
    }
    struct Proposal: Decodable, Identifiable {
        let id: String
        let yt_id: String
        let title: String
        let artist: String
        let album: String?
        let previous: String?
        let previous_artist: String?
    }
    let total: Int
    let matched: Int
    let unknown: Int
    let protected: Int
    let changes: [Change]
    let inbox: [Proposal]
}

extension Client {
    func confirmDelivery(_ token: String, track: String, owner: String) async {
        for delay in [0, 600, 1800, 5000, 15000] {
            if delay > 0 { try? await Task.sleep(for: .milliseconds(delay)) }
            guard !Task.isCancelled, self.owner == owner else { return }
            let confirmed: Bool? = try? await liveRows("rpc/music_confirm", owner: owner,
                body: ["p_track": track, "p_token": token])
            if confirmed == true { return }
        }
    }
    func candidates(_ draft: MetadataDraft, duration: Double?) async throws -> [MusicCandidate] {
        struct Response: Decodable { let candidates: [MusicCandidate] }
        await routes.prepare()
        guard let endpoint = routes.current else { throw ClientError.connection }
        var params = [URLQueryItem(name: "title", value: draft.cleanTitle),
                      URLQueryItem(name: "artist", value: draft.cleanArtist)]
        if let duration { params.append(.init(name: "duration", value: String(Int(duration.rounded())))) }
        let url = endpoint.url.appending(path: "art/candidates").appending(queryItems: params)
        var request = URLRequest(url: url, timeoutInterval: 22)
        endpoint.authorize(&request)
        let (data, response) = try await URLSession.shared.data(for: request, delegate: RejectRedirect())
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ClientError.connection }
        return try JSONDecoder().decode(Response.self, from: data).candidates.filter {
            URL(string: $0.cover)?.scheme == "https"
        }
    }
}

extension Catalog {
    func edit(_ song: Song, draft: MetadataDraft, access: MetadataAccess?, action: String) async throws {
        guard draft.valid else { throw ClientError.conflict }
        if demo {
            let edited = Song(id: song.id, title: draft.cleanTitle, artist: draft.cleanArtist,
                              cover_url: draft.cover, yt_id: song.yt_id, duration_seconds: song.duration_seconds,
                              demoFile: song.demoFile, album: draft.cleanAlbum)
            replaceMetadata([edited])
            return
        }
        guard let access, client.owner == owner else { throw ClientError.connection }
        let result: Song = try await client.liveRows("rpc/music_edit", owner: owner, body: [
            "p_track": song.id, "p_version": access.version, "p_action": action,
            "p_title": draft.cleanTitle, "p_artist": draft.cleanArtist,
            "p_album": draft.cleanAlbum, "p_cover": (draft.cover as Any?) ?? NSNull()
        ])
        guard client.owner == owner, result.id == song.id, result.yt_id == song.yt_id else { throw ClientError.conflict }
        replaceMetadata([result])
    }
    func apply(_ selection: [MusicAnalysis.Change]) async throws {
        guard !selection.isEmpty, client.owner == owner else { throw ClientError.connection }
        let count: Int = try await client.liveRows("rpc/music_apply", owner: owner,
            body: ["p_items": selection.map(\.payload)])
        guard client.owner == owner, count == selection.count else { throw ClientError.conflict }
        replaceMetadata(selection.compactMap { change in
            guard let source = library.lookup[change.id] else { return nil }
            return Song(id: source.id, title: change.proposed, artist: change.performer,
                        cover_url: source.cover_url, yt_id: source.yt_id, duration_seconds: source.duration_seconds,
                        album: source.album, metadata_edited: true)
        })
    }
}
