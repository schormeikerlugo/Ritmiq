import SwiftUI

func time(_ seconds: Double) -> String {
    let n = Int(min(max(0, seconds), 86_400_000))
    return String(format: "%d:%02d", n / 60, n % 60)
}

struct Caption: View {
    let song: Song
    var compact = false
    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 1 : 4) {
            Text(song.title).font(.system(size: compact ? 13 : 16, weight: compact ? .semibold : .medium))
            Text(song.artist ?? "Artista desconocido").font(.system(size: compact ? 11 : 14)).foregroundStyle(RQ.muted)
        }.lineLimit(1)
    }
}

struct SongDetails: View {
    @Environment(\.motion) private var motion
    let title: String
    let artist: String?
    let duration: Double?
    var active = false
    var download: DownloadPhase = .idle
    @Environment(\.dynamicTypeSize) private var typeSize
    @ScaledMetric(relativeTo: .body) private var titleSize: CGFloat = 16
    @ScaledMetric(relativeTo: .subheadline) private var subtitleSize: CGFloat = 13
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: titleSize, weight: .medium))
                .foregroundStyle(active ? RQ.trackAccent : RQ.text)
                .lineLimit(typeSize.isAccessibilitySize ? nil : 2)
                .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 5) {
                if download != .idle { DownloadMark(phase: download, size: 14) }
                Text(artist ?? "Artista desconocido").lineLimit(typeSize.isAccessibilitySize ? 2 : 1)
                if let duration, duration > 0, !typeSize.isAccessibilitySize {
                    Text("· \(time(duration))").monospacedDigit().fixedSize()
                }
            }.font(.system(size: subtitleSize)).foregroundStyle(RQ.muted)
                .animation(motion.standard(), value: download == .ready)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct SelectionMark: View {
    @Environment(\.motion) private var motion
    let selected: Bool
    var body: some View {
        Image(systemName: selected ? "checkmark.circle.fill" : "circle")
            .font(.system(size: 22)).foregroundStyle(selected ? RQ.trackAccent : RQ.muted)
            .contentTransition(motion.effects ? .symbolEffect(.replace) : .identity)
            .animation(motion.standard(0.12), value: selected)
            .frame(width: 32, height: 44).accessibilityHidden(true)
    }
}

struct SongRows: View {
    let songs: [Song]
    var selection: Binding<Set<String>>? = nil
    var body: some View {
        if songs.isEmpty {
            Text("Sin canciones").font(.subheadline).foregroundStyle(RQ.muted).padding(.vertical, 16)
        }
        ForEach(songs.indices, id: \.self) { offset in
            SongRow(song: songs[offset], selection: selection, songs: songs, offset: offset)
                .id(songs[offset].identity)
                .listRowBackground(RQ.base).listRowSeparator(.hidden)
                .listRowInsets(.init(top: 2, leading: 12, bottom: 2, trailing: 12))
        }
    }
}

struct SongRow: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var downloads: Downloads
    let song: Song
    let selection: Binding<Set<String>>?
    let songs: [Song]
    let offset: Int
    var move: ((IndexSet, Int) -> Void)?
    private var active: Bool { player.queue.current?.identity == song.identity }
    private var selected: Bool { selection?.wrappedValue.contains(song.identity) == true }
    private var action: String {
        if selection != nil { return selected ? "Deseleccionar" : "Seleccionar" }
        if player.jam?.following == true { return "Ver Jam" }
        if active { return player.playing ? "Pausar" : "Reanudar" }
        return "Reproducir"
    }

    private func tap() {
        if let selection {
            if selected { selection.wrappedValue.remove(song.identity) }
            else { selection.wrappedValue.insert(song.identity) }
        } else if active && player.jam?.following != true {
            player.toggle()
        } else {
            player.start(songs, at: offset)
        }
    }

    var body: some View {
        let download = downloads.phase(song)
        HStack(spacing: 0) {
            Button(action: tap) {
                HStack(spacing: 12) {
                    Art(url: song.artwork).frame(width: 44, height: 44)
                        .overlay {
                            if active && selection == nil {
                                RoundedRectangle(cornerRadius: 4).fill(.black.opacity(0.54))
                                if player.buffering { ProgressView().tint(.white) }
                                else if player.playing && motion.loops { PlaybackBars(size: 18).foregroundStyle(.white) }
                                else {
                                    Icon(player.playing ? "Pause" : "Play", 18, filled: true).foregroundStyle(.white)
                                }
                            }
                        }
                    SongDetails(title: song.title, artist: song.artist, duration: song.duration_seconds,
                                active: selection == nil && active, download: download)
                    if selection != nil { SelectionMark(selected: selected) }
                }.padding(.vertical, 8).frame(minHeight: 60).contentShape(Rectangle())
            }.buttonStyle(PressStyle(scale: 0.99))
                .accessibilityLabel("\(action) \(song.title)")
                .accessibilityValue([song.artist, song.duration_seconds.map(time), download == .idle ? nil : download.label]
                    .compactMap { $0 }.joined(separator: ", "))
                .accessibilityAddTraits(selected ? .isSelected : [])
                .accessibilityActions {
                    if let move {
                        if offset > 0 { Button("Subir canción") { move([offset], offset - 1) } }
                        if offset + 1 < songs.count { Button("Bajar canción") { move([offset], offset + 2) } }
                    }
                }
            if selection == nil {
                FavoriteButton(song: song)
                SongMenu(song: song, toStart: offset > 0 ? move.map { action in { action([offset], 0) } } : nil,
                         toEnd: offset + 1 < songs.count ? move.map { action in { action([offset], songs.count) } } : nil)
            }
        }
        .padding(.leading, 8).padding(.trailing, selection == nil ? 0 : 6)
        .background((selection == nil ? active : selected) ? RQ.accent.opacity(0.15) : Color.clear,
                    in: .rect(cornerRadius: 8))
        .animation(motion.standard(0.18), value: active)
        .animation(motion.standard(0.12), value: selected)
    }
}

struct SongMenu: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @EnvironmentObject private var player: Player
    @State private var creating = false
    @State private var sharing: MusicShare?
    @State private var edit: Song?
    let song: Song
    var toStart: (() -> Void)?
    var toEnd: (() -> Void)?
    var body: some View {
        let saved = catalog.library.saved(song)
        let favorite = catalog.library.isFavorite(song)
        Menu {
            Button(favorite ? "Quitar de Favoritas" : "Añadir a Favoritas", systemImage: favorite ? "heart.slash" : "heart") {
                catalog.toggleFavorite(song)
            }.disabled(catalog.working)
            if saved == nil {
                Button("Guardar en biblioteca", systemImage: "plus.circle") {
                    catalog.perform { try await catalog.ensure(song) }
                }.disabled(catalog.working)
            }
            if let saved {
                Button("Editar canción", systemImage: "pencil") { edit = saved }
                    .disabled(catalog.working || catalog.offline)
            }
            Menu("Playlists", systemImage: "music.note.list") {
                Button("Nueva playlist", systemImage: "plus") { creating = true }
                ForEach(catalog.library.playlists.filter { !$0.is_favorites }) { list in
                    let included = list.playlist_tracks.contains { $0.track_id == saved?.id }
                    Button(list.name, systemImage: included ? "checkmark.circle.fill" : "circle") {
                        catalog.toggle(song, in: list)
                    }
                }
            }.disabled(catalog.working)
            if toStart != nil || toEnd != nil {
                Menu("Mover en la playlist", systemImage: "arrow.up.arrow.down") {
                    if let toStart { Button("Mover al principio", systemImage: "arrow.up.to.line", action: toStart) }
                    if let toEnd { Button("Mover al final", systemImage: "arrow.down.to.line", action: toEnd) }
                }
            }
            Divider()
            Button("Reproducir después", systemImage: "text.line.first.and.arrowtriangle.forward") {
                player.enqueue(saved ?? song, next: true)
            }
            Button("Añadir a la cola", systemImage: "text.append") { player.enqueue(saved ?? song, next: false) }
            if catalog.socialAvailable && (catalog.demo || song.yt_id?.isEmpty == false) {
                Button("Compartir con amigos", systemImage: "paperplane") { sharing = MusicShare(playlist: nil, songs: [song]) }
                JamMenu(store: catalog.jam, song: song)
            }
            if !catalog.demo && song.yt_id != nil {
                Divider()
                if downloads.contains(song) {
                    Button("Eliminar descarga", systemImage: "trash", role: .destructive) { downloads.remove(song) }
                } else if downloads.pending(song) {
                    if downloads.phase(song) == .verifying {
                        Button("Verificando", systemImage: "shield") {}.disabled(true)
                    } else {
                        Button("Cancelar descarga", systemImage: "xmark.circle") { downloads.cancel(song) }
                    }
                } else {
                    Button(downloads.failed[song.identity] == nil ? "Descargar" : "Reintentar descarga", systemImage: "arrow.down.circle") {
                        catalog.perform {
                            let track = try await catalog.ensure(song)
                            downloads.start([track], client: catalog.client)
                        }
                    }.disabled(catalog.working)
                }
            }
        } label: {
            Icon("MoreHorizontal", 20).frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .accessibilityLabel("Opciones de \(song.title)").menuStyle(.borderlessButton)
        .newPlaylist(isPresented: $creating, song: song)
        .sheet(item: $sharing) { ShareMusicSheet(music: $0) }
        .sheet(item: $edit) { SongEditor(song: $0) }
    }
}

private struct NewPlaylist: ViewModifier {
    @EnvironmentObject private var catalog: Catalog
    @Binding var presented: Bool
    @State private var name = ""
    let song: Song?
    func body(content: Content) -> some View {
        content.alert("Nueva playlist", isPresented: $presented) {
            TextField("Nombre", text: $name)
            Button("Cancelar", role: .cancel) { name = "" }
            Button("Crear") { catalog.create(name, song: song); name = "" }
                .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }
}

extension View {
    func newPlaylist(isPresented: Binding<Bool>, song: Song? = nil) -> some View {
        modifier(NewPlaylist(presented: isPresented, song: song))
    }
}
