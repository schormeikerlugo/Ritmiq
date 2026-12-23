import SwiftUI

struct MusicTabs: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @State private var selected = 0
    @State private var expanded = false
    let signOut: () -> Void

    var body: some View {
        TabView(selection: $selected) {
            stack { HomeScreen(openSearch: { selected = 1 }, signOut: signOut) }
                .tabItem { Label("Inicio", systemImage: "house.fill") }.tag(0)
            stack { SearchScreen() }
                .tabItem { Label("Buscar", systemImage: "magnifyingglass") }.tag(1)
            stack { LibraryView(library: catalog.library) }
                .tabItem { Label("Biblioteca", systemImage: "books.vertical.fill") }.tag(2)
            stack { DownloadScreen() }
                .tabItem { Label("Descargas", systemImage: "arrow.down.circle.fill") }.tag(3)
        }
        .sheet(isPresented: $expanded) {
            NowPlaying().presentationDragIndicator(.visible).catalogFeedback()
        }
        .catalogFeedback(enabled: !expanded)
    }

    private func stack<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        NavigationStack {
            content()
                .navigationDestination(for: String.self) { id in
                    if let list = catalog.library.playlists.first(where: { $0.id == id }) {
                        PlaylistView(playlist: list, songs: list.songs(in: catalog.library.lookup))
                    }
                }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { MiniPlayer(expanded: $expanded) }
    }
}

private struct HomeScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let openSearch: () -> Void
    let signOut: () -> Void

    var body: some View {
        let library = catalog.library
        ScrollView {
            VStack(alignment: .leading, spacing: 24) {
                if catalog.offline {
                    Button { Task { await catalog.refresh() } } label: {
                        Label("Biblioteca local · Reintentar conexión", systemImage: "wifi.slash")
                    }.font(.subheadline)
                }
                if let song = player.queue.current ?? library.songs.first {
                    Button {
                        if player.queue.current == nil { player.start(library.songs, at: 0) }
                        else { player.toggle() }
                    } label: {
                        HStack(spacing: 16) {
                            Art(url: song.cover_url, pixels: 420).frame(width: 108, height: 108)
                                .shadow(color: .black.opacity(0.35), radius: 12, y: 6)
                            VStack(alignment: .leading, spacing: 6) {
                                Text(player.playing ? "AHORA SUENA" : player.queue.current == nil ? "TU MÚSICA" : "CONTINÚA ESCUCHANDO")
                                    .font(.caption2.bold()).tracking(1).foregroundStyle(.white.opacity(0.8))
                                Text(song.title).font(.title3.bold()).lineLimit(2)
                                Text(song.artist ?? "Ritmiq").font(.subheadline).lineLimit(1).foregroundStyle(.secondary)
                                Image(systemName: player.playing ? "pause.circle.fill" : "play.circle.fill")
                                    .font(.title).padding(.top, 4)
                            }
                            Spacer(minLength: 0)
                        }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                            .background(LinearGradient(colors: [.indigo, violet.opacity(0.25), .blue.opacity(0.15)],
                                                       startPoint: .topLeading, endPoint: .bottomTrailing),
                                        in: .rect(cornerRadius: 22))
                    }.buttonStyle(.plain)
                } else {
                    ContentUnavailableView {
                        Label("Tu primera canción", systemImage: "waveform")
                    } description: {
                        Text("Busca una canción y toca el corazón para añadirla a Favoritas.")
                    } actions: {
                        Button("Buscar música", action: openSearch).buttonStyle(.borderedProminent)
                    }
                }
                if !library.playlists.isEmpty {
                    Text("Tus playlists").font(.title2.bold())
                    ScrollView(.horizontal, showsIndicators: false) {
                        LazyHStack(alignment: .top, spacing: 16) {
                            ForEach(library.playlists) { playlist in
                                NavigationLink(value: playlist.id) {
                                    VStack(alignment: .leading, spacing: 9) {
                                        let first = playlist.playlist_tracks.min { $0.position < $1.position }
                                        let cover = playlist.cover_url ?? first.flatMap { library.lookup[$0.track_id]?.cover_url }
                                        Art(url: playlist.is_favorites ? nil : cover,
                                            icon: playlist.is_favorites ? "heart.fill" : "music.note.list", pixels: 420)
                                            .frame(width: 138, height: 138)
                                        Text(playlist.name).font(.subheadline.bold()).lineLimit(1)
                                        Text("\(playlist.playlist_tracks.count) pistas").font(.caption).foregroundStyle(.secondary)
                                    }.frame(width: 138, alignment: .leading)
                                }.buttonStyle(.plain)
                            }
                        }
                    }
                }
                if !library.songs.isEmpty {
                    Text("Añadidas recientemente").font(.title2.bold())
                    LazyVStack(spacing: 15) { SongRows(songs: Array(library.songs.prefix(12))) }
                }
            }.padding(.horizontal, 18).padding(.vertical, 16)
        }
        .background(LinearGradient(colors: [violet.opacity(0.16), ink, ink], startPoint: .topLeading, endPoint: .bottom))
        .refreshable { await catalog.refresh() }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Label("Ritmiq", systemImage: "waveform").labelStyle(.titleAndIcon)
                    .font(.title2.bold()).foregroundStyle(violet)
            }
            ToolbarItem(placement: .topBarTrailing) {
                Menu {
                    if !catalog.demo {
                        Button("Actualizar biblioteca", systemImage: "arrow.clockwise") {
                            Task { await catalog.refresh() }
                        }.disabled(catalog.working)
                    }
                    Button(catalog.demo ? "Salir de la prueba" : "Cerrar sesión", role: .destructive, action: signOut)
                } label: { Image(systemName: "person.crop.circle").accessibilityLabel("Cuenta") }
            }
        }
    }
}

private struct SearchScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var query = ""
    @State private var submitted = ""
    @State private var response: SearchResponse?
    @State private var searching = false
    @State private var failure = false
    @State private var request = UUID()

    var body: some View {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let local = catalog.library.songs.filter { "\($0.title) \($0.artist ?? "")".localizedCaseInsensitiveContains(term) }
        List {
            if term.isEmpty {
                ContentUnavailableView("Encuentra tu música", systemImage: "magnifyingglass",
                    description: Text(catalog.demo ? "Busca entre las tres pistas locales." : "Escribe un título o artista y pulsa Buscar para consultar el servidor."))
            } else {
                if !catalog.demo {
                    Button("Buscar «\(term)» en Ritmiq", systemImage: "magnifyingglass") { submit(term) }
                }
                if !local.isEmpty { Section("En tu biblioteca") { SongRows(songs: local) } }
                if term == submitted {
                    if searching { ProgressView("Buscando…") }
                    else if failure { Text("No pudimos buscar. Vuelve a intentarlo.").foregroundStyle(.orange) }
                    else if let response {
                        Section("Resultados") { SongRows(songs: response.songs(in: catalog.library)) }
                    }
                } else if catalog.demo && local.isEmpty { ContentUnavailableView.search(text: term) }
            }
        }
        .navigationTitle("Buscar").listStyle(.plain).scrollContentBackground(.hidden).background(ink)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Canciones y artistas")
        .onSubmit(of: .search) { submit(term) }
        .task(id: request) {
            guard !submitted.isEmpty, !catalog.demo else { return }
            do {
                let result = try await catalog.client.search(submitted)
                guard !Task.isCancelled else { return }
                response = result
            } catch {
                guard !Task.isCancelled else { return }
                failure = true
            }
            searching = false
        }
    }
    private func submit(_ term: String) {
        guard !catalog.demo, !term.isEmpty else { return }
        failure = false
        response = nil
        searching = true
        submitted = term
        request = UUID()
    }
}

struct SongMenu: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @EnvironmentObject private var player: Player
    @State private var creating = false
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
            Button("Añadir a la cola", systemImage: "text.append") {
                player.enqueue(saved ?? song, next: false)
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
            Image(systemName: "ellipsis").frame(width: 40, height: 44).contentShape(Rectangle())
                .foregroundStyle(.secondary).accessibilityLabel("Opciones de \(song.title)")
        }
        .menuStyle(.borderlessButton)
        .newPlaylist(isPresented: $creating, song: song)
    }
}

struct QueueView: View {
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
                        if player.queue.index == i { Image(systemName: "waveform").foregroundStyle(violet) }
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
            }
            .navigationTitle("Cola de reproducción").navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Listo") { dismiss() } }
        }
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

private struct Feedback: ViewModifier {
    @EnvironmentObject private var catalog: Catalog
    let enabled: Bool
    func body(content: Content) -> some View {
        content.alert("Ritmiq", isPresented: Binding(get: { enabled && catalog.message != nil },
            set: { if !$0 { catalog.message = nil } })) {
            Button("Aceptar") { catalog.message = nil }
        } message: { Text(catalog.message ?? "") }
    }
}

extension View {
    func newPlaylist(isPresented: Binding<Bool>, song: Song? = nil) -> some View {
        modifier(NewPlaylist(presented: isPresented, song: song))
    }
    func catalogFeedback(enabled: Bool = true) -> some View { modifier(Feedback(enabled: enabled)) }
}
