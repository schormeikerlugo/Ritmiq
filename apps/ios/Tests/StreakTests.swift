import XCTest
@testable import Ritmiq

final class StreakTests: XCTestCase {
    func testMeterIgnoresSeekPauseAndRepeatedTicks() {
        var meter = ListeningMeter()
        XCTAssertNil(meter.observe(position: 0, duration: 200, uptime: 0))
        XCTAssertNil(meter.observe(position: 12, duration: 200, uptime: 12))
        XCTAssertNil(meter.observe(position: 95, duration: 200, uptime: 13))
        meter.resetPosition()
        XCTAssertNil(meter.observe(position: 95, duration: 200, uptime: 50))
        XCTAssertNil(meter.observe(position: 112, duration: 200, uptime: 67))
        XCTAssertEqual(meter.observe(position: 113, duration: 200, uptime: 68), 30)
        XCTAssertNil(meter.observe(position: 150, duration: 200, uptime: 105))
        var short = ListeningMeter()
        XCTAssertNil(short.observe(position: 0, duration: 20, uptime: 0))
        XCTAssertEqual(short.observe(position: 6, duration: 20, uptime: 6), 6)
    }

    func testOfflineQueueRetainsIdAndDeduplicatesByVideo() throws {
        let now = Date()
        let song = Song(id: "yt:abc", title: "Luz", artist: "Sol", cover_url: nil, yt_id: "abc", duration_seconds: 180)
        let saved = Song(id: UUID().uuidString, title: "Luz", artist: "Sol", cover_url: nil, yt_id: "abc", duration_seconds: 180)
        var cache = StreakCache(owner: UUID().uuidString)
        let event = HistoryPlay(song, heard: 30, duration: 180, now: now)
        XCTAssertTrue(cache.enqueue(event))
        XCTAssertFalse(cache.enqueue(.init(saved, heard: 30, duration: 180, now: now.addingTimeInterval(60))))
        XCTAssertTrue(cache.enqueue(.init(saved, heard: 30, duration: 180, now: now.addingTimeInterval(61))))
        let copy = try JSONDecoder().decode(StreakCache.self, from: JSONEncoder().encode(cache))
        XCTAssertEqual(copy.pending.first?.id, event.id)
        XCTAssertNil(copy.pending[0].row(owner: copy.owner)["track_id"])
        XCTAssertEqual(copy.pending[1].row(owner: copy.owner)["track_id"] as? String, saved.id)
        XCTAssertEqual(copy.pending[0].row(owner: copy.owner)["user_id"] as? String, cache.owner)
    }

    func testConsecutiveLocalDaysIncludeDaylightSavingAndResetAfterGap() throws {
        let cal = Calendar.streak("America/New_York")
        let date = try XCTUnwrap(ISO8601DateFormatter().date(from: "2026-03-09T04:05:00Z"))
        XCTAssertEqual(cal.streakDay(date, offset: -1), "2026-03-08")
        let before = StreakSnapshot(current_streak: 6, longest_streak: 12, last_played_date: "2026-03-07")
        let updated = before.including([date, date, date.addingTimeInterval(-3600)], calendar: cal)
        XCTAssertEqual(updated.current_streak, 8)
        XCTAssertEqual(updated.longest_streak, 12)
        XCTAssertEqual(before.including([date], calendar: cal).current_streak, 1)
        XCTAssertEqual(Calendar.streak("America/Los_Angeles").streakDay(date), "2026-03-08")
    }

    func testLateOfflineUploadDoesNotGrantTodayOrShowDaily() {
        let now = Date()
        let calendar = Calendar.streak("America/Bogota")
        var data = StreakData(snapshot: StreakSnapshot(current_streak: 6, longest_streak: 8,
                              last_played_date: calendar.streakDay(now)), zone: calendar.timeZone.identifier)
        data.snapshot.verifyToday(playedToday: true, now: now, calendar: calendar)
        XCTAssertEqual(data.snapshot.last_played_date, calendar.streakDay(now))
        data.snapshot.verifyToday(playedToday: false, now: now, calendar: calendar)
        XCTAssertEqual(data.snapshot.last_played_date, calendar.streakDay(now, offset: -1))
        XCTAssertTrue(Celebration.events(previous: nil, current: data, now: now, welcome: true,
                                         lastWelcome: nil, lastDaily: nil).isEmpty)
        XCTAssertEqual(data.snapshot.including([now], calendar: calendar).current_streak, 7)
    }

    func testRiskPhasesAndRepair() throws {
        let cal = Calendar.streak("UTC")
        let date = try XCTUnwrap(ISO8601DateFormatter().date(from: "2026-12-23T00:00:00Z"))
        let snap = StreakSnapshot(current_streak: 8, longest_streak: 11, last_played_date: "2026-12-22")
        let phases = [0, 12, 18, 23, 24].map {
            StreakStatus.evaluate(snap, offer: nil, now: date.addingTimeInterval(Double($0 * 3600)), calendar: cal).phase
        }
        XCTAssertEqual(phases, [.calm, .danger, .urgent, .lastHour, .broken])
        let offer = try JSONDecoder().decode(RepairOffer.self, from: Data(#"{"available":true,"reason":"ok","cost":1,"previous_streak":8,"restored_streak":9,"remaining":5,"monthly_limit":5,"missed_days":["2026-12-23"],"deadline":"2026-12-25"}"#.utf8))
        XCTAssertEqual(StreakStatus.evaluate(snap, offer: offer, now: date.addingTimeInterval(86400), calendar: cal).phase, .paused)
        XCTAssertEqual(StreakStatus.evaluate(snap.including([date], calendar: cal), offer: offer, now: date, calendar: cal).phase, .fulfilled)
    }

    func testWelcomeCooldownDailyReceiptAndPriority() {
        let now = Date()
        let day = Calendar.streak("UTC").streakDay(now)
        var data = StreakData(snapshot: StreakSnapshot(current_streak: 8, longest_streak: 8, last_played_date: day),
                              awards: [3, 7], hours: [1])
        func events(_ old: StreakData? = nil, welcome: Date? = nil, daily: String? = nil) -> [Celebration] {
            Celebration.events(previous: old, current: data, now: now, welcome: true, lastWelcome: welcome, lastDaily: daily)
        }
        XCTAssertEqual(events().map(\.kind), [.welcome, .daily(day)])
        XCTAssertEqual(events().first?.value, 7)
        XCTAssertTrue(events(welcome: now.addingTimeInterval(-86399), daily: day).isEmpty)
        XCTAssertEqual(events(welcome: now.addingTimeInterval(-86400), daily: day).map(\.kind), [.welcome])
        XCTAssertEqual(events(StreakData(awards: [3])).map(\.kind), [.milestone, .hours, .daily(day)])
        data.snapshot.last_daily_celebrated_date = day
        data.awards = [365]
        XCTAssertTrue(events().isEmpty)
        XCTAssertNil(Celebration(kind: .milestone, value: 365).duration)
    }
}
