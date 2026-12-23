import AVFoundation
import Foundation

// A fragmented audio-only MP4 can report the full duration twice: in the
// empty initialization track and in the fragments. AVFoundation adds them.
// Leave the movie duration, segment index, byte ranges and AAC data intact.
enum DashDuration {
    static func correction(_ data: Data, size: UInt64) -> Int? {
        let b = [UInt8](data)
        func u32(_ i: Int) -> Int {
            Int(b[i]) << 24 | Int(b[i+1]) << 16 | Int(b[i+2]) << 8 | Int(b[i+3])
        }
        func tag(_ i: Int, _ name: String) -> Bool {
            i+4 <= b.count && b[i..<i+4].elementsEqual(name.utf8)
        }
        func child(_ name: String, in parent: Int, minimum: Int) -> Int? {
            let end = parent+u32(parent)
            guard end <= b.count else { return nil }
            var found: Int?
            var i = parent+8
            while i < end {
                guard i+8 <= end else { return nil }
                let n = u32(i)
                guard n >= 8, i+n <= end else { return nil }
                if tag(i+4, name) {
                    guard found == nil, n >= minimum else { return nil }
                    found = i
                }
                i += n
            }
            return found
        }
        guard b.count >= 32, tag(4, "ftyp"), tag(8, "dash") else { return nil }
        let movie = u32(0)
        guard movie >= 16, tag(movie+4, "moov"), u32(movie) >= 8,
              child("mvex", in: movie, minimum: 16) != nil,
              let track = child("trak", in: movie, minimum: 16),
              let media = child("mdia", in: track, minimum: 16),
              let handler = child("hdlr", in: media, minimum: 24), tag(handler+16, "soun"),
              let info = child("minf", in: media, minimum: 16),
              let table = child("stbl", in: info, minimum: 16),
              let times = child("stts", in: table, minimum: 16), u32(times+12) == 0,
              let header = child("mdhd", in: media, minimum: 32), b[header+8] == 0 else { return nil }
        let scale = u32(header+20), duration = u32(header+24)
        let index = movie+u32(movie)
        guard scale > 0, duration > 0, duration < 0xffff_ffff,
              index+32 <= b.count, tag(index+4, "sidx"), b[index+8] == 0,
              u32(index+16) == scale, u32(index+24) == 0 else { return nil }
        let entries = u32(index+28) & 0xffff
        var end = index+32+entries*12
        guard entries > 0, end+8 <= b.count, end == index+u32(index), tag(end+4, "moof") else { return nil }
        var total = 0
        for offset in stride(from: index+32, to: end, by: 12) {
            let length = u32(offset)
            guard length >= 8, length < 0x8000_0000 else { return nil }
            end += length
            total += u32(offset+4)
        }
        guard UInt64(end) == size, total == duration else { return nil }
        return header+24
    }

    static func offset(in url: URL) throws -> Int? {
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        let size = try file.seekToEnd()
        try file.seek(toOffset: 0)
        return correction(try file.read(upToCount: 16384) ?? Data(), size: size)
    }

    private static func clear(_ offset: Int, in url: URL) throws {
        let file = try FileHandle(forWritingTo: url)
        defer { try? file.close() }
        try file.seek(toOffset: UInt64(offset))
        try file.write(contentsOf: Data(repeating: 0, count: 4))
    }

    // Only use in place on uncommitted URLSession files.
    static func normalizeDownload(_ url: URL) throws {
        if let offset = try offset(in: url) { try clear(offset, in: url) }
    }

    static func repair(_ url: URL) throws -> Bool {
        guard let offset = try offset(in: url) else { return false }
        let fm = FileManager.default
        let copy = url.deletingLastPathComponent().appending(component: ".\(UUID().uuidString).repair")
        defer { try? fm.removeItem(at: copy) }
        try fm.copyItem(at: url, to: copy)
        try clear(offset, in: copy)
        let before = try AVAudioFile(forReading: url)
        let after = try AVAudioFile(forReading: copy)
        guard after.length > 0, before.length == after.length,
              before.fileFormat.sampleRate == after.fileFormat.sampleRate else { throw CocoaError(.fileReadCorruptFile) }
        // An atomic swap requires both names to exist, so a concurrent
        // deletion cannot resurrect the song.
        guard renamex_np(copy.path, url.path, UInt32(RENAME_SWAP)) == 0 else { throw CocoaError(.fileWriteUnknown) }
        return true
    }

    struct Report: Codable { var inspected = 0, repaired = 0, failed = 0 }
    static func migrate(_ folder: URL, files: [URL]) {
        let receipt = folder.appending(component: "dash-duration-v1.json")
        guard !files.isEmpty, !FileManager.default.fileExists(atPath: receipt.path) else { return }
        var report = Report()
        for url in files where url.pathExtension == "m4a" {
            if Task.isCancelled { return }
            autoreleasepool {
                report.inspected += 1
                do { if try repair(url) { report.repaired += 1 } }
                catch { if FileManager.default.fileExists(atPath: url.path) { report.failed += 1 } }
            }
        }
        if report.failed == 0 {
            try? JSONEncoder().encode(report).write(to: receipt, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
    }

    // For an uncorrected stream, only suppress a near-exact duplicate
    // timeline. Other edits and longer live versions keep their own time.
    static func effective(_ measured: Double, catalog: Double?) -> Double {
        guard let catalog, catalog.isFinite, catalog > 0 else { return measured }
        guard measured.isFinite, measured > 0 else { return catalog }
        return abs(measured / 2 - catalog) <= min(1.5, catalog * 0.05) ? measured / 2 : measured
    }
}
