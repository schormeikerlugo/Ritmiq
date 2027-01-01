import Foundation
import Observation

struct DownloadQueue: Codable {
    var songs = [Song]()
    var paused = false
    var priority: String?
    var saved = 0
    var cached = Set<String>()
    var checked = Set<String>()

    static func limit(local: Bool, cellular: Bool, lowPower: Bool) -> Int {
        if lowPower { return cellular ? 1 : 2 }
        return cellular ? 2 : local ? 6 : 4
    }

    // A server busy response is not a network failure. Keep the route and
    // slow the whole batch instead of immediately trying the next song.
    static func retryDelay(status: Int, attempt: Int, retryAfter: String?) -> Int? {
        guard [429,503].contains(status), (0..<4).contains(attempt) else { return nil }
        let minimum = Int(retryAfter ?? "") ?? 0
        guard minimum <= 300 else { return nil }
        return max(minimum, 2 << attempt)
    }

    // Manually promoted items first, then complete server files in the
    // original order. Never occupy the entire queue preparing cache misses.
    func next(running: Set<String>, limit: Int) -> Song? {
        guard !paused, running.count < limit else { return nil }
        let waiting = songs.filter { !running.contains($0.identity) }
        let preparing = running.subtracting(cached).count
        let capacity = min(3, limit)
        if let priority, let song = waiting.first(where: { $0.identity == priority }),
           cached.contains(priority) || preparing < capacity { return song }
        if let hit = waiting.first(where: { cached.contains($0.identity) }) { return hit }
        return preparing < capacity ? waiting.first : nil
    }
    mutating func discard(_ key: String) {
        songs.removeAll { $0.identity == key }
        if priority == key { priority = nil }
        cached.remove(key)
        checked.remove(key)
    }
    static func read(_ owner: String) -> Self {
        guard UUID(uuidString: owner) != nil,
              let data = try? Data(contentsOf: LocalMusic.folder(owner).appending(component: "downloads.json")),
              let value = try? JSONDecoder().decode(Self.self, from: data) else { return Self() }
        return value
    }
    private static let writer = DispatchQueue(label: "org.ritmiq.downloads.persist", qos: .utility)
    func persist(_ owner: String) {
        guard UUID(uuidString: owner) != nil else { return }
        Self.writer.async {
            guard let dir = try? LocalMusic.prepare(owner) else { return }
            let file = dir.appending(component: "downloads.json")
            if songs.isEmpty { try? FileManager.default.removeItem(at: file) }
            else { try? JSONEncoder().encode(self).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]) }
        }
    }
}

// Read by the progress card only. Time in the queue and time spent paused
// aren't included in the transfer rate. Estimates use completed file sizes.
@Observable final class TransferRate {
    private(set) var bytesPerSecond = 0.0
    private var since = 0.0
    private var bytes: Int64 = 0
    private var completedBytes: Int64 = 0
    private var samples = 0
    private var received = [String: Int64]()
    private var lengths = [String: Int64]()
    var speedLabel: String {
        ByteCountFormatter.string(fromByteCount: Int64(bytesPerSecond), countStyle: .file) + "/s"
    }
    func resetWindow(now: Double = ProcessInfo.processInfo.systemUptime) {
        since = now
        bytes = 0
        bytesPerSecond = 0
    }
    func observe(_ key: String, total: Int64, expected: Int64, done: Bool = false,
                 now: Double = ProcessInfo.processInfo.systemUptime) {
        bytes += max(0, total - (received[key] ?? 0))
        received[key] = total
        if expected > 0 { lengths[key] = expected }
        let elapsed = now - since
        if elapsed >= 0.5 || (done && elapsed > 0 && bytesPerSecond == 0) {
            bytesPerSecond = Double(bytes) / elapsed
            since = now
            bytes = 0
        }
        if done {
            completedBytes += total
            samples += 1
            discard(key)
        }
    }
    func discard(_ key: String) { received[key] = nil; lengths[key] = nil }
    func remaining(_ count: Int) -> Int? {
        guard bytesPerSecond > 0, samples > 0 || lengths.count >= count else { return nil }
        let known = lengths.reduce(0.0) { $0 + Double(max(0, $1.value - (received[$1.key] ?? 0))) }
        let estimate = Double(completedBytes) / Double(max(samples, 1)) * Double(max(0, count - lengths.count))
        return max(1, Int(min(86400, ceil((known + estimate) / bytesPerSecond))))
    }
}
