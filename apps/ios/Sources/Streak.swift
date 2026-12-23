import Foundation

struct StreakSnapshot: Codable, Equatable {
    var current_streak = 0
    var longest_streak = 0
    var last_played_date: String?
    var last_daily_celebrated_date: String?

    // Older triggers stamp the upload date even when the audio was heard offline yesterday.
    // A positive run without a play today is counted backwards from yesterday.
    mutating func verifyToday(playedToday: Bool, now: Date, calendar: Calendar) {
        guard current_streak > 0, last_played_date == calendar.streakDay(now), !playedToday else { return }
        last_played_date = calendar.streakDay(now, offset: -1)
    }

    func including(_ dates: [Date], calendar: Calendar) -> Self {
        var result = self
        for date in dates.sorted() {
            let key = calendar.streakDay(date)
            if let last = result.last_played_date, last >= key { continue }
            let previous = calendar.streakDay(date, offset: -1)
            result.current_streak = result.last_played_date == previous ? result.current_streak + 1 : 1
            result.longest_streak = max(result.longest_streak, result.current_streak)
            result.last_played_date = key
        }
        return result
    }
}

extension Calendar {
    static func streak(_ zone: String) -> Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: zone) ?? .gmt
        return calendar
    }
    func streakDay(_ date: Date, offset: Int = 0) -> String {
        let target = self.date(byAdding: .day, value: offset, to: date) ?? date
        let parts = dateComponents([.year, .month, .day], from: target)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }
}

struct RepairOffer: Codable, Equatable {
    let reason: String
    let available: Bool
    let cost: Int?
    let previous_streak: Int?
    let restored_streak: Int?
    let remaining: Int
    let monthly_limit: Int
    let deadline: String?
    let missed_days: [String]?
}

struct StreakData: Codable {
    var snapshot = StreakSnapshot()
    var zone = "UTC"
    var awards = [Int]()
    var hours = [Int]()
    var offer: RepairOffer?
    var calendar: Calendar { .streak(zone) }
}

struct HistoryPlay: Codable, Identifiable {
    let id: UUID
    let song: Song
    let time: Date
    let seconds: Int
    let duration: Int?
    init(_ song: Song, heard: Double, duration: Double, now: Date) {
        self.id = UUID()
        self.song = song
        self.time = now
        self.seconds = max(1, Int(heard.rounded()))
        self.duration = duration.isFinite && duration > 0 ? Int(duration.rounded()) : nil
    }
    func row(owner: String) -> [String: Any] {
        var body: [String: Any] = [
            "id": id.uuidString, "user_id": owner, "title": song.title, "duration_played_seconds": seconds,
            "played_at": ISO8601DateFormatter().string(from: time), "source": song.yt_id == nil ? "local" : "youtube"
        ]
        body["yt_id"] = song.yt_id
        body["artist"] = song.artist
        body["cover_url"] = song.cover_url
        body["duration_seconds"] = duration
        if UUID(uuidString: song.id) != nil { body["track_id"] = song.id }
        return body
    }
}

struct StreakCache: Codable {
    let owner: String
    var data: StreakData?
    var pending = [HistoryPlay]()
    var recent = [String: Date]()
    var playedSeconds = 0
    var daily: String?
    var welcome: Date?

    mutating func enqueue(_ play: HistoryPlay) -> Bool {
        recent = recent.filter { play.time.timeIntervalSince($0.value) <= 60 && $0.value <= play.time }
        guard recent[play.song.identity] == nil else { return false }
        recent[play.song.identity] = play.time
        pending.append(play)
        return true
    }
}

struct StreakStatus {
    enum Phase { case inactive, fulfilled, calm, danger, urgent, lastHour, paused, broken }
    let phase: Phase
    let days: Int
    let label: String
    let detail: String

    static func evaluate(_ snapshot: StreakSnapshot, offer: RepairOffer?, now: Date, calendar: Calendar) -> Self {
        let n = snapshot.current_streak
        let unit = n == 1 ? "día" : "días"
        if snapshot.last_played_date == calendar.streakDay(now), n > 0 {
            let text = n == snapshot.longest_streak && n >= 3 ? "¡Tu mejor racha!" : n == 1 ? "Primer día" : "Consecutivos"
            return .init(phase: .fulfilled, days: n, label: "¡Día cumplido!", detail: text)
        }
        if snapshot.last_played_date == calendar.streakDay(now, offset: -1), n > 0 {
            let hour = calendar.component(.hour, from: now)
            let seconds = Int(ceil(calendar.dateInterval(of: .day, for: now)?.end.timeIntervalSince(now) ?? 0))
            let remaining = "\(seconds / 3600) h \(seconds % 3600 / 60) min"
            switch hour {
            case ..<12: return .init(phase: .calm, days: n, label: "Mantén tu racha hoy", detail: "\(n) \(unit) acumulados")
            case ..<18: return .init(phase: .danger, days: n, label: "Te quedan \(remaining)", detail: "Racha de \(n) \(unit)")
            case ..<23: return .init(phase: .urgent, days: n, label: "¡Quedan \(remaining)!", detail: "Escucha algo hoy")
            default: return .init(phase: .lastHour, days: n, label: "Tu racha se apaga",
                                  detail: String(format: "%02d:%02d", seconds / 60, seconds % 60))
            }
        }
        if let offer, offer.available, let previous = offer.previous_streak {
            return .init(phase: .paused, days: previous, label: "Racha en pausa", detail: "Recupérala abajo")
        }
        if snapshot.longest_streak > 0 {
            return .init(phase: .broken, days: 0, label: "Racha interrumpida", detail: "Empieza de nuevo")
        }
        return .init(phase: .inactive, days: 0, label: "Empieza tu racha hoy", detail: "Escucha una canción")
    }
}

struct Celebration: Identifiable {
    enum Kind: Equatable {
        case daily(String), welcome, milestone, hours, replay
    }
    enum Variant { case daily, spark, bloom, fanfare, legend, hours }
    let id = UUID()
    let kind: Kind
    let value: Int
    var variant: Variant {
        if case .daily = kind { return .daily }
        if kind == .hours { return .hours }
        if value >= 365 { return .legend }
        if value >= 180 || value == 100 { return .fanfare }
        if value >= 50 { return .bloom }
        return .spark
    }
    var duration: Double? {
        switch variant {
        case .daily: 7
        case .spark: 4.5
        case .bloom: 5
        case .fanfare: 6.5
        case .legend: nil
        case .hours: 6
        }
    }
    static let days = [3, 7, 14, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300, 330, 365, 500, 730, 1000]
    static let hours = [1, 10, 50, 100, 500, 1000, 5000]
    static func events(previous: StreakData?, current: StreakData, now: Date, welcome: Bool,
                       lastWelcome: Date?, lastDaily: String?) -> [Self] {
        var result = [Self]()
        if let previous {
            result += current.awards.filter { !previous.awards.contains($0) }.sorted().map { Self(kind: .milestone, value: $0) }
            result += current.hours.filter { !previous.hours.contains($0) }.sorted().map { Self(kind: .hours, value: $0) }
        }
        let snapshot = current.snapshot
        let today = current.calendar.streakDay(now)
        if result.isEmpty, welcome, now.timeIntervalSince(lastWelcome ?? .distantPast) >= 86400,
           let best = current.awards.filter({ $0 != 365 }).max() {
            result.append(Self(kind: .welcome, value: best))
        }
        if snapshot.current_streak > 0, snapshot.last_played_date == today,
           snapshot.last_daily_celebrated_date != today, lastDaily != today {
            result.append(Self(kind: .daily(today), value: snapshot.current_streak))
        }
        return result
    }
}
