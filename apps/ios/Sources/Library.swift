import Foundation

struct Song: Codable, Identifiable, Hashable {
    let id: String
    let title: String
    let artist: String?
    let cover_url: String?
    let yt_id: String?
    let duration_seconds: Double?
    var demoFile: String? = nil
    var temporary: Bool { id.hasPrefix("yt:") }
    var identity: String { yt_id.map { "yt:" + $0 } ?? id }
}

struct SearchResponse: Decodable {
    struct Hit: Decodable {
        let id: String
        let title: String?
        let uploader: String?
        let thumbnail: String?
        let duration: Double?
    }
    let items: [Hit]

    func songs(in library: Library) -> [Song] {
        var seen = Set<String>()
        return items.compactMap { hit in
            guard !hit.id.isEmpty, seen.insert(hit.id).inserted else { return nil }
            return library.byVideo[hit.id] ?? Song(id: "yt:" + hit.id, title: hit.title ?? "Sin título",
                artist: hit.uploader, cover_url: hit.thumbnail ?? "https://i.ytimg.com/vi/\(hit.id)/mqdefault.jpg",
                yt_id: hit.id, duration_seconds: hit.duration)
        }
    }
}

struct Playlist: Codable, Identifiable, Hashable {
    let id: String
    let name: String
    let cover_url: String?
    let is_favorites: Bool
    var playlist_tracks: [Entry]
    struct Entry: Codable, Hashable {
        let track_id: String
        let position: Int
    }

    func songs(in library: [String: Song]) -> [Song] {
        playlist_tracks.sorted { $0.position < $1.position }.compactMap { library[$0.track_id] }
    }
}

struct Library {
    let songs: [Song]
    let playlists: [Playlist]
    let lookup: [String: Song]
    let byVideo: [String: Song]
    let favorites: Set<String>

    func saved(_ song: Song) -> Song? {
        lookup[song.id] ?? song.yt_id.flatMap { byVideo[$0] }
    }

    func isFavorite(_ song: Song) -> Bool {
        favorites.contains(saved(song)?.id ?? song.id)
    }

    init(songs: [Song], playlists: [Playlist]) {
        self.songs = songs
        self.playlists = playlists
        lookup = Dictionary(songs.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        byVideo = Dictionary(songs.compactMap { song in song.yt_id.map { ($0, song) } },
                             uniquingKeysWith: { first, _ in first })
        favorites = Set(playlists.first(where: \.is_favorites)?.playlist_tracks.map(\.track_id) ?? [])
    }

    static var demo: Library {
        let songs = ["Aurora", "Prisma", "Órbita"].enumerated().map { i, title in
            Song(id: "demo\(i)", title: title, artist: "Ritmiq · Sesión local", cover_url: nil,
                 yt_id: nil, duration_seconds: 16, demoFile: "demo\(i)")
        }
        let playlist = Playlist(id: "local", name: "Primer pulso", cover_url: nil, is_favorites: false,
            playlist_tracks: songs.enumerated().map { .init(track_id: $0.element.id, position: $0.offset) })
        return Library(songs: songs, playlists: [playlist])
    }
}

enum ClientError: String, LocalizedError {
    case setup = "Esta compilación solo incluye la sesión de prueba."
    case login = "No se pudo iniciar sesión. Revisa tu correo y contraseña."
    case pending = "Tu iPhone está pendiente de autorización en el servidor. Vuelve a intentarlo después de la aprobación."
    case storage = "No se pudo guardar la sesión en el llavero del iPhone."
    case connection = "No pudimos conectar con Ritmiq. Revisa la conexión e inténtalo de nuevo."
    case conflict = "La biblioteca cambió en otro dispositivo. Actualiza la lista."
    case download = "No se pudo completar la descarga. Vuelve a intentarlo."
    var errorDescription: String? { rawValue }
}

#if os(iOS)
import Security

private enum Keychain {
    static let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "org.ritmiq.ios",
        kSecAttrAccount as String: "session"
    ]
    static func read() -> Data? {
        var lookup = query
        lookup[kSecReturnData as String] = true
        var result: CFTypeRef?
        guard SecItemCopyMatching(lookup as CFDictionary, &result) == errSecSuccess else { return nil }
        return result as? Data
    }
    static func save(_ data: Data) throws {
        let attrs: [String: Any] = [kSecValueData as String: data,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]
        let status = SecItemUpdate(query as CFDictionary, attrs as CFDictionary)
        if status == errSecItemNotFound {
            let item = query.merging(attrs) { _, value in value }
            guard SecItemAdd(item as CFDictionary, nil) == errSecSuccess else { throw ClientError.storage }
        } else if status != errSecSuccess { throw ClientError.storage }
    }
    static func clear() { SecItemDelete(query as CFDictionary) }
}

@MainActor
final class Client {
    private struct Session: Decodable {
        struct User: Decodable { let id: String }
        let user: User
        let access_token: String
        let refresh_token: String
        let expires_in: TimeInterval?
    }
    private struct Credentials: Codable {
        let refresh: String
        let user: String
        let device: String
        var token: String?
    }
    private struct Pair: Decodable { let status: String; let deviceToken: String? }
    private let settings: [String: String]
    private var credentials: Credentials?
    private var active: Session?
    private var expiry = Date.distantPast
    private var generation = UUID()
    private let http = URLSession(configuration: .ephemeral)
    var owner: String? { credentials?.user }
    var configured: Bool {
        base("VITE_SUPABASE_URL") != nil && base("VITE_SERVER_URL") != nil &&
        !(settings["VITE_SUPABASE_ANON_KEY"] ?? "").isEmpty
    }
    init() {
        let file = Bundle.main.url(forResource: "Client", withExtension: "json")
        settings = file.flatMap { try? JSONDecoder().decode([String: String].self, from: Data(contentsOf: $0)) } ?? [:]
        credentials = Keychain.read().flatMap { try? JSONDecoder().decode(Credentials.self, from: $0) }
    }
    private func base(_ key: String) -> URL? {
        guard let value = settings[key], let url = URL(string: value),
              url.scheme == "https", url.host != nil else { return nil }
        return url
    }
    private func send(_ path: String, params: [String: String] = [:], body: [String: Any]? = nil,
                      jwt: String? = nil, server: Bool = false, method: String? = nil) async throws -> Data {
        let original = generation
        guard let url = base(server ? "VITE_SERVER_URL" : "VITE_SUPABASE_URL") else { throw ClientError.setup }
        let items = params.map { URLQueryItem(name: $0.key, value: $0.value) }
        var req = URLRequest(url: url.appending(path: path).appending(queryItems: items))
        req.timeoutInterval = 20
        if !server { req.setValue(settings["VITE_SUPABASE_ANON_KEY"], forHTTPHeaderField: "apikey") }
        if let jwt { req.setValue("Bearer \(jwt)", forHTTPHeaderField: "Authorization") }
        if let body {
            req.httpMethod = "POST"
            req.httpBody = try JSONSerialization.data(withJSONObject: body)
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let method { req.httpMethod = method }
        if path.hasPrefix("rest/v1/"), body != nil { req.setValue("return=representation", forHTTPHeaderField: "Prefer") }
        let (data, response) = try await http.data(for: req)
        try Task.checkCancellation()
        guard generation == original else { throw CancellationError() }
        if (response as? HTTPURLResponse)?.statusCode == 409 { throw ClientError.conflict }
        guard let status = (response as? HTTPURLResponse)?.statusCode, (200...299).contains(status) else {
            let code = (response as? HTTPURLResponse)?.statusCode ?? 0
            throw path == "auth/v1/token" && [400,401].contains(code) ? ClientError.login : ClientError.connection
        }
        return data
    }
    private func request<T: Decodable>(_ path: String, params: [String: String] = [:],
                                       body: [String: Any]? = nil, jwt: String? = nil,
                                       server: Bool = false) async throws -> T {
        let data = try await send(path, params: params, body: body, jwt: jwt, server: server)
        return try JSONDecoder().decode(T.self, from: data)
    }
    private func rows<T: Decodable>(_ table: String, fields: String, order: String,
                                     session: Session) async throws -> [T] {
        var all = [T]()
        while true {
            let page: [T] = try await request("rest/v1/\(table)", params: [
                "select": fields, "user_id": "eq.\(session.user.id)", "order": order,
                "limit": "500", "offset": String(all.count)
            ], jwt: session.access_token)
            all.append(contentsOf: page)
            if page.count < 500 { return all }
        }
    }
    private func authenticate(email: String? = nil, password: String = "") async throws -> Session {
        if email == nil, let active, expiry > Date() { return active }
        let body: [String: String]
        if let email { body = ["email": email, "password": password] }
        else if let saved = credentials { body = ["refresh_token": saved.refresh] }
        else { throw ClientError.login }
        let session: Session = try await request("auth/v1/token",
            params: ["grant_type": email == nil ? "refresh_token" : "password"], body: body)
        let previous = session.user.id == owner ? credentials : nil
        var saved = Credentials(refresh: session.refresh_token, user: session.user.id,
            device: previous?.device ?? UUID().uuidString.lowercased(), token: previous?.token)
        try Keychain.save(JSONEncoder().encode(saved))
        credentials = saved
        if saved.token == nil {
            let pair: Pair = try await request("pair", body: ["device_id": saved.device,
                "display_name": "Ritmiq · iPhone", "supabase_user_id": saved.user,
                "pin": String(Int.random(in: 1000...9999))], jwt: session.access_token, server: true)
            guard pair.status == "approved", let token = pair.deviceToken else { throw ClientError.pending }
            saved.token = token
            try Keychain.save(JSONEncoder().encode(saved))
            credentials = saved
        }
        active = session
        expiry = Date().addingTimeInterval((session.expires_in ?? 3600) - 90)
        return session
    }
    func connect(email: String? = nil, password: String = "") async throws -> Library {
        let session = try await authenticate(email: email, password: password)
        let songs: [Song] = try await rows("tracks", fields: "id,title,artist,cover_url,yt_id,duration_seconds",
                                           order: "created_at.desc,id", session: session)
        let playlists: [Playlist] = try await rows("playlists",
            fields: "id,name,cover_url,is_favorites,playlist_tracks(track_id,position)",
            order: "is_favorites.desc,sort_key.desc,id", session: session)
        return Library(songs: songs, playlists: playlists)
    }
    func search(_ query: String) async throws -> SearchResponse {
        guard let token = credentials?.token else { throw ClientError.pending }
        return try await request("yt/search", params: ["q": query], jwt: token, server: true)
    }
    func save(_ song: Song) async throws -> Song {
        guard song.temporary, let yt = song.yt_id else { return song }
        let session = try await authenticate()
        var body: [String: Any] = ["user_id": session.user.id, "source": "youtube", "yt_id": yt,
                                   "title": song.title, "id": UUID().uuidString.lowercased()]
        body["cover_url"] = song.cover_url
        body["artist"] = song.artist
        body["duration_seconds"] = song.duration_seconds.map { Int($0.rounded()) }
        let rows: [Song]
        do {
            rows = try await request("rest/v1/tracks", body: body, jwt: session.access_token)
        } catch ClientError.conflict {
            rows = try await request("rest/v1/tracks", params: ["user_id": "eq.\(session.user.id)",
                "yt_id": "eq.\(yt)", "limit": "1"], jwt: session.access_token)
        }
        guard let result = rows.first else { throw ClientError.conflict }
        return result
    }
    func createPlaylist(_ name: String, favorites: Bool = false) async throws -> Playlist {
        struct Row: Decodable { let id: String; let name: String; let cover_url: String? }
        let session = try await authenticate()
        let row: Row
        if favorites {
            row = try await request("rest/v1/rpc/ensure_favorites", body: [:], jwt: session.access_token)
        } else {
            let results: [Row] = try await request("rest/v1/playlists", body: ["name": name,
                "user_id": session.user.id, "id": UUID().uuidString.lowercased()], jwt: session.access_token)
            guard let created = results.first else { throw ClientError.connection }
            row = created
        }
        return Playlist(id: row.id, name: row.name, cover_url: row.cover_url, is_favorites: favorites, playlist_tracks: [])
    }
    func toggle(_ song: Song, in playlist: Playlist) async throws -> Playlist {
        let session = try await authenticate()
        var updated = playlist
        if playlist.playlist_tracks.contains(where: { $0.track_id == song.id }) {
            _ = try await send("rest/v1/playlist_tracks",
                params: ["playlist_id": "eq.\(playlist.id)", "track_id": "eq.\(song.id)"],
                jwt: session.access_token, method: "DELETE")
            updated.playlist_tracks.removeAll { $0.track_id == song.id }
        } else {
            let position = (playlist.playlist_tracks.map(\.position).max() ?? -1) + 1
            let rows: [Playlist.Entry] = try await request("rest/v1/playlist_tracks", body: [
                "playlist_id": playlist.id, "track_id": song.id, "position": position], jwt: session.access_token)
            guard let row = rows.first else { throw ClientError.connection }
            updated.playlist_tracks.append(row)
        }
        return updated
    }
    func downloadRequest(_ song: Song) throws -> URLRequest {
        guard let token = credentials?.token, let server = base("VITE_SERVER_URL"),
              !song.temporary, let yt = song.yt_id else { throw ClientError.download }
        let url = server.appending(path: "download").appending(component: song.id)
            .appending(queryItems: [.init(name: "yt", value: yt)])
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return request
    }
    func source(_ song: Song) -> URL? {
        if let demo = song.demoFile { return Bundle.main.url(forResource: demo, withExtension: "wav") }
        if let owner, let file = LocalMusic.existing(song, owner: owner) { return file }
        guard let token = credentials?.token, let server = base("VITE_SERVER_URL") else { return nil }
        var query = [URLQueryItem(name: "token", value: token)]
        if let yt = song.yt_id { query.append(.init(name: "yt", value: yt)) }
        return server.appending(path: "stream").appending(component: song.id).appending(queryItems: query)
    }
    func signOut() {
        generation = UUID()
        active = nil
        credentials = nil
        Keychain.clear()
    }
}
#endif
