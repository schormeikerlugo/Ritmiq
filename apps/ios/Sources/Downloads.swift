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
        guard let http = response as? HTTPURLResponse, http.statusCode == 200,
              let destination = file(song, owner: owner) else { throw ClientError.download }
        let length = try temporary.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        guard length > 0, http.expectedContentLength < 0 || http.expectedContentLength == Int64(length) else {
            throw ClientError.download
        }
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
    @Published private(set) var progress: [String: Double] = [:]
    @Published private(set) var failed: [String: Song] = [:]
    @Published private(set) var files: [String: Int64] = [:]
    private var tasks: [String: URLSessionDownloadTask] = [:]
    private var owner = ""
    private var completed: (() -> Void)?
    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.background(withIdentifier: Self.identifier)
        config.sessionSendsLaunchEvents = true
        config.httpMaximumConnectionsPerHost = 2
        config.timeoutIntervalForResource = 3600
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 1
        return URLSession(configuration: config, delegate: self, delegateQueue: queue)
    }()

    func resumeEvents(_ handler: @escaping () -> Void) {
        completed = handler
        _ = session
    }
    func activate(_ account: String) {
        owner = account
        tasks = [:]; progress = [:]; failed = [:]; files = [:]
        guard account != "demo" else { return }
        let directory = LocalMusic.folder(account)
        let urls = (try? FileManager.default.contentsOfDirectory(at: directory,
                            includingPropertiesForKeys: [.fileSizeKey])) ?? []
        var sizes = [String: Int64]()
        for url in urls where url.pathExtension == "m4a" {
            sizes[url.deletingPathExtension().lastPathComponent] = Int64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        files = sizes
        Task {
            let existing = await session.allTasks
            guard owner == account else { return }
            for case let task as URLSessionDownloadTask in existing {
                guard let info = Transfer.read(task), info.owner == account,
                      task.state == .running, !contains(info.song) else { continue }
                tasks[info.song.identity] = task
                progress[info.song.identity] = task.progress.fractionCompleted
            }
        }
    }
    func contains(_ song: Song) -> Bool { song.yt_id.map { files[$0] != nil } ?? false }
    func pending(_ song: Song) -> Bool { tasks[song.identity] != nil }
    func start(_ songs: [Song], client: Client) {
        guard owner == client.owner else { return }
        for song in songs where !contains(song) && !pending(song) {
            let key = song.identity
            guard let request = try? client.downloadRequest(song), LocalMusic.key(song) != nil,
                  let description = Transfer(owner: owner, song: song).description else {
                failed[key] = song
                continue
            }
            let task = session.downloadTask(with: request)
            task.taskDescription = description
            tasks[key] = task
            failed[key] = nil
            progress[key] = 0
            task.resume()
        }
    }
    func remove(_ song: Song) {
        guard let url = LocalMusic.file(song, owner: owner), let key = song.yt_id else { return }
        try? FileManager.default.removeItem(at: url)
        if !FileManager.default.fileExists(atPath: url.path) { files[key] = nil }
    }
    func cancel(_ song: Song) {
        tasks.removeValue(forKey: song.identity)?.cancel()
        progress[song.identity] = nil
        failed[song.identity] = nil
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didWriteData bytesWritten: Int64, totalBytesWritten: Int64,
                                totalBytesExpectedToWrite expected: Int64) {
        guard let value = DownloadProgress.step(bytes: bytesWritten, total: totalBytesWritten, expected: expected),
              let info = Transfer.read(downloadTask) else { return }
        Task { @MainActor in
            let key = info.song.identity
            guard self.owner == info.owner, self.tasks[key] === downloadTask,
                  value > (self.progress[key] ?? 0) else { return }
            self.progress[key] = value
        }
    }

    nonisolated func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask,
                                didFinishDownloadingTo location: URL) {
        guard let info = Transfer.read(downloadTask) else { return }
        try? LocalMusic.commit(location, response: downloadTask.response, song: info.song, owner: info.owner)
    }

    nonisolated func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let info = Transfer.read(task) else { return }
        let cancelled = (error as? URLError)?.code == .cancelled
        DispatchQueue.main.async {
            let key = info.song.identity
            guard self.owner == info.owner, self.tasks[key] == nil || self.tasks[key] === task else { return }
            self.tasks[key] = nil
            self.progress[key] = nil
            if let file = LocalMusic.existing(info.song, owner: info.owner), let yt = info.song.yt_id {
                self.files[yt] = Int64((try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
            } else if !cancelled { self.failed[key] = info.song }
        }
    }
    nonisolated func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        DispatchQueue.main.async {
            let handler = self.completed
            self.completed = nil
            handler?()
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
        let ready = songs.filter { (catalog.demo || downloads.contains($0)) && $0.matches(query) }
        let pending = songs.filter { downloads.pending($0) }
        List {
            if !pending.isEmpty {
                Section("Descargando · \(pending.count)") {
                    ForEach(pending) { song in
                        HStack {
                            VStack(alignment: .leading) {
                                Text(song.title).lineLimit(1)
                                ProgressView(value: downloads.progress[song.identity] ?? 0)
                            }
                            Button { downloads.cancel(song) } label: { Image(systemName: "xmark.circle") }
                                .accessibilityLabel("Cancelar descarga")
                        }
                    }
                }
            }
            if !downloads.failed.isEmpty {
                Section("Pendientes de reintento") {
                    ForEach(Array(downloads.failed.values)) { song in
                        HStack {
                            Caption(song: song)
                            Spacer()
                            Button("Reintentar") { downloads.start([song], client: catalog.client) }
                        }
                    }
                }
            }
            if ready.isEmpty && !query.isEmpty {
                ContentUnavailableView.search(text: query)
            } else if ready.isEmpty && pending.isEmpty {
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
