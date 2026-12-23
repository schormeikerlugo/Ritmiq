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

struct SongRows: View {
    let songs: [Song]
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var downloads: Downloads
    var body: some View {
        if songs.isEmpty {
            Text("Sin canciones").font(.subheadline).foregroundStyle(RQ.muted).padding(.vertical, 16)
        }
        ForEach(songs.indices, id: \.self) { offset in
            let song = songs[offset]
            let active = player.queue.current?.identity == song.identity
            HStack(spacing: 0) {
                Button { player.start(songs, at: offset) } label: {
                    HStack(spacing: 12) {
                        Art(url: song.cover_url).frame(width: 44, height: 44)
                        Caption(song: song).foregroundStyle(active ? RQ.accent : RQ.text)
                        Spacer(minLength: 0)
                        if downloads.contains(song) {
                            Icon("CircleCheck", 16).foregroundStyle(RQ.success).accessibilityHidden(false)
                                .accessibilityLabel("Descargada")
                        }
                        if active {
                            Image(systemName: "waveform").foregroundStyle(RQ.accent)
                        } else if let value = song.duration_seconds {
                            Text(time(value)).font(.caption.monospacedDigit()).foregroundStyle(RQ.muted)
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(PressStyle())
                SongMenu(song: song)
            }
            .padding(.leading, 4).frame(minHeight: 62)
            .background(active ? RQ.accent.opacity(0.15) : Color.clear, in: .rect(cornerRadius: 8))
            .listRowBackground(RQ.base).listRowSeparator(.hidden)
        }
    }
}

struct SongMenu: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @EnvironmentObject private var player: Player
    @State private var creating = false
    @State private var sharing: MusicShare?
    let song: Song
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
            Menu("Playlists", systemImage: "music.note.list") {
                Button("Nueva playlist", systemImage: "plus") { creating = true }
                ForEach(catalog.library.playlists.filter { !$0.is_favorites }) { list in
                    let included = list.playlist_tracks.contains { $0.track_id == saved?.id }
                    Button(list.name, systemImage: included ? "checkmark.circle.fill" : "circle") {
                        catalog.toggle(song, in: list)
                    }
                }
            }.disabled(catalog.working)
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
                    Button("Cancelar descarga", systemImage: "xmark.circle") { downloads.cancel(song) }
                } else {
                    Button("Descargar", systemImage: "arrow.down.circle") {
                        catalog.perform {
                            let track = try await catalog.ensure(song)
                            downloads.start([track], client: catalog.client)
                        }
                    }.disabled(catalog.working)
                }
            }
        } label: {
            Icon("MoreHorizontal", 22).frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .accessibilityLabel("Opciones de \(song.title)").menuStyle(.borderlessButton)
        .newPlaylist(isPresented: $creating, song: song)
        .sheet(item: $sharing) { ShareMusicSheet(music: $0) }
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
