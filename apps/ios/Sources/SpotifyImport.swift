import SwiftUI

struct SpotifySource: Equatable {
    let id: String
    var link: String { "https://open.spotify.com/playlist/\(id)" }

    init?(_ input: String) {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines)
        let candidate: String
        if text.hasPrefix("spotify:playlist:") {
            candidate = String(text.dropFirst("spotify:playlist:".count))
        } else {
            guard let url = URL(string: text), url.scheme?.lowercased() == "https",
                  url.host?.lowercased() == "open.spotify.com", url.user == nil, url.password == nil, url.port == nil
            else { return nil }
            var parts = url.path.split(separator: "/")
            if parts.first?.hasPrefix("intl-") == true { parts.removeFirst() }
            guard parts.count == 2, parts[0] == "playlist" else { return nil }
            candidate = String(parts[1])
        }
        guard candidate.range(of: "^[A-Za-z0-9]{16,64}$", options: .regularExpression) != nil else { return nil }
        id = candidate
    }
}

struct SpotifyPlaylist: Decodable {
    let name: String
    let coverUrl: String?
    let tracks: [Track]

    struct Track: Decodable, Hashable {
        let title: String
        let artist: String
        let durationMs: Double?

        func match(_ results: SearchResponse) -> Song? {
            let candidates = results.items.filter { !$0.id.isEmpty }
            let hit = candidates.first { $0.uploader?.localizedCaseInsensitiveContains("topic") == true } ?? candidates.first
            guard let hit else { return nil }
            return Song(id: "yt:\(hit.id)", title: title, artist: artist, cover_url: hit.thumbnail,
                        yt_id: hit.id, duration_seconds: hit.duration ?? durationMs.map { $0 / 1000 })
        }
    }
}

struct SpotifyReview {
    let rows: [Song?]
    let duplicates: Set<Int>
    let songs: [Song]
    let missing: Int

    init(_ list: SpotifyPlaylist, matches: [SpotifyPlaylist.Track: Song]) {
        var seen = Set<String>()
        var repeated = Set<Int>()
        let rows = list.tracks.enumerated().map { index, track -> Song? in
            guard let song = matches[track] else { return nil }
            guard seen.insert(song.identity).inserted else { repeated.insert(index); return nil }
            return song
        }
        self.rows = rows
        duplicates = repeated
        songs = rows.compactMap { $0 }
        missing = rows.count - songs.count - repeated.count
    }

    func chosen(excluding ids: Set<String>) -> [Song] { songs.filter { !ids.contains($0.identity) } }
}

@MainActor
struct SpotifyImportView: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.dismiss) private var dismiss
    @State private var input = ""
    @State private var preview: SpotifyPlaylist?
    @State private var matches: [SpotifyPlaylist.Track: Song] = [:]
    @State private var excluded = Set<String>()
    @State private var completed = 0
    @State private var warning: String?
    @State private var operation: Task<Void, Never>?
    @State private var saving = false
    @FocusState private var focused: Bool
    private var source: SpotifySource? { SpotifySource(input) }

    var body: some View {
        let review = preview.map { SpotifyReview($0, matches: matches) }
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 4) {
                    if let preview, let review {
                        header(preview, review).padding(.bottom, 8)
                        ForEach(preview.tracks.indices, id: \.self) { i in
                            trackRow(preview.tracks[i], index: i, review: review)
                        }
                    } else { linkForm }
                }.padding(16)
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if let preview, let review {
                    footer(preview, review)
                }
            }
            .musicBackground().navigationTitle("Importar de Spotify").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Cancelar") { operation?.cancel(); dismiss() }.disabled(saving) }
        }.presentationDragIndicator(.visible).interactiveDismissDisabled(saving).onDisappear { operation?.cancel() }
    }

    private var linkForm: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                SpotifyLogo(size: 36)
                Text("Playlist pública").font(.title2.bold())
            }
            Text("Pega el enlace de Spotify para buscar hasta 100 canciones en YouTube. Podrás elegir cuáles guardar.")
                .font(.subheadline).foregroundStyle(RQ.muted)
            TextField("Enlace de Spotify", text: $input)
                .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                .focused($focused).padding().background(RQ.card, in: .rect(cornerRadius: 8))
                .submitLabel(.search).onSubmit { if source != nil && operation == nil { load() } }
                .disabled(operation != nil)
            if !input.isEmpty && source == nil { Text("Usa un enlace de open.spotify.com/playlist/…").font(.footnote) }
            if let warning { Text(warning).font(.subheadline).foregroundStyle(RQ.warning) }
            if operation != nil { ProgressView("Abriendo playlist…") }
            else {
                Button { load() } label: { Text("Ver playlist").frame(maxWidth: .infinity, minHeight: 34) }
                    .buttonStyle(.borderedProminent).buttonBorderShape(.capsule).disabled(source == nil)
            }
        }
    }

    private func header(_ list: SpotifyPlaylist, _ review: SpotifyReview) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 14) {
                Art(url: list.coverUrl, icon: "Music", pixels: 240, radius: 8, colorful: true).frame(width: 76, height: 76)
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        SpotifyLogo(size: 16)
                        Text("Playlist de Spotify").font(.caption.weight(.medium)).foregroundStyle(RQ.muted)
                    }
                    Text(list.name).font(.title2.bold()).lineLimit(2)
                    Text(list.tracks.count == 1 ? "1 canción" : "\(list.tracks.count) canciones")
                        .font(.subheadline).foregroundStyle(RQ.muted)
                }
            }
            if operation == nil && !review.songs.isEmpty {
                HStack {
                    Text("Canciones").font(.headline)
                    Spacer()
                    Button(excluded.isEmpty ? "Deseleccionar todas" : "Seleccionar todas") {
                        excluded = excluded.isEmpty ? Set(review.songs.map(\.identity)) : []
                    }.font(.subheadline.weight(.medium)).foregroundStyle(RQ.trackAccent).frame(minHeight: 44)
                }
            }
            Divider()
        }
    }

    private func trackRow(_ track: SpotifyPlaylist.Track, index: Int, review: SpotifyReview) -> some View {
        let song = review.rows[index]
        let selected = song.map { !excluded.contains($0.identity) } ?? false
        let state = review.duplicates.contains(index) ? "Repetida" : operation != nil && !saving ? "Buscando…" : "Sin coincidencia"
        return Button {
            guard let song else { return }
            if selected { excluded.insert(song.identity) } else { excluded.remove(song.identity) }
        } label: {
            HStack(spacing: 12) {
                Art(url: song?.cover_url).frame(width: 44, height: 44)
                    .overlay {
                        if song?.cover_url == nil {
                            Text("\(index + 1)").font(.subheadline.monospacedDigit()).foregroundStyle(RQ.muted)
                                .frame(maxWidth: .infinity, maxHeight: .infinity).background(RQ.card, in: .rect(cornerRadius: 4))
                        }
                    }
                SongDetails(title: track.title, artist: track.artist, duration: track.durationMs.map { $0 / 1000 })
                if song != nil { SelectionMark(selected: selected) }
                else { Text(state).font(.caption).foregroundStyle(RQ.muted).fixedSize() }
            }.padding(.horizontal, 6).padding(.vertical, 8).contentShape(Rectangle())
        }.buttonStyle(PressStyle()).disabled(song == nil || operation != nil)
            .accessibilityLabel(track.title).accessibilityValue(song == nil ? state : track.artist)
            .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func footer(_ list: SpotifyPlaylist, _ review: SpotifyReview) -> some View {
        let songs = review.chosen(excluding: excluded)
        return VStack(spacing: 8) {
            if let warning { Text(warning).font(.subheadline).foregroundStyle(RQ.warning) }
            if saving { ProgressView("Guardando en tu biblioteca…") }
            else if operation != nil {
                ProgressView("Buscando en YouTube · \(completed)/\(list.tracks.count)", value: Double(completed), total: Double(list.tracks.count))
            } else {
                if review.missing > 0 {
                    Button("Reintentar búsquedas pendientes (\(review.missing))") { find(list) }
                        .font(.subheadline).foregroundStyle(RQ.trackAccent)
                }
                Button { save(list, songs) } label: {
                    Text("Guardar playlist · \(songs.count)").font(.headline).frame(maxWidth: .infinity, minHeight: 34)
                }.buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                    .disabled(songs.isEmpty || catalog.working)
                    .accessibilityLabel("Guardar playlist").accessibilityValue("\(songs.count) canciones")
            }
        }.padding(16).frame(maxWidth: .infinity).background(RQ.nav)
            .overlay(alignment: .top) { RQ.border.frame(height: 1) }
    }

    private func load() {
        guard let source else { return }
        focused = false
        warning = nil
        operation = Task {
            do {
                let list: SpotifyPlaylist
                #if targetEnvironment(simulator)
                if catalog.demo {
                    list = SpotifyPlaylist(name: "Pulso verde", coverUrl: nil, tracks: catalog.library.songs.map {
                        .init(title: $0.title, artist: "Ritmiq", durationMs: 16000)
                    })
                } else { list = try await catalog.client.spotify(source, owner: catalog.owner) }
                #else
                list = try await catalog.client.spotify(source, owner: catalog.owner)
                #endif
                try Task.checkCancellation()
                guard !list.tracks.isEmpty else { warning = "La playlist no muestra canciones públicas."; operation = nil; return }
                preview = list
                find(list)
            } catch {
                warning = error as? ClientError == .pending ? ClientError.pending.localizedDescription :
                    "No pudimos abrir la playlist. Comprueba que sea pública y que tengas conexión."
                operation = nil
            }
        }
    }

    private func resolve(_ track: SpotifyPlaylist.Track) async -> Song? {
        if catalog.demo { return catalog.library.songs.first { $0.title == track.title } }
        guard catalog.client.owner == catalog.owner, !Task.isCancelled,
              let result = try? await catalog.client.search("\(track.artist) \(track.title) Topic") else { return nil }
        return track.match(result)
    }

    private func find(_ list: SpotifyPlaylist) {
        warning = nil
        var seen = Set<SpotifyPlaylist.Track>()
        let pending = list.tracks.filter { matches[$0] == nil && seen.insert($0).inserted }
        completed = list.tracks.count - pending.count
        operation = Task {
            defer { operation = nil }
            for index in stride(from: 0, to: pending.count, by: 2) {
                guard !Task.isCancelled else { return }
                let first = pending[index]
                async let a = resolve(first)
                if index + 1 < pending.count {
                    let second = pending[index + 1]
                    async let b = resolve(second)
                    matches[second] = await b
                    completed += 1
                }
                matches[first] = await a
                completed += 1
            }
        }
    }

    private func save(_ list: SpotifyPlaylist, _ songs: [Song]) {
        guard let source else { return }
        saving = true
        warning = nil
        operation = Task {
            defer { saving = false; operation = nil }
            do {
                try await catalog.importCollection(key: "spotify.\(source.id)", name: list.name, cover: list.coverUrl, songs: songs)
                dismiss()
            } catch { warning = "No se pudo confirmar la copia. Vuelve a guardar para continuar." }
        }
    }
}
