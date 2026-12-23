import AVFoundation
import Network
import XCTest
@testable import Ritmiq

final class PlayerExperienceTests: XCTestCase {
    func testTransferNeverRevertsDuringValidation() {
        let transfer = DownloadTransfer()
        XCTAssertEqual(transfer.phase, .queued)
        transfer.advance(.transferring(nil))
        XCTAssertEqual(transfer.phase.label, "Descargando")
        transfer.advance(.transferring(0.65))
        transfer.advance(.transferring(0.6))
        XCTAssertEqual(transfer.phase.label, "Descargando · 65 %")
        transfer.advance(.verifying)
        transfer.advance(.transferring(1))
        XCTAssertEqual(transfer.phase, .verifying)
        XCTAssertNotEqual(transfer.phase, .ready)
    }

    func testSwipeIgnoresVerticalAndUnfinishedGestures() {
        func swipe(_ x: CGFloat, _ y: CGFloat, _ projected: CGFloat) -> Bool? {
            CoverSwipe.back(translation: .init(width: x, height: y),
                            predicted: .init(width: projected, height: y), width: 300)
        }
        XCTAssertNil(swipe(10, 2, 190))
        XCTAssertNil(swipe(120, 140, 250))
        XCTAssertNil(swipe(-52, 0, 180))
        XCTAssertEqual(swipe(-52, 0, -180), false)
        XCTAssertEqual(swipe(95, 4, 105), true)
    }

    func testLyricsUseOrderedTimestampsAndSupportSeekingBackwards() {
        let lyrics = Lyrics(synced: "[ar:Test]\n[00:12.5][00:02.5]Coro\n[00:07]Verso\n[00:65]Error",
                            plain: nil, duration: 16, instrumental: nil)
        let lines = lyrics.lines(for: Library.demo.songs[0])
        XCTAssertEqual(lines.map(\.text), ["Coro", "Verso", "Coro"])
        XCTAssertNil(Lyrics.active(in: lines, at: 2.49))
        XCTAssertEqual(Lyrics.active(in: lines, at: 12.5), 2)
        XCTAssertEqual(Lyrics.active(in: lines, at: 8), 1)
        XCTAssertEqual(Lyrics.active(in: lines, at: 2.5), 0)
    }

    #if targetEnvironment(simulator)
    @MainActor func testDownloadBatchOverLoopback() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".m4a")
        defer { try? FileManager.default.removeItem(at: url) }
        try makeTone(url)
        let server = try AudioFixture(data: Data(contentsOf: url))
        defer { server.listener.cancel() }
        let ready = expectation(description: "download server")
        server.start { ready.fulfill() }
        await fulfillment(of: [ready], timeout: 5)
        let port = try XCTUnwrap(server.listener.port)
        let owner = UUID().uuidString
        let client = Client(testSession: URLSession(configuration: .ephemeral), owner: owner)
        let endpoint = MusicEndpoint(url: URL(string: "http://127.0.0.1:\(port.rawValue)")!, token: "loopback")
        let original = UserDefaults.standard.object(forKey: "ritmiq.wifiOnly")
        defer { UserDefaults.standard.set(original, forKey: "ritmiq.wifiOnly") }
        UserDefaults.standard.set(true, forKey: "ritmiq.wifiOnly")
        client.routes.configure(server: endpoint, link: nil)
        client.routes.select(.remote)
        client.routes.networkChanged(wifi: false, cellular: true, connected: true)
        let downloads = Downloads.shared
        downloads.activate(owner, client: client)
        defer {
            downloads.activate("demo")
            try? FileManager.default.removeItem(at: LocalMusic.folder(owner))
        }
        let songs = (0..<12).map { Song(id: "id\($0)", title: "Test", artist: nil, cover_url: nil,
                                        yt_id: "video\($0)", duration_seconds: 4) }
        downloads.start(songs + songs, client: client)
        downloads.togglePause()
        downloads.prioritize(songs[6])
        downloads.cancel(songs[3])
        XCTAssertEqual(downloads.transfers.count, 11)
        XCTAssertEqual(downloads.phase(songs[0]), .paused)
        downloads.togglePause()
        for _ in 0..<50 where downloads.status.isEmpty { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(downloads.status, "Esperando Wi-Fi")
        XCTAssertTrue(downloads.files.isEmpty)
        client.routes.networkChanged(wifi: true, cellular: false, connected: true)
        for _ in 0..<200 where !downloads.transfers.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(downloads.transfers.isEmpty)
        XCTAssertTrue(downloads.failed.isEmpty)
        XCTAssertEqual(downloads.files.count, 11)
        XCTAssertFalse(downloads.contains(songs[3]))
        XCTAssertEqual(downloads.batch.saved, 11)
        XCTAssertGreaterThan(downloads.rate.bytesPerSecond, 0)
        XCTAssertEqual(downloads.files["video6"], Int64(server.data.count))
    }

    @MainActor func testEqualizerChangesDecodedAudioWithoutVisibleArtwork() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".m4a")
        defer { try? FileManager.default.removeItem(at: url) }
        try makeTone(url)
        let server = try AudioFixture(data: Data(contentsOf: url))
        defer { server.listener.cancel() }
        let ready = expectation(description: "progressive")
        server.start { ready.fulfill() }
        await fulfillment(of: [ready], timeout: 5)
        let port = try XCTUnwrap(server.listener.port)
        for source in [url, URL(string: "http://127.0.0.1:\(port.rawValue)/stream/test.m4a")!] {
            let baseline = try await verifyLevels(source)
            let item = AVPlayerItem(url: source)
            let pulse = AudioPulse()
            pulse.configure(SoundSettings(enabled: true, gains: [-12,-12,-12,-12,-12,-12]))
            pulse.replace(item)
            for _ in 0..<60 where item.audioMix == nil { try await Task.sleep(for: .milliseconds(50)) }
            XCTAssertNotNil(item.audioMix)
            pulse.setEnabled(true)
            let player = AVPlayer(playerItem: item)
            defer { player.pause(); pulse.replace(nil) }
            player.play()
            var peak = 0.0
            for _ in 0..<180 {
                try await Task.sleep(for: .milliseconds(25))
                let seconds = player.currentTime().seconds
                if seconds > 3 { break }
                if seconds > 2.2 { peak = max(peak, pulse.frame(at: seconds).band(11)) }
            }
            XCTAssertNil(item.error)
            // Undo the logarithmic display compression before comparing amplitudes.
            let attenuation = 20 * log10(expm1(peak / 0.28) / expm1(baseline / 0.28))
            XCTAssertTrue((-14 ... -7).contains(attenuation), "Cambio de nivel: \(attenuation) dB")
            pulse.setEnabled(false)
            XCTAssertNotNil(item.audioMix)
        }
    }

    @MainActor func testQueueTransitionsAndSleep() async throws {
        let player = Player()
        let original = player.sound
        defer { player.clear(); player.sound = original }
        let songs = Library.demo.songs
        for fade in [0.0, 1.0] {
            player.sound = SoundSettings(normalize: true, fade: fade)
            player.start(songs, at: 0)
            for _ in 0..<50 where player.lyricPosition < 0.1 { try await Task.sleep(for: .milliseconds(50)) }
            XCTAssertGreaterThan(player.duration, 2)
            player.seek(player.duration - 1.8)
            for _ in 0..<80 where player.queue.index == 0 { try await Task.sleep(for: .milliseconds(50)) }
            XCTAssertEqual(player.queue.index, 1)
            XCTAssertTrue(player.playing)
            try await Task.sleep(for: .milliseconds(1100))
            XCTAssertGreaterThan(player.lyricPosition, 0.2)
            XCTAssertEqual(player.queue.index, 1)
            player.step()
            XCTAssertEqual(player.queue.index, 2)
            player.pause()
            XCTAssertFalse(player.playing)
        }
        player.play()
        player.setSleepTimer(1)
        try await Task.sleep(for: .milliseconds(1300))
        XCTAssertFalse(player.playing)
        XCTAssertNil(player.sleepUntil)
        player.setSleepTimer(60)
        player.enteringJam()
        XCTAssertNil(player.sleepUntil)
    }

    @MainActor func testDecodedBassLocalAndProgressiveHTTP() async throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".m4a")
        defer { try? FileManager.default.removeItem(at: url) }
        try makeTone(url)
        try await verifyLevels(url)
        let server = try AudioFixture(data: Data(contentsOf: url))
        defer { server.listener.cancel() }
        let ready = expectation(description: "localhost")
        server.start { ready.fulfill() }
        await fulfillment(of: [ready], timeout: 5)
        let port = try XCTUnwrap(server.listener.port)
        try await verifyLevels(URL(string: "http://127.0.0.1:\(port.rawValue)/stream/demo.m4a")!)
    }

    private func makeTone(_ url: URL) throws {
        let file = try AVAudioFile(forWriting: url, settings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44100, AVNumberOfChannelsKey: 2
        ])
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 44100 * 4))
        buffer.frameLength = buffer.frameCapacity
        for i in 0..<Int(buffer.frameLength) {
            let t = Double(i) / 44100
            let sample: Float = t < 1 || t > 3 ? 0 : Float(0.2 * sin(2 * .pi * (t < 2 ? 86 : 2400) * t))
            buffer.floatChannelData?[0][i] = sample
            buffer.floatChannelData?[1][i] = sample
        }
        try file.write(from: buffer)
    }

    @discardableResult @MainActor private func verifyLevels(_ url: URL) async throws -> Double {
        let item = AVPlayerItem(url: url)
        let pulse = AudioPulse()
        pulse.replace(item)
        let player = AVPlayer(playerItem: item)
        player.play()
        defer { player.pause(); pulse.replace(nil) }
        var bass = 0.0, high = 0.0, silence = 0.0
        var frames = 0
        var enabled = false
        for _ in 0..<300 {
            try await Task.sleep(for: .milliseconds(25))
            let seconds = player.currentTime().seconds
            if !enabled && seconds > 0.25 {
                pulse.setEnabled(true)
                enabled = true
            }
            if seconds > 3.75 || item.status == .failed { break }
            let frame = pulse.frame(at: seconds)
            guard frame.raw.valid else { continue }
            frames += 1
            if (1..<1.55).contains(seconds) { bass = max(bass, frame.beat) }
            if (2.45..<2.9).contains(seconds) { high = max(high, frame.band(11)) }
            if (3.5..<3.75).contains(seconds) { silence = max(silence, frame.beat) }
        }
        let source = url.isFileURL ? "local" : "HTTP"
        print("Audio \(source): \(frames) frames, bass \(bass), high \(high), silence \(silence)")
        XCTAssertNil(item.error)
        XCTAssertGreaterThan(frames, 30, source)
        XCTAssertGreaterThan(bass, 0.5, source)
        XCTAssertGreaterThan(high, 0.3, source)
        XCTAssertLessThan(silence, 0.1, source)
        pulse.setEnabled(false)
        XCTAssertFalse(pulse.frame(at: player.currentTime().seconds).raw.valid)
        return high
    }
    #endif
}

#if targetEnvironment(simulator)
private final class AudioFixture {
    let listener: NWListener
    let data: Data
    init(data: Data) throws {
        self.data = data
        let params = NWParameters.tcp
        params.requiredInterfaceType = .loopback
        listener = try NWListener(using: params)
    }

    func start(ready: @escaping () -> Void) {
        let queue = DispatchQueue(label: "org.ritmiq.test.audio")
        listener.stateUpdateHandler = { if case .ready = $0 { ready() } }
        listener.newConnectionHandler = { [data] client in
            client.start(queue: queue)
            client.receive(minimumIncompleteLength: 1, maximumLength: 8192) { request, _, _, _ in
                guard let request else { client.cancel(); return }
                let text = String(decoding: request, as: UTF8.self).lowercased()
                if text.hasPrefix("get /shared-cache/check") {
                    let json = Data(#"{"cached":["video6","video7","video8","video9","video10","video11"]}"#.utf8)
                    let header = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: \(json.count)\r\nConnection: close\r\n\r\n"
                    client.send(content: Data(header.utf8) + json, completion: .contentProcessed { _ in client.cancel() })
                    return
                }
                let range = text.components(separatedBy: "range: bytes=").dropFirst().first?
                    .prefix(while: { $0.isNumber || $0 == "-" }).split(separator: "-").compactMap { Int($0) }
                let first = range?.first ?? 0
                let last = min(data.count - 1, range?.dropFirst().first ?? data.count - 1)
                guard first <= last else { client.cancel(); return }
                let status = range == nil ? "200 OK" : "206 Partial Content"
                var headers = "HTTP/1.1 \(status)\r\nContent-Type: audio/mp4\r\nAccept-Ranges: bytes\r\n"
                if range != nil { headers += "Content-Range: bytes \(first)-\(last)/\(data.count)\r\n" }
                headers += "Content-Length: \(last-first+1)\r\nConnection: close\r\n\r\n"
                var response = Data(headers.utf8)
                if !text.hasPrefix("head ") { response.append(data[first...last]) }
                client.send(content: response, completion: .contentProcessed { _ in client.cancel() })
            }
        }
        listener.start(queue: queue)
    }
}
#endif
