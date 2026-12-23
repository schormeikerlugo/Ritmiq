import SwiftUI

struct MiniPlayer: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @Binding var expanded: Bool
    var body: some View {
        if let song = player.queue.current {
            VStack(spacing: 0) {
                PositionBar(progress: player.progress, compact: true).id(song.identity)
                HStack(spacing: 8) {
                    Button { expanded = true } label: {
                        HStack(spacing: 12) {
                            Art(url: song.cover_url, vinyl: player.playing && !player.buffering)
                                .frame(width: 40, height: 40)
                            if player.problem != nil {
                                Text("Error de reproducción. Pulsa para reintentar.").font(.caption).foregroundStyle(RQ.warning)
                            } else { Caption(song: song, compact: true) }
                            Spacer(minLength: 0)
                        }.frame(height: 60).contentShape(Rectangle())
                            .id(song.identity).transition(motion.rise)
                    }.buttonStyle(PressStyle(scale: 0.98)).accessibilityIdentifier("mini.open")
                        .animation(motion.emphasized(0.2), value: song.identity)
                    if player.controllingTV {
                        Button { catalog.jam.presented = true } label: {
                            Image(systemName: "tv").foregroundStyle(RQ.hover).frame(width: 40, height: 44)
                        }.accessibilityLabel("Mando de TV")
                    }
                    TransportButton()
                }
            }
            .padding(.leading, 8).padding(.trailing, 12).frame(height: 64)
            .background(RQ.card, in: .rect(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(RQ.border))
            .shadow(color: .black.opacity(0.25), radius: 14, y: 6)
            .buttonStyle(PressStyle()).foregroundStyle(RQ.text).padding(.horizontal, 8)
            .transition(motion.rise)
        }
    }
}

private struct TransportButton: View {
    @EnvironmentObject private var player: Player
    @Environment(\.motion) private var motion
    var large = false
    var body: some View {
        Button { player.toggle() } label: {
            Icon(player.playing ? "Pause" : "Play", large ? 28 : 22, filled: true)
                .id(player.playing).transition(.opacity.combined(with: .scale(scale: 0.85)))
                .foregroundStyle(large ? RQ.base : RQ.text)
                .frame(width: large ? 64 : 44, height: large ? 64 : 44)
                .animation(motion.standard(0.12), value: player.playing)
                .background(large ? RQ.text : Color.clear, in: Circle())
                .shadow(color: RQ.accent.opacity(large ? 0.25 : 0), radius: 15)
        }.accessibilityLabel(player.playing ? "Pausar" : "Reproducir")
            .buttonStyle(PressStyle(scale: large ? 0.94 : 0.88))
            .accessibilityIdentifier(large ? "player.transport" : "mini.transport")
    }
}

private struct PositionBar: View {
    @EnvironmentObject private var player: Player
    @Environment(\.motion) private var motion
    @ObservedObject var progress: PlaybackProgress
    var compact = false
    @State private var scrub: Double?
    @State private var position: Double?
    var body: some View {
        let total = max(1, player.duration)
        let value = min(scrub ?? progress.seconds, total)
        VStack(spacing: 0) {
            GeometryReader { geo in
                let width = max(1, geo.size.width)
                let x = width * min(total, max(0, scrub ?? position ?? value)) / total
                ZStack(alignment: .leading) {
                    Capsule().fill(compact ? RQ.raised : RQ.text.opacity(0.25)).frame(height: compact ? 2 : 4)
                    Capsule().fill(player.buffering || scrub != nil ? RQ.accent : RQ.text).frame(width: x, height: compact ? 2 : 4)
                    if player.buffering && motion.loops {
                        Capsule().fill(RQ.accent).frame(width: width * 0.32, height: compact ? 2 : 4)
                            .phaseAnimator([false, true]) { bar, end in
                                bar.offset(x: end ? width * 0.68 : 0)
                            } animation: { _ in .easeInOut(duration: 1.1) }
                    }
                    if !compact {
                        Circle().fill(scrub == nil ? RQ.text : RQ.accent).frame(width: 14, height: 14)
                            .scaleEffect(scrub != nil && motion.effects ? 1.3 : 1)
                            .animation(motion.standard(0.12), value: scrub != nil)
                            .offset(x: max(0, min(width - 14, x - 7)))
                    }
                }.frame(maxHeight: .infinity)
                    .contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
                        scrub = min(max(drag.location.x / width, 0), 1) * total
                    }.onEnded { _ in
                        if let scrub { player.seek(scrub); position = progress.seconds }
                        scrub = nil
                    })
            }.frame(height: compact ? 2 : 34).allowsHitTesting(!compact && player.duration > 0)
            if !compact {
                HStack {
                    Text(player.buffering ? "Cargando…" : time(value))
                    Spacer()
                    Text(time(player.duration))
                }.font(.system(size: 12).monospacedDigit()).foregroundStyle(RQ.muted)
            }
        }
        .onChange(of: progress.seconds, initial: true) { previous, current in
            if player.playing, !player.buffering, scrub == nil,
               let duration = motion.progressDuration(delta: current - previous, remote: player.controllingTV) {
                withAnimation(.linear(duration: duration)) { position = current }
            } else { position = current }
        }
        .accessibilityElement(children: .ignore).accessibilityLabel("Posición de la canción")
            .accessibilityValue("\(time(value)) de \(time(player.duration))")
            .accessibilityAdjustableAction { direction in player.seek(value + (direction == .increment ? 10 : -10)) }
            .accessibilityHidden(compact)
    }
}

struct NowPlaying: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    @Environment(\.dismiss) private var dismiss
    @Environment(\.motion) private var motion
    @State private var showQueue = false
    @State private var showLyrics = false
    @State private var coverVisible = true
    @State private var color: Color?
    @AppStorage("ritmiq.visualizer") private var visualizer = false
    var body: some View {
        if let song = player.queue.current {
            GeometryReader { geo in
                ScrollViewReader { reader in
                    ScrollView {
                        VStack(spacing: 0) {
                            header(song)
                            let side = min(geo.size.width * 0.7, 380, geo.size.height * 0.4)
                            Art(url: song.cover_url, pixels: 1080, radius: 12, fade: true)
                                .frame(width: side, height: side)
                                .shadow(color: .black.opacity(0.4), radius: 18, y: 12)
                                .background {
                                    if player.playing && !player.buffering && motion.loops && !showQueue && coverVisible {
                                        PlaybackGlow(radius: 32, period: 4)
                                    }
                                }
                                .scaleEffect(player.playing || !motion.effects ? 1 : 0.94)
                                .animation(motion.emphasized(), value: player.playing)
                                .onGeometryChange(for: Bool.self) {
                                    $0.frame(in: .named("player.viewport")).maxY > 0
                                } action: { coverVisible = $0 }
                                .padding(.vertical, geo.size.height < 740 ? 16 : 32)
                            info(song)
                            ZStack {
                                if visualizer {
                                    Visualizer(playing: player.playing && !player.buffering && motion.loops && !showQueue)
                                        .transition(motion.rise)
                                }
                            }.animation(motion.standard(), value: visualizer)
                            PositionBar(progress: player.progress).id(song.identity).padding(.top, 12)
                            controls.padding(.vertical, 24)
                            if let problem = player.problem { Text(problem).font(.footnote).foregroundStyle(RQ.warning) }
                            HStack {
                                Button {
                                    showLyrics.toggle()
                                    if showLyrics {
                                        withAnimation(motion.emphasized()) { reader.scrollTo("panel", anchor: .top) }
                                    }
                                } label: { Icon("Music2").foregroundStyle(showLyrics ? RQ.accent : RQ.muted).frame(width: 44, height: 44) }
                                    .accessibilityLabel(showLyrics ? "Ocultar letra" : "Mostrar letra")
                                Spacer()
                                Button { visualizer.toggle() } label: {
                                    Icon("Sparkles").foregroundStyle(visualizer ? RQ.accent : RQ.muted).frame(width: 44, height: 44)
                                }.accessibilityLabel("Visualizador")
                                Spacer()
                                Button {
                                    if player.controllingTV { catalog.jam.presented = true }
                                    else { showQueue = true }
                                } label: { Icon("ListMusic").frame(width: 44, height: 44) }
                                    .accessibilityLabel("Cola")
                            }.foregroundStyle(RQ.muted).padding(.horizontal, 8)
                            Spacer(minLength: 28)
                        }.frame(minHeight: geo.size.height * 0.92).padding(.horizontal, 24)
                        VStack(alignment: .leading, spacing: 16) {
                            if showLyrics {
                                SectionTitle(title: "Letra")
                                LyricsPanel(song: song, progress: player.progress).id(song.identity)
                            } else if let artist = song.artist {
                                SectionTitle(title: "Acerca del artista")
                                HStack {
                                    Art(url: song.cover_url, icon: "User").frame(width: 48, height: 48).clipShape(Circle())
                                    Text(artist).font(.headline)
                                }
                                if let others = catalog.library.artists[artist], others.count > 1 {
                                    SongRows(songs: others.filter { $0.identity != song.identity })
                                }
                            }
                        }.frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 24).padding(.vertical, 20).id("panel")
                            .animation(motion.standard(), value: showLyrics)
                    }.coordinateSpace(name: "player.viewport")
                }
            }.foregroundStyle(RQ.text).buttonStyle(PressStyle())
            .background(LinearGradient(colors: [color ?? RQ.nav, RQ.base], startPoint: .top,
                                       endPoint: .init(x: 0.5, y: 0.75)).ignoresSafeArea())
            .sheet(isPresented: $showQueue) { QueueView() }
            .task(id: song.cover_url) {
                let next = await Artwork.shared.dominant(song.cover_url)
                guard !Task.isCancelled else { return }
                withAnimation(motion.standard(0.4)) { color = next }
            }
        }
    }

    private func header(_ song: Song) -> some View {
        HStack {
            Button { dismiss() } label: { Icon("ChevronDown", 24).frame(width: 44, height: 44) }.accessibilityLabel("Cerrar")
            Spacer()
            VStack(spacing: 3) {
                Text(player.controllingTV ? "REPRODUCIENDO EN TV" : "REPRODUCIENDO")
                    .tracking(1.2).font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(player.controllingTV ? RQ.hover : RQ.muted)
                Text(song.artist ?? "Ritmiq").font(.subheadline.bold()).lineLimit(1)
            }
            Spacer()
            SongMenu(song: song)
        }.frame(height: 48).padding(.top, 12).contentShape(Rectangle())
            .simultaneousGesture(DragGesture().onEnded { if $0.translation.height > 64 { dismiss() } })
    }

    private func info(_ song: Song) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 5) {
                Text(song.title).font(.system(size: 24, weight: .bold)).lineLimit(1)
                Text(song.artist ?? "—").font(.system(size: 16)).foregroundStyle(RQ.muted).lineLimit(1)
            }.id(song.identity).transition(motion.rise)
            Spacer()
            FavoriteButton(song: song, large: true)
        }.animation(motion.emphasized(0.2), value: song.identity)
    }

    private var controls: some View {
        HStack(spacing: 0) {
            Button { player.shuffle() } label: { Icon("Shuffle", 22).frame(width: 44, height: 48) }
                .foregroundStyle(player.queue.shuffled ? RQ.accent : RQ.muted).accessibilityLabel("Aleatorio")
                .animation(motion.standard(0.12), value: player.queue.shuffled)
                .disabled(player.controllingTV).opacity(player.controllingTV ? 0.3 : 1)
            Spacer(minLength: 0)
            Button { player.step(back: true) } label: { Icon("SkipBack", 26, filled: true).frame(width: 44, height: 48) }
                .accessibilityLabel("Anterior")
            Spacer(minLength: 0)
            TransportButton(large: true)
            Spacer(minLength: 0)
            Button { player.step() } label: { Icon("SkipForward", 26, filled: true).frame(width: 44, height: 48) }
                .accessibilityLabel("Siguiente")
            Spacer(minLength: 0)
            Button { player.repeatMode() } label: { Icon(player.queue.mode == 2 ? "Repeat1" : "Repeat", 22).frame(width: 44, height: 48) }
                .foregroundStyle(player.queue.mode == 0 ? RQ.muted : RQ.accent).accessibilityLabel("Repetición")
                .animation(motion.standard(0.12), value: player.queue.mode)
                .disabled(player.controllingTV).opacity(player.controllingTV ? 0.3 : 1)
        }.buttonStyle(PressStyle(scale: 0.9))
    }
}

private struct Visualizer: View {
    let playing: Bool
    @State private var visible = true
    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 24, paused: !playing || !visible)) { tick in
            Canvas { context, size in
                let t = tick.date.timeIntervalSinceReferenceDate
                for i in 0..<48 {
                    let x = size.width * Double(i) / 48
                    let h = playing ? 3 + abs(sin(t * 3 + Double(i)) * cos(t * 2 + Double(i) / 6)) * 29 : 3
                    context.fill(Path(roundedRect: CGRect(x: x, y: (32-h)/2, width: size.width / 80, height: h),
                                      cornerRadius: 2), with: .color(RQ.accent))
                }
            }
        }.frame(height: 32).padding(.top, 16).accessibilityHidden(true)
            .onGeometryChange(for: Bool.self) {
                $0.frame(in: .named("player.viewport")).maxY > 0
            } action: { visible = $0 }
    }
}

private struct QueueView: View {
    @EnvironmentObject private var player: Player
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List(player.queue.songs.indices, id: \.self) { i in
                let song = player.queue.songs[i]
                Button {
                    player.select(i)
                    dismiss()
                } label: {
                    HStack {
                        Art(url: song.cover_url).frame(width: 46, height: 46)
                        Caption(song: song)
                        Spacer()
                        if player.queue.index == i { Image(systemName: "waveform").foregroundStyle(RQ.accent) }
                    }.contentShape(Rectangle())
                }.buttonStyle(PressStyle()).listRowBackground(RQ.base)
            }.listStyle(.plain).scrollContentBackground(.hidden).musicBackground()
            .navigationTitle("Cola de reproducción").navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Listo") { dismiss() } }
        }
    }
}
