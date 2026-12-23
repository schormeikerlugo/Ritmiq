import SwiftUI

struct LibrarySnapshot: Codable {
    let owner: String
    let songs: [Song]
    let playlists: [Playlist]

    func restore(for account: String) -> Library? {
        guard owner == account else { return nil }
        return Library(songs: songs, playlists: playlists)
    }
}

@MainActor
final class Catalog: ObservableObject {
    @Published private(set) var library: Library
    @Published private(set) var working = false
    @Published private(set) var offline = false
    @Published var message: String?
    @Published private(set) var profile: Profile?
    @Published private(set) var summary = ListeningSummary()
    @Published private(set) var mixes = [Mix]()
    private var mixSeed: String?
    @Published private(set) var friends = [Profile]()
    @Published private(set) var incoming = [Profile]()
    @Published private(set) var inbox = [SharedItem]()
    @Published private(set) var activity = [Presence]()
    @Published private(set) var socialError = false
    @Published private(set) var loadingFriends = false
    var badge: Int { incoming.count + inbox.filter { $0.read_at == nil }.count }
    var name: String { profile?.name ?? (demo ? "Demo" : "Ritmiq") }
    let owner: String
    let client: Client
    let streaks: StreakStore
    var demo: Bool { owner == "demo" }
    private let writer = DispatchQueue(label: "org.ritmiq.catalog", qos: .utility)

    init(_ library: Library, owner: String, client: Client) {
        self.library = library
        self.owner = owner
        self.client = client
        self.streaks = StreakStore(owner: owner, client: client)
        streaks.historyChanged = { [weak self] in await self?.loadHistory() }
        cache()
    }

    static func cached(for owner: String) async -> Library? {
        await Task.detached(priority: .userInitiated) {
            let url = LocalMusic.folder(owner).appending(component: "library.json")
            guard let data = try? Data(contentsOf: url) else { return nil }
            return (try? JSONDecoder().decode(LibrarySnapshot.self, from: data))?.restore(for: owner)
        }.value
    }
    private func cache() {
        guard !demo else { return }
        let value = LibrarySnapshot(owner: owner, songs: library.songs, playlists: library.playlists)
        writer.async {
            do {
                let url = try LocalMusic.prepare(value.owner).appending(component: "library.json")
                try JSONEncoder().encode(value).write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            } catch {
                Task { @MainActor in self.message = "No se pudo conservar la biblioteca en el iPhone." }
            }
        }
    }
    func refresh() async {
        guard !demo, !working, owner == client.owner else { return }
        working = true
        defer { working = false }
        do {
            let updated = try await client.connect()
            guard owner == client.owner else { return }
            library = updated
            offline = false
            cache()
            streaks.refresh()
            await loadPersonalization()
        } catch {
            offline = true
            if error as? ClientError == .login { message = "La sesión caducó. Vuelve a iniciar sesión para sincronizar." }
        }
    }
    func loadPersonalization() async {
        guard !demo, owner == client.owner else { return }
        if let result = try? await client.profile(), result.id == owner { profile = result }
        await loadHistory()
    }
    private var historyVersion = 0
    private func loadHistory() async {
        guard !demo, owner == client.owner else { return }
        historyVersion += 1
        let version = historyVersion
        if let events = try? await client.history() {
            let snapshot = library
            let result = await Task.detached(priority: .utility) { ListeningSummary(events, library: snapshot) }.value
            guard version == historyVersion else { return }
            summary = result
            streaks.setPlayedSeconds(result.playedSeconds)
        }
    }
    func loadMixes() async {
        guard !demo, owner == client.owner, let latest = summary.latest else { return }
        if mixSeed != latest.identity {
            mixSeed = latest.identity
            mixes = []
        }
        var queries: [(kind: String, seed: String, title: String, subtitle: String)] = []
        if let artist = latest.artist {
            queries.append(("mix-by-track", "\(artist)::\(latest.title)", "Porque escuchaste \(latest.title)", "Canciones similares a \(artist)"))
        }
        if let artist = summary.artists.first {
            queries.append(("similar-artist", artist, "Mix de \(artist)", "Artistas similares a los que más escuchas"))
            queries.append(("auto-genre-mix", "", "Mix por género", "Basado en lo que más escuchas"))
        }
        if summary.artists.count >= 2 {
            queries.append(("discover", "", "Para descubrir", "Artistas nuevos que podrían gustarte"))
        }
        for query in queries where !mixes.contains(where: { $0.id == query.kind }) {
            guard !Task.isCancelled, owner == client.owner, latest.identity == mixSeed else { return }
            guard let response = try? await client.recommendations(kind: query.kind, seed: query.seed),
                  !Task.isCancelled, latest.identity == mixSeed else { continue }
            let songs = response.songs(in: library)
            if songs.isEmpty { continue }
            let title = query.kind == "auto-genre-mix" ? response.seed.map { "Mix de \($0.capitalized)" } : nil
            mixes.append(Mix(id: query.kind, title: title ?? query.title, subtitle: query.subtitle, songs: songs))
        }
    }
    func saveProfile(name: String? = nil, sharing: Bool? = nil) {
        guard !demo, owner == client.owner else { return }
        perform { self.profile = try await self.client.editProfile(name: name, sharing: sharing) }
    }
    func loadSocial() async {
        guard !demo, owner == client.owner, !loadingFriends else { return }
        loadingFriends = true
        defer { loadingFriends = false }
        socialError = false
        do {
            friends = try await client.friends()
            let ids = Set(friends.map(\.id))
            activity = try await client.presence().filter { ids.contains($0.user_id) }
            incoming = try await client.requests()
            inbox = try await client.inbox()
        } catch { if !Task.isCancelled { socialError = true } }
    }
    func perform(_ action: @escaping @MainActor () async throws -> Void) {
        guard !working else { return }
        working = true
        Task {
            defer { working = false }
            do {
                try await action()
                offline = false
            } catch is CancellationError {
            } catch { message = (error as? ClientError ?? .connection).localizedDescription }
        }
    }
    @discardableResult
    func ensure(_ song: Song) async throws -> Song {
        if let saved = library.saved(song) { return saved }
        guard !demo, client.owner == owner else { throw ClientError.login }
        let saved = try await client.save(song)
        library = Library(songs: [saved] + library.songs, playlists: library.playlists)
        cache()
        return saved
    }
    func create(_ name: String, song: Song? = nil) {
        let cleaned = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleaned.isEmpty else { return }
        perform {
            let list = try await self.newList(cleaned, favorites: false)
            if let song { try await self.change(song, list) }
        }
    }
    func toggleFavorite(_ song: Song) {
        perform {
            if let list = self.library.playlists.first(where: \.is_favorites) {
                try await self.change(song, list)
            } else {
                let list = try await self.newList("Favoritas", favorites: true)
                try await self.change(song, list)
            }
        }
    }
    func toggle(_ song: Song, in list: Playlist) {
        perform { try await self.change(song, list) }
    }
    private func newList(_ name: String, favorites: Bool) async throws -> Playlist {
        let list = demo ? Playlist(id: UUID().uuidString, name: name, cover_url: nil,
                                   is_favorites: favorites, playlist_tracks: [])
                        : try await client.createPlaylist(name, favorites: favorites)
        update(list)
        return list
    }
    private func change(_ song: Song, _ list: Playlist) async throws {
        let saved = try await ensure(song)
        var current = library.playlists.first { $0.id == list.id } ?? list
        if demo {
            if current.playlist_tracks.contains(where: { $0.track_id == saved.id }) {
                current.playlist_tracks.removeAll { $0.track_id == saved.id }
            } else {
                let next = (current.playlist_tracks.last?.position ?? -1) + 1
                current.playlist_tracks.append(.init(track_id: saved.id, position: next))
            }
        } else {
            current = try await client.toggle(saved, in: current)
        }
        update(current)
    }
    private func update(_ playlist: Playlist) {
        var lists = library.playlists
        if let index = lists.firstIndex(where: { $0.id == playlist.id }) { lists[index] = playlist }
        else { lists.insert(playlist, at: playlist.is_favorites ? 0 : lists.count) }
        library = Library(songs: library.songs, playlists: lists)
        cache()
    }
}
