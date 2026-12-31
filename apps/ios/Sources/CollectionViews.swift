import SwiftUI

struct LibraryView: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var catalog: Catalog
    @Binding var filter: String
    let account: () -> Void
    @State private var creating = false
    @State private var spotify = false
    @State private var searching = false
    @State private var query = ""
    @State private var alphabetical = false
    @FocusState private var searchFocused: Bool
    private var canImport: Bool {
        #if targetEnvironment(simulator)
        if catalog.demo { return ProcessInfo.processInfo.arguments.contains("-ritmiq-music-test") }
        #endif
        return !catalog.demo
    }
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
                    Text("Tu biblioteca").font(.system(size: 18, weight: .bold)).lineLimit(1).minimumScaleFactor(0.85)
                    Spacer(minLength: 0)
                    HStack(spacing: 0) {
                        Button {
                            searching.toggle()
                            if !searching { query = "" }
                        } label: { Icon(searching ? "X" : "Search").frame(width: 44, height: 44).contentShape(Rectangle()) }
                            .accessibilityLabel(searching ? "Cerrar búsqueda" : "Buscar en biblioteca")
                        if canImport {
                            Button { spotify = true } label: {
                                SpotifyLogo(size: 22).frame(width: 44, height: 44).contentShape(Rectangle())
                            }.accessibilityLabel("Importar de Spotify")
                        }
                    }
                }
                if searching {
                    SearchBox(text: $query, prompt: "Buscar en tu biblioteca").focused($searchFocused)
                        .transition(.opacity)
                        .onAppear { searchFocused = true }
                }
                FilterChips(labels: ["Playlists", "Artistas", "Descargados"], selected: $filter)
            }.padding(.horizontal, 12).padding(.top, 28).padding(.bottom, 8)
                .animation(motion.standard(0.12), value: searching)
            if filter == "Descargados" {
                DownloadScreen(query: query)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        HStack {
                            Menu {
                                Picker("Ordenar por", selection: $alphabetical) {
                                    Text("Recientes").tag(false)
                                    Text("Orden alfabético").tag(true)
                                }
                            } label: {
                                HStack(spacing: 6) {
                                    Icon("ChevronDown", 14)
                                    Text(alphabetical ? "Orden alfabético" : "Recientes")
                                }.foregroundStyle(RQ.muted).frame(minHeight: 44).contentShape(Rectangle())
                            }.accessibilityLabel("Ordenar por").accessibilityValue(alphabetical ? "Orden alfabético" : "Recientes")
                            Spacer()
                            if filter == "Playlists" {
                                Button { creating = true } label: {
                                    Icon("Plus", 22).frame(width: 44, height: 44).contentShape(Rectangle())
                                }.accessibilityLabel("Nueva playlist").disabled(catalog.working)
                            }
                        }.font(.system(size: 13)).frame(minHeight: 48)
                        Divider()
                        if filter == "Playlists" {
                            ForEach(alphabetical ? playlists.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending } : playlists) {
                                PlaylistRow(list: $0)
                            }
                            if playlists.isEmpty && query.isEmpty && canImport {
                                VStack(spacing: 12) {
                                    SpotifyLogo(size: 64)
                                    Text("Empieza tu biblioteca").font(.title2.bold())
                                    Text("Importa una playlist pública de Spotify o crea una con el botón +.")
                                        .foregroundStyle(RQ.muted).multilineTextAlignment(.center)
                                    Button("Importar playlist") { spotify = true }.buttonStyle(.borderedProminent)
                                }.frame(maxWidth: .infinity).padding(24).background(RQ.nav, in: .rect(cornerRadius: 12)).padding(.top)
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
                    }.padding(.horizontal, 16).padding(.bottom, 24)
                }.scrollDismissesKeyboard(.interactively).refreshable { await catalog.refresh() }
            }
        }.buttonStyle(PressStyle()).musicBackground().newPlaylist(isPresented: $creating)
            .sheet(isPresented: $spotify) { SpotifyImportView() }
    }
}

struct SpotifyLogo: View {
    let size: CGFloat
    var body: some View {
        Image("SpotifyLogo").renderingMode(.original).resizable().scaledToFit()
            .frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct PlaylistRow: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let list: Playlist
    var body: some View {
        let queue = player.queue
        let active = queue.current != nil && !player.controllingTV && player.jam?.following != true
            && queue.songs.count == list.playlist_tracks.count
            && queue.songs.elementsEqual(list.songs(in: catalog.library.lookup), by: { $0.identity == $1.identity })
        HStack(spacing: 12) {
            Button {
                if active { player.toggle() }
                else { player.start(list.songs(in: catalog.library.lookup), at: 0) }
            } label: {
                Art(url: list.cover_url, icon: list.is_favorites ? "Heart" : "Music", radius: 8)
                    .frame(width: 56, height: 56)
                    .overlay { PlaylistPlayIcon(active: active) }
            }.disabled(list.playlist_tracks.isEmpty)
                .accessibilityLabel(active ? (player.playing ? "Pausar \(list.name)" : "Reanudar \(list.name)") : "Reproducir \(list.name)")
            NavigationLink(value: Destination.playlist(list.id)) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(list.name).font(.system(size: 16, weight: .medium)).lineLimit(1)
                    Text(list.is_favorites ? "Playlist · Tus favoritas" : "Playlist").font(.system(size: 13)).foregroundStyle(RQ.muted)
                }.frame(maxWidth: .infinity, minHeight: 72, alignment: .leading).contentShape(Rectangle())
            }.accessibilityLabel(list.name).buttonStyle(PressStyle(scale: 0.995))
        }.buttonStyle(PressStyle())
    }
}

struct ArtistRow: View {
    @EnvironmentObject private var catalog: Catalog
    let artist: String
    var body: some View {
        NavigationLink(value: Destination.artist(artist)) {
            HStack(spacing: 12) {
                Art(url: catalog.library.artists[artist]?.compactMap(\.portrait).first, icon: "User").frame(width: 56, height: 56).clipShape(Circle())
                VStack(alignment: .leading, spacing: 5) {
                    Text(artist).font(.body.weight(.medium)).lineLimit(1)
                    Text("Artista").font(.system(size: 13)).foregroundStyle(RQ.muted)
                }
                Spacer()
            }.frame(height: 72).contentShape(Rectangle())
        }.buttonStyle(PressStyle())
    }
}

struct PlaylistView: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @State private var query = ""
    @State private var color: Color?
    @State private var sharing = false
    @State private var selecting = false
    @State private var ordering = false
    @State private var selection = Set<String>()
    @State private var compactHeader = false
    @State private var hadMini: Bool?
    let playlist: Playlist
    let songs: [Song]

    private var canOrder: Bool {
        !selecting && query.isEmpty && songs.count > 1 && songs.count == playlist.playlist_tracks.count
    }

    private func move(_ source: IndexSet, _ destination: Int) {
        guard canOrder else { return }
        catalog.moveTracks(in: playlist, songs: songs, from: source, to: destination)
    }

    private var orderButton: some View {
        Button {
            withAnimation(motion.standard()) { ordering.toggle() }
        } label: {
            Image(systemName: ordering ? "checkmark" : "arrow.up.arrow.down")
                .font(.system(size: 19, weight: .medium))
                .foregroundStyle(ordering ? RQ.trackAccent : RQ.text)
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }.accessibilityLabel(ordering ? "Terminar de ordenar" : "Ordenar canciones")
            .disabled((!canOrder || catalog.working) && !ordering)
    }

    var body: some View {
        let visible = songs.filter { $0.matches(query) }
        let cover = playlist.cover_url ?? songs.first?.artwork
        let downloadable = songs.filter { $0.yt_id != nil }
        let pending = downloadable.filter { !downloads.contains($0) && !downloads.pending($0) }
        let currentList = player.queue.current != nil && player.queue.songs.elementsEqual(visible, by: { $0.identity == $1.identity })
            && player.jam?.following != true && !player.controllingTV
        ScrollViewReader { reader in
            playlistScroll(visible, downloadable: downloadable, pending: pending, currentList: currentList, cover: cover)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { _ in
                    // Wait for List to receive its smaller viewport before scrolling.
                    let current = player.queue.current
                    defer { hadMini = current != nil }
                    if hadMini == false, let last = visible.last, last.identity == current?.identity {
                        DispatchQueue.main.async { reader.scrollTo(last.id, anchor: .bottom) }
                    }
                }
        }
    }

    private func playlistScroll(_ visible: [Song], downloadable: [Song], pending: [Song],
                                currentList: Bool, cover: String?) -> some View {
        let transferring = downloadable.contains(where: downloads.pending)
        let ready = downloadable.filter(downloads.contains).count
        let failed = downloadable.filter { downloads.failed[$0.identity] != nil }.count
        let onMove: ((IndexSet, Int) -> Void)? = canOrder && !catalog.working ? move : nil
        return List {
            VStack(spacing: 12) {
                Art(url: cover, icon: playlist.is_favorites ? "Heart" : "Music", pixels: 720, radius: 8, colorful: !playlist.is_favorites)
                    .frame(width: 180, height: 180).shadow(color: .black.opacity(0.35), radius: 16, y: 8).padding(.top, 12)
                Text(playlist.name).font(.system(size: 22, weight: .bold)).multilineTextAlignment(.center)
                    .onGeometryChange(for: Bool.self) { geometry in
                        geometry.frame(in: .named("playlist.viewport")).maxY < 8
                    } action: { compactHeader = $0 }
                Text("\(songs.count) \(songs.count == 1 ? "canción" : "canciones") · \(time(songs.reduce(0) { $0 + ($1.duration_seconds ?? 0) }))")
                    .font(.subheadline).foregroundStyle(RQ.muted)
                HStack(spacing: 4) {
                    if !downloadable.isEmpty && (!catalog.demo || transferring) {
                        Button { downloads.start(pending, client: catalog.client) } label: {
                            if transferring {
                                DownloadMark(phase: .transferring(Double(ready) / Double(downloadable.count)), size: 22)
                            }
                            else { Icon(pending.isEmpty ? "CircleCheck" : "Download", 22).foregroundStyle(pending.isEmpty ? RQ.success : RQ.text) }
                        }.frame(width: 44, height: 44).disabled(pending.isEmpty || catalog.demo)
                            .accessibilityLabel(ready == downloadable.count ? "Playlist descargada" : "Descargar playlist")
                            .accessibilityValue("\(ready) de \(downloadable.count)")
                    }
                    Button { player.shuffle() } label: {
                        Icon("Shuffle", 22).foregroundStyle(player.queue.shuffled ? RQ.accent : RQ.text).frame(width: 44, height: 44)
                    }.accessibilityLabel("Aleatorio")
                    Button {
                        selection.removeAll()
                        selecting = true
                    } label: {
                        Icon("ListChecks", 22).foregroundStyle(selecting ? RQ.trackAccent : RQ.text)
                            .frame(width: 44, height: 44).contentShape(Rectangle())
                    }.accessibilityLabel("Seleccionar canciones").disabled(visible.isEmpty || ordering)
                    if songs.count > 1 { orderButton }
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
                    Button {
                        if currentList { player.toggle() }
                        else { player.start(visible, at: player.queue.shuffled ? visible.indices.randomElement() ?? 0 : 0) }
                    } label: {
                        PlaylistPlayIcon(active: currentList, large: true)
                    }.disabled(visible.isEmpty)
                        .accessibilityLabel(currentList ? (player.playing ? "Pausar playlist" : "Reanudar playlist") : "Reproducir playlist")
                        .accessibilityIdentifier("playlist.transport")
                }.buttonStyle(PressStyle()).disabled(selecting)
                if transferring || failed > 0 {
                    HStack(spacing: 8) {
                        Text("\(ready) de \(downloadable.count) descargadas").monospacedDigit()
                        Spacer()
                        if transferring && !catalog.demo {
                            NavigationLink(value: Destination.downloads) {
                                Label("Ver cola", systemImage: "arrow.down.circle").font(.footnote.bold())
                            }.buttonStyle(.borderless).foregroundStyle(RQ.trackAccent)
                        }
                        if failed > 0 {
                            Button("Reintentar (\(failed))") {
                                downloads.start(downloadable.filter { downloads.failed[$0.identity] != nil }, client: catalog.client)
                            }.foregroundStyle(RQ.trackAccent).frame(minHeight: 44).disabled(catalog.demo)
                        }
                    }.font(.subheadline).foregroundStyle(RQ.muted)
                }
                if ordering {
                    Label(catalog.working ? "Guardando cambios…" : "Arrastra las canciones para cambiar su posición.",
                          systemImage: catalog.working ? "arrow.triangle.2.circlepath" : "line.3.horizontal")
                        .font(.subheadline).foregroundStyle(RQ.muted).frame(minHeight: 44)
                } else {
                    SearchBox(text: $query, prompt: "Buscar en esta playlist").disabled(selecting)
                }
                if visible.isEmpty {
                    if query.isEmpty { Text("Sin canciones").foregroundStyle(RQ.muted) }
                    else { ContentUnavailableView.search(text: query) }
                }
            }
            .buttonStyle(PressStyle())
            .listRowBackground(Color.clear).listRowSeparator(.hidden)
            .listRowInsets(.init(top: 0, leading: 16, bottom: 10, trailing: 16))
            .moveDisabled(true)
            ForEach(Array(visible.enumerated()), id: \.element.id) { index, song in
                Group {
                    if ordering {
                        HStack(spacing: 12) {
                            Art(url: song.artwork).frame(width: 44, height: 44)
                            SongDetails(title: song.title, artist: song.artist, duration: song.duration_seconds,
                                        active: player.queue.current?.identity == song.identity)
                        }.padding(.leading, 8).padding(.vertical, 8)
                            .accessibilityElement(children: .combine)
                            .accessibilityLabel(song.title).accessibilityValue("\(index + 1) de \(visible.count)")
                    } else {
                        SongRow(song: song, selection: selecting ? $selection : nil, songs: visible, offset: index, move: onMove)
                    }
                }
                .padding(.bottom, index == visible.count - 1 ? 22 : 0)
                .listRowBackground(Color.clear).listRowSeparator(.hidden)
                .listRowInsets(.init(top: 2, leading: 16, bottom: 2, trailing: 16))
            }.onMove(perform: onMove)
        }
        .listStyle(.plain).scrollContentBackground(.hidden)
        .environment(\.defaultMinListRowHeight, 0)
        .environment(\.editMode, .constant(ordering ? .active : .inactive))
        .accessibilityIdentifier("playlist.list")
        .onChange(of: canOrder) { _, enabled in if !enabled { ordering = false } }
        .coordinateSpace(name: "playlist.viewport")
        .scrollDismissesKeyboard(.interactively)
        .safeAreaInset(edge: .bottom, spacing: selecting ? 12 : 0) {
            ZStack {
                if selecting { selectionBar(visible).transition(motion.rise) }
            }.animation(motion.emphasized(0.2), value: selecting)
        }
        .navigationTitle(compactHeader ? playlist.name : "")
        .musicNavigationBar(compact: compactHeader)
        .toolbar {
            if compactHeader {
                ToolbarItemGroup(placement: .topBarTrailing) {
                    if canOrder { orderButton }
                    if !ordering {
                        Button { selecting.toggle(); selection.removeAll() } label: {
                            Icon(selecting ? "X" : "ListChecks", 22).frame(width: 44, height: 44).contentShape(Rectangle())
                        }.foregroundStyle(RQ.text).disabled(visible.isEmpty && !selecting)
                            .accessibilityLabel(selecting ? "Cancelar selección" : "Seleccionar canciones")
                    }
                }
            }
        }
        .background(LinearGradient(colors: [color ?? RQ.accent.opacity(0.38), RQ.base], startPoint: .top,
                                   endPoint: .init(x: 0.5, y: 0.55)).ignoresSafeArea())
        .task(id: cover) {
            let next = await Artwork.shared.dominant(cover)
            guard !Task.isCancelled else { return }
            withAnimation(motion.standard(0.6)) { color = next }
        }
        .sheet(isPresented: $sharing) { ShareMusicSheet(music: .init(playlist: playlist, songs: songs)) }
    }

    private func finishSelection() {
        selecting = false
        selection.removeAll()
    }

    private func selectionBar(_ visible: [Song]) -> some View {
        let chosen = visible.filter { selection.contains($0.identity) }
        let all = !visible.isEmpty && chosen.count == visible.count
        let pending = chosen.filter { $0.yt_id != nil && !downloads.contains($0) && !downloads.pending($0) }
        let canQueue = !player.controllingTV && player.jam?.following != true
        return HStack(spacing: 0) {
            Button {
                selection = all ? [] : Set(visible.map(\.identity))
            } label: {
                HStack(spacing: 4) {
                    SelectionMark(selected: all)
                    Text("\(chosen.count)/\(visible.count)").font(.subheadline.monospacedDigit().bold())
                }.frame(minHeight: 44).contentShape(Rectangle())
            }.accessibilityLabel(all ? "Deseleccionar todas" : "Seleccionar todas")
                .accessibilityValue("\(chosen.count) de \(visible.count)")
            Spacer(minLength: 0)
            if canQueue {
                Button {
                    player.start(chosen, at: 0)
                    finishSelection()
                } label: { Icon("Play", 19, filled: true).frame(width: 44, height: 44).contentShape(Rectangle()) }
                    .accessibilityLabel("Reproducir selección").disabled(chosen.isEmpty)
                Button {
                    player.append(chosen)
                    finishSelection()
                } label: { Icon("ListPlus", 22).frame(width: 44, height: 44).contentShape(Rectangle()) }
                    .accessibilityLabel("Añadir selección a la cola").disabled(chosen.isEmpty)
            }
            if !catalog.demo {
                Button {
                    downloads.start(pending, client: catalog.client)
                    finishSelection()
                } label: { Icon("ArrowDownToLine", 21).frame(width: 44, height: 44).contentShape(Rectangle()) }
                    .accessibilityLabel("Descargar selección").disabled(pending.isEmpty)
            }
            Button(action: finishSelection) {
                Icon("X", 20).frame(width: 44, height: 44).contentShape(Rectangle())
            }.accessibilityLabel("Salir de selección")
        }.buttonStyle(.plain).padding(.horizontal, 12).padding(.vertical, 4)
            .background(RQ.nav).overlay(alignment: .top) { RQ.border.frame(height: 1) }
    }
}
