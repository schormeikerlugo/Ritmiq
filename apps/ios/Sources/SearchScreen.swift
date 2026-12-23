import SwiftUI

struct SearchScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @Binding var query: String
    @State private var submitted = ""
    @State private var results: SearchResponse?
    @State private var searching = false
    @State private var failed = false
    @State private var request = UUID()
    @State private var filter = "Todo"
    @FocusState private var editing: Bool

    private var term: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }
    var body: some View {
        VStack(spacing: 16) {
            SearchBox(text: $query, submit: { submit(term) }).focused($editing)
            ScrollView {
                if term.isEmpty { explore }
                else { matches }
            }.scrollDismissesKeyboard(.interactively)
        }.padding(.horizontal, 12).padding(.top, 28).musicBackground()
        .onChange(of: query) { _, value in
            if value != submitted { submitted = ""; results = nil; request = UUID(); failed = false; searching = false }
        }
        .task(id: request) {
            guard !catalog.demo, !submitted.isEmpty, results == nil else { return }
            do {
                let response = try await catalog.client.search(submitted)
                try Task.checkCancellation()
                results = response
            } catch {
                guard !Task.isCancelled else { return }
                failed = true
            }
            searching = false
        }
    }

    private func submit(_ value: String) {
        editing = false
        guard !value.isEmpty else { return }
        query = value
        submitted = value
        filter = "Todo"
        failed = false
        results = nil
        searching = !catalog.demo
        request = UUID()
    }

    private var explore: some View {
        LazyVStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Explorar").font(.system(size: 22, weight: .bold))
                Text("Descubre música nueva").font(.subheadline).foregroundStyle(RQ.muted)
            }.padding(.vertical, 16)
            if let mix = catalog.mixes.first(where: { $0.id == "auto-genre-mix" }) {
                Shelf(title: "Recomendaciones del día", subtitle: "Basadas en lo que más escuchas", songs: mix.songs)
            }
            Text("Géneros y estados de ánimo").font(.system(size: 18, weight: .bold))
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible())], spacing: 12) {
                ForEach(Self.genres, id: \.name) { genre in
                    Button { submit(genre.name) } label: {
                        LinearGradient(colors: [Color(rgb: genre.start), Color(rgb: genre.end)],
                                       startPoint: .topLeading, endPoint: .bottomTrailing)
                            .aspectRatio(1.6, contentMode: .fit)
                            .overlay(alignment: .topTrailing) { Circle().fill(.white.opacity(0.08)).offset(x: 46, y: -56) }
                            .overlay(alignment: .bottomLeading) {
                                Text(genre.name).font(.system(size: 16, weight: .bold)).foregroundStyle(.white).padding(10)
                            }.clipShape(.rect(cornerRadius: 12))
                    }.buttonStyle(PressStyle())
                }
            }
        }.padding(.bottom)
    }

    private var matches: some View {
        let library = catalog.library
        let local = library.songs.filter { $0.matches(term) }
        let ids = Set(local.map(\.identity))
        let remote = (results?.songs(in: library) ?? []).filter { !ids.contains($0.identity) }
        let channels = remote.compactMap { song -> String? in
            guard let channel = song.artist, channel.hasSuffix(" - Topic") else { return nil }
            return String(channel.dropLast(" - Topic".count))
        }
        let artists = Set(library.artists.keys).union(channels).filter { $0.localizedStandardContains(term) }.sorted()
        let lists = library.playlists.filter { $0.name.localizedStandardContains(term) }
        let tracks = filter == "Todo" || filter == "Canciones"
        let people = filter == "Todo" || filter == "Artistas"
        let collections = filter == "Todo" || filter == "Playlists"
        return LazyVStack(alignment: .leading, spacing: 12) {
            SectionTitle(title: "“\(term)”", subtitle: "Resultados de búsqueda")
            FilterChips(labels: ["Todo", "Canciones", "Artistas", "Playlists"], selected: $filter)
            if !catalog.demo && (submitted != term || failed) {
                Button(failed ? "Reintentar búsqueda" : "Buscar en Ritmiq", systemImage: "magnifyingglass") { submit(term) }
                    .foregroundStyle(RQ.accent)
            }
            if searching { ProgressView("Buscando…") }
            if tracks && !local.isEmpty {
                SectionTitle(title: "En tu biblioteca")
                LazyVStack(spacing: 4) { SongRows(songs: local) }
            }
            if tracks && !remote.isEmpty {
                SectionTitle(title: "Canciones")
                LazyVStack(spacing: 4) { SongRows(songs: remote) }
            }
            if people && !artists.isEmpty {
                SectionTitle(title: "Artistas")
                ForEach(artists, id: \.self) { ArtistRow(artist: $0) }
            }
            if collections && !lists.isEmpty {
                SectionTitle(title: "Playlists")
                ForEach(lists) { PlaylistRow(list: $0) }
            }
            if !searching && !failed && (!tracks || (local.isEmpty && remote.isEmpty)) &&
                (!people || artists.isEmpty) && (!collections || lists.isEmpty) {
                Text(catalog.demo ? "Sin coincidencias en las tres pistas de prueba." : "Sin coincidencias.")
                    .foregroundStyle(RQ.muted)
            }
        }.padding(.bottom, 24)
    }

    private static let genres: [(name: String, start: Int, end: Int)] = [
        ("Pop", 0xec4899, 0xdb2777), ("Rock", 0xdc2626, 0x7f1d1d),
        ("Indie", 0xf59e0b, 0xb45309), ("Hip-Hop", 0x8b5cf6, 0x5b21b6),
        ("Reggaetón", 0x14b8a6, 0x0f766e), ("Electrónica", 0x06b6d4, 0x0e7490),
        ("Jazz", 0xf97316, 0xc2410c), ("Salsa", 0xeab308, 0xa16207),
        ("R&B", 0xa855f7, 0x6b21a8), ("Soundtracks", 0x475569, 0x0f172a),
        ("Acústico", 0x84cc16, 0x4d7c0f), ("Latin Pop", 0xf43f5e, 0xbe123c),
        ("Metal", 0x1e293b, 0x020617), ("Clásica", 0xc2410c, 0x422006)
    ]
}
