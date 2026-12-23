import SwiftUI

struct InboxCard: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let item: SharedItem
    let sender: Profile

    var body: some View {
        let songs = item.songs.compactMap { song -> Song? in
            if catalog.demo { return song.yt_id.flatMap { catalog.library.lookup[$0] } }
            return catalog.library.saved(song) ?? song
        }
        let unread = item.read_at == nil
        let author = sender.username.map { "@\($0)" } ?? sender.name
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Avatar(name: sender.name, url: sender.avatar_url, size: 26)
                Text("\(author) te envió \(item.isPlaylist ? "una playlist" : "una canción")")
                    .font(.caption.weight(.medium)).foregroundStyle(RQ.muted)
                Spacer()
                if unread { Circle().fill(RQ.accent).frame(width: 8, height: 8).accessibilityLabel("Sin leer") }
            }
            HStack(spacing: 10) {
                Button {
                    player.start(songs, at: 0)
                    Task { await catalog.markShared(item) }
                } label: {
                    HStack(spacing: 10) {
                        Art(url: item.cover, icon: item.isPlaylist ? "ListMusic" : "Music", radius: 8)
                            .frame(width: 60, height: 60)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(item.name).font(.subheadline.bold()).lineLimit(2)
                            Text(item.isPlaylist ? "\(songs.count) \(songs.count == 1 ? "canción" : "canciones")" : item.artist ?? "")
                                .font(.caption).lineLimit(1).foregroundStyle(RQ.muted)
                        }
                        Spacer(minLength: 0)
                        Icon("Play", 16, filled: true).foregroundStyle(.white).frame(width: 36, height: 36)
                            .background(RQ.accent, in: Circle())
                    }.contentShape(Rectangle())
                }.buttonStyle(PressStyle()).accessibilityLabel("Reproducir \(item.name)").disabled(songs.isEmpty)
                if !item.isPlaylist, let track = songs.first { SongMenu(song: track) }
            }
            if let message = item.message, !message.isEmpty {
                Text(message).font(.subheadline).foregroundStyle(RQ.muted)
                    .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                    .background(RQ.card, in: .rect(cornerRadius: 8))
            }
            HStack {
                if songs.isEmpty {
                    Text("Contenido no disponible").foregroundStyle(RQ.muted)
                } else if item.saved_at == nil {
                    Button("Guardar en biblioteca", systemImage: "plus.circle") { catalog.saveShared(item) }
                        .disabled(catalog.working).accessibilityIdentifier("save.\(item.id)")
                } else {
                    Label("Guardado", systemImage: "checkmark.circle.fill").foregroundStyle(RQ.success)
                }
                Spacer()
                if unread {
                    Button("Marcar como leído") { Task { await catalog.markShared(item) } }
                }
            }.font(.caption.bold()).foregroundStyle(RQ.hover).frame(minHeight: 34)
        }.padding(14).background(RQ.nav, in: .rect(cornerRadius: 14))
            .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(unread ? RQ.accent.opacity(0.55) : RQ.border))
    }
}

struct ShareMusicSheet: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.dismiss) private var dismiss
    @State private var selected = Set<String>()
    @State private var sent = Set<String>()
    @State private var message = ""
    @State private var feedback: String?
    @State private var filter = ""
    let music: MusicShare

    private func send() {
        let recipients = selected.subtracting(sent)
        guard !recipients.isEmpty, !catalog.sharing else { return }
        Task {
            let confirmed = await catalog.sendShare(music, to: recipients, message: message)
            sent.formUnion(confirmed)
            selected.subtract(confirmed)
            let missing = recipients.subtracting(confirmed).count
            feedback = missing == 0 ? "Enviado" : "Sin confirmar: \(missing). Comprueba el envío antes de repetirlo."
        }
    }

    var body: some View {
        let friends = catalog.social.friends.filter {
            filter.isEmpty || "\($0.name) @\($0.username ?? "")".localizedStandardContains(filter)
        }
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    HStack(spacing: 12) {
                        Art(url: music.cover, icon: music.playlist == nil ? "Music" : "ListMusic", radius: 8)
                            .frame(width: 54, height: 54)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(music.name).font(.headline).lineLimit(2)
                            if music.playlist != nil {
                                let count = catalog.demo ? music.songs.count : music.playable.count
                                Text(count == music.songs.count ? "\(count) \(count == 1 ? "canción" : "canciones")" :
                                     "\(count) de \(music.songs.count) canciones disponibles para compartir")
                                    .font(.caption).foregroundStyle(RQ.muted)
                            } else if let artist = music.songs.first?.artist {
                                Text(artist).font(.subheadline).foregroundStyle(RQ.muted).lineLimit(1)
                            }
                        }
                    }.frame(maxWidth: .infinity, alignment: .leading).padding(12)
                        .background(RQ.nav, in: .rect(cornerRadius: 12))
                    TextField("Mensaje opcional", text: $message, axis: .vertical)
                        .lineLimit(2...5).padding(12).background(RQ.card, in: .rect(cornerRadius: 10))
                    Text("\(message.utf16.count)/280").font(.caption.monospacedDigit())
                        .foregroundStyle(message.utf16.count > 280 ? RQ.danger : RQ.muted)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                    if catalog.loadingFriends { ProgressView("Cargando amigos…") }
                    else if catalog.socialError {
                        Button("Reintentar carga de Amigos") { Task { await catalog.loadSocial() } }
                    } else if catalog.social.friends.isEmpty {
                        Text("Añade amigos desde Amigos → Buscar para compartir música.").foregroundStyle(RQ.muted)
                    } else {
                        if catalog.social.friends.count > 6 { SearchBox(text: $filter, prompt: "Buscar entre tus amigos") }
                        ForEach(friends) { person in
                            Button {
                                if !selected.insert(person.id).inserted { selected.remove(person.id) }
                                feedback = nil
                            } label: {
                                HStack {
                                    PersonLabel(person: person)
                                    if sent.contains(person.id) { Text("Enviado").font(.caption.bold()).foregroundStyle(RQ.success) }
                                    else {
                                        Image(systemName: selected.contains(person.id) ? "checkmark.circle.fill" : "circle")
                                            .font(.title2).foregroundStyle(selected.contains(person.id) ? RQ.accent : RQ.subtle)
                                    }
                                }.contentShape(Rectangle())
                            }.buttonStyle(PressStyle()).disabled(sent.contains(person.id))
                                .accessibilityLabel(person.name).accessibilityAddTraits(selected.contains(person.id) ? .isSelected : [])
                        }
                    }
                }.padding(20).disabled(catalog.sharing)
            }.musicBackground()
                .navigationTitle(music.playlist == nil ? "Compartir canción" : "Compartir playlist")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Listo") { dismiss() }.disabled(catalog.sharing) }
                .safeAreaInset(edge: .bottom) {
                    VStack(spacing: 10) {
                        if let feedback { Text(feedback).font(.subheadline).foregroundStyle(selected.isEmpty ? RQ.success : RQ.warning) }
                        let enabled = !selected.isEmpty && !catalog.sharing && !catalog.loadingFriends &&
                            !catalog.socialError && message.utf16.count <= 280 && (!music.playable.isEmpty || catalog.demo)
                        Button(action: send) {
                            Text(catalog.sharing ? "Enviando…" : selected.isEmpty ? "Enviar" : "Enviar (\(selected.count))")
                                .font(.headline).foregroundStyle(.white).frame(maxWidth: .infinity, minHeight: 48)
                                .background(RQ.accent.opacity(enabled ? 1 : 0.4), in: Capsule())
                        }.disabled(!enabled).accessibilityIdentifier("share.send")
                    }.padding(16).background(RQ.base)
                }
        }.presentationDragIndicator(.visible).interactiveDismissDisabled(catalog.sharing)
            .task { await catalog.loadSocial() }
    }
}
