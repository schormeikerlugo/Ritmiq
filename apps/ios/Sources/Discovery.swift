import Foundation

extension RecommendationResponse {
    // Same positional weights and consensus bonus as hybrid-scoring.js.
    static func ranked(lastFM: [Song], youtube: [Song], excluding seed: String?) -> [Song] {
        var scores = [String: Double]()
        var order = [Song]()
        for (tracks, weight) in [(lastFM, 1.0), (youtube, 0.85)] {
            var seen = Set<String>()
            for (index, song) in tracks.enumerated() {
                guard let id = song.yt_id, !id.isEmpty, id != seed, seen.insert(id).inserted else { continue }
                let score = weight * (1 - Double(index) / Double(max(1, tracks.count - 1)))
                if scores[id] == nil { order.append(song); scores[id] = score }
                else { scores[id, default: 0] += score + 0.5 }
            }
        }
        return Array(order.sorted { scores[$0.yt_id ?? "", default: 0] > scores[$1.yt_id ?? "", default: 0] }.prefix(20))
    }
}

extension Client {
    func hybridMix(_ song: Song, owner: String, library: Library) async -> [Song] {
        async let last = related(song, owner: owner, youtube: false)
        async let yt = related(song, owner: owner, youtube: true)
        return await RecommendationResponse.ranked(lastFM: last?.songs(in: library) ?? [],
            youtube: yt?.songs(in: library) ?? [], excluding: song.yt_id)
    }

    private func related(_ song: Song, owner: String, youtube: Bool) async -> RecommendationResponse? {
        guard !Task.isCancelled, owner == self.owner else { return nil }
        if youtube {
            guard let video = song.yt_id, !video.isEmpty else { return nil }
            return try? await liveRows("functions/v1/yt-recs", owner: owner, params: ["seed": video])
        }
        guard let artist = song.artist, !artist.isEmpty else { return nil }
        return try? await recommendations(kind: "mix-by-track", seed: "\(artist)::\(song.title)")
    }
}

struct ArtistProfile: Decodable {
    struct Similar: Decodable { let name: String; let image: String? }
    struct Album: Decodable, Hashable {
        let title: String
        let coverUrl: String?
        let year: Int?
    }
    let name: String
    let image: String?
    let listeners: Int?
    let tags: [String]
    let bio: String?
    let topTracks: [DiscoveryTrack]
    let albums: [Album]
    var similar: [Similar]? = nil
    var bioUrl: String? = nil
}

struct AlbumDetail: Decodable {
    let album: String
    let artist: String
    let coverUrl: String?
    let year: Int?
    let tracks: [DiscoveryTrack]
}

struct DiscoveryTrack: Decodable {
    let ytId: String?
    let title: String
    let artist: String?
    let thumbnail: String?
    let duration: Double?

    static func playable(_ tracks: [Self], artist: String, library: Library) -> [Song] {
        SearchResponse(items: tracks.compactMap {
            guard let id = $0.ytId, !id.isEmpty else { return nil }
            return .init(id: id, title: $0.title, uploader: $0.artist ?? artist, thumbnail: $0.thumbnail, duration: $0.duration)
        }).songs(in: library)
    }
}

// Per-catalogue cache: never share authenticated responses between accounts.
@MainActor final class DiscoveryCache {
    private let cache = NSCache<NSString, NSData>()
    init() {
        cache.countLimit = 48
        cache.totalCostLimit = 3 * 1024 * 1024
    }

    func fetch<T: Decodable>(_ path: String, params: [String: String], catalog: Catalog) async throws -> T {
        let key = path + params.sorted { $0.key < $1.key }.map { "\($0.value.utf8.count):\($0.value)" }.joined()
        if let data = cache.object(forKey: key as NSString) { return try JSONDecoder().decode(T.self, from: data as Data) }
        let bytes = try await catalog.client.live("functions/v1/\(path)", owner: catalog.owner, params: params)
        try Task.checkCancellation()
        let result = try JSONDecoder().decode(T.self, from: bytes)
        cache.setObject(bytes as NSData, forKey: key as NSString, cost: bytes.count)
        return result
    }
}

extension Catalog {
    func artistProfile(_ name: String) async throws -> ArtistProfile {
        #if targetEnvironment(simulator)
        if demo {
            return ArtistProfile(name: name, image: nil, listeners: 12480, tags: ["electrónica", "ambient"],
                bio: "Tres pistas para probar la reproducción local.", topTracks: [],
                albums: [.init(title: "Sesión nocturna", coverUrl: nil, year: 2026)])
        }
        #endif
        return try await discovery.fetch("artist-detail", params: ["name": ArtistName.display(name)], catalog: self)
    }

    func resolveAlbum(artist: String, title: String) async throws -> AlbumDetail {
        #if targetEnvironment(simulator)
        if demo { return AlbumDetail(album: title, artist: artist, coverUrl: nil, year: 2026, tracks: []) }
        #endif
        return try await discovery.fetch("album-resolve", params: ["artist": artist, "album": title], catalog: self)
    }

    func albumSongs(_ detail: AlbumDetail) -> [Song] {
        if demo { return library.songs }
        return DiscoveryTrack.playable(detail.tracks, artist: detail.artist, library: library)
    }

    func saveAlbum(_ detail: AlbumDetail) async throws {
        let name = "\(detail.artist) – \(detail.album)"
        try await importCollection(key: "album.\(name)", name: name, cover: detail.coverUrl, songs: albumSongs(detail))
    }
}
