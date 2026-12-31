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
    let discovery = DiscoveryCache()
    @Published private(set) var social = CommunityState()
    @Published private(set) var socialBusy = false
    @Published private(set) var sharing = false
    private var socialRevision = 0
    @Published private(set) var socialError = false
    @Published private(set) var loadingFriends = false
    @Published private var unreadCount: Int?
    let live = LiveSocial()
    let jam: JamStore
    @Published var liveConnected = false
    @Published var liveBanner: String?
    @Published private(set) var feed = SocialFeed()
    @Published private(set) var feedError = false
    private var feedRevision = 0
    private(set) var socialLoaded = false
    var badge: Int { (unreadCount ?? social.badge) + feed.unread }
    var socialAvailable: Bool {
        #if targetEnvironment(simulator)
        if demo { return ProcessInfo.processInfo.arguments.contains("-ritmiq-social-test") }
        #endif
        return !demo && client.owner == owner
    }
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
        jam = JamStore(owner: owner, client: client)
        streaks.historyChanged = { [weak self] in await self?.loadHistory() }
        #if targetEnvironment(simulator)
        if demo && socialAvailable {
            social = .fixture
            feed = SocialFeed(notices: [
                ActivityNotice(id: "notice", actor_id: "alex", type: "playlist_pulled",
                    data: .init(playlistId: "local", playlistName: "Primer pulso"),
                    created_at: "2026-12-23T12:00:00Z", read_at: nil)
            ], people: social.profiles)
        }
        #endif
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
        async let pictures: Void = loadArtwork()
        if let result = try? await client.profile(), result.id == owner { profile = result }
        await loadHistory()
        await pictures
    }

    private func loadArtwork() async {
        guard let art: [String:MusicArtwork] = try? await client.liveRows("rpc/music_art", owner: owner, body: [:]),
              !Task.isCancelled, owner == client.owner else { return }
        let server = client.artworkServer
        let songs = library.songs.map { song in
            song.yt_id.flatMap { art[$0] }?.decorate(song, server: server) ?? song
        }
        if songs != library.songs {
            library = Library(songs: songs, playlists: library.playlists)
            cache()
        }
    }

    func replaceMetadata(_ songs: [Song]) {
        guard demo || client.owner == owner else { return }
        guard songs.contains(where: { song in
            guard let old = library.lookup[song.id] else { return false }
            return old.title != song.title || old.artist != song.artist || old.album != song.album ||
                old.cover_url != song.cover_url || old.metadata_edited != song.metadata_edited
        }) else { return }
        let changes = Dictionary(songs.map { ($0.id, $0) }, uniquingKeysWith: { _, latest in latest })
        library = Library(songs: library.songs.map { changes[$0.id] ?? $0 }, playlists: library.playlists)
        mixes = []
        mixSeed = nil
        cache()
        if !demo {
            Task { await loadArtwork(); await loadHistory() }
        }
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
        if !mixes.contains(where: { $0.id == "mix-by-track" }) {
            let songs = await client.hybridMix(latest, owner: owner, library: library)
            guard !Task.isCancelled, owner == client.owner, latest.identity == mixSeed else { return }
            if !songs.isEmpty {
                mixes.append(Mix(id: "mix-by-track", title: "Porque escuchaste \(latest.title)",
                    subtitle: latest.artist.map { "Canciones similares a \($0)" } ?? "Sugerencias de YouTube", songs: songs))
            }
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
    func saveAccount(_ draft: AccountDraft, original: Profile) async throws {
        guard !working, !demo, original.id == owner else { throw ClientError.conflict }
        working = true
        defer { working = false }
        let updated = try await client.saveAccount(draft, original: original)
        guard owner == client.owner else { throw CancellationError() }
        profile = updated
    }
    func refreshPrivacy() async {
        guard !demo, socialAvailable, !working else { return }
        if let result = try? await client.profile(), result.id == owner, !working { profile = result }
    }
    func refreshActivity() async {
        guard !demo, socialAvailable, !social.friends.isEmpty else { return }
        let revision = socialRevision
        let rows = try? await client.presence()
        guard socialAvailable, revision == socialRevision, !Task.isCancelled else { return }
        let ids = Set(social.friends.map(\.id))
        social.activity = (rows ?? []).filter { ids.contains($0.id) }
    }
    func loadFeed() async {
        guard !demo, socialAvailable else { return }
        feedRevision += 1
        let revision = feedRevision
        do {
            let result = try await client.socialFeed(owner: owner)
            guard revision == feedRevision, socialAvailable else { return }
            feed = result
            feedError = false
        } catch { if !Task.isCancelled && revision == feedRevision { feedError = true } }
    }
    func markNoticesRead() async {
        let ids = feed.notices.filter { $0.read_at == nil }.map(\.id)
        guard socialAvailable, !ids.isEmpty else { return }
        do {
            let now = ISO8601DateFormatter().string(from: Date())
            if !demo {
                try await client.live("notifications", owner: owner, params: [
                    "user_id": "eq.\(owner)", "id": "in.(\(ids.joined(separator: ",")))", "read_at": "is.null"
                ], body: ["read_at": now], method: "PATCH", prefer: "return=minimal")
            }
            for i in feed.notices.indices where ids.contains(feed.notices[i].id) { feed.notices[i].read_at = now }
        } catch { message = ClientError.social.localizedDescription }
    }
    func refreshBadge() async {
        guard !demo, socialAvailable, !loadingFriends, !socialBusy else { return }
        let revision = socialRevision
        if let count = try? await client.unreadCount(owner: owner), revision == socialRevision, socialAvailable {
            unreadCount = count
        }
    }
    func loadSocial() async {
        guard !demo, socialAvailable, !loadingFriends, !socialBusy else { return }
        let revision = socialRevision
        loadingFriends = true
        defer { loadingFriends = false }
        socialError = false
        do {
            let result = try await client.community(owner: owner)
            guard revision == socialRevision, socialAvailable else { return }
            socialRevision += 1
            unreadCount = nil
            social = result
            socialLoaded = true
        } catch { if !Task.isCancelled { socialError = true } }
    }
    func searchPeople(_ term: String) async throws -> [PersonResult] {
        let query = term.trimmingCharacters(in: .whitespacesAndNewlines)
        guard socialAvailable, query.count >= 2 else { return [] }
        #if targetEnvironment(simulator)
        if demo { return CommunityState.directory.filter { "@\($0.username ?? "")".localizedStandardContains(query) } }
        #endif
        return try await client.searchPeople(query, owner: owner)
    }
    func friendship(_ action: FriendshipAction) async -> Bool {
        guard socialAvailable, !socialBusy, action.allowed(in: social, owner: owner) else { return false }
        socialBusy = true
        socialRevision += 1
        defer { socialBusy = false }
        do {
            let id = demo ? UUID().uuidString : try await client.friendship(action, owner: owner)
            guard socialAvailable else { return false }
            unreadCount = nil
            social.apply(action, owner: owner, receipt: id)
            return true
        } catch {
            message = ClientError.social.localizedDescription
            return false
        }
    }
    func sendShare(_ music: MusicShare, to recipients: Set<String>, message: String) async -> Set<String> {
        guard socialAvailable, !sharing, !recipients.isEmpty else { return [] }
        sharing = true
        defer { sharing = false }
        var sent = Set<String>()
        for id in recipients.sorted() {
            guard socialAvailable, !Task.isCancelled else { break }
            guard id != owner, social.friends.contains(where: { $0.id == id }) else { continue }
            do {
                if !demo { try await client.share(music, to: id, message: message, owner: owner) }
                sent.insert(id)
            } catch { continue }
        }
        return sent
    }
    func markShared(_ item: SharedItem, saved: Bool = false) async {
        guard socialAvailable, saved || item.read_at == nil else { return }
        do {
            if !demo { try await client.markShared(item, saved: saved, owner: owner) }
            guard socialAvailable, let i = social.inbox.firstIndex(where: { $0.id == item.id }) else { return }
            socialRevision += 1
            unreadCount = nil
            let now = ISO8601DateFormatter().string(from: Date())
            social.inbox[i].read_at = now
            if saved { social.inbox[i].saved_at = now }
        } catch {
            message = saved ? "La música se guardó, pero no pudimos actualizar el estado de la bandeja." :
                              "No pudimos marcar el envío como leído."
        }
    }
    func saveShared(_ item: SharedItem) {
        guard socialAvailable, item.saved_at == nil, !item.songs.isEmpty else { return }
        perform {
            let tracks = try await self.materialize(item.songs)
            if item.isPlaylist {
                let key = "ritmiq.import.\(self.owner).\(item.id)"
                let id = UserDefaults.standard.string(forKey: key) ?? UUID().uuidString.lowercased()
                if self.demo {
                    self.update(Playlist(id: id, name: item.name, cover_url: nil, is_favorites: false,
                        playlist_tracks: tracks.enumerated().map { .init(track_id: $0.element.id, position: $0.offset) }))
                } else {
                    UserDefaults.standard.set(id, forKey: key)
                    let list = try await self.client.importPlaylist(name: item.name, id: id, tracks: tracks, owner: self.owner)
                    self.update(list)
                }
                await self.markShared(item, saved: true)
                if !self.demo, self.social.inbox.contains(where: { $0.id == item.id && $0.saved_at != nil }) {
                    UserDefaults.standard.removeObject(forKey: key)
                }
                return
            }
            await self.markShared(item, saved: true)
        }
    }
    func importCollection(key source: String, name: String, cover: String?, songs: [Song]) async throws {
        guard !working, !songs.isEmpty, demo || owner == client.owner else { throw ClientError.conflict }
        working = true
        defer { working = false }
        if demo {
            update(Playlist(id: UUID().uuidString, name: name, cover_url: nil, is_favorites: false,
                playlist_tracks: songs.enumerated().map { .init(track_id: $0.element.id, position: $0.offset) }))
            return
        }
        let tracks = try await materialize(songs)
        try Task.checkCancellation()
        let key = "ritmiq.collection.\(owner).\(source)"
        let id = UserDefaults.standard.string(forKey: key) ?? UUID().uuidString.lowercased()
        UserDefaults.standard.set(id, forKey: key)
        let list = try await client.importPlaylist(name: name, id: id, tracks: tracks, owner: owner, cover: cover)
        guard owner == client.owner else { throw CancellationError() }
        update(list)
        UserDefaults.standard.removeObject(forKey: key)
        offline = false
    }
    private func materialize(_ songs: [Song]) async throws -> [Song] {
        var seen = Set<String>()
        var tracks = [Song]()
        var added = [Song]()
        // Publish and cache once, including rows already confirmed if the transfer stops.
        defer {
            if !added.isEmpty && socialAvailable {
                library = Library(songs: added + library.songs, playlists: library.playlists)
                cache()
            }
        }
        for song in songs where seen.insert(song.identity).inserted {
            try Task.checkCancellation()
            guard socialAvailable else { throw CancellationError() }
            if demo {
                guard let id = song.yt_id, let local = library.lookup[id] else { throw ClientError.social }
                tracks.append(local)
            } else if let saved = library.saved(song) {
                tracks.append(saved)
            } else {
                let saved = try await client.save(song)
                added.append(saved)
                tracks.append(saved)
            }
        }
        return tracks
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
    func moveTracks(in list: Playlist, songs: [Song], from source: IndexSet, to destination: Int) {
        guard !working, !source.isEmpty, source.allSatisfy(songs.indices.contains),
              (0...songs.count).contains(destination), demo || client.owner == owner else { return }
        var ids = songs.map(\.id)
        guard library.playlists.contains(list),
              list.playlist_tracks.sorted(by: { $0.position < $1.position }).map(\.track_id) == ids else {
            message = ClientError.conflict.localizedDescription
            return
        }
        ids.move(fromOffsets: source, toOffset: destination)
        guard ids != songs.map(\.id), let result = try? list.reordered(ids) else { return }
        // List needs its model updated synchronously. Persist only the confirmed order.
        update(result, persist: false)
        guard !demo else { return }
        perform {
            do {
                try await self.client.saveOrder(ids, in: list, owner: self.owner)
                guard self.client.owner == self.owner else { throw CancellationError() }
                self.cache()
            } catch {
                self.update(list, persist: false)
                throw error
            }
        }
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
    private func update(_ playlist: Playlist, persist: Bool = true) {
        var lists = library.playlists
        if let index = lists.firstIndex(where: { $0.id == playlist.id }) { lists[index] = playlist }
        else { lists.insert(playlist, at: playlist.is_favorites ? 0 : lists.count) }
        library = Library(songs: library.songs, playlists: lists)
        if persist { cache() }
    }
}
