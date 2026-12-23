import SwiftUI

enum VisualIntensity: String, CaseIterable {
    case subtle = "Sutil", balanced = "Equilibrada", expressive = "Expresiva"
    var amount: Double {
        switch self { case .subtle: 0.45; case .balanced: 0.75; case .expressive: 1 }
    }
}

struct AmbientCover: View {
    let url: String?
    let moving: Bool
    let reading: Bool
    let intensity: VisualIntensity
    @Environment(\.motion) private var motion
    @Environment(\.colorScheme) private var scheme
    @State private var palette: Artwork.Palette?

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width
            let strength = intensity.amount
            ZStack {
                RQ.base
                wash(palette?.main ?? RQ.accent, width: width, drift: width * 0.28 * strength)
                    .position(x: width * 0.32, y: geo.size.height * 0.19)
                wash(palette?.secondary ?? RQ.hover, width: width * 0.9, drift: -width * 0.24 * strength)
                    .position(x: width * 0.88, y: geo.size.height * 0.43)
                LinearGradient(colors: [RQ.base.opacity(0.55), .clear, RQ.base.opacity(0.78), RQ.base],
                               startPoint: .top, endPoint: .bottom)
                if reading { RQ.base.opacity(scheme == .dark ? 0.44 : 0.32) }
            }.frame(width: width, height: geo.size.height).clipped()
        }
        .ignoresSafeArea().allowsHitTesting(false).accessibilityHidden(true)
        .task(id: url) {
            let next = await Artwork.shared.palette(url)
            guard !Task.isCancelled else { return }
            withAnimation(motion.standard(0.65)) { palette = next }
        }
    }

    @ViewBuilder private func wash(_ color: Color, width: CGFloat, drift: CGFloat) -> some View {
        let layer = RadialGradient(colors: [color, color.opacity(0)], center: .center,
                                   startRadius: 0, endRadius: width)
            .frame(width: width * 2, height: width * 2)
            .opacity((scheme == .dark ? 0.82 : 0.4) * intensity.amount)
        if moving && motion.loops {
            layer.phaseAnimator([false, true]) { gradient, shifted in
                gradient.offset(x: shifted ? drift : 0, y: shifted ? -drift * 0.7 : 0)
            } animation: { _ in .easeInOut(duration: drift > 0 ? 8 : 11) }
        } else { layer }
    }
}

enum CoverSwipe {
    static func back(translation: CGSize, predicted: CGSize, width: CGFloat) -> Bool? {
        let x = translation.width
        guard abs(x) >= 24, abs(x) > abs(translation.height) * 1.5,
              abs(x) >= width * 0.24 || (abs(predicted.width) >= width * 0.55 && predicted.width * x > 0)
        else { return nil }
        return x > 0
    }
}

struct PlayerCover: View {
    @EnvironmentObject private var player: Player
    @Environment(\.motion) private var motion
    @GestureState(resetTransaction: Transaction(animation: .spring(duration: 0.28, bounce: 0.16)))
    private var drag: CGFloat = 0
    @State private var committed = false
    let song: Song
    let side: CGFloat
    let moving: Bool
    let intensity: VisualIntensity

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !moving)) { _ in
            let energy = moving ? player.pulseFrame().beat : 0
            Art(url: song.cover_url, pixels: 1080, radius: 12, fade: true)
                .frame(width: side, height: side)
                .shadow(color: .black.opacity(0.4), radius: 18, y: 12)
                .background {
                    if moving {
                        PlaybackGlow(radius: 32, period: 4)
                            .scaleEffect(1 + energy * 0.1 * intensity.amount)
                    }
                }
                .scaleEffect(1 + energy * 0.055 * intensity.amount)
        }
        .id(song.identity).transition(.opacity)
        .frame(width: side, height: side)
        .animation(motion.standard(0.22), value: song.identity)
        .scaleEffect(player.playing || !motion.effects ? 1 : 0.94)
        .animation(motion.emphasized(), value: player.playing)
        .offset(x: motion.effects ? drag : 0)
        .opacity(motion.effects ? 1 - min(0.42, abs(drag) / max(1, side)) : 1)
        .contentShape(Rectangle())
        .simultaneousGesture(DragGesture(minimumDistance: 16, coordinateSpace: .global)
            .updating($drag) { value, state, _ in
                guard player.jam?.following != true, abs(value.translation.width) > abs(value.translation.height) * 1.5 else { return }
                state = max(-side * 0.6, min(side * 0.6, value.translation.width * 0.68))
            }
            .onEnded { value in
                if let back = CoverSwipe.back(translation: value.translation, predicted: value.predictedEndTranslation, width: side),
                   player.swipeTrack(back: back) { committed.toggle() }
            })
        .sensoryFeedback(.selection, trigger: committed) { _, _ in motion.haptics }
    }
}
