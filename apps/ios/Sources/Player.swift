import Foundation

// Measure advancement of the audio, not the position reached by a seek.
struct ListeningMeter {
    private var last: (position: Double, uptime: Double)?
    private var elapsed = 0.0
    private var recorded = false

    mutating func resetPosition() { last = nil }
    mutating func observe(position: Double, duration: Double, uptime: Double) -> Double? {
        guard !recorded, position.isFinite, position >= 0 else { return nil }
        defer { last = (position, uptime) }
        guard let last else { return nil }
        let delta = position - last.position
        let interval = uptime - last.uptime
        guard delta > 0, interval > 0, delta <= interval + 0.3 else { return nil }
        elapsed += delta
        guard elapsed >= (duration > 0 ? min(30, duration * 0.3) : 30) else { return nil }
        recorded = true
        return elapsed
    }
}

struct PlaybackQueue {
    private(set) var songs: [Song] = []
    private var state = RQQueue()
    var index: Int { Int(state.index) }
    var current: Song? { songs.indices.contains(index) ? songs[index] : nil }
    var shuffled: Bool { state.shuffle != 0 }
    var mode: Int { Int(state.repeat_mode) }
    var seconds: Double { Double(state.position_ms) / 1000 }

    struct Snapshot: Codable {
        let ids: [String]
        let index: Int
        let seconds: Double
        let mode: Int
        let shuffled: Bool
    }

    var snapshot: Snapshot {
        Snapshot(ids: songs.map(\.id), index: index, seconds: seconds, mode: mode, shuffled: shuffled)
    }

    mutating func replace(_ list: [Song], at offset: Int) {
        songs = list
        state.count = UInt32(clamping: list.count)
        state.index = UInt32(clamping: offset)
        state.position_ms = 0
        state = rq_restore(state)
    }

    mutating func reconcile(_ library: Library) {
        songs = songs.map { library.saved($0) ?? $0 }
    }

    mutating func restore(_ saved: Snapshot, from library: Library) {
        guard saved.ids.indices.contains(saved.index),
              library.lookup[saved.ids[saved.index]] != nil else { return }
        let prefix = saved.ids.prefix(saved.index).compactMap { library.lookup[$0] }
        replace(saved.ids.compactMap { library.lookup[$0] }, at: prefix.count)
        state.shuffle = saved.shuffled ? 1 : 0
        state.repeat_mode = UInt32(clamping: saved.mode)
        state = rq_restore(state)
        update(saved.seconds)
    }

    mutating func update(_ seconds: Double) {
        guard seconds.isFinite else { return }
        state.position_ms = UInt64(min(max(seconds, 0), 86_400_000) * 1000)
    }
    mutating func toggleShuffle() { state.shuffle ^= 1 }
    mutating func enqueue(_ song: Song, next: Bool) {
        songs.insert(song, at: next ? min(index + 1, songs.count) : songs.count)
        state.count = UInt32(clamping: songs.count)
    }
    mutating func cycleRepeat() { state.repeat_mode = (state.repeat_mode + 1) % 3 }
    mutating func advance(back: Bool) -> Bool {
        let next = back ? rq_previous(state) : rq_next(state, UInt32.random(in: .min ... .max))
        state.position_ms = 0
        guard next < state.count else { return false }
        state.index = next
        return true
    }
}

#if os(iOS)
import AVFoundation
import MediaPlayer
import SwiftUI

@MainActor
final class PlaybackProgress: ObservableObject {
    @Published var seconds: Double = 0
}

@MainActor
final class Player: ObservableObject {
    let client = Client()
    private var audio = AVQueuePlayer()
    private var replayLoader: ReplayLoader?
    private var pulse = AudioPulse()
    private var outgoing: AVPlayer?
    private var fadeTask: Task<Void, Never>?
    private var upcoming: (item: AVPlayerItem, queue: PlaybackQueue, pulse: AudioPulse)?
    private var sleepTask: Task<Void, Never>?
    private var retried = false
    @Published private(set) var sleepUntil: Date?
    @Published var sound = SoundSettings.read() {
        didSet {
            UserDefaults.standard.set(try? JSONEncoder().encode(sound), forKey: SoundSettings.key)
            pulse.configure(sound)
            upcoming?.pulse.configure(sound)
            if sound.fade != oldValue.fade || sound.seamless != oldValue.seamless {
                resetTransition()
                if sound.fade != oldValue.fade { attachClock() }
            }
        }
    }
    private var currentURL: URL? { (audio.currentItem?.asset as? AVURLAsset)?.url }
    var sourceLabel: String {
        if controllingTV { return "TV" }
        guard let url = currentURL else { return "Sin pista" }
        if url.isFileURL { return "iPhone" }
        if url.host == MusicEndpoint.home.url.host && url.port == MusicEndpoint.home.url.port { return "Red local" }
        if let local = client.routes.link?.url, local.host == url.host, local.port == url.port { return "Mi ordenador" }
        return "Servidor 24/7"
    }
    func setSleepTimer(_ seconds: Int?) {
        sleepTask?.cancel()
        sleepTask = nil
        sleepUntil = nil
        guard let seconds, seconds > 0, jam?.room == nil, !controllingTV else { return }
        sleepUntil = Date().addingTimeInterval(Double(seconds))
        sleepTask = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(seconds)) } catch { return }
            guard let self else { return }
            self.sleepUntil = nil
            if self.jam?.room == nil && !self.controllingTV { self.pauseLocal() }
        }
    }
    func enteringJam() {
        resetTransition()
        setSleepTimer(nil)
    }
    private func resetTransition() {
        fadeTask?.cancel()
        fadeTask = nil
        outgoing?.pause()
        outgoing = nil
        audio.volume = 1
        promoteIfNeeded()
        if let upcoming { audio.remove(upcoming.item); self.upcoming = nil }
        audio.actionAtItemEnd = .pause
    }
    private func promoteIfNeeded() {
        guard let next = upcoming, audio.currentItem === next.item else { return }
        upcoming = nil
        audio.actionAtItemEnd = .pause
        status = nil
        queue = next.queue
        pulse = next.pulse
        setAnalysis(wantsAnalysis)
        meter = ListeningMeter()
        progress.seconds = 0
        duration = queue.current?.duration_seconds ?? 0
        updateArtwork(queue.current)
        observeItem(next.item)
        persist()
        publish()
        if next.item.status == .failed { fail() }
    }
    private func transition(remaining: Double) {
        guard jam?.room == nil, personalQueue == nil, !controllingTV, upcoming == nil, outgoing == nil,
              currentURL?.isFileURL == true, remaining > 0, remaining <= max(5, sound.fade),
              sound.fade > 0 || sound.seamless,
              !queue.shuffled || queue.songs.allSatisfy({ $0.demoFile != nil || Downloads.shared.contains($0) }) else { return }
        let fade = min(sound.fade, duration / 2)
        guard fade == 0 || remaining <= fade else { return }
        var next = queue
        guard next.advance(back: false), let song = next.current, let url = client.source(song), url.isFileURL else { return }
        if fade > 0 {
            queue = next
            load()
        } else {
            let item = AVPlayerItem(url: url)
            guard audio.canInsert(item, after: audio.currentItem) else { return }
            let analysis = AudioPulse()
            analysis.configure(sound)
            analysis.replace(item)
            upcoming = (item, next, analysis)
            audio.insert(item, after: audio.currentItem)
            audio.actionAtItemEnd = .advance
        }
    }
    private func crossfade(seconds: Double) {
        guard let outgoing else { return }
        fadeTask = Task { [weak self] in
            let start = ProcessInfo.processInfo.systemUptime
            while !Task.isCancelled {
                guard let self, self.outgoing === outgoing else { return }
                let fraction = min(1, (ProcessInfo.processInfo.systemUptime - start) / seconds)
                self.audio.volume = Float(fraction)
                outgoing.volume = Float(1 - fraction)
                if fraction >= 1 {
                    outgoing.pause()
                    self.outgoing = nil
                    self.fadeTask = nil
                    return
                }
                do { try await Task.sleep(for: .milliseconds(25)) } catch { return }
            }
        }
    }
    private var wantsAnalysis = false
    func setAnalysis(_ active: Bool) {
        wantsAnalysis = active
        pulse.setEnabled(active && playing && !buffering && !controllingTV)
    }
    func pulseFrame() -> PulseFrame {
        guard wantsAnalysis, playing, !buffering, !controllingTV else { return .silent }
        return pulse.frame(at: lyricPosition)
    }

    private func replaceAudio(_ item: AVPlayerItem?) {
        if item == nil { replayLoader?.cancel(); replayLoader = nil }
        pulse.replace(item)
        audio.replaceCurrentItem(with: item)
    }
    private let session = AVAudioSession.sharedInstance()
    private var observations: [NSObjectProtocol] = []
    private var status: NSKeyValueObservation?
    private var clock: Any?
    private var resumeAfterInterruption = false
    private var savedAt = 0
    private var storageKey: String?
    private var meter = ListeningMeter()
    weak var streaks: StreakStore?
    weak var jam: JamStore?
    private var personalQueue: PlaybackQueue?
    @Published private(set) var controllingTV = false
    private var remoteClock: Task<Void, Never>?
    private var artworkTask: Task<Void, Never>?
    private var nowArtwork: MPMediaItemArtwork?
    // Only the two progress controls subscribe to the periodic clock.
    let progress = PlaybackProgress()
    private(set) var queue = PlaybackQueue()
    @Published private(set) var playing = false
    @Published private(set) var buffering = false
    @Published private(set) var duration: Double = 0
    @Published var problem: String?

    init() {
        observeAudio()
        installCommands()
        pulse.configure(sound)
        attachClock()
    }
    private func attachClock() {
        if let clock { audio.removeTimeObserver(clock) }
        audio.actionAtItemEnd = .pause
        let interval = sound.fade > 0 ? 0.2 : 0.5
        clock = audio.addPeriodicTimeObserver(forInterval: CMTime(seconds: interval, preferredTimescale: 600),
                                               queue: .main) { [weak self] _ in
            Task { @MainActor in self?.tick() }
        }
    }

    func restore(_ library: Library, owner: String) {
        storageKey = "ritmiq.ios.queue.v1.\(owner)"
        guard let key = storageKey, let data = UserDefaults.standard.data(forKey: key),
              let saved = try? JSONDecoder().decode(PlaybackQueue.Snapshot.self, from: data) else { return }
        queue.restore(saved, from: library)
        progress.seconds = queue.seconds
        duration = queue.current?.duration_seconds ?? 0
    }

    func persist() {
        guard personalQueue == nil, let key = storageKey, queue.current != nil else { return }
        UserDefaults.standard.set(try? JSONEncoder().encode(queue.snapshot), forKey: key)
        savedAt = Int(queue.seconds)
    }

    func clear() {
        setSleepTimer(nil)
        if controllingTV { endFollowing() }
        jam = nil
        personalQueue = nil
        streaks?.stop()
        streaks = nil
        artworkTask?.cancel()
        nowArtwork = nil
        pause()
        status = nil
        replaceAudio(nil)
        queue = PlaybackQueue()
        progress.seconds = 0
        storageKey = nil
        problem = nil
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        try? session.setActive(false, options: .notifyOthersOnDeactivation)
    }

    func start(_ songs: [Song], at index: Int) {
        guard songs.indices.contains(index) else { return }
        if jam?.remote == true {
            jam?.control("play-now", song: songs[index])
            return
        }
        if jam?.following == true {
            jam?.presented = true
            return
        }
        resetTransition()
        queue.replace(songs, at: index)
        load()
    }

    func beginFollowing() {
        enteringJam()
        pause()
        if personalQueue == nil { personalQueue = queue }
        status = nil
        replaceAudio(nil)
        queue = PlaybackQueue()
        progress.seconds = 0
        artworkTask?.cancel()
        nowArtwork = nil
        problem = nil
        duration = 0
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    }

    // A synchronized guest already has the right AVPlayerItem. Keep it running.
    // A former remote becomes a speaker only after the user presses play.
    func becomeJamHost() {
        guard controllingTV else { return }
        remoteClock?.cancel()
        remoteClock = nil
        controllingTV = false
        pauseLocal()
    }

    func followAfterTransfer() {
        if personalQueue == nil { personalQueue = queue }
        if let current = queue.current {
            let position = queue.seconds
            objectWillChange.send()
            queue.replace([current], at: 0)
            queue.update(position)
            publish()
        }
    }

    // The TV owns the audio. Reuse the visible queue and system controls without
    // installing an AVPlayerItem, persisting TV tracks or counting local listens.
    func beginRemote(_ room: JamRoom) {
        beginFollowing()
        controllingTV = true
        do {
            try session.setCategory(.playback, mode: .default)
            try session.setActive(true)
        } catch { jam?.warning = "iOS no ha podido activar los controles multimedia." }
        mirror(room)
    }

    func updateRemoteClock(visible: Bool) {
        guard controllingTV, playing, visible else {
            remoteClock?.cancel()
            remoteClock = nil
            return
        }
        guard remoteClock == nil else { return }
        remoteClock = Task { [weak self] in
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                guard let self, controllingTV else { return }
                guard playing, UIApplication.shared.applicationState == .active else { continue }
                let next = progress.seconds + 1
                queue.update(duration > 0 ? min(duration, next) : next)
                progress.seconds = queue.seconds
            }
        }
    }

    func mirror(_ room: JamRoom) {
        guard controllingTV else { return }
        let song = room.current_track?.song
        if queue.current != song {
            objectWillChange.send()
            queue.replace(song.map { [$0] } ?? [], at: 0)
            updateArtwork(song)
            duration = song?.duration_seconds ?? 0
        }
        let position = max(0, room.position_seconds)
        queue.update(duration > 0 ? min(duration, position) : position)
        progress.seconds = queue.seconds
        let active = song != nil && room.is_playing
        if playing != active { playing = active }
        updateRemoteClock(visible: UIApplication.shared.applicationState == .active)
        if song == nil { MPNowPlayingInfoCenter.default().nowPlayingInfo = nil }
        else { publish() }
    }

    func prepareGuest(_ song: Song, position: Double) {
        guard personalQueue != nil else { return }
        queue.replace([song], at: 0)
        queue.update(position)
        load(prepareOnly: true)
    }

    func endFollowing() {
        guard let personalQueue else { return }
        remoteClock?.cancel()
        remoteClock = nil
        if controllingTV {
            controllingTV = false
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
        }
        pauseLocal()
        artworkTask?.cancel()
        nowArtwork = nil
        status = nil
        replaceAudio(nil)
        queue = personalQueue
        self.personalQueue = nil
        progress.seconds = queue.seconds
        duration = queue.current?.duration_seconds ?? 0
        problem = nil
        updateArtwork(queue.current)
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        publish()
    }

    func shuffle() { guard !controllingTV else { return }; resetTransition(); objectWillChange.send(); queue.toggleShuffle(); persist() }
    func enqueue(_ song: Song, next: Bool) {
        if controllingTV { jam?.suggest(song); return }
        if queue.current == nil { start([song], at: 0); return }
        objectWillChange.send()
        resetTransition()
        queue.enqueue(song, next: next)
        persist()
    }
    func select(_ index: Int) { start(queue.songs, at: index) }
    func append(_ songs: [Song]) {
        if controllingTV { jam?.presented = true; return }
        if queue.current == nil { start(songs, at: 0); return }
        objectWillChange.send()
        resetTransition()
        for song in songs { queue.enqueue(song, next: false) }
        persist()
    }
    func repeatMode() { guard !controllingTV else { return }; resetTransition(); objectWillChange.send(); queue.cycleRepeat(); persist() }
    func step(back: Bool = false) {
        if jam?.following == true { pause(); return }
        if jam?.remote == true { jam?.control(back ? "prev" : "next"); return }
        resetTransition()
        if queue.advance(back: back) { load() }
        else {
            pause()
            status = nil
            replaceAudio(nil)
            seek(0)
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
        }
    }

    // A swipe explicitly requests the previous track even after the first
    // three seconds. The transport and lock-screen buttons keep restart.
    @discardableResult func swipeTrack(back: Bool) -> Bool {
        guard jam?.following != true, queue.current != nil else { return false }
        if jam?.remote == true {
            jam?.control(back ? "prev" : "next")
        } else if back {
            guard queue.index > 0 || queue.mode == 1 else { return false }
            select(queue.index > 0 ? queue.index - 1 : queue.songs.count - 1)
        } else {
            guard queue.index + 1 < queue.songs.count || queue.mode != 0 || queue.shuffled else { return false }
            step()
        }
        return true
    }

    var lyricPosition: Double {
        guard !controllingTV, let seconds = audio.currentItem?.currentTime().seconds, seconds.isFinite else {
            return progress.seconds
        }
        return seconds
    }

    func reconcileMetadata(_ library: Library) {
        // A TV or synced Jam owns its metadata; update the parked personal queue only.
        if personalQueue != nil { personalQueue?.reconcile(library); return }
        let old = queue.current
        objectWillChange.send()
        queue.reconcile(library)
        upcoming?.queue.reconcile(library)
        if queue.current != old {
            updateArtwork(queue.current)
            publish()
        }
    }

    private func updateArtwork(_ song: Song?) {
        artworkTask?.cancel()
        nowArtwork = nil
        guard let song else { return }
        artworkTask = Task { [weak self] in
            guard let image = await Artwork.shared.image(song.artwork, pixels: 1080),
                  !Task.isCancelled, let self, self.queue.current?.id == song.id else { return }
            self.nowArtwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
            self.publish()
        }
    }

    private func load(prepareOnly: Bool = false, retry: Bool = false) {
        retried = retry
        resetTransition()
        let url = queue.current.flatMap { client.source($0) }
        let remaining = duration - lyricPosition
        let fade = min(sound.fade, remaining, (queue.current?.duration_seconds ?? 16)/2)
        let mix = playing && !prepareOnly && !retry && jam?.room == nil && personalQueue == nil &&
            currentURL?.isFileURL == true && url?.isFileURL == true && remaining.isFinite && fade > 0.08
        meter = ListeningMeter()
        updateArtwork(queue.current)
        progress.seconds = queue.seconds
        status = nil
        if mix {
            if let clock { audio.removeTimeObserver(clock) }
            clock = nil
            outgoing = audio
            audio = AVQueuePlayer()
            attachClock()
            audio.volume = 0
        } else { audio.pause() }
        playing = false
        buffering = false
        replaceAudio(nil)
        problem = nil
        guard let song = queue.current, let url else { fail(); return }
        duration = song.duration_seconds ?? 0
        if !retry, jam?.room == nil, let owner = client.owner {
            replayLoader = ReplayLoader(url: url, owner: owner, song: song)
        }
        let item = replayLoader?.item() ?? AVPlayerItem(url: url)
        observeItem(item)
        replaceAudio(item)
        if queue.seconds > 0 { audio.seek(to: CMTime(seconds: queue.seconds, preferredTimescale: 600)) }
        persist()
        if !prepareOnly && jam?.coordinate(song) != true { play() }
        if mix { crossfade(seconds: fade) }
    }
    private func observeItem(_ item: AVPlayerItem) {
        status = item.observe(\.status, options: [.new]) { [weak self] observed, _ in
            Task { @MainActor in
                guard let self, self.audio.currentItem === observed else { return }
                if observed.status == .failed { self.streamFailed() }
                if observed.status == .readyToPlay { self.tick(); self.publish(); self.jam?.ready() }
            }
        }
    }
    private func streamFailed() {
        if !retried, replayLoader != nil { load(retry: true); return }
        if !retried, playing, jam?.room == nil, let url = currentURL, !url.isFileURL,
           client.routes.connected, client.routes.retryAfterFailure(url) {
            load(retry: true)
        } else { fail() }
    }

    func play(coordinated: Bool = false) {
        if jam?.remote == true { jam?.control("play"); return }
        if !coordinated, jam?.hosting == true, jam?.round != nil { jam?.startIfReady(force: true); return }
        guard queue.current != nil else { return }
        if audio.currentItem == nil || problem != nil { load(); return }
        if !coordinated, let current = queue.current, jam?.prepareResume(current, position: queue.seconds) == true {
            if audio.currentItem?.status == .readyToPlay { jam?.ready() }
            return
        }
        do {
            try session.setCategory(.playback, mode: .default)
            try session.setActive(true)
            playing = true
            audio.play()
            publish()
            if !coordinated { jam?.didControl("play") }
        } catch { fail() }
    }

    func pause() {
        if controllingTV { jam?.control("pause"); return }
        pauseLocal()
        jam?.didControl("pause")
    }
    private func pauseLocal() {
        resetTransition()
        meter.resetPosition()
        resumeAfterInterruption = false
        audio.pause()
        playing = false
        buffering = false
        persist()
        publish()
    }
    func toggle() { if playing { pause() } else { play() } }

    func seek(_ seconds: Double) {
        guard seconds.isFinite else { return }
        if controllingTV {
            jam?.control("seek", seconds: max(0, duration > 0 ? min(seconds, duration) : seconds))
            return
        }
        resetTransition()
        meter.resetPosition()
        queue.update(duration > 0 ? min(seconds, duration) : seconds)
        progress.seconds = queue.seconds
        audio.seek(to: CMTime(seconds: queue.seconds, preferredTimescale: 600))
        persist()
        publish()
        jam?.didControl("seek", seconds: queue.seconds)
    }
    private func fail() {
        pause()
        problem = "La pista no se pudo reproducir. Comprueba la conexión o el acceso al servidor."
    }
    private func tick() {
        promoteIfNeeded()
        guard let item = audio.currentItem else { return }
        let measured = item.duration.seconds
        let length = DashDuration.effective(measured, catalog: queue.current?.duration_seconds)
        if measured.isFinite, measured > length, length > 0, !item.forwardPlaybackEndTime.isValid {
            item.forwardPlaybackEndTime = CMTime(seconds: length, preferredTimescale: 44100)
        }
        if length.isFinite && length > 0 && duration != length { duration = length }
        let waiting = playing && audio.timeControlStatus == .waitingToPlayAtSpecifiedRate
        if waiting != buffering { buffering = waiting; publish() }
        guard playing, item.status == .readyToPlay, !waiting else { meter.resetPosition(); return }
        queue.update(item.currentTime().seconds)
        progress.seconds = queue.seconds
        if let song = queue.current,
           let heard = meter.observe(position: queue.seconds, duration: duration, uptime: ProcessInfo.processInfo.systemUptime) {
            streaks?.record(song, heard: heard, duration: duration)
        }
        if abs(Int(queue.seconds) - savedAt) >= 10 { persist() }
        if measured.isFinite && length > 0 { transition(remaining: length - queue.seconds) }
    }

    var nowPlayingMetadata: [String: Any]? {
        guard let current = queue.current else { return nil }
        var metadata: [String: Any] = [
            MPMediaItemPropertyTitle: current.title,
            MPMediaItemPropertyArtist: current.artist ?? "Ritmiq",
            MPNowPlayingInfoPropertyElapsedPlaybackTime: queue.seconds,
            MPNowPlayingInfoPropertyPlaybackRate: playing && !buffering ? 1.0 : 0.0,
            MPNowPlayingInfoPropertyPlaybackQueueIndex: queue.index,
            MPNowPlayingInfoPropertyPlaybackQueueCount: queue.songs.count
        ]
        if duration > 0 { metadata[MPMediaItemPropertyPlaybackDuration] = duration }
        if let nowArtwork { metadata[MPMediaItemPropertyArtwork] = nowArtwork }
        if controllingTV {
            metadata[MPMediaItemPropertyAlbumTitle] = "Ritmiq · TV"
            metadata[MPNowPlayingInfoPropertyExternalContentIdentifier] = current.identity
            metadata.removeValue(forKey: MPNowPlayingInfoPropertyPlaybackQueueIndex)
            metadata.removeValue(forKey: MPNowPlayingInfoPropertyPlaybackQueueCount)
        }
        return metadata
    }
    private func publish() {
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nowPlayingMetadata
    }

    // One instance for the lifetime of the app, independent of SwiftUI screens.
    private func installCommands() {
        let center = MPRemoteCommandCenter.shared()
        func bind(_ command: MPRemoteCommand, _ action: @escaping @MainActor (Player) -> Void) {
            command.isEnabled = true
            command.addTarget { [weak self] _ in
                Task { @MainActor in if let self { action(self) } }
                return .success
            }
        }
        bind(center.playCommand) { $0.play() }
        bind(center.pauseCommand) { $0.pause() }
        bind(center.togglePlayPauseCommand) { $0.toggle() }
        bind(center.nextTrackCommand) { $0.step() }
        bind(center.previousTrackCommand) { $0.step(back: true) }
        center.changePlaybackPositionCommand.isEnabled = true
        center.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let seconds = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime else {
                return .commandFailed
            }
            Task { @MainActor in self?.seek(seconds) }
            return .success
        }
    }

    private func observeAudio() {
        let center = NotificationCenter.default
        for name in [AVPlayerItem.didPlayToEndTimeNotification, AVPlayerItem.failedToPlayToEndTimeNotification] {
            observations.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                guard let item = note.object as? AVPlayerItem else { return }
                Task { @MainActor in
                    guard let self else { return }
                    self.promoteIfNeeded()
                    guard item === self.audio.currentItem else { return }
                    if name == AVPlayerItem.didPlayToEndTimeNotification {
                        if self.upcoming == nil { self.step() }
                    } else { self.streamFailed() }
                }
            })
        }
        observations.append(center.addObserver(forName: AVAudioSession.interruptionNotification,
                                               object: session, queue: .main) { [weak self] note in
            let type = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            let options = note.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            Task { @MainActor in
                guard let self, !self.controllingTV else { return }
                if type == AVAudioSession.InterruptionType.began.rawValue {
                    let active = self.playing
                    self.pause()
                    self.resumeAfterInterruption = active
                } else if type == AVAudioSession.InterruptionType.ended.rawValue {
                    let resume = self.resumeAfterInterruption
                    self.resumeAfterInterruption = false
                    if resume && AVAudioSession.InterruptionOptions(rawValue: options).contains(.shouldResume) {
                        self.play()
                    }
                }
            }
        })
        observations.append(center.addObserver(forName: AVAudioSession.routeChangeNotification,
                                               object: session, queue: .main) { [weak self] note in
            let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            if reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
                Task { @MainActor in if self?.controllingTV == false { self?.pause() } }
            }
        })
    }
}
#endif
