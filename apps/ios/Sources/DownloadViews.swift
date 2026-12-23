import SwiftUI

struct DownloadMark: View {
    @Environment(\.motion) private var motion
    let phase: DownloadPhase
    var size: CGFloat = 16

    var body: some View {
        ZStack {
            switch phase {
            case .idle: EmptyView()
            case .queued:
                Image(systemName: "clock").foregroundStyle(RQ.muted)
            case .transferring(let value):
                Circle().stroke(RQ.trackAccent.opacity(0.22), lineWidth: 2)
                if let value {
                    Circle().trim(from: 0, to: value)
                        .stroke(RQ.trackAccent, style: .init(lineWidth: 2, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                        .animation(motion.standard(0.18), value: value)
                } else if motion.loops {
                    TransferArc()
                }
                Image(systemName: "arrow.down").font(.system(size: size * 0.55, weight: .bold))
                    .foregroundStyle(RQ.trackAccent)
            case .verifying:
                Image(systemName: "shield.lefthalf.filled").foregroundStyle(RQ.trackAccent)
                    .symbolEffect(.pulse, isActive: motion.loops)
            case .ready:
                Icon("CircleCheck", size).foregroundStyle(RQ.success)
                    .transition(.opacity.combined(with: .scale(scale: 0.72)))
            case .failed:
                Image(systemName: "exclamationmark.circle").foregroundStyle(RQ.warning)
            }
        }.font(.system(size: size * 0.94, weight: .medium)).frame(width: size, height: size)
            .animation(motion.standard(), value: phase == .ready)
            .accessibilityHidden(true)
    }
}

private struct TransferArc: View {
    @State private var spinning = false
    var body: some View {
        Circle().trim(from: 0, to: 0.32)
            .stroke(RQ.trackAccent, style: .init(lineWidth: 2, lineCap: .round))
            .rotationEffect(.degrees(spinning ? 360 : 0))
            .onAppear {
                withAnimation(.linear(duration: 1).repeatForever(autoreverses: false)) { spinning = true }
            }
    }
}

struct DownloadRow: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    let song: Song

    var body: some View {
        let phase = downloads.phase(song)
        HStack(spacing: 12) {
            Art(url: song.cover_url).frame(width: 44, height: 44)
            VStack(alignment: .leading, spacing: 4) {
                Text(song.title).font(.body.weight(.medium)).lineLimit(2)
                HStack(spacing: 6) {
                    DownloadMark(phase: phase)
                    Text(phase.label).font(.footnote.monospacedDigit()).foregroundStyle(RQ.muted)
                }
            }.accessibilityElement(children: .combine)
            Spacer(minLength: 0)
            if phase == .failed {
                Button { downloads.start([song], client: catalog.client) } label: {
                    Text("Reintentar").frame(minHeight: 44).contentShape(Rectangle())
                }
                    .font(.subheadline.bold()).foregroundStyle(RQ.trackAccent)
                    .accessibilityLabel("Reintentar descarga de \(song.title)")
            } else if phase != .verifying {
                Button { downloads.cancel(song) } label: {
                    Icon("X", 18).frame(width: 44, height: 44).contentShape(Rectangle()).foregroundStyle(RQ.muted)
                }.accessibilityLabel("Cancelar descarga de \(song.title)")
            }
        }.buttonStyle(PressStyle()).listRowBackground(RQ.base).listRowSeparator(.hidden)
    }
}

struct LibraryTransferBadge: View {
    @EnvironmentObject private var downloads: Downloads
    var body: some View {
        if !downloads.transfers.isEmpty {
            Image(systemName: "arrow.down").font(.system(size: 10, weight: .bold))
                .foregroundStyle(.white).frame(width: 16, height: 16)
                .background(RQ.accent, in: Circle()).offset(x: 9, y: -5)
                .accessibilityHidden(true)
        }
    }
}
