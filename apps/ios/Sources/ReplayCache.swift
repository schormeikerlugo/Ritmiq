import AVFoundation
import Foundation

// Keep user downloads and short-lived copies in separate directories. Only
// complete, verified library tracks are eligible, never temporary Jam items.
enum ReplayCache {
    static func location(owner: String, song: Song) -> URL? {
        guard UUID(uuidString: owner) != nil, UUID(uuidString: song.id) != nil,
              let video = LocalMusic.key(song), video.count == 11 else { return nil }
        return URL.cachesDirectory.appending(component: "RitmiqReplay")
            .appending(component: owner).appending(component: "\(song.id)-\(video).m4a")
    }

    static func existing(owner: String, song: Song) -> URL? {
        guard let file = location(owner: owner, song: song),
              let values = try? file.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey]),
              (values.fileSize ?? 0) > 12, let modified = values.contentModificationDate,
              (0..<604800).contains(Date().timeIntervalSince(modified)) else { return nil }
        return file
    }

    static func save(_ data: Data, to file: URL) throws {
        let manager = FileManager.default
        let dir = file.deletingLastPathComponent()
        try manager.createDirectory(at: dir, withIntermediateDirectories: true)
        try data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        let keys: Set<URLResourceKey> = [.contentModificationDateKey, .fileSizeKey]
        let saved = try manager.contentsOfDirectory(at: dir, includingPropertiesForKeys: Array(keys))
            .filter { $0.pathExtension == "m4a" }.compactMap { url -> (URL, Date, Int)? in
                guard let attrs = try? url.resourceValues(forKeys: keys),
                      let date = attrs.contentModificationDate, let size = attrs.fileSize else { return nil }
                return (url, date, size)
            }.sorted { $0.1 > $1.1 }
        var remaining = 2 * 1024 * 1024 * 1024
        for (url, date, size) in saved {
            if size > remaining || Date().timeIntervalSince(date) >= 604800 {
                try? manager.removeItem(at: url)
            } else { remaining -= size }
        }
    }
}

// A single URLSession task feeds both AVFoundation and the local cache.
// The serial delegate queue owns all mutable state.
final class ReplayLoader: NSObject, AVAssetResourceLoaderDelegate, URLSessionDataDelegate, @unchecked Sendable {
    private let queue = DispatchQueue(label: "org.ritmiq.replay")
    private let original: URL
    private let destination: URL
    private var waiting: [AVAssetResourceLoadingRequest] = []
    private var session: URLSession?
    private var bytes = Data()
    private var length = 0
    private var failed = false
    private var started = false

    init?(url: URL, owner: String, song: Song) {
        guard url.scheme == "https", url.host == "ritmiq.org", url.port == nil,
              url.path == "/stream/\(song.id)",
              let file = ReplayCache.location(owner: owner, song: song) else { return nil }
        original = url
        destination = file
    }
    func item() -> AVPlayerItem {
        let asset = AVURLAsset(url: URL(string: "ritmiq-replay://local/stream.m4a")!)
        asset.resourceLoader.setDelegate(self, queue: queue)
        return AVPlayerItem(asset: asset)
    }
    func cancel() {
        queue.async { self.failed = true; self.session?.invalidateAndCancel(); self.flush() }
    }
    func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        waiting.append(request)
        if !started && !failed {
            started = true
            let delegateQueue = OperationQueue()
            delegateQueue.maxConcurrentOperationCount = 1
            delegateQueue.underlyingQueue = queue
            let transport = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: delegateQueue)
            session = transport
            transport.dataTask(with: URLRequest(url: original, timeoutInterval: 20)).resume()
        }
        flush()
        return true
    }
    func resourceLoader(_ loader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        waiting.removeAll { $0 === request }
    }
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
                    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void) {
        guard (response as? HTTPURLResponse)?.statusCode == 200,
              ["audio/mp4","video/mp4"].contains(response.mimeType ?? ""),
              (12...33554432).contains(response.expectedContentLength) else { completionHandler(.cancel); return }
        length = Int(response.expectedContentLength)
        completionHandler(.allow)
    }
    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard !failed, bytes.count + data.count <= length else { dataTask.cancel(); return }
        bytes.append(data)
        flush()
    }
    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        session.finishTasksAndInvalidate()
        self.session = nil
        guard !failed, error == nil, length >= 12, bytes.count == length,
              bytes[4..<8] == Data("ftyp".utf8) else { failed = true; flush(); return }
        flush()
        try? ReplayCache.save(bytes, to: destination)
    }
    private func flush() {
        var pending: [AVAssetResourceLoadingRequest] = []
        for request in waiting where !request.isCancelled {
            if failed { request.finishLoading(with: URLError(.cannotLoadFromNetwork)); continue }
            guard length > 0 else { pending.append(request); continue }
            if let info = request.contentInformationRequest {
                info.contentType = AVFileType.m4a.rawValue
                info.contentLength = Int64(length)
                info.isByteRangeAccessSupported = true
            }
            if let data = request.dataRequest {
                let offset = Int(data.currentOffset)
                let end = data.requestsAllDataToEndOfResource ? length :
                    Int(data.requestedOffset) + min(length - Int(data.requestedOffset), data.requestedLength)
                guard offset >= 0, offset <= end else { request.finishLoading(with: URLError(.badServerResponse)); continue }
                if offset < min(bytes.count,end) { data.respond(with: bytes.subdata(in: offset..<min(bytes.count,end))) }
                if bytes.count < end { pending.append(request); continue }
            }
            request.finishLoading()
        }
        waiting = pending
    }
}
