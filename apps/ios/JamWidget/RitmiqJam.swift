import ActivityKit
import SwiftUI
import WidgetKit

@main
struct RitmiqJam: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: TVActivity.self) { context in
            VStack(alignment: .leading, spacing: 10) {
                Label("Ritmiq · TV", systemImage: "tv")
                    .font(.caption.bold()).foregroundStyle(Color(red: 0.73, green: 0.66, blue: 1))
                HStack(spacing: 10) {
                    SongTitle(state: context.state)
                    Controls(context: context)
                }
            }
            .padding(.horizontal, 18).padding(.vertical, 14)
            .activityBackgroundTint(Color(red: 0.075, green: 0.075, blue: 0.095))
            .activitySystemActionForegroundColor(.white)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Label("Ritmiq · TV", systemImage: "tv").font(.caption.bold()).foregroundStyle(.purple)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    HStack(spacing: 8) {
                        SongTitle(state: context.state)
                        Controls(context: context)
                    }.padding(.horizontal, 6)
                }
            } compactLeading: {
                Image(systemName: "tv").foregroundStyle(.purple)
            } compactTrailing: {
                Image(systemName: context.state.playing ? "waveform" : "pause.fill")
            } minimal: {
                Image(systemName: "tv")
            }
        }
    }
}

private struct SongTitle: View {
    let state: TVActivity.ContentState
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(state.title).font(.subheadline.bold()).foregroundStyle(.white)
            Text(state.artist).font(.caption).foregroundStyle(.white.opacity(0.72))
        }.lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct Controls: View {
    let context: ActivityViewContext<TVActivity>
    var body: some View {
        HStack(spacing: 3) {
            control("prev", "Anterior", "backward.end.fill")
            if context.state.playing {
                control("pause", "Pausar", "pause.fill", primary: true)
            } else {
                control("play", "Reproducir", "play.fill", primary: true)
            }
            control("next", "Siguiente", "forward.end.fill")
        }.fixedSize()
    }

    private func control(_ action: String, _ label: String, _ icon: String, primary: Bool = false) -> some View {
        Button(intent: TVCommandIntent(action, connection: context.attributes.connection)) {
            Image(systemName: icon).font(.system(size: primary ? 19 : 17, weight: .semibold))
                .foregroundStyle(.white).frame(width: 44, height: 44)
                .background(primary ? Color(red: 0.486, green: 0.361, blue: 1) : .clear, in: Circle())
                .contentShape(Circle())
        }.buttonStyle(.plain).accessibilityLabel(label)
    }
}
