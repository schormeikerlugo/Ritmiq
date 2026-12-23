import SwiftUI

let violet = Color(red: 0.62, green: 0.49, blue: 1)
let ink = Color(red: 0.055, green: 0.052, blue: 0.078)

@main
struct RitmiqApp: App {
    @UIApplicationDelegateAdaptor(DownloadDelegate.self) private var appDelegate
    @StateObject private var player = Player()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(player)
                .preferredColorScheme(.dark)
                .tint(violet)
                .onChange(of: phase) { _, value in
                    if value != .active { player.persist() }
                }
        }
    }
}

private struct RootView: View {
    @EnvironmentObject private var player: Player
    @State private var catalog: Catalog?
    @State private var busy = false
    @State private var email = ""
    @State private var password = ""
    @State private var failure: String?
    @State private var triedRestore = false

    var body: some View {
        Group {
            if let catalog {
                MusicTabs {
                    player.clear()
                    if !catalog.demo { player.client.signOut() }
                    self.catalog = nil
                }
                .environmentObject(catalog)
                .environmentObject(Downloads.shared)
            } else {
                signIn
            }
        }
        .task {
            guard !triedRestore else { return }
            triedRestore = true
            #if targetEnvironment(simulator)
            if ProcessInfo.processInfo.arguments.contains("-ritmiq-demo-test") { return }
            #endif
            if let owner = player.client.owner {
                busy = true
                let cached = await Catalog.cached(for: owner)
                busy = false
                if let cached {
                    open(cached, owner: owner)
                    await catalog?.refresh()
                } else { await connect(restoring: true) }
            }
        }
    }

    private var signIn: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Label("Ritmiq", systemImage: "waveform")
                    .font(.largeTitle.bold()).foregroundStyle(violet).padding(.top, 64)
                Text("Tu música, contigo.").font(.title.bold()).padding(.bottom, 14)
                if player.client.configured {
                    TextField("Correo electrónico", text: $email)
                        .keyboardType(.emailAddress).textContentType(.username)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                        .padding().background(.white.opacity(0.08), in: .rect(cornerRadius: 14))
                    SecureField("Contraseña", text: $password).textContentType(.password)
                        .padding().background(.white.opacity(0.08), in: .rect(cornerRadius: 14))
                    Button {
                        Task { await connect(restoring: false) }
                    } label: {
                        Text("Iniciar sesión").frame(maxWidth: .infinity).padding(.vertical, 7)
                    }
                    .buttonStyle(.borderedProminent).disabled(email.isEmpty || password.isEmpty)
                    if player.client.owner != nil {
                        Button("Reintentar con mi cuenta") { Task { await connect(restoring: true) } }
                    }
                }
                if busy { ProgressView("Conectando…") }
                if let failure { Text(failure).foregroundStyle(.orange).font(.callout) }
                Divider()
                Button {
                    password = ""
                    failure = nil
                    open(.demo, owner: "demo")
                } label: {
                    Label("Probar con tres pistas locales", systemImage: "play.circle.fill")
                }
                Text("Sesión de prueba sin conexión. No modifica tu biblioteca.").font(.footnote).foregroundStyle(.secondary)
            }
            .padding(26).disabled(busy)
        }
        .background(LinearGradient(colors: [violet.opacity(0.23), ink, ink], startPoint: .topLeading, endPoint: .bottom).ignoresSafeArea())
    }

    @MainActor private func connect(restoring: Bool) async {
        guard !busy else { return }
        busy = true
        failure = nil
        defer { busy = false; password = "" }
        do {
            let result = try await player.client.connect(
                email: restoring ? nil : email.trimmingCharacters(in: .whitespacesAndNewlines), password: password)
            guard let owner = player.client.owner else { throw ClientError.login }
            open(result, owner: owner)
        } catch { failure = (error as? ClientError ?? .connection).localizedDescription }
    }

    private func open(_ library: Library, owner: String) {
        Downloads.shared.activate(owner)
        player.restore(library, owner: owner)
        catalog = Catalog(library, owner: owner, client: player.client)
    }
}

struct Art: View {
    let url: String?
    var icon = "waveform"
    var pixels = 180
    @State private var artwork: UIImage?
    var body: some View {
        LinearGradient(colors: [violet, .indigo, .blue.opacity(0.4)], startPoint: .topLeading, endPoint: .bottomTrailing)
        .aspectRatio(1, contentMode: .fit)
        .overlay {
            Image(systemName: icon).resizable().scaledToFit().scaleEffect(0.48).foregroundStyle(.white.opacity(0.85))
            if let artwork { Image(uiImage: artwork).resizable().scaledToFill() }
        }
        .clipShape(.rect(cornerRadius: 12, style: .continuous))
        .accessibilityHidden(true)
        .task(id: url) {
            artwork = nil
            let image = await Artwork.shared.image(url, pixels: pixels)
            if !Task.isCancelled { artwork = image }
        }
    }
}

struct LibraryView: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var creating = false
    let library: Library
    @State private var query = ""
    var body: some View {
        let visible = query.isEmpty ? library.songs : library.songs.filter {
            "\($0.title) \($0.artist ?? "")".localizedCaseInsensitiveContains(query)
        }
        List {
            if query.isEmpty && !library.playlists.isEmpty {
                Section("Playlists") {
                    ForEach(library.playlists) { playlist in
                        NavigationLink(value: playlist.id) {
                            HStack(spacing: 14) {
                                Art(url: playlist.cover_url, icon: playlist.is_favorites ? "heart.fill" : "music.note.list")
                                    .frame(width: 56, height: 56)
                                VStack(alignment: .leading, spacing: 5) {
                                    Text(playlist.name).font(.headline).lineLimit(1)
                                    Text("\(playlist.playlist_tracks.count) pistas").font(.subheadline).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
            }
            Section("Canciones") { SongRows(songs: visible) }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden).background(ink)
        .navigationTitle("Mi biblioteca")
        .toolbar {
            Button("Nueva playlist", systemImage: "plus") { creating = true }
                .disabled(catalog.working)
        }
        .newPlaylist(isPresented: $creating)
        .refreshable { await catalog.refresh() }
        .searchable(text: $query, prompt: "Canciones y artistas")
    }
}

struct PlaylistView: View {
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    let playlist: Playlist
    let songs: [Song]
    var body: some View {
        List {
            VStack(spacing: 19) {
                Art(url: playlist.cover_url ?? songs.first?.cover_url, icon: playlist.is_favorites ? "heart.fill" : "waveform", pixels: 720)
                    .frame(width: 208, height: 208).shadow(color: violet.opacity(0.23), radius: 24)
                Text(playlist.name).font(.title.bold()).multilineTextAlignment(.center)
                Button { player.start(songs, at: 0) } label: {
                    Label("Reproducir", systemImage: "play.fill").font(.headline).padding(.horizontal, 22)
                }
                .buttonStyle(.borderedProminent).buttonBorderShape(.capsule).disabled(songs.isEmpty)
                if !catalog.demo && songs.contains(where: { $0.yt_id != nil }) {
                    let pending = songs.filter { $0.yt_id != nil && !downloads.contains($0) && !downloads.pending($0) }
                    Button {
                        downloads.start(pending, client: catalog.client)
                    } label: {
                        let label = pending.isEmpty ? (songs.contains { downloads.pending($0) } ? "Descargando…" : "Descargada") : "Descargar playlist"
                        Label(label, systemImage: "arrow.down.circle")
                    }
                    .buttonStyle(.borderless)
                    .disabled(pending.isEmpty)
                }
            }
            .frame(maxWidth: .infinity).padding(.vertical, 18)
            .listRowBackground(Color.clear)
            SongRows(songs: songs)
        }
        .listStyle(.plain).scrollContentBackground(.hidden).background(ink)
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct SongRows: View {
    let songs: [Song]
    var body: some View {
        if songs.isEmpty {
            ContentUnavailableView("Sin canciones", systemImage: "music.note")
        }
        ForEach(songs.indices, id: \.self) { offset in
            SongRow(songs: songs, offset: offset)
        }
    }
}

private struct SongRow: View {
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    let songs: [Song]
    let offset: Int
    var body: some View {
        let song = songs[offset]
        HStack(spacing: 4) {
          Button { player.start(songs, at: offset) } label: {
            HStack(spacing: 12) {
                Art(url: song.cover_url).frame(width: 50, height: 50)
                Caption(song: song)
                Spacer()
                if downloads.contains(song) {
                    Image(systemName: "arrow.down.circle.fill").foregroundStyle(.mint)
                        .accessibilityLabel("Descargada")
                }
                if player.queue.current?.identity == song.identity {
                    Image(systemName: "waveform").foregroundStyle(violet)
                } else if let value = song.duration_seconds {
                    Text(time(value)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
            }
            .contentShape(Rectangle())
          }
          .buttonStyle(.plain)
          SongMenu(song: song)
        }
    }
}

struct Caption: View {
    let song: Song
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(song.title).font(.headline).lineLimit(1)
            Text(song.artist ?? "Artista desconocido").font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
        }
    }
}

struct MiniPlayer: View {
    @EnvironmentObject private var player: Player
    @Binding var expanded: Bool
    var body: some View {
        if let song = player.queue.current {
            VStack(spacing: 6) {
                HStack(spacing: 12) {
                    Button { expanded = true } label: {
                        HStack {
                            Art(url: song.cover_url).frame(width: 44, height: 44)
                            Caption(song: song)
                            Spacer()
                        }.contentShape(Rectangle())
                    }.buttonStyle(.plain)
                    .accessibilityIdentifier("mini.open")
                    TransportButton()
                    Button { player.step() } label: { Image(systemName: "forward.end.fill").frame(width: 44, height: 44) }
                        .accessibilityLabel("Siguiente")
                }
                if player.problem != nil { Text("Error de reproducción. Pulsa reproducir para reintentar.").font(.caption).foregroundStyle(.orange) }
                Timeline(progress: player.progress, compact: true)
            }
            .padding(12).background(.ultraThinMaterial, in: .rect(cornerRadius: 18)).padding(.horizontal, 10)
        }
    }
}

private struct TransportButton: View {
    @EnvironmentObject private var player: Player
    var large = false
    var body: some View {
        Button { player.toggle() } label: {
            Image(systemName: player.playing ? "pause.fill" : "play.fill")
                .frame(width: large ? 72 : 44, height: large ? 72 : 44)
                .background(large ? violet : Color.clear, in: Circle())
        }
        .accessibilityLabel(player.playing ? "Pausar" : "Reproducir")
    }
}

private func time(_ seconds: Double) -> String {
    let n = Int(max(0, seconds))
    return String(format: "%d:%02d", n / 60, n % 60)
}

private struct Timeline: View {
    @EnvironmentObject private var player: Player
    @ObservedObject var progress: PlaybackProgress
    let compact: Bool
    @State private var scrub: Double?
    var body: some View {
        let total = max(1, player.duration)
        let value = min(progress.seconds, total)
        if compact {
            ProgressView(value: value, total: total)
        } else {
            VStack {
                Slider(value: Binding(get: { scrub ?? value }, set: { scrub = $0 }),
                       in: 0...total, onEditingChanged: { editing in
                    if !editing, let value = scrub { player.seek(value); scrub = nil }
                }).disabled(player.duration <= 0).accessibilityLabel("Posición")
                HStack {
                    Text(time(scrub ?? progress.seconds))
                    Spacer()
                    if player.buffering { ProgressView() }
                    Spacer()
                    Text(time(player.duration))
                }.font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
    }
}

struct NowPlaying: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var showQueue = false
    @EnvironmentObject private var player: Player
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        if let song = player.queue.current {
            ScrollView {
                VStack(spacing: 24) {
                    HStack {
                        Button { dismiss() } label: {
                            Label("Reproduciendo", systemImage: "chevron.down").font(.subheadline.bold())
                        }
                        Spacer()
                        SongMenu(song: song)
                    }
                    Art(url: song.cover_url, pixels: 1080).frame(maxWidth: 350).shadow(color: violet.opacity(0.2), radius: 30)
                    VStack(spacing: 6) {
                        Text(song.title).font(.title2.bold()).multilineTextAlignment(.center)
                        Text(song.artist ?? "Artista desconocido").foregroundStyle(.secondary)
                    }
                    Timeline(progress: player.progress, compact: false).id(song.id)
                    controls
                    if let problem = player.problem { Text(problem).foregroundStyle(.orange) }
                    HStack {
                        Button { catalog.toggleFavorite(song) } label: {
                            Image(systemName: catalog.library.isFavorite(song) ? "heart.fill" : "heart")
                                .font(.title2).frame(width: 44, height: 44)
                        }.accessibilityLabel("Favoritas").disabled(catalog.working)
                        Spacer()
                        Button { showQueue = true } label: {
                            Label("Cola · \(player.queue.index + 1) de \(player.queue.songs.count)", systemImage: "list.bullet")
                        }
                    }
                }
                .padding(24)
            }
            .background(LinearGradient(colors: [violet.opacity(0.25), ink], startPoint: .top, endPoint: .bottom).ignoresSafeArea())
            .sheet(isPresented: $showQueue) { QueueView() }
        }
    }

    private var controls: some View {
        HStack {
            Button { player.shuffle() } label: { Image(systemName: "shuffle").font(.body) }
                .foregroundStyle(player.queue.shuffled ? violet : .gray).accessibilityLabel("Aleatorio")
            Spacer()
            Button { player.step(back: true) } label: { Image(systemName: "backward.end.fill") }
                .accessibilityLabel("Anterior")
            Spacer()
            TransportButton(large: true)
            Spacer()
            Button { player.step() } label: { Image(systemName: "forward.end.fill") }
                .accessibilityLabel("Siguiente")
            Spacer()
            Button { player.repeatMode() } label: {
                Image(systemName: player.queue.mode == 2 ? "repeat.1" : "repeat").font(.body)
            }.foregroundStyle(player.queue.mode == 0 ? .gray : violet).accessibilityLabel("Repetición")
        }.font(.title2).buttonStyle(.plain)
    }
}
