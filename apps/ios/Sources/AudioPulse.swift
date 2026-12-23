import AVFoundation
import MediaToolbox

struct PulseFrame {
    static let silent = PulseFrame(raw: RQSpectrum())
    let raw: RQSpectrum
    var beat: Double { Double(raw.beat) }
    func band(_ index: Int) -> Double {
        Double(((index < 8 ? raw.low : raw.high) >> (8 * (index % 8))) & 255) / 255
    }
}

@MainActor final class AudioPulse {
    private var tap: MTAudioProcessingTap?
    private weak var item: AVPlayerItem?
    private var loading: Task<Void, Never>?
    private var enabled = false

    func replace(_ next: AVPlayerItem?) {
        loading?.cancel()
        loading = nil
        if let tap { rq_enable_tap(tap, false) }
        tap = nil
        item = next
        setEnabled(enabled)
    }

    func setEnabled(_ value: Bool) {
        enabled = value
        if let tap { rq_enable_tap(tap, value); return }
        guard value, let item, loading == nil else { return }
        loading = Task { [weak self, weak item] in
            guard let item else { return }
            let track = try? await item.asset.loadTracks(withMediaType: .audio).first
            guard let self, !Task.isCancelled, self.item === item else { return }
            self.loading = nil
            guard self.enabled, let track, let tap = rq_create_tap() else { return }
            let params = AVMutableAudioMixInputParameters(track: track)
            params.audioTapProcessor = tap
            let mix = AVMutableAudioMix()
            mix.inputParameters = [params]
            self.tap = tap
            rq_enable_tap(tap, true)
            item.audioMix = mix
        }
    }

    func frame(at seconds: Double) -> PulseFrame {
        guard enabled, let tap else { return .silent }
        return PulseFrame(raw: rq_spectrum(tap, seconds))
    }
}
