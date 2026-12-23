import SwiftUI

struct LibraryView: View {
    @EnvironmentObject private var catalog: Catalog
    @Binding var filter: String
    let account: () -> Void
    @State private var creating = false
    @State private var searching = false
    @State private var query = ""
    @State private var alphabetical = false
    var body: some View {
        let library = catalog.library
        let playlists = library.playlists.filter { query.isEmpty || $0.name.localizedStandardContains(query) }
        let artists = library.artists.keys.filter { query.isEmpty || $0.localizedStandardContains(query) }
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 12) {
                    Button(action: account) {
                        Avatar(name: catalog.name, url: catalog.profile?.avatar_url, size: 36)
                    }.accessibilityLabel("Cuenta")
                    Text("Tu biblioteca").font(.system(size: 18, weight: .bold)).lineLimit(1)
                    Spacer(minLength: 0)
                    Button {
                        searching.toggle()
                        if !searching { query = "" }
                    } label: { Icon(searching ? "X" : "Search").frame(width: 36, height: 44) }
                        .accessibilityLabel("Buscar en biblioteca")
                    Button { creating = true } label: { Icon("Plus", 24).frame(width: 36, height: 44) }
                        .accessibilityLabel("Nueva playlist").disabled(catalog.working)
                }
                if searching { SearchBox(text: $query, prompt: "Buscar en tu biblioteca") }
                FilterChips(labels: ["Playlists", "Artistas", "Descargados"], selected: $filter)
            }.padding(.horizontal, 12).padding(.top, 28).padding(.bottom, 8)
            if filter == "Descargados" {
                DownloadScreen(query: query)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        Button { alphabetical.toggle() } label: {
                            HStack {
                                Image(systemName: "arrow.up.arrow.down")
                                Text(alphabetical ? "Orden alfabético" : "Recientes")
                            }.font(.system(size: 13)).foregroundStyle(RQ.muted).frame(height: 48)
                        }
                        Divider()
                        if filter == "Playlists" {
                            ForEach(alphabetical ? playlists.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending } : playlists) {
                                PlaylistRow(list: $0)
                            }
                            if playlists.isEmpty && query.isEmpty {
                                Button("Nueva playlist", systemImage: "plus") { creating = true }.padding(.vertical, 16)
                            }
                            if !query.isEmpty { SongRows(songs: library.songs.filter { $0.matches(query) }) }
                        } else {
                            let sorted = artists.sorted { a, b in
                                if alphabetical { return a.localizedStandardCompare(b) == .orderedAscending }
                                return (library.artistOrder[a] ?? 0) < (library.artistOrder[b] ?? 0)
                            }
                            ForEach(sorted, id: \.self) { ArtistRow(artist: $0) }
                            if sorted.isEmpty { Text("Sin artistas").foregroundStyle(RQ.muted).padding(.vertical) }
                        }
                    }.padding(.horizontal, 16).padding(.bottom)
                }.refreshable { await catalog.refresh() }
            }
        }.buttonStyle(PressStyle()).musicBackground().newPlaylist(isPresented: $creating)
    }
}

struct PlaylistRow: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let list: Playlist
    var body: some View {
        HStack(spacing: 12) {
            Button { player.start(list.songs(in: catalog.library.lookup), at: 0) } label: {
                Art(url: list.cover_url, icon: list.is_favorites ? "Heart" : "Music", radius: 8)
                    .frame(width: 56, height: 56)
                    .overlay { Icon("Play", 14, filled: true).foregroundStyle(.white).frame(width: 26, height: 26).background(.black.opacity(0.5), in: Circle()) }
            }.disabled(list.playlist_tracks.isEmpty).accessibilityLabel("Reproducir \(list.name)")
            NavigationLink(value: Destination.playlist(list.id)) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(list.name).font(.system(size: 16, weight: .medium)).lineLimit(1)
                    Text(list.is_favorites ? "Playlist · Tus favoritas" : "Playlist").font(.system(size: 13)).foregroundStyle(RQ.muted)
                }.frame(maxWidth: .infinity, minHeight: 72, alignment: .leading).contentShape(Rectangle())
            }.accessibilityLabel(list.name)
        }.buttonStyle(PressStyle())
    }
}

struct ArtistRow: View {
    @EnvironmentObject private var catalog: Catalog
    let artist: String
    var body: some View {
        NavigationLink(value: Destination.artist(artist)) {
            HStack(spacing: 12) {
                Art(url: catalog.library.artists[artist]?.first?.cover_url, icon: "User").frame(width: 56, height: 56).clipShape(Circle())
                VStack(alignment: .leading, spacing: 5) {
                    Text(artist).font(.body.weight(.medium)).lineLimit(1)
                    Text("Artista").font(.system(size: 13)).foregroundStyle(RQ.muted)
                }
                Spacer()
            }.frame(height: 72).contentShape(Rectangle())
        }.buttonStyle(PressStyle())
    }
}

struct ArtistScreen: View {
    @EnvironmentObject private var catalog: Catalog
    let artist: String
    var body: some View {
        let songs = catalog.library.artists[artist] ?? []
        ScrollView {
            LazyVStack(spacing: 12) {
                Art(url: songs.first?.cover_url, icon: "User", pixels: 720).frame(width: 180, height: 180).clipShape(Circle())
                Text(artist).font(.title.bold())
                SongRows(songs: songs)
            }.padding(.horizontal, 12)
        }.navigationBarTitleDisplayMode(.inline).musicBackground()
    }
}

struct PlaylistView: View {
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var color: Color?
    @State private var sharing = false
    let playlist: Playlist
    let songs: [Song]

    var body: some View {
        let visible = songs.filter { $0.matches(query) }
        let cover = playlist.cover_url ?? songs.first?.cover_url
        let downloadable = songs.filter { $0.yt_id != nil }
        let pending = downloadable.filter { !downloads.contains($0) && !downloads.pending($0) }
        ScrollView {
            LazyVStack(spacing: 12) {
                Art(url: cover, icon: playlist.is_favorites ? "Heart" : "Music", pixels: 720, radius: 8, colorful: !playlist.is_favorites)
                    .frame(width: 180, height: 180).shadow(color: .black.opacity(0.35), radius: 16, y: 8).padding(.top, 32)
                Text(playlist.name).font(.system(size: 22, weight: .bold)).multilineTextAlignment(.center)
                Text("\(songs.count) canciones · \(time(songs.reduce(0) { $0 + ($1.duration_seconds ?? 0) }))")
                    .font(.subheadline).foregroundStyle(RQ.muted)
                HStack(spacing: 4) {
                    if !catalog.demo && !downloadable.isEmpty {
                        Button { downloads.start(pending, client: catalog.client) } label: {
                            if downloadable.contains(where: { downloads.pending($0) }) && pending.isEmpty { ProgressView() }
                            else { Icon(pending.isEmpty ? "CircleCheck" : "Download", 22).foregroundStyle(pending.isEmpty ? RQ.success : RQ.text) }
                        }.frame(width: 44, height: 44).disabled(pending.isEmpty).accessibilityLabel("Descargar playlist")
                    }
                    Button { player.shuffle() } label: {
                        Icon("Shuffle", 22).foregroundStyle(player.queue.shuffled ? RQ.accent : RQ.text).frame(width: 44, height: 44)
                    }.accessibilityLabel("Aleatorio")
                    Menu {
                        if catalog.socialAvailable && (!downloadable.isEmpty || catalog.demo && !songs.isEmpty) {
                            Button("Compartir con amigos", systemImage: "paperplane") { sharing = true }
                        }
                        Button("Añadir a la cola") { player.append(visible) }.disabled(visible.isEmpty)
                        Button("Reproducir descargadas") {
                            player.start(visible.filter { catalog.demo || downloads.contains($0) }, at: 0)
                        }.disabled(!visible.contains { catalog.demo || downloads.contains($0) })
                    } label: { Icon("MoreHorizontal", 22).frame(width: 44, height: 44) }.accessibilityLabel("Opciones de playlist")
                    Spacer()
                    Button { player.start(visible, at: player.queue.shuffled ? visible.indices.randomElement() ?? 0 : 0) } label: {
                        Icon("Play", 24, filled: true).foregroundStyle(.white).frame(width: 56, height: 56).background(RQ.accent, in: Circle())
                    }.disabled(visible.isEmpty).accessibilityLabel("Reproducir playlist")
                }.buttonStyle(PressStyle())
                SearchBox(text: $query, prompt: "Buscar en esta playlist")
                SongRows(songs: visible)
            }.padding(.horizontal, 16).padding(.bottom, 24)
        }
        .overlay(alignment: .topLeading) {
            Button { dismiss() } label: {
                Icon("ArrowLeft").foregroundStyle(.white).frame(width: 44, height: 44).background(.black.opacity(0.35), in: Circle())
            }.padding(12).accessibilityLabel("Volver")
        }
        .background(LinearGradient(colors: [color ?? RQ.accent.opacity(0.38), RQ.base], startPoint: .top,
                                   endPoint: .init(x: 0.5, y: 0.55)).ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .task(id: cover) { color = await Artwork.shared.dominant(cover) }
        .sheet(isPresented: $sharing) { ShareMusicSheet(music: .init(playlist: playlist, songs: songs)) }
    }
}
