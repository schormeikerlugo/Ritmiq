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
            case .preparing:
                Image(systemName: "server.rack").foregroundStyle(RQ.trackAccent)
            case .paused:
                Image(systemName: "pause.circle").foregroundStyle(RQ.trackAccent)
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
            Art(url: (catalog.library.saved(song) ?? song).artwork).frame(width: 44, height: 44)
            VStack(alignment: .leading, spacing: 4) {
                Text(catalog.library.saved(song)?.title ?? song.title).font(.body.weight(.medium)).lineLimit(2)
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
                if downloads.isQueued(song) {
                    Button { downloads.prioritize(song) } label: {
                        Image(systemName: downloads.batch.priority == song.identity ? "arrow.up.circle.fill" : "arrow.up.circle")
                            .frame(width: 40, height: 44).contentShape(Rectangle()).foregroundStyle(RQ.trackAccent)
                    }.accessibilityLabel("Priorizar descarga de \(song.title)")
                }
                Button { downloads.cancel(song) } label: {
                    Icon("X", 18).frame(width: 44, height: 44).contentShape(Rectangle()).foregroundStyle(RQ.muted)
                }.accessibilityLabel("Cancelar descarga de \(song.title)")
            }
        }.buttonStyle(PressStyle()).listRowBackground(RQ.base).listRowSeparator(.hidden)
    }
}

struct TransferSummary: View {
    @EnvironmentObject private var downloads: Downloads
    private func timeLabel(_ seconds: Int) -> String {
        if seconds < 60 { return "≈ \(seconds) s" }
        if seconds < 3600 { return "≈ \(seconds / 60) min" }
        return "≈ \(seconds / 3600) h \(seconds / 60 % 60) min"
    }
    var body: some View {
        let batch = downloads.batch
        let rate = downloads.rate
        let total = batch.songs.count + batch.saved
        let progress = batch.songs.reduce(Double(batch.saved)) { result, song in
            if case .transferring(let fraction?) = downloads.transfers[song.identity]?.phase { return result + fraction }
            return result
        } / Double(max(1, total))
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(batch.paused ? "Descargas en pausa" : "\(batch.saved) de \(total) guardadas").font(.headline)
                    HStack(spacing: 6) {
                        if !downloads.route.isEmpty {
                            Label(downloads.route, systemImage: downloads.route == "Red local" ? "wifi" : "network")
                        }
                        if !batch.paused && rate.bytesPerSecond > 0 {
                            Text(rate.speedLabel)
                            if let seconds = rate.remaining(batch.songs.count) { Text(timeLabel(seconds)) }
                        }
                    }.font(.caption.monospacedDigit()).foregroundStyle(RQ.muted)
                }
                Spacer(minLength: 0)
                Button { downloads.togglePause() } label: {
                    Image(systemName: batch.paused ? "play.fill" : "pause.fill")
                        .frame(width: 44, height: 44).background(RQ.accent, in: Circle()).foregroundStyle(.white)
                }.buttonStyle(PressStyle()).accessibilityLabel(batch.paused ? "Reanudar descargas" : "Pausar descargas")
            }
            HStack(spacing: 12) {
                ProgressView(value: min(1, progress)).tint(RQ.accent)
                Text("\(Int(progress * 100)) %").font(.caption.bold().monospacedDigit())
            }
            if !downloads.status.isEmpty && !batch.paused {
                Text(downloads.status).preferenceHint()
                if downloads.status.hasPrefix("Sin conexión local") || downloads.needsPermissionRetry {
                    Button("Volver a probar") { downloads.retryRoute() }.buttonStyle(.borderless)
                }
            } else if !batch.checked.isEmpty {
                Text("\(batch.cached.count) en caché · \(batch.checked.count - batch.cached.count) por preparar")
                    .font(.caption).foregroundStyle(RQ.muted)
            }
        }.padding(14).background(RQ.nav, in: .rect(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(RQ.border))
            .listRowBackground(RQ.base).listRowSeparator(.hidden)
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
