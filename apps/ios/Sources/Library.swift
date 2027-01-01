import Foundation

struct Song: Codable, Identifiable, Hashable {
    let id: String
    let title: String
    let artist: String?
    let cover_url: String?
    let yt_id: String?
    let duration_seconds: Double?
    var demoFile: String? = nil
    var album: String? = nil
    var metadata_edited: Bool? = nil
    var officialCover: String? = nil
    var portrait: String? = nil
    var hasCustomCover: Bool {
        guard let cover_url, let host = URL(string: cover_url)?.host?.lowercased() else { return false }
        return !["ytimg.com", "ggpht.com", "googleusercontent.com"].contains { host == $0 || host.hasSuffix("." + $0) }
    }
    var artwork: String? { hasCustomCover ? cover_url : officialCover ?? cover_url }
    var lyricKey: String { [identity, title, artist ?? "", metadata_edited == true ? "edited" : ""].joined(separator: "\u{1f}") }
    var temporary: Bool { id.hasPrefix("yt:") }
    var identity: String { yt_id.map { "yt:" + $0 } ?? id }
    func matches(_ query: String) -> Bool {
        query.isEmpty || "\(title) \(artist ?? "")".localizedStandardContains(query)
    }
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

    func reordered(_ ids: [String]) throws -> Playlist {
        guard ids.count == playlist_tracks.count, Set(ids).count == ids.count,
              Set(ids) == Set(playlist_tracks.map(\.track_id)) else { throw ClientError.conflict }
        var result = self
        result.playlist_tracks = ids.enumerated().map { Entry(track_id: $0.element, position: $0.offset) }
        return result
    }
}

enum ArtistName {
    static func display(_ value: String) -> String {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        let clean = trimmed.replacingOccurrences(of: #"(?i)(\s+-\s*topic|vevo)$"#, with: "", options: .regularExpression)
        return clean.isEmpty ? trimmed : clean
    }
    static func key(_ value: String) -> String {
        display(value).folding(options: [.caseInsensitive, .widthInsensitive], locale: Locale(identifier: "es"))
    }
}

struct Library {
    let songs: [Song]
    let playlists: [Playlist]
    let lookup: [String: Song]
    let byVideo: [String: Song]
    let favorites: Set<String>
    let artists: [String: [Song]]
    let artistOrder: [String: Int]
    private let artistGroups: [String: String]
    func songsBy(_ artist: String) -> [Song] {
        guard let label = artistGroups[ArtistName.key(artist)] else { return [] }
        return artists[label] ?? []
    }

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
        var labels = [String:String](), groups = [String:[Song]](), order = [String:Int]()
        for (index, song) in songs.enumerated() {
            guard let raw = song.artist, !raw.isEmpty else { continue }
            let key = ArtistName.key(raw)
            let label = labels[key] ?? ArtistName.display(raw)
            labels[key] = label
            groups[label, default: []].append(song)
            if order[label] == nil { order[label] = index }
        }
        artistGroups = labels; artists = groups; artistOrder = order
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
    case username = "Ese nombre de usuario ya está en uso."
    case login = "No se pudo iniciar sesión. Revisa tu correo y contraseña."
    case pending = "Tu iPhone está pendiente de autorización en el servidor. Vuelve a intentarlo después de la aprobación."
    case storage = "No se pudo guardar la sesión en el llavero del iPhone."
    case connection = "No pudimos conectar con Ritmiq. Revisa la conexión e inténtalo de nuevo."
    case conflict = "La biblioteca cambió en otro dispositivo. Actualiza la lista."
    case social = "No se pudo confirmar el cambio. Actualiza Amigos antes de volver a intentarlo."
    case download = "No se pudo completar la descarga. Vuelve a intentarlo."
    case password = "Comprueba tu contraseña actual y usa una contraseña nueva de al menos 8 caracteres."
    case image = "No se pudo preparar o guardar la foto."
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
        struct User: Decodable { let id: String; let email: String? }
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
        var computer: MusicEndpoint?
    }
    private struct Pair: Decodable { let status: String; let deviceToken: String? }
    private let settings: [String: String]
    private var credentials: Credentials?
    private var active: Session?
    private var refreshing: Task<Session, Error>?
    var email: String? { active?.user.email }
    private var expiry = Date.distantPast
    private var generation = UUID()
    private let http: URLSession
    lazy var routes = MusicRoutes(http: http)
    private func configureRoutes() {
        let server = base("VITE_SERVER_URL").flatMap { url in
            credentials?.token.map { MusicEndpoint(url: url, token: $0) }
        }
        routes.configure(server: server, link: credentials?.computer)
    }
    func storeLink(_ computer: MusicEndpoint?, owner: String) throws {
        guard var saved = credentials, saved.user == owner else { throw CancellationError() }
        saved.computer = computer
        try Keychain.save(JSONEncoder().encode(saved))
        credentials = saved
        configureRoutes()
    }
    var owner: String? { credentials?.user }
    var configured: Bool {
        base("VITE_SUPABASE_URL") != nil && base("VITE_SERVER_URL") != nil &&
        !(settings["VITE_SUPABASE_ANON_KEY"] ?? "").isEmpty
    }
    init() {
        http = URLSession(configuration: .ephemeral)
        let file = Bundle.main.url(forResource: "Client", withExtension: "json")
        settings = file.flatMap { try? JSONDecoder().decode([String: String].self, from: Data(contentsOf: $0)) } ?? [:]
        credentials = Keychain.read().flatMap { try? JSONDecoder().decode(Credentials.self, from: $0) }
        configureRoutes()
        routes.monitorNetwork()
    }
    #if targetEnvironment(simulator)
    init(testSession: URLSession, owner: String) {
        http = testSession
        settings = ["VITE_SUPABASE_URL": "https://ritmiq.invalid", "VITE_SUPABASE_ANON_KEY": "test",
                    "VITE_SERVER_URL": "https://music.ritmiq.invalid"]
        credentials = Credentials(refresh: "", user: owner, device: "test", token: "device-test")
        active = Session(user: .init(id: owner, email: nil), access_token: "test", refresh_token: "", expires_in: nil)
        expiry = .distantFuture
        configureRoutes()
    }
    #endif
    private func base(_ key: String) -> URL? {
        guard let value = settings[key], let url = URL(string: value),
              url.scheme == "https", url.host != nil else { return nil }
        return url
    }
    var artworkServer: URL? { base("VITE_SERVER_URL") }
    private func send(_ path: String, params: [String: String] = [:], body: [String: Any]? = nil,
                      jwt: String? = nil, server: Bool = false, method: String? = nil,
                      prefer: String = "return=representation", rows: [[String: Any]]? = nil) async throws -> Data {
        let original = generation
        guard let url = base(server ? "VITE_SERVER_URL" : "VITE_SUPABASE_URL") else { throw ClientError.setup }
        let items = params.map { URLQueryItem(name: $0.key, value: $0.value) }
        var target = url.appending(path: path).appending(queryItems: items)
        if var parts = URLComponents(url: target, resolvingAgainstBaseURL: false), parts.percentEncodedQuery?.contains("+") == true {
            // URLSearchParams interprets an unescaped + in emails and artist names as a space.
            parts.percentEncodedQuery = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
            target = parts.url ?? target
        }
        var req = URLRequest(url: target)
        req.timeoutInterval = 20
        if !server { req.setValue(settings["VITE_SUPABASE_ANON_KEY"], forHTTPHeaderField: "apikey") }
        if let jwt { req.setValue("Bearer \(jwt)", forHTTPHeaderField: "Authorization") }
        let payload: Any? = rows.map { $0 as Any } ?? body.map { $0 as Any }
        if let payload {
            req.httpMethod = "POST"
            req.httpBody = try JSONSerialization.data(withJSONObject: payload)
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        if let method { req.httpMethod = method }
        if path.hasPrefix("rest/v1/"), body != nil || rows != nil || method == "DELETE" {
            req.setValue(prefer, forHTTPHeaderField: "Prefer")
        }
        let (data, response) = try await http.data(for: req, delegate: RejectRedirect())
        try Task.checkCancellation()
        guard generation == original else { throw CancellationError() }
        if (response as? HTTPURLResponse)?.statusCode == 409 { throw ClientError.conflict }
        if path == "functions/v1/get-stream-url", (response as? HTTPURLResponse)?.statusCode == 404,
           let result = try? JSONSerialization.jsonObject(with: data) as? [String: Any], result["url"] is NSNull { return data }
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
        if email == nil, let refreshing { return try await refreshing.value }
        let task = Task { try await self.startSession(email: email, password: password) }
        refreshing = task
        let original = generation
        defer { if generation == original { refreshing = nil } }
        return try await task.value
    }
    private func startSession(email: String?, password: String) async throws -> Session {
        try Task.checkCancellation()
        let body: [String: String]
        if let email { body = ["email": email, "password": password] }
        else if let saved = credentials { body = ["refresh_token": saved.refresh] }
        else { throw ClientError.login }
        let session: Session = try await request("auth/v1/token",
            params: ["grant_type": email == nil ? "refresh_token" : "password"], body: body)
        let previous = session.user.id == owner ? credentials : nil
        var saved = Credentials(refresh: session.refresh_token, user: session.user.id,
            device: previous?.device ?? UUID().uuidString.lowercased(), token: previous?.token, computer: previous?.computer)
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
        configureRoutes()
        routes.refreshIfNeeded()
        active = session
        expiry = Date().addingTimeInterval((session.expires_in ?? 3600) - 90)
        return session
    }
    func connect(email: String? = nil, password: String = "") async throws -> Library {
        let session = try await authenticate(email: email, password: password)
        let songs: [Song] = try await rows("tracks", fields: "id,title,artist,album,cover_url,yt_id,duration_seconds,metadata_edited",
                                           order: "created_at.desc,id", session: session)
        let playlists: [Playlist] = try await rows("playlists",
            fields: "id,name,cover_url,is_favorites,playlist_tracks(track_id,position)",
            order: "is_favorites.desc,sort_key.desc,id", session: session)
        return Library(songs: songs, playlists: playlists)
    }
    func register(_ email: String, password: String, username: String, name: String) async throws {
        struct Taken: Decodable { let username: String }
        let matches: [Taken] = try await request("rest/v1/profiles",
            params: ["select": "username", "username": "eq.\(username)", "limit": "1"])
        guard matches.isEmpty else { throw ClientError.username }
        _ = try await send("auth/v1/signup", body: ["email": email, "password": password,
            "data": ["username": username, "display_name": name.isEmpty ? username : name]])
    }
    func recover(_ email: String) async throws {
        _ = try await send("auth/v1/recover", body: ["email": email])
    }
    func profile() async throws -> Profile? {
        let session = try await authenticate()
        let rows: [Profile] = try await request("rest/v1/profiles", params: [
            "select": "user_id,username,display_name,avatar_url,show_activity,bio", "user_id": "eq.\(session.user.id)"
        ], jwt: session.access_token)
        return rows.first
    }
    func editProfile(name: String? = nil, sharing: Bool? = nil) async throws -> Profile {
        let session = try await authenticate()
        var body: [String: Any] = [:]
        body["display_name"] = name
        body["show_activity"] = sharing
        let data = try await send("rest/v1/profiles", params: ["user_id": "eq.\(session.user.id)"],
                                  body: body, jwt: session.access_token, method: "PATCH")
        guard let updated = try JSONDecoder().decode([Profile].self, from: data).first else { throw ClientError.connection }
        return updated
    }
    func saveAccount(_ draft: AccountDraft, original: Profile) async throws -> Profile {
        let token = try await socialToken(original.id)
        guard draft.valid, let base = base("VITE_SUPABASE_URL") else { throw ClientError.conflict }
        var body: [String: Any] = ["display_name": draft.cleanName, "username": draft.handle, "bio": draft.bio]
        let folder = base.appending(path: "storage/v1/object/public/avatars/\(original.id)")
        let key = "avatar-\(UUID().uuidString.lowercased())"
        var uploaded: [String] = []
        func discard(_ names: [String]) async {
            guard owner == original.id, !names.isEmpty else { return }
            _ = try? await send("storage/v1/object/avatars", body: ["prefixes": names.map { "\(original.id)/\($0)" }],
                                jwt: token, method: "DELETE")
        }
        if let photo = draft.photo {
            do {
                for (name, bytes) in [("\(key)-sm.png", photo.small), ("\(key).png", photo.large)] {
                    guard owner == original.id else { throw CancellationError() }
                    var upload = URLRequest(url: base.appending(path: "storage/v1/object/avatars/\(original.id)/\(name)"))
                    upload.httpMethod = "POST"
                    upload.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
                    upload.setValue(settings["VITE_SUPABASE_ANON_KEY"], forHTTPHeaderField: "apikey")
                    upload.setValue("image/png", forHTTPHeaderField: "Content-Type")
                    let (_, response) = try await http.upload(for: upload, from: bytes, delegate: RejectRedirect())
                    guard let code = (response as? HTTPURLResponse)?.statusCode, (200...299).contains(code) else { throw ClientError.image }
                    uploaded.append(name)
                }
                body["avatar_url"] = folder.appending(component: "\(key).png").absoluteString
            } catch { await discard(uploaded); throw error }
        } else if draft.remove { body["avatar_url"] = NSNull() }
        guard owner == original.id else { throw CancellationError() }
        let data: Data
        do {
            data = try await send("rest/v1/profiles", params: ["user_id": "eq.\(original.id)"],
                                  body: body, jwt: token, method: "PATCH")
        } catch ClientError.conflict { await discard(uploaded); throw ClientError.username }
        guard let updated = try JSONDecoder().decode([Profile].self, from: data).first, updated.id == original.id else {
            throw ClientError.connection
        }
        if draft.remove || draft.photo != nil, let old = original.avatar_url.flatMap(URL.init(string:)),
           old.host == folder.host, old.deletingLastPathComponent().path == folder.path,
           old.lastPathComponent.range(of: #"^avatar(-[a-fA-F0-9-]+)?\.(png|webp|jpg)$"#, options: .regularExpression) != nil {
            let thumb = old.deletingPathExtension().lastPathComponent + "-sm." + old.pathExtension
            await discard([old.lastPathComponent, thumb])
        }
        return updated
    }

    func changePassword(current: String, new: String, owner: String) async throws {
        guard self.owner == owner, let email, new.count >= 8, !current.isEmpty, new != current else { throw ClientError.password }
        do {
            let verified: Session = try await request("auth/v1/token", params: ["grant_type": "password"],
                                                      body: ["email": email, "password": current])
            guard verified.user.id == owner, self.owner == owner, var saved = credentials else { throw CancellationError() }
            saved = Credentials(refresh: verified.refresh_token, user: owner, device: saved.device, token: saved.token, computer: saved.computer)
            try Keychain.save(JSONEncoder().encode(saved))
            credentials = saved
            active = verified
            expiry = Date().addingTimeInterval((verified.expires_in ?? 3600) - 90)
            _ = try await send("auth/v1/user", body: ["password": new, "current_password": current],
                               jwt: verified.access_token, method: "PUT")
        } catch let error as URLError { throw error }
        catch is CancellationError { throw CancellationError() }
        catch { throw ClientError.password }
    }

    func recordPlay(_ play: HistoryPlay, owner: String) async throws {
        let session = try await authenticate()
        guard session.user.id == owner, self.owner == owner, play.song.demoFile == nil else { throw CancellationError() }
        // A lost response must not create another history row when retried.
        var row = play.row(owner: owner)
        func insert(_ body: [String: Any]) async throws {
            _ = try await send("rest/v1/play_history", params: ["on_conflict": "id"], body: body,
                               jwt: session.access_token, prefer: "resolution=ignore-duplicates,return=minimal")
        }
        do { try await insert(row) }
        catch ClientError.conflict where row["track_id"] != nil {
            // A track may have been removed from the library on a second device.
            row.removeValue(forKey: "track_id")
            try await insert(row)
        }
    }

    func streakData(owner: String) async throws -> StreakData {
        struct Zone: Decodable { let timezone: String? }
        struct Award: Decodable { let milestone: Int }
        struct Hours: Decodable { let hours: Int }
        let session = try await authenticate()
        guard session.user.id == owner, self.owner == owner else { throw CancellationError() }
        let user = "eq.\(owner)"
        let token = session.access_token
        async let snapshots: [StreakSnapshot] = request("rest/v1/user_streaks", params: [
            "user_id": user, "select": "current_streak,longest_streak,last_played_date,last_daily_celebrated_date"
        ], jwt: token)
        async let awards: [Award] = request("rest/v1/streak_milestones",
            params: ["user_id": user, "select": "milestone"], jwt: token)
        async let hours: [Hours] = request("rest/v1/hour_milestones",
            params: ["user_id": user, "select": "hours"], jwt: token)
        async let zones: [Zone] = request("rest/v1/profiles",
            params: ["user_id": user, "select": "timezone"], jwt: token)
        async let offer: RepairOffer? = try? request("rest/v1/rpc/get_streak_repair_offer", body: [:], jwt: token)
        var data = try await StreakData(snapshot: snapshots.first ?? StreakSnapshot(), zone: zones.first?.timezone ?? "UTC",
                                        awards: awards.map(\.milestone).sorted(), hours: hours.map(\.hours).sorted(), offer: offer)
        let now = Date()
        let calendar = data.calendar
        if data.snapshot.last_played_date == calendar.streakDay(now), data.snapshot.current_streak > 0 {
            let start = ISO8601DateFormatter().string(from: calendar.startOfDay(for: now))
            let plays: [[String: String]] = try await request("rest/v1/play_history",
                params: ["user_id": user, "select": "id", "played_at": "gte.\(start)", "limit": "1"], jwt: token)
            data.snapshot.verifyToday(playedToday: !plays.isEmpty, now: now, calendar: calendar)
        }
        return data
    }

    func repairStreak(owner: String, expected: RepairOffer) async throws {
        let session = try await authenticate()
        guard session.user.id == owner, self.owner == owner, expected.available else { throw CancellationError() }
        let current: RepairOffer = try await request("rest/v1/rpc/get_streak_repair_offer", body: [:], jwt: session.access_token)
        guard current == expected else { throw ClientError.conflict }
        _ = try await send("rest/v1/rpc/repair_streak", body: [:], jwt: session.access_token)
    }

    func history(days: Int? = nil) async throws -> [ListeningEvent] {
        let session = try await authenticate()
        var params = [
            "select": "track_id,yt_id,title,artist,cover_url,duration_seconds,duration_played_seconds,played_at",
            "user_id": "eq.\(session.user.id)", "order": "played_at.desc,id.desc", "limit": "500"
        ]
        if let days { params["played_at"] = "gte." + ISO8601DateFormatter().string(from: Date().addingTimeInterval(-Double(days) * 86400)) }
        var events = [ListeningEvent]()
        while true {
            try Task.checkCancellation()
            guard owner == session.user.id else { throw CancellationError() }
            params["offset"] = String(events.count)
            let page: [ListeningEvent] = try await request("rest/v1/play_history", params: params, jwt: session.access_token)
            events.append(contentsOf: page)
            if days == nil || page.count < 500 { return events }
        }
    }
    func recommendations(kind: String, seed: String) async throws -> RecommendationResponse {
        let session = try await authenticate()
        var params = ["kind": kind]
        if !seed.isEmpty { params["seed"] = seed }
        return try await request("functions/v1/recommendations", params: params, jwt: session.access_token)
    }
    func friends() async throws -> [Profile] {
        struct Delta: Decodable { let changed: [Profile] }
        let session = try await authenticate()
        let response: Delta = try await request("rest/v1/rpc/friend_changes",
            body: ["p_known": [String: String]()], jwt: session.access_token)
        return response.changed.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
    private func socialToken(_ owner: String) async throws -> String {
        guard owner == self.owner else { throw CancellationError() }
        let session = try await authenticate()
        guard session.user.id == owner, self.owner == owner else { throw CancellationError() }
        return session.access_token
    }
    func realtimeCredentials(owner: String) async throws -> (URL, String) {
        let token = try await socialToken(owner)
        guard let base = base("VITE_SUPABASE_URL"), let key = settings["VITE_SUPABASE_ANON_KEY"],
              var parts = URLComponents(url: base.appending(path: "realtime/v1/websocket"), resolvingAgainstBaseURL: false)
        else { throw ClientError.setup }
        parts.scheme = "wss"
        parts.queryItems = [.init(name: "apikey", value: key), .init(name: "vsn", value: "1.0.0")]
        guard let url = parts.url else { throw ClientError.setup }
        return (url, token)
    }

    // A media command may wake the app after iOS suspended its WebSocket.
    func broadcastToSpeaker(id: String, owner: String, fields: [String: Any]) async throws {
        let token = try await socialToken(owner)
        try Task.checkCancellation()
        let message: [String: Any] = ["topic": "jam:\(id)", "event": "control",
                                      "payload": fields, "private": false]
        _ = try await send("realtime/v1/api/broadcast", body: ["messages": [message]], jwt: token)
    }

    @discardableResult
    func live(_ path: String, owner: String, params: [String: String] = [:], body: [String: Any]? = nil,
              method: String? = nil, prefer: String = "return=representation") async throws -> Data {
        let token = try await socialToken(owner)
        let route = path.hasPrefix("functions/v1/") ? path : "rest/v1/" + path
        return try await send(route, params: params, body: body, jwt: token, method: method, prefer: prefer)
    }

    func liveRows<T: Decodable>(_ path: String, owner: String, params: [String: String] = [:],
                                body: [String: Any]? = nil, method: String? = nil) async throws -> T {
        let bytes = try await live(path, owner: owner, params: params, body: body, method: method)
        return try JSONDecoder().decode(T.self, from: bytes)
    }
    func pushSubscription(_ token: Data?, environment: String, owner: String) async throws {
        guard let device = credentials?.device, self.owner == owner else { throw CancellationError() }
        let hex = token.map { $0.map { String(format: "%02x", $0) }.joined() }
        try await live("rpc/set_ios_push", owner: owner, body: [
            "p_installation": device, "p_environment": environment, "p_token": (hex as Any?) ?? NSNull()
        ], prefer: "return=minimal")
    }
    func unreadCount(owner: String) async throws -> Int {
        let token = try await socialToken(owner)
        async let pending: [[String: String]] = request("rest/v1/friendships", params: [
            "select": "id", "status": "eq.pending", "addressee": "eq.\(owner)", "limit": "10"
        ], jwt: token)
        async let unread: [[String: String]] = request("rest/v1/shared_items", params: [
            "select": "id", "read_at": "is.null", "receiver_id": "eq.\(owner)", "limit": "10"
        ], jwt: token)
        return try await pending.count + unread.count
    }
    func community(owner: String) async throws -> CommunityState {
        let token = try await socialToken(owner)
        async let people = friends()
        async let listening = presence()
        async let items = inbox()
        let pending: [Invitation] = try await request("rest/v1/friendships", params: [
            "select": "id,requester,addressee", "or": "(requester.eq.\(owner),addressee.eq.\(owner))",
            "status": "eq.pending", "order": "created_at.desc"
        ], jwt: token)
        var state = try await CommunityState(friends: people, incoming: pending.filter { $0.addressee == owner },
            outgoing: pending.filter { $0.requester == owner }, inbox: items)
        for friend in state.friends { state.profiles[friend.id] = friend }
        let ids = Array(Set(state.incoming.map(\.requester) + state.outgoing.map(\.addressee) + state.inbox.map(\.sender_id))
            .subtracting(state.profiles.keys))
        for start in stride(from: 0, to: ids.count, by: 60) {
            let batch = ids.dropFirst(start).prefix(60).joined(separator: ",")
            let rows: [Profile] = try await request("rest/v1/profiles", params: [
                "select": "user_id,username,display_name,avatar_url", "user_id": "in.(\(batch))"
            ], jwt: token)
            for profile in rows { state.profiles[profile.id] = profile }
        }
        let active = try await listening
        let friendIDs = Set(state.friends.map(\.id))
        state.activity = active.filter { friendIDs.contains($0.user_id) }
        return state
    }
    func searchPeople(_ query: String, owner: String) async throws -> [PersonResult] {
        struct Results: Decodable { let users: [PersonResult] }
        let token = try await socialToken(owner)
        let result: Results = try await request("functions/v1/search-users", params: ["q": query, "limit": "20"], jwt: token)
        return result.users.filter { $0.id != owner && $0.friendshipStatus != "blocked" }
    }
    func friendship(_ action: FriendshipAction, owner: String) async throws -> String {
        struct Receipt: Decodable { let id: String; let status: String }
        struct Response: Decodable { let friendship: Receipt }
        let token = try await socialToken(owner)
        let filter: [String: String]
        switch action {
        case .invite(let person):
            let result: Response = try await request("functions/v1/send-friend-request",
                body: ["addresseeId": person.id], jwt: token)
            guard result.friendship.status == "pending" else { throw ClientError.social }
            return result.friendship.id
        case .accept(let row), .reject(let row):
            let accept: Bool
            if case .accept = action { accept = true } else { accept = false }
            let result: Response = try await request("functions/v1/respond-friend-request",
                body: ["friendshipId": row.id, "action": accept ? "accept" : "reject"], jwt: token)
            guard result.friendship.id == row.id, result.friendship.status == (accept ? "accepted" : "rejected")
                else { throw ClientError.social }
            return result.friendship.id
        case .cancel(let row):
            filter = ["id": "eq.\(row.id)", "requester": "eq.\(owner)", "status": "eq.pending"]
        case .remove(let person):
            filter = ["status": "eq.accepted", "or": "(and(requester.eq.\(owner),addressee.eq.\(person.id)),and(requester.eq.\(person.id),addressee.eq.\(owner)))"]
        }
        let bytes = try await send("rest/v1/friendships", params: filter, jwt: token, method: "DELETE")
        guard let receipt = try JSONDecoder().decode([Receipt].self, from: bytes).first else { throw ClientError.social }
        return receipt.id
    }
    func share(_ music: MusicShare, to receiver: String, message: String, owner: String) async throws {
        struct Sent: Decodable { struct Item: Decodable { let id: UUID }; let item: Item }
        let token = try await socialToken(owner)
        let _: Sent = try await request("functions/v1/send-share", body: music.payload(to: receiver, message: message), jwt: token)
    }
    func markShared(_ item: SharedItem, saved: Bool, owner: String) async throws {
        let token = try await socialToken(owner)
        let now = ISO8601DateFormatter().string(from: Date())
        var fields = ["read_at": item.read_at ?? now]
        if saved { fields["saved_at"] = now }
        let bytes = try await send("rest/v1/shared_items", params: ["id": "eq.\(item.id)",
            "receiver_id": "eq.\(owner)", "select": "id"], body: fields, jwt: token, method: "PATCH")
        guard try JSONDecoder().decode([[String: String]].self, from: bytes).first?["id"] == item.id
            else { throw ClientError.social }
    }
    func presence() async throws -> [Presence] {
        let session = try await authenticate()
        return try await request("rest/v1/presence", params: [
            "select": "user_id,title,artist,yt_id,cover_url,expires_at",
            "expires_at": "gt.\(ISO8601DateFormatter().string(from: Date()))"
        ], jwt: session.access_token)
    }
    func inbox() async throws -> [SharedItem] {
        struct Entry: Decodable {
            let value: SharedItem?
            init(from decoder: Decoder) { value = try? SharedItem(from: decoder) }
        }
        let session = try await authenticate()
        let rows: [Entry] = try await request("rest/v1/shared_items", params: [
            "select": "id,sender_id,kind,title,artist,yt_id,cover_url,duration_seconds,playlist_name,playlist_snapshot,message,read_at,saved_at", "receiver_id": "eq.\(session.user.id)",
            "limit": "50", "order": "created_at.desc"
        ], jwt: session.access_token)
        // A malformed legacy snapshot must not prevent loading friends and pending requests.
        return rows.compactMap(\.value)
    }
    func spotify(_ source: SpotifySource, owner: String) async throws -> SpotifyPlaylist {
        guard self.owner == owner else { throw CancellationError() }
        return try await musicRequest("spotify/playlist", param: .init(name: "url", value: source.link))
    }
    func search(_ query: String) async throws -> SearchResponse {
        if routes.mode != .local, base("VITE_SERVER_URL")?.host == "ritmiq.org" {
            struct Results: Decodable { let music: [SearchResponse.Hit] }
            let session = try await authenticate()
            let result: Results = try await request("v2/music", body: ["query": query], jwt: session.access_token, server: true)
            return SearchResponse(items: result.music)
        }
        return try await musicRequest("yt/search", param: .init(name: "q", value: query))
    }
    private func musicRequest<T: Decodable>(_ path: String, param: URLQueryItem) async throws -> T {
        let original = generation
        await routes.prepare()
        guard let first = routes.current else { throw ClientError.pending }
        for endpoint in [first, routes.alternate].compactMap({ $0 }) {
            try Task.checkCancellation()
            guard generation == original, endpoint == routes.current || endpoint == routes.alternate else { throw CancellationError() }
            var url = endpoint.url.appending(path: path).appending(queryItems: [param])
            if let fixed = URL(string: url.absoluteString.replacingOccurrences(of: "+", with: "%2B")) { url = fixed }
            var req = URLRequest(url: url, timeoutInterval: 20)
            endpoint.authorize(&req)
            do {
                let (data, response) = try await http.data(for: req, delegate: RejectRedirect())
                try Task.checkCancellation()
                guard generation == original else { throw CancellationError() }
                guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ClientError.connection }
                return try JSONDecoder().decode(T.self, from: data)
            } catch {
                guard generation == original, endpoint == first, routes.alternate != nil, !Task.isCancelled else { throw error }
                routes.failed(endpoint.url)
            }
        }
        throw ClientError.connection
    }
    func youtubeLinked() async throws -> Bool {
        struct Response: Decodable {
            struct Device: Decodable { let device_id: String; let has_cookies: Bool }
            let devices: [Device]
        }
        let session = try await authenticate()
        let result: Response = try await request("devices/mine", jwt: session.access_token, server: true)
        guard let device = result.devices.first(where: { $0.device_id == credentials?.device }) else { throw ClientError.connection }
        return device.has_cookies
    }
    func checkCache() async throws -> String {
        let session = try await authenticate()
        let bytes = try await send("functions/v1/get-stream-url", params: ["ytId": "dQw4w9WgXcQ"], jwt: session.access_token)
        guard let result = try JSONSerialization.jsonObject(with: bytes) as? [String: Any] else { throw ClientError.connection }
        return result["url"] is String ? "Acierto" : "Sin entrada"
    }
    func lyrics(_ song: Song) async throws -> Lyrics {
        let session = try await authenticate()
        if song.metadata_edited != true, let yt = song.yt_id {
            let rows: [Lyrics]? = try? await request("rest/v1/track_lyrics",
                params: ["yt_id": "eq.\(yt)", "status": "eq.found", "select": "synced", "limit": "1"],
                jwt: session.access_token)
            if let result = rows?.first, result.synced?.isEmpty == false { return result }
        }
        try Task.checkCancellation()
        var params = ["title": song.title, "artist": song.artist ?? ""]
        if let duration = song.duration_seconds { params["duration"] = String(Int(duration.rounded())) }
        return try await request("functions/v1/lyrics", params: params, jwt: session.access_token)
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
    func importPlaylist(name: String, id: String, tracks: [Song], owner: String, cover: String? = nil) async throws -> Playlist {
        let token = try await socialToken(owner)
        var fields = ["name": name, "user_id": owner, "id": id]
        fields["cover_url"] = cover
        // The same import ID survives an interrupted copy. Never toggle membership on retry.
        _ = try await send("rest/v1/playlists", params: ["on_conflict": "id"],
            body: fields, jwt: token, prefer: "resolution=ignore-duplicates,return=minimal")
        let rows: [[String: Any]] = tracks.enumerated().map { index, song in
            ["playlist_id": id, "track_id": song.id, "position": index]
        }
        _ = try await send("rest/v1/playlist_tracks", params: ["on_conflict": "playlist_id,track_id"], jwt: token,
                           prefer: "resolution=ignore-duplicates,return=minimal", rows: rows)
        let lists: [Playlist] = try await request("rest/v1/playlists", params: [
            "select": "id,name,cover_url,is_favorites,playlist_tracks(track_id,position)", "id": "eq.\(id)", "user_id": "eq.\(owner)"
        ], jwt: token)
        guard let list = lists.first, Set(tracks.map(\.id)).isSubset(of: list.playlist_tracks.map(\.track_id))
            else { throw ClientError.conflict }
        return list
    }
    func saveOrder(_ ids: [String], in original: Playlist, owner: String) async throws {
        let ordered = try original.reordered(ids)
        let token = try await socialToken(owner)
        // A stale upsert could bring back a track deleted on another device.
        // Compare the saved positions before sending the same bulk write as the PWA.
        let lists: [Playlist] = try await request("rest/v1/playlists", params: [
            "select": "id,name,cover_url,is_favorites,playlist_tracks(track_id,position)",
            "id": "eq.\(original.id)", "user_id": "eq.\(owner)"
        ], jwt: token)
        guard let remote = lists.first, remote.id == original.id,
              remote.playlist_tracks.count == original.playlist_tracks.count,
              Set(remote.playlist_tracks) == Set(original.playlist_tracks) else { throw ClientError.conflict }
        let rows: [[String: Any]] = ordered.playlist_tracks.map {
            ["playlist_id": original.id, "track_id": $0.track_id, "position": $0.position]
        }
        _ = try await send("rest/v1/playlist_tracks", params: ["on_conflict": "playlist_id,track_id"],
                           jwt: token, prefer: "resolution=merge-duplicates,return=minimal", rows: rows)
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
    struct DownloadGrant: Decodable {
        let yt: String
        let exp: Int
        let sig: String
        var usable: Bool {
            Double(exp) > Date().timeIntervalSince1970 + 30 && sig.count == 43 &&
                sig.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }
        }
    }
    func downloadCache(_ ids: [String]) async throws -> Set<String> {
        struct Reply: Decodable { let cached: [String] }
        let session = try await authenticate()
        let reply: Reply = try await request("v2/cache", body: ["ids": ids], jwt: session.access_token, server: true)
        return Set(reply.cached).intersection(ids)
    }
    func downloadGrants(_ songs: [Song]) async throws -> [String: DownloadGrant] {
        struct Reply: Decodable { let tickets: [DownloadGrant?] }
        guard (1...5).contains(songs.count) else { throw ClientError.download }
        let items = try songs.map { song -> [String:String] in
            guard UUID(uuidString: song.id) != nil, let yt = LocalMusic.key(song), yt.count == 11 else {
                throw ClientError.download
            }
            return ["track": song.id, "video": yt]
        }
        let session = try await authenticate()
        let reply: Reply = try await request("v2/tickets", body: ["items":items], jwt: session.access_token, server: true)
        guard reply.tickets.count == songs.count else { throw ClientError.connection }
        var result = [String: DownloadGrant]()
        for (song, grant) in zip(songs, reply.tickets) {
            guard let grant, grant.usable, grant.yt == song.yt_id else { throw ClientError.connection }
            result[song.id] = grant
        }
        return result
    }
    func downloadRequest(_ song: Song, grant: DownloadGrant? = nil) throws -> URLRequest {
        guard let endpoint = routes.current,
              !song.temporary, let yt = LocalMusic.key(song) else { throw ClientError.download }
        var params = [URLQueryItem(name: "yt", value: yt)]
        if endpoint.isHome {
            guard let grant, grant.usable, grant.yt == yt, UUID(uuidString: song.id) != nil else {
                throw ClientError.download
            }
            params.append(.init(name: "exp", value: String(grant.exp)))
            params.append(.init(name: "sig", value: grant.sig))
        }
        if UUID(uuidString: song.id) != nil { params.append(.init(name: "confirm", value: "1")) }
        let url = endpoint.url.appending(path: "download").appending(component: song.id)
            .appending(queryItems: params)
        var request = URLRequest(url: url)
        request.allowsCellularAccess = !UserDefaults.standard.bool(forKey: "ritmiq.wifiOnly")
        endpoint.authorize(&request)
        return request
    }
    func source(_ song: Song) -> URL? {
        if let demo = song.demoFile { return Bundle.main.url(forResource: demo, withExtension: "wav") }
        if let owner, let file = LocalMusic.existing(song, owner: owner) { return file }
        if let owner, let file = ReplayCache.existing(owner: owner, song: song) { return file }
        routes.refreshIfNeeded()
        guard let endpoint = routes.current else { return nil }
        var query = endpoint.isHome ? [] : [URLQueryItem(name: "token", value: endpoint.token)]
        if let yt = song.yt_id { query.append(.init(name: "yt", value: yt)) }
        return endpoint.url.appending(path: "stream").appending(component: song.id).appending(queryItems: query)
    }
    func signOut() {
        generation = UUID()
        refreshing?.cancel()
        refreshing = nil
        active = nil
        credentials = nil
        configureRoutes()
        Keychain.clear()
    }
}
#endif
