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

@MainActor
struct SpotifyImportView: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.dismiss) private var dismiss
    @State private var input = ""
    @State private var preview: SpotifyPlaylist?
    @State private var matches: [SpotifyPlaylist.Track: Song] = [:]
    @State private var completed = 0
    @State private var warning: String?
    @State private var operation: Task<Void, Never>?
    @State private var saving = false
    @FocusState private var focused: Bool
    private var source: SpotifySource? { SpotifySource(input) }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if let preview { review(preview) }
                    else {
                        Text("Pega el enlace de una playlist pública. Spotify muestra hasta 100 canciones. Buscaremos las versiones de YouTube antes de guardar.")
                            .foregroundStyle(RQ.muted)
                        TextField("Enlace de Spotify", text: $input)
                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                            .focused($focused).padding().background(RQ.nav, in: .rect(cornerRadius: 12))
                            .disabled(operation != nil)
                        if !input.isEmpty && source == nil { Text("Usa un enlace de open.spotify.com/playlist/…").font(.footnote) }
                        Button("Ver playlist") { load() }.buttonStyle(.borderedProminent).tint(RQ.accent)
                            .disabled(source == nil || operation != nil)
                    }
                    if let warning { Text(warning).font(.subheadline).foregroundStyle(RQ.warning) }
                    if operation != nil && (preview == nil || saving) { ProgressView(saving ? "Guardando en tu biblioteca…" : "Abriendo playlist…") }
                    if let preview {
                        ForEach(preview.tracks.indices, id: \.self) { i in
                            let track = preview.tracks[i]
                            HStack {
                                Text("\(i + 1)").font(.caption.monospacedDigit()).foregroundStyle(RQ.muted)
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(track.title).font(.body.weight(.medium))
                                    Text(track.artist).font(.footnote).foregroundStyle(RQ.muted)
                                }.lineLimit(1)
                                Spacer()
                                if matches[track] != nil {
                                    Image(systemName: "checkmark.circle.fill").foregroundStyle(RQ.hover).accessibilityLabel("Encontrada")
                                } else if operation == nil || saving {
                                    Text("Sin coincidencia").font(.caption).foregroundStyle(RQ.muted)
                                }
                            }
                        }
                    }
                }.padding(20)
            }.musicBackground().navigationTitle("Importar de Spotify").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Cancelar") { operation?.cancel(); dismiss() }.disabled(saving) }
        }.interactiveDismissDisabled(saving).onDisappear { operation?.cancel() }
    }

    @ViewBuilder private func review(_ list: SpotifyPlaylist) -> some View {
        let songs = uniqueSongs(list)
        HStack(spacing: 14) {
            Art(url: list.coverUrl, icon: "Music").frame(width: 72, height: 72)
            VStack(alignment: .leading) {
                Text(list.name).font(.title2.bold())
                Text("\(list.tracks.count) canciones · Hasta 100").font(.footnote).foregroundStyle(RQ.muted)
            }
        }
        if operation != nil && !saving {
            ProgressView("Buscando en YouTube · \(completed)/\(list.tracks.count)", value: Double(completed), total: Double(list.tracks.count))
        } else if !saving {
            Text("Se guardarán \(songs.count) canciones sin repetir, en el orden original.").font(.subheadline).foregroundStyle(RQ.muted)
            if list.tracks.contains(where: { matches[$0] == nil }) {
                Button("Reintentar búsquedas pendientes") { find(list) }
            }
            Button("Guardar playlist") { save(list, songs) }.buttonStyle(.borderedProminent).tint(RQ.accent)
                .disabled(songs.isEmpty || catalog.working)
        }
    }

    private func uniqueSongs(_ list: SpotifyPlaylist) -> [Song] {
        var seen = Set<String>()
        return list.tracks.compactMap { matches[$0] }.filter { seen.insert($0.identity).inserted }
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
