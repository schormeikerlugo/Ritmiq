import AVFoundation
import SwiftUI

enum LocalMusic {
    static func folder(_ owner: String) -> URL {
        URL.applicationSupportDirectory.appending(component: "Offline").appending(component: owner)
    }

    static func prepare(_ owner: String) throws -> URL {
        guard UUID(uuidString: owner) != nil else { throw ClientError.storage }
        var directory = folder(owner)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true,
            attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication])
        var flags = URLResourceValues()
        flags.isExcludedFromBackup = true
        try directory.setResourceValues(flags)
        return directory
    }

    static func key(_ song: Song) -> String? {
        guard let id = song.yt_id, !id.isEmpty, id.count <= 64,
              id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }) else { return nil }
        return id
    }

    static func file(_ song: Song, owner: String) -> URL? {
        guard UUID(uuidString: owner) != nil, let key = key(song) else { return nil }
        return folder(owner).appending(component: key + ".m4a")
    }

    static func existing(_ song: Song, owner: String) -> URL? {
        guard let url = file(song, owner: owner), FileManager.default.fileExists(atPath: url.path) else { return nil }
        return url
    }

    static func commit(_ temporary: URL, response: URLResponse?, song: Song, owner: String) throws {
        guard let http = response as? HTTPURLResponse, [200, 206].contains(http.statusCode),
              let destination = file(song, owner: owner) else { throw ClientError.download }
        let length = try temporary.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        let whole = http.statusCode == 206
            ? http.value(forHTTPHeaderField: "Content-Range")?.split(separator: "/").last.flatMap { Int64($0) }
            : http.expectedContentLength
        guard length > 0, let whole, whole < 0 || whole == Int64(length) else {
            throw ClientError.download
        }
        try DashDuration.normalizeDownload(temporary)
        let audio = try AVAudioFile(forReading: temporary)
        guard audio.length > 0 else { throw ClientError.download }
        _ = try prepare(owner)
        let manager = FileManager.default
        try manager.setAttributes([.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
                                  ofItemAtPath: temporary.path)
        if !manager.fileExists(atPath: destination.path) { try manager.moveItem(at: temporary, to: destination) }
    }
}

enum DownloadProgress {
    // At most 20 updates per transfer before decoding task metadata and
    // scheduling work on the main actor, even with very small data packets.
    static func step(bytes: Int64, total: Int64, expected: Int64) -> Double? {
        guard expected > 0, bytes > 0, total >= bytes else { return nil }
        let current = min(1, Double(total) / Double(expected))
        let previous = Double(total - bytes) / Double(expected)
        return floor(current * 20) > floor(previous * 20) ? current : nil
    }
}

enum DownloadPhase: Equatable {
    case idle, queued, preparing, paused, transferring(Double?), verifying, ready, failed

    var label: String {
        switch self {
        case .idle: ""
        case .queued: "En espera"
        case .preparing: "Preparando en el servidor"
        case .paused: "En pausa"
        case .transferring(let value): value.map { "Descargando · \(min(99, Int($0 * 100))) %" } ?? "Descargando"
        case .verifying: "Verificando"
        case .ready: "Descargada"
        case .failed: "Error de descarga"
        }
    }
}

// Fraction changes only invalidate the row reading this transfer.
@Observable final class DownloadTransfer {
    var phase: DownloadPhase
    init(_ phase: DownloadPhase = .queued) { self.phase = phase }
    func advance(_ next: DownloadPhase) {
        if phase == .verifying { return }
        if case let .transferring(previous?) = phase, case let .transferring(value) = next,
           (value ?? 0) <= previous { return }
        phase = next
    }
}

private struct Transfer: Codable {
    let owner: String
    let song: Song
    var description: String? { (try? JSONEncoder().encode(self))?.base64EncodedString() }
    static func read(_ task: URLSessionTask) -> Self? {
        guard let value = task.taskDescription, let data = Data(base64Encoded: value) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }
}

final class DownloadDelegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        PushRegistration.shared.received(deviceToken)
    }
    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        PushRegistration.shared.failed()
    }
    func application(_ application: UIApplication, handleEventsForBackgroundURLSession identifier: String,
                     completionHandler: @escaping () -> Void) {
        guard identifier == Downloads.identifier else { completionHandler(); return }
        Downloads.shared.resumeEvents(completionHandler)
    }
}

@MainActor
final class Downloads: NSObject, ObservableObject, URLSessionDownloadDelegate {
    static let shared = Downloads()
    static let identifier = "org.ritmiq.ios.downloads.v1"
    @Published private(set) var transfers: [String: DownloadTransfer] = [:]
    @Published private(set) var failed: [String: Song] = [:]
    @Published private(set) var files: [String: Int64] = [:]
    @Published private(set) var batch = DownloadQueue()
    @Published private(set) var route = ""
    @Published private(set) var status = ""
    @Published private(set) var needsPermissionRetry = false
    @Published private(set) var rate = TransferRate()
    private weak var client: Client?
    private var restoring = false
    private var migration: Task<Void, Never>?
    private var generation = UUID()
    private var scheduling: Task<Void, Never>?
    private var retries = Set<String>()
    private var busyAttempts = [String:Int]()
    private var retryAt = Date.distantPast
    private var grants = [String:Client.DownloadGrant]()
    private var renewed = Set<String>()
    private var background = false
    private var execution: UIBackgroundTaskIdentifier = .invalid
    private var tasks: [String: URLSessionDownloadTask] = [:]
    private var owner = ""
    private var completed: (() -> Void)?
    private lazy var session = makeSession(background: true)
    private lazy var interactive = makeSession(background: false)
    private func makeSession(background: Bool) -> URLSession {
        let config = background ? URLSessionConfiguration.background(withIdentifier: Self.identifier) : .ephemeral
        if background {
            config.sessionSendsLaunchEvents = true
            config.isDiscretionary = false
        }
        config.httpMaximumConnectionsPerHost = 6
        config.httpShouldSetCookies = false
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.timeoutIntervalForRequest = 45
        config.timeoutIntervalForResource = 3600
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        return URLSession(configuration: config, delegate: self, delegateQueue: queue)
    }

    func setBackground(_ value: Bool) {
        background = value
        if !value { endExecution(); schedule(); return }
        guard execution == .invalid, !batch.songs.isEmpty,
              !batch.paused else { return }
        execution = UIApplication.shared.beginBackgroundTask(withName: "Ritmiq · Descargas") { [weak self] in
            Task { @MainActor in
                guard let self else { return }
                if self.background { self.restartInteractive() }
                self.endExecution()
            }
        }
    }
    private var foregroundKeys = Set<String>()
    private func restartInteractive() {
        for key in foregroundKeys {
            tasks.removeValue(forKey: key)?.cancel()
            transfers[key]?.phase = .queued
            rate.discard(key)
        }
        foregroundKeys.removeAll()
        schedule()
    }
    private func endExecution() {
        if execution != .invalid { UIApplication.shared.endBackgroundTask(execution); execution = .invalid }
    }

    func resumeEvents(_ handler: @escaping () -> Void) {
        background = true
        completed = handler
        _ = session
    }
    func activate(_ account: String, client: Client? = nil) {
        migration?.cancel()
        if owner != account {
            self.client?.routes.onChange = nil
            tasks.values.forEach { $0.cancel() }
            endExecution()
        }
        generation = UUID()
        scheduling?.cancel()
        scheduling = nil
        self.client = client
        owner = account
        needsPermissionRetry = false
        grants.removeAll()
        renewed.removeAll()
        busyAttempts.removeAll()
        retryAt = .distantPast
        retries.removeAll()
        foregroundKeys.removeAll()
        batch = DownloadQueue()
        rate = TransferRate()
        route = ""; status = ""
        tasks = [:]; transfers = [:]; failed = [:]; files = [:]
        restoring = false
        guard UUID(uuidString: account) != nil else { return }
        client?.routes.onChange = { [weak self] in self?.networkChanged() }
        let directory = LocalMusic.folder(account)
        let urls = (try? FileManager.default.contentsOfDirectory(at: directory,
                            includingPropertiesForKeys: [.fileSizeKey])) ?? []
        var sizes = [String: Int64]()
        for url in urls where url.pathExtension == "m4a" {
            sizes[url.deletingPathExtension().lastPathComponent] = Int64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        files = sizes
        if client != nil {
            migration = Task.detached(priority: .utility) { DashDuration.migrate(directory, files: urls) }
        }
        batch = DownloadQueue.read(account)
        batch.songs = batch.songs.filter { !contains($0) && LocalMusic.key($0) != nil }
        inspected.removeAll()
        checkedRoute = nil
        for song in batch.songs { transfers[song.identity] = DownloadTransfer() }
        restoring = true
        let savedGeneration = generation
        Task {
            let existing = await session.allTasks
            guard owner == account, generation == savedGeneration else { return }
            for case let task as URLSessionDownloadTask in existing {
                guard let info = Transfer.read(task), info.owner == account,
                      task.state == .running || task.state == .suspended, !contains(info.song) else { continue }
                let key = info.song.identity
                guard tasks[key] == nil else { continue }
                tasks[key] = task
                if !batch.songs.contains(where: { $0.identity == key }) { batch.songs.append(info.song) }
                if batch.paused, task.state == .running { task.suspend() }
                if !batch.paused, task.state == .suspended { task.resume() }
                let expected = task.countOfBytesExpectedToReceive
                let value = expected > 0 ? min(1, Double(task.countOfBytesReceived) / Double(expected)) : nil
                transfers[key] = DownloadTransfer(task.countOfBytesReceived > 0 ? .transferring(value) : .queued)
            }
            restoring = false
            rate.resetWindow()
            networkChanged()
        }
    }
    func contains(_ song: Song) -> Bool { song.yt_id.map { files[$0] != nil } ?? false }
    func pending(_ song: Song) -> Bool { transfers[song.identity] != nil }
    func phase(_ song: Song) -> DownloadPhase {
        if contains(song) { return .ready }
        if let transfer = transfers[song.identity] { return batch.paused && transfer.phase != .verifying ? .paused : transfer.phase }
        return failed[song.identity] == nil ? .idle : .failed
    }

    #if targetEnvironment(simulator)
    func preview(_ songs: [Song]) {
        guard owner == "demo", songs.count >= 6, let first = songs.first?.yt_id else { return }
        files[first] = 8192
        for (song, state) in zip(songs.dropFirst(), [DownloadPhase.transferring(0.45), .transferring(nil), .queued, .verifying]) {
            transfers[song.identity] = DownloadTransfer(state)
        }
        failed[songs[5].identity] = songs[5]
        batch.songs = Array(songs[1...4])
        batch.saved = 1
        batch.cached = Set(batch.songs.prefix(3).map(\.identity))
        batch.checked = Set(batch.songs.map(\.identity))
        route = "Red local"
        rate.resetWindow(now: 0)
        rate.observe("done", total: 4_000_000, expected: 4_000_000, done: true, now: 1)
    }
    #endif
    func start(_ songs: [Song], client: Client) {
        guard owner == client.owner else { return }
        self.client = client
        if batch.songs.isEmpty {
            batch = DownloadQueue()
            retryAt = .distantPast
            rate = TransferRate()
            rate.resetWindow()
            retries.removeAll()
        }
        var next = batch
        var queued = transfers
        for song in songs where !contains(song) && queued[song.identity] == nil {
            let key = song.identity
            guard !song.temporary, LocalMusic.key(song) != nil else {
                failed[key] = song
                continue
            }
            next.songs.append(song)
            failed[key] = nil
            queued[key] = DownloadTransfer()
        }
        batch = next
        transfers = queued
        batch.persist(owner)
        schedule()
    }
    private var checkedRoute: URL?
    private var inspected = Set<String>()
    private var schedulerID = UUID()
    private var wifiOnly: Bool { UserDefaults.standard.bool(forKey: "ritmiq.wifiOnly") }
    private func networkChanged() {
        scheduling?.cancel()
        scheduling = nil
        checkedRoute = nil
        grants.removeAll()
        inspected.removeAll()
        guard let routes = client?.routes else { return }
        for (key, task) in tasks where transfers[key]?.phase != .verifying {
            let home = task.originalRequest?.url?.host == MusicEndpoint.home.url.host
            if !routes.connected || (wifiOnly && !routes.wifi) ||
                (home && (!routes.wifi || routes.mode == .remote)) || (!home && routes.mode == .local) ||
                (routes.cellular && (wifiOnly || task.originalRequest?.allowsCellularAccess == false)) {
                tasks[key] = nil
                foregroundKeys.remove(key)
                task.cancel()
                rate.discard(key)
                transfers[key]?.phase = .queued
            }
        }
        schedule()
    }
    func preferencesChanged() { networkChanged() }
    func retryRoute() {
        guard let routes = client?.routes else { return }
        routes.select(routes.mode)
    }
    func togglePause() {
        batch.paused.toggle()
        batch.persist(owner)
        if batch.paused {
            scheduling?.cancel()
            scheduling = nil
            tasks.values.filter { $0.state == .running }.forEach { $0.suspend() }
            endExecution()
        } else {
            rate.resetWindow()
            tasks.values.filter { $0.state == .suspended }.forEach { $0.resume() }
            schedule()
        }
    }
    func prioritize(_ song: Song) {
        guard pending(song), tasks[song.identity] == nil else { return }
        batch.priority = song.identity
        batch.persist(owner)
        schedule()
    }
    func isQueued(_ song: Song) -> Bool { pending(song) && tasks[song.identity] == nil && transfers[song.identity]?.phase == .queued }
    private func schedule() {
        guard !restoring, scheduling == nil, !batch.paused, !batch.songs.isEmpty,
              let client, owner == client.owner else { return }
        let routes = client.routes
        guard routes.connected else { status = "Esperando conexión"; return }
        guard !wifiOnly || routes.wifi else { status = "Esperando Wi-Fi"; return }
        let id = UUID()
        schedulerID = id
        scheduling = Task { @MainActor in
            guard !Task.isCancelled else { return }
            defer {
                if !Task.isCancelled, schedulerID == id {
                    scheduling = nil
                    if retryAt > Date() || checkedRoute != routes.current?.url && routes.current != nil {
                        schedule()
                    }
                }
            }
            needsPermissionRetry = false
            while retryAt > Date() {
                let seconds = min(300, max(1, Int(ceil(retryAt.timeIntervalSinceNow))))
                status = "Cortex ocupado · reintentando en \(seconds) s"
                try? await Task.sleep(for: .seconds(seconds))
                guard !Task.isCancelled else { return }
            }
            if tasks.isEmpty && route.isEmpty { status = "Comprobando conexión…" }
            await routes.prepare()
            guard !Task.isCancelled, owner == client.owner else { return }
            guard let endpoint = routes.current else { status = "Sin conexión local. Vuelve a probar o cambia el modo."; return }
            if checkedRoute != endpoint.url {
                checkedRoute = endpoint.url
                inspected.removeAll()
                batch.cached.removeAll()
                batch.checked.removeAll()
                rate.resetWindow()
            }
            if route != routes.name { route = routes.name }
            if !status.isEmpty { status = "" }
            while !Task.isCancelled {
                let candidates = Array(batch.songs.lazy.filter { !self.inspected.contains($0.identity) }.prefix(100))
                if candidates.isEmpty {
                    await launchReady()
                    // A selection may have been appended while waiting for grants.
                    if !needsPermissionRetry, retryAt <= Date(), endpoint == routes.current,
                       batch.songs.contains(where: { !inspected.contains($0.identity) }) { continue }
                    return
                }
                if tasks.isEmpty { status = "Consultando caché…" }
                let ids = candidates.compactMap(\.yt_id)
                let cached: Set<String>?
                if endpoint.isHome {
                    cached = try? await client.downloadCache(ids)
                } else {
                    cached = try? await routes.cachedIDs(ids, at: endpoint, wifiOnly: wifiOnly)
                }
                guard !Task.isCancelled, owner == client.owner else { return }
                if routes.current != endpoint {
                    scheduling = nil
                    schedule()
                    return
                }
                var copy = batch
                for song in candidates where pending(song) {
                    inspected.insert(song.identity)
                    if let cached, let yt = song.yt_id {
                        copy.checked.insert(song.identity)
                        if cached.contains(yt) { copy.cached.insert(song.identity) }
                    }
                }
                batch = copy
                status = ""
                await launchReady()
                if Task.isCancelled || needsPermissionRetry || routes.current != endpoint || retryAt > Date() { return }
            }
        }
    }
    private func launchReady() async {
        guard !batch.paused, let client, owner == client.owner, client.routes.connected,
              !wifiOnly || client.routes.wifi, let endpoint = client.routes.current, endpoint.url == checkedRoute else { return }
        let limit = DownloadQueue.limit(local: endpoint.url.scheme == "http", cellular: client.routes.cellular,
                                        lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled)
        while let song = batch.next(running: Set(tasks.keys), limit: limit) {
            let key = song.identity
            guard !Task.isCancelled, !batch.paused, inspected.contains(key), endpoint == client.routes.current else { break }
            if retryAt > Date() { return }
            if let file = LocalMusic.existing(song, owner: owner), let yt = song.yt_id {
                files[yt] = Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
                finish(key, success: true)
                continue
            }
            if endpoint.isHome && grants[song.id]?.usable != true {
                guard UUID(uuidString: song.id) != nil, LocalMusic.key(song)?.count == 11 else {
                    failed[key] = song
                    finish(key, success: false)
                    continue
                }
                let extra = batch.songs.lazy.filter {
                    $0.id != song.id && self.tasks[$0.identity] == nil && self.inspected.contains($0.identity) &&
                    self.grants[$0.id]?.usable != true && UUID(uuidString: $0.id) != nil &&
                    LocalMusic.key($0)?.count == 11 && self.batch.cached.contains($0.identity) == self.batch.cached.contains(key)
                }.prefix(4)
                let group = [song] + Array(extra)
                status = "Solicitando permisos…"
                let issued = try? await client.downloadGrants(group)
                guard !Task.isCancelled, owner == client.owner, endpoint == client.routes.current else { return }
                guard let issued else {
                    needsPermissionRetry = true
                    status = "No se pudieron obtener los permisos. Vuelve a probar."
                    return
                }
                grants.merge(issued) { _, latest in latest }
                status = ""
                continue
            }
            guard let request = try? client.downloadRequest(song, grant: grants[song.id]),
                  let description = Transfer(owner: owner, song: song).description else {
                failed[key] = song
                finish(key, success: false)
                continue
            }
            let task = (background ? session : interactive).downloadTask(with: request)
            if !background { foregroundKeys.insert(key) }
            task.taskDescription = description
            task.priority = batch.priority == key ? URLSessionTask.highPriority : URLSessionTask.defaultPriority
            tasks[key] = task
            transfers[key]?.advance(batch.checked.contains(key) && !batch.cached.contains(key) ? .preparing : .transferring(nil))
            task.resume()
        }
        if foregroundKeys.isEmpty { endExecution() }
    }
    private func finish(_ key: String, success: Bool) {
        if success { batch.saved += 1 }
        if let song = batch.songs.first(where: { $0.identity == key }) { grants[song.id] = nil }
        busyAttempts[key] = nil
        renewed.remove(key)
        batch.discard(key)
        inspected.remove(key)
        retries.remove(key)
        transfers[key] = nil
        batch.persist(owner)
        if batch.songs.isEmpty {
            scheduling?.cancel()
            scheduling = nil
            status = ""
            endExecution()
        }
    }
    func remove(_ song: Song) {
        guard let url = LocalMusic.file(song, owner: owner), let key = song.yt_id else { return }
        try? FileManager.default.removeItem(at: url)
        if !FileManager.default.fileExists(atPath: url.path) { files[key] = nil }
    }
    func removeAll(for account: String) async throws {
        guard owner == account, UUID(uuidString: account) != nil, transfers.isEmpty else { throw ClientError.download }
        let folder = LocalMusic.folder(account)
        let deleted = try await Task.detached(priority: .utility) {
            let fm = FileManager.default
            let urls = try fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
            var removed = [String]()
            for url in urls where url.pathExtension == "m4a" {
                if (try? fm.removeItem(at: url)) != nil { removed.append(url.deletingPathExtension().lastPathComponent) }
            }
            return removed
        }.value
        guard owner == account else { return }
        for id in deleted { files[id] = nil }
        if !files.isEmpty { throw ClientError.download }
    }
    func cancel(_ song: Song) {
        tasks.removeValue(forKey: song.identity)?.cancel()
        foregroundKeys.remove(song.identity)
        rate.discard(song.identity)
        finish(song.identity, success: false)
        failed[song.identity] = nil
        schedule()
    }

    nonisolated func urlSession(_ session: URLSession, task: URLSessionTask,
                                willPerformHTTPRedirection response: HTTPURLResponse,
                                newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                                totalBytesExpectedToWrite expected: Int64) {
        guard bytesWritten > 0 else { return }
        let step = DownloadProgress.step(bytes: bytesWritten, total: totalBytesWritten, expected: expected)
        // First packet + 5...95 %. Only didFinish can enter verification.
        guard step != nil || totalBytesWritten == bytesWritten,
              expected <= 0 || totalBytesWritten < expected,
              let info = Transfer.read(downloadTask) else { return }
        let value = expected > 0 ? Double(totalBytesWritten) / Double(expected) : nil
        DispatchQueue.main.async {
            let key = info.song.identity
            guard self.owner == info.owner, self.tasks[key] === downloadTask else { return }
            self.rate.observe(key, total: totalBytesWritten, expected: expected)
            self.transfers[key]?.advance(.transferring(value))
        }
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didFinishDownloadingTo location: URL) {
        guard let info = Transfer.read(downloadTask) else { return }
        DispatchQueue.main.async {
            let key = info.song.identity
            guard self.owner == info.owner, self.tasks[key] === downloadTask else { return }
            self.transfers[key]?.advance(.verifying)
        }
        try? LocalMusic.commit(location, response: downloadTask.response, song: info.song, owner: info.owner)
    }

    nonisolated func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let info = Transfer.read(task) else { return }
        let cancelled = (error as? URLError)?.code == .cancelled
        DispatchQueue.main.async {
            let key = info.song.identity
            guard self.owner == info.owner, self.tasks[key] === task else { return }
            self.tasks[key] = nil
            self.foregroundKeys.remove(key)
            let response = task.response as? HTTPURLResponse
            let code = response?.statusCode ?? 0
            let attempt = self.busyAttempts[key] ?? 0
            if let file = LocalMusic.existing(info.song, owner: info.owner), let yt = info.song.yt_id {
                let size = Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
                self.files[yt] = size
                if error == nil, let response = task.response as? HTTPURLResponse, response.statusCode == 200,
                   let token = response.value(forHTTPHeaderField: "X-Ritmiq-Delivery"), UUID(uuidString: token) != nil,
                   let client = self.client {
                    Task { await client.confirmDelivery(token, track: info.song.id, owner: info.owner) }
                }
                self.rate.observe(key, total: size, expected: size, done: true)
                self.finish(key, success: true)
            } else if !cancelled, let delay = DownloadQueue.retryDelay(status: code, attempt: attempt,
                    retryAfter: response?.value(forHTTPHeaderField: "Retry-After")) {
                self.busyAttempts[key] = attempt + 1
                self.retryAt = max(self.retryAt, Date().addingTimeInterval(Double(delay)))
                self.transfers[key]?.phase = .queued
                self.rate.discard(key)
            } else if !cancelled, [401,403].contains(code),
                      task.originalRequest?.url?.host == MusicEndpoint.home.url.host,
                      self.renewed.insert(key).inserted {
                self.grants[info.song.id] = nil
                self.transfers[key]?.phase = .queued
                self.rate.discard(key)
            } else if !cancelled, error is URLError, code == 0,
                      let routes = self.client?.routes, let url = task.originalRequest?.url,
                      self.retries.insert(key).inserted, routes.retryAfterFailure(url) {
                self.transfers[key]?.phase = .queued
                self.rate.discard(key)
            } else {
                if !cancelled { self.failed[key] = info.song }
                self.finish(key, success: false)
                self.rate.discard(key)
            }
            self.schedule()
        }
    }
    nonisolated func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        DispatchQueue.main.async {
            let handler = self.completed
            self.completed = nil
            // Let the next batch reach the background session before iOS
            // suspends the app again after processing these completions.
            Task { @MainActor in
                await self.scheduling?.value
                handler?()
            }
        }
    }
}

struct DownloadScreen: View {
    var query = ""
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @EnvironmentObject private var player: Player
    var body: some View {
        let songs = catalog.library.songs
        let ready = songs.filter { ((catalog.demo && $0.yt_id == nil) || downloads.contains($0)) && $0.matches(query) }
        let pending = downloads.batch.songs.filter { downloads.pending($0) && $0.matches(query) }
        let failed = downloads.failed.values.filter { $0.matches(query) }.sorted { $0.title < $1.title }
        List {
            if !downloads.batch.songs.isEmpty && query.isEmpty { TransferSummary() }
            if !pending.isEmpty {
                Section("Descargando · \(pending.count)") {
                    ForEach(pending) { song in
                        DownloadRow(song: song)
                    }
                }
            }
            if !failed.isEmpty {
                Section("Pendientes de reintento") {
                    ForEach(failed) { song in DownloadRow(song: song) }
                }
            }
            if ready.isEmpty && pending.isEmpty && failed.isEmpty && !query.isEmpty {
                ContentUnavailableView.search(text: query)
            } else if ready.isEmpty && pending.isEmpty && failed.isEmpty {
                ContentUnavailableView("Tu música sin conexión", systemImage: "arrow.down.circle",
                    description: Text("Elige Descargar en el menú de una canción o abre una playlist para descargarla completa."))
            }
            if !ready.isEmpty {
                let size = ByteCountFormatter.string(fromByteCount: downloads.files.values.reduce(0, +), countStyle: .file)
                Section(catalog.demo ? "Sesión local" : "\(ready.count) pistas · \(size)") {
                    Button("Reproducir sin conexión", systemImage: "play.fill") { player.start(ready, at: 0) }
                    SongRows(songs: ready)
                }
            }
        }
        .listStyle(.plain).scrollContentBackground(.hidden).background(RQ.base)
        .contentMargins(.bottom, 24, for: .scrollContent)
    }
}
