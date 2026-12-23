import SwiftUI

// Timings and curves from packages/ui/src/styles/tokens.css, in seconds.
struct Motion: Equatable {
    let reduced: Bool
    var active: Bool
    let lowPower: Bool
    var haptics = true
    var vinyl = true

    var effects: Bool { active && !reduced }
    var loops: Bool { effects && !lowPower }

    func progressDuration(delta: Double, remote: Bool) -> Double? {
        let interval = remote ? 1.0 : 0.5
        guard loops, delta > 0, delta <= interval * 1.5 else { return nil }
        return min(delta, interval, 0.2)
    }

    func standard(_ seconds: Double = 0.2) -> Animation? {
        effects ? .timingCurve(0.2, 0, 0, 1, duration: seconds) : nil
    }

    func emphasized(_ seconds: Double = 0.32) -> Animation? {
        effects ? .timingCurve(0.16, 1, 0.3, 1, duration: seconds) : nil
    }

    var rise: AnyTransition {
        effects ? .opacity.combined(with: .offset(y: 8)) : .identity
    }
}

// Keep rotation on the image layer. Pausing captures its angle without a
// frame callback or an extra timer on the audio / SwiftUI update path.
struct Vinyl: UIViewRepresentable {
    let image: UIImage
    let spinning: Bool

    final class Disc: UIView {
        private let art = CALayer()
        private var start: CFTimeInterval?
        private var angle = 0.0
        var spinning = false { didSet { updateRotation() } }

        override init(frame: CGRect) {
            super.init(frame: frame)
            art.contentsGravity = .resizeAspectFill
            art.masksToBounds = true
            layer.addSublayer(art)
        }

        required init?(coder: NSCoder) { nil }

        func display(_ image: UIImage) {
            art.contents = image.cgImage
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            art.bounds = bounds
            art.position = CGPoint(x: bounds.midX, y: bounds.midY)
            art.cornerRadius = min(bounds.width, bounds.height) / 2
        }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            updateRotation()
        }

        private func updateRotation() {
            let now = CACurrentMediaTime()
            if spinning && window != nil {
                guard start == nil else { return }
                start = now
                let spin = CABasicAnimation(keyPath: "transform.rotation.z")
                spin.fromValue = angle
                spin.toValue = angle + 2 * .pi
                spin.duration = 16
                spin.repeatCount = .infinity
                spin.timingFunction = CAMediaTimingFunction(name: .linear)
                art.add(spin, forKey: "vinyl")
            } else if let start {
                angle = (angle + (now - start) * .pi / 8).truncatingRemainder(dividingBy: 2 * .pi)
                self.start = nil
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                art.setAffineTransform(CGAffineTransform(rotationAngle: angle))
                art.removeAnimation(forKey: "vinyl")
                CATransaction.commit()
            }
        }
    }

    func makeUIView(context: Context) -> Disc { Disc() }
    func updateUIView(_ view: Disc, context: Context) {
        view.display(image)
        view.spinning = spinning
    }
}

struct PlaybackBars: View {
    let size: CGFloat
    var large = false
    var body: some View {
        let heights: [CGFloat] = large ? [0.55, 1, 0.75, 0.9] : [0.6, 1, 0.7]
        PhaseAnimator(0..<6) { phase in
            HStack(alignment: .bottom, spacing: size * 0.1) {
                ForEach(heights.indices, id: \.self) { i in
                    let wave = cos(Double(phase - i) * .pi / 3)
                    Capsule().frame(width: size * 0.15, height: size * heights[i])
                        .scaleEffect(y: 0.7 - 0.3 * wave, anchor: .bottom)
                }
            }
        } animation: { _ in .linear(duration: 0.15) }
        .frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct PlaylistPlayIcon: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var player: Player
    let active: Bool
    var large = false

    var body: some View {
        let size: CGFloat = large ? 56 : 26
        let playing = active && player.playing
        let moving = playing && !player.buffering && motion.loops
        ZStack {
            if moving { PlaybackGlow(radius: size * 0.22, period: 1.4) }
            Circle().fill(active || large ? RQ.accent : .black.opacity(0.5))
            if playing && player.buffering { ProgressView().tint(.white).controlSize(.small) }
            else if moving { PlaybackBars(size: large ? 23 : 13, large: large) }
            else { Icon(playing ? "Pause" : "Play", large ? 24 : 14, filled: true) }
        }
        .foregroundStyle(.white).frame(width: size, height: size)
        .animation(motion.standard(0.12), value: playing)
    }
}

struct PlaybackGlow: View {
    let radius: CGFloat
    let period: Double
    var body: some View {
        RoundedRectangle(cornerRadius: radius)
            .fill(RQ.accent.opacity(0.65))
            .blur(radius: radius)
            .phaseAnimator([false, true]) { glow, bright in
                glow.opacity(bright ? 0.9 : 0.45).scaleEffect(bright ? 1.05 : 0.98)
            } animation: { _ in .easeInOut(duration: period / 2) }
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}

extension EnvironmentValues {
    @Entry var motion = Motion(reduced: false, active: true, lowPower: false)
}

struct MotionSettings: ViewModifier {
    @AppStorage("ritmiq.reduce") private var reduce = false
    @AppStorage("ritmiq.haptics") private var haptics = true
    @AppStorage("ritmiq.vinyl") private var vinyl = true
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.scenePhase) private var phase
    @State private var lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled

    func body(content: Content) -> some View {
        #if targetEnvironment(simulator)
        let forceReduced = ProcessInfo.processInfo.arguments.contains("-ritmiq-reduce-motion-test")
        #else
        let forceReduced = false
        #endif
        content.environment(\.motion, Motion(reduced: reduce || reduced || forceReduced, active: phase == .active,
                                             lowPower: lowPower, haptics: haptics, vinyl: vinyl))
            .onReceive(NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange)) { _ in
                lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
            }
    }
}

struct FavoriteButton: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.motion) private var motion
    @State private var tapped = false
    let song: Song
    var large = false

    var body: some View {
        let favorite = catalog.library.isFavorite(song)
        let size: CGFloat = large ? 48 : 44
        Button {
            tapped.toggle()
            catalog.toggleFavorite(song)
        } label: {
            Icon("Heart", large ? 26 : 19, filled: favorite)
                .foregroundStyle(favorite ? (large ? RQ.accent : RQ.trackAccent) : (large ? RQ.text : RQ.muted))
                .animation(motion.standard(0.12), value: favorite)
                .phaseAnimator([1.0, 1.22, 1.0], trigger: tapped) { icon, scale in
                    icon.scaleEffect(motion.effects ? scale : 1)
                } animation: { _ in motion.standard(0.12) }
                .frame(width: size, height: size).contentShape(Rectangle())
        }
        .buttonStyle(PressStyle(scale: 0.9)).disabled(catalog.working)
        .sensoryFeedback(.impact(weight: .light), trigger: tapped) { _, _ in motion.haptics }
        .accessibilityLabel(large ? "Favoritas" : (favorite ? "Quitar \(song.title) de Favoritas" : "Añadir \(song.title) a Favoritas"))
        .accessibilityValue(favorite ? "Sí" : "No")
    }
}
