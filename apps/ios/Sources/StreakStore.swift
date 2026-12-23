import SwiftUI
import Network

@MainActor
final class StreakStore: ObservableObject {
    private let owner: String
    private let client: Client
    private let storage: URL?
    private let monitor = NWPathMonitor()
    private var observing = false
    private var stopped = false
    private var needsRefresh = false
    private var needsHistory = false
    private var worker: Task<Void, Never>?
    private var firstLoad = true
    private var pendingNotices = [Celebration]()
    private var active = false
    private var loadedDay: String?
    @Published private var cache: StreakCache
    @Published private(set) var notice: Celebration?
    @Published private(set) var offline = false
    @Published private(set) var repairing = false
    @Published var warning: String?
    var historyChanged: (() async -> Void)?

    var demo: Bool { owner == "demo" }
    var calendar: Calendar { cache.data?.calendar ?? .current }
    var snapshot: StreakSnapshot {
        (cache.data?.snapshot ?? StreakSnapshot()).including(cache.pending.map(\.time), calendar: calendar)
    }
    var awards: [Int] { cache.data?.awards ?? [] }
    var hours: [Int] { cache.data?.hours ?? [] }
    var minutes: Int { (cache.playedSeconds + cache.pending.reduce(0) { $0 + $1.seconds }) / 60 }
    var pendingCount: Int { cache.pending.count }
    var offer: RepairOffer? {
        guard !offline, cache.pending.isEmpty, loadedDay == calendar.streakDay(Date()) else { return nil }
        return cache.data?.offer
    }
    func status(_ date: Date) -> StreakStatus {
        .evaluate(snapshot, offer: offer, now: date, calendar: calendar)
    }

    init(owner: String, client: Client) {
        self.owner = owner
        self.client = client
        let file = UUID(uuidString: owner) == nil ? nil : try? LocalMusic.prepare(owner).appending(component: "activity.json")
        storage = file
        if let file, let bytes = try? Data(contentsOf: file),
           let saved = try? JSONDecoder().decode(StreakCache.self, from: bytes), saved.owner == owner {
            cache = saved
        } else { cache = StreakCache(owner: owner) }
        #if targetEnvironment(simulator)
        if owner == "demo" && ProcessInfo.processInfo.arguments.contains("-ritmiq-streak-test") {
            let zone = TimeZone.current.identifier
            let today = Calendar.streak(zone).streakDay(Date())
            cache.data = StreakData(snapshot: StreakSnapshot(current_streak: 8, longest_streak: 8, last_played_date: today),
                                    zone: zone, awards: [3, 7], hours: [1])
            cache.playedSeconds = 4560
        }
        #endif
    }

    func setPlayedSeconds(_ seconds: Int) {
        cache.playedSeconds = seconds
        persist()
    }

    private func persist() {
        guard !demo, !stopped else { return }
        do {
            guard let storage else { throw ClientError.storage }
            try JSONEncoder().encode(cache).write(to: storage, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        } catch { warning = "No se pudo guardar la actividad en el iPhone." }
    }

    func setActive(_ value: Bool) {
        guard !stopped else { return }
        active = value
        guard value else { return }
        if !observing && !demo {
            observing = true
            monitor.pathUpdateHandler = { [weak self] path in
                guard path.status == .satisfied else { return }
                Task { @MainActor in
                    guard let self, self.offline || self.pendingCount > 0 else { return }
                    self.refresh()
                }
            }
            monitor.start(queue: DispatchQueue(label: "org.ritmiq.ios.activity"))
        }
        if demo {
            if firstLoad, let data = cache.data { reconcile(data) }
        } else { refresh() }
        presentNext()
    }

    func stop() {
        stopped = true
        worker?.cancel()
        monitor.cancel()
        historyChanged = nil
        pendingNotices.removeAll()
        notice = nil
    }

    func record(_ song: Song, heard: Double, duration: Double) {
        guard !stopped, demo ? song.demoFile != nil : (client.owner == owner && song.demoFile == nil) else { return }
        let play = HistoryPlay(song, heard: heard, duration: duration, now: Date())
        guard cache.enqueue(play) else { return }
        if demo {
            var data = cache.data ?? StreakData(zone: TimeZone.current.identifier)
            data.snapshot = snapshot
            cache.playedSeconds += play.seconds
            cache.pending = []
            reconcile(data)
            return
        }
        persist()
        refresh()
    }

    func refresh() {
        guard !stopped, !demo, owner == client.owner else { return }
        if worker != nil { needsRefresh = true; return }
        worker = Task {
            defer { worker = nil }
            repeat {
                needsRefresh = false
                do {
                    if cache.data == nil && !cache.pending.isEmpty {
                        cache.data = try await client.streakData(owner: owner)
                    }
                    // Keep the durable queue until both the write and the new snapshot
                    // are confirmed. A failed read can safely retry the same UUIDs.
                    let batch = cache.pending
                    for play in batch {
                        try Task.checkCancellation()
                        try await client.recordPlay(play, owner: owner)
                    }
                    let result = try await client.streakData(owner: owner)
                    guard !stopped, client.owner == owner else { return }
                    if !batch.isEmpty {
                        cache.pending.removeFirst(batch.count)
                        cache.playedSeconds += batch.reduce(0) { $0 + $1.seconds }
                        needsHistory = true
                    }
                    offline = false
                    reconcile(result)
                    if needsHistory {
                        needsHistory = false
                        await historyChanged?()
                    }
                } catch {
                    guard !stopped else { return }
                    offline = true
                    if firstLoad, let data = cache.data { reconcile(data) }
                    if !cache.pending.isEmpty, cache.data != nil {
                        let day = calendar.streakDay(Date())
                        let local = snapshot
                        if local.last_played_date == day, cache.daily != day, local.last_daily_celebrated_date != day {
                            pendingNotices.removeAll { if case .daily = $0.kind { return true }; return false }
                            pendingNotices.append(Celebration(kind: .daily(day), value: local.current_streak))
                            presentNext()
                        }
                    }
                }
            } while needsRefresh && !Task.isCancelled
        }
    }

    private func reconcile(_ data: StreakData) {
        let now = Date()
        loadedDay = data.calendar.streakDay(now)
        let items = Celebration.events(previous: cache.data, current: data, now: now,
            welcome: firstLoad, lastWelcome: cache.welcome, lastDaily: cache.daily)
        firstLoad = false
        cache.data = data
        pendingNotices.removeAll { if case .daily = $0.kind { return true }; return false }
        pendingNotices.append(contentsOf: items)
        persist()
        presentNext()
    }

    private func presentNext() {
        guard active, !stopped, notice == nil else { return }
        while !pendingNotices.isEmpty {
            let item = pendingNotices.removeFirst()
            if case .daily(let day) = item.kind {
                guard day == calendar.streakDay(Date()), day != cache.daily else { continue }
                // user_streaks is read-only under RLS. Respect the shared flag and
                // keep a per-account delivery receipt without editing the streak.
                cache.daily = day
            }
            if item.kind == .welcome || item.kind == .milestone { cache.welcome = Date() }
            persist()
            notice = item
            break
        }
    }
    func dismiss(_ id: UUID) {
        guard notice?.id == id else { return }
        notice = nil
        presentNext()
    }
    func replay(_ value: Int, isHours: Bool) {
        guard (isHours ? hours : awards).contains(value) else { return }
        pendingNotices.append(Celebration(kind: isHours ? .hours : .replay, value: value))
        presentNext()
    }
    func repair(_ expected: RepairOffer) {
        guard !repairing, !demo, !stopped, expected == offer, expected.available, owner == client.owner else { return }
        repairing = true
        Task {
            defer { repairing = false; refresh() }
            do { try await client.repairStreak(owner: owner, expected: expected) }
            catch { warning = "No se pudo confirmar la recuperación. Revisa la racha actualizada antes de volver a intentarlo." }
        }
    }
}
