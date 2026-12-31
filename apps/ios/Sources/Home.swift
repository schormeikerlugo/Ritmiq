import SwiftUI

struct RecommendationResponse: Decodable {
    struct Track: Decodable {
        let ytId: String
        let title: String
        let artist: String?
        let thumbnail: String?
        let duration: Double?
    }
    let tracks: [Track]
    let seed: String?
    func songs(in library: Library) -> [Song] {
        SearchResponse(items: tracks.map {
            .init(id: $0.ytId, title: $0.title, uploader: $0.artist, thumbnail: $0.thumbnail, duration: $0.duration)
        }).songs(in: library)
    }
}

struct Mix: Identifiable {
    let id: String
    let title: String
    let subtitle: String
    let songs: [Song]
}

struct ListeningEvent: Decodable {
    let track_id: String?
    let yt_id: String?
    let title: String?
    let artist: String?
    let cover_url: String?
    let duration_seconds: Double?
    let duration_played_seconds: Double?
    let played_at: String

    func song(in library: Library) -> Song? {
        if let track_id, let saved = library.lookup[track_id] { return saved }
        guard let yt_id, !yt_id.isEmpty else { return nil }
        return library.byVideo[yt_id] ?? Song(id: "yt:" + yt_id, title: title ?? "Sin título", artist: artist,
            cover_url: cover_url, yt_id: yt_id, duration_seconds: duration_seconds)
    }
}

struct ListeningSummary {
    var playedSeconds = 0
    var latest: Song?
    var unfinished = [Song]()
    var top = [Song]()
    var artists = [String]()

    init(_ events: [ListeningEvent] = [], library: Library? = nil, now: Date = Date(), days: Int = 30) {
        guard let library else { return }
        let cutoff = now.addingTimeInterval(-Double(days) * 86400)
        let iso = ISO8601DateFormatter()
        let precise = ISO8601DateFormatter()
        precise.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        var counts = [String: Int]()
        var artistCounts = [String: Int]()
        for event in events {
            let date = precise.date(from: event.played_at) ?? iso.date(from: event.played_at)
            if let date, date >= cutoff {
                let heard = event.duration_played_seconds ?? 0
                playedSeconds += max(0, Int(heard > 0 ? heard : (event.duration_seconds ?? 0)))
            }
            guard let song = event.song(in: library) else { continue }
            if latest == nil { latest = song }
            if let played = event.duration_played_seconds, let duration = event.duration_seconds,
               played >= 30, played < duration * 0.8, unfinished.count < 8,
               !unfinished.contains(where: { $0.identity == song.identity }) { unfinished.append(song) }
            guard let date, date >= cutoff else { continue }
            if counts[song.identity] == nil { top.append(song) }
            counts[song.identity, default: 0] += 1
            if let artist = song.artist, !artist.isEmpty {
                artistCounts[ArtistName.display(artist), default: 0] += 1
            }
        }
        top = Array(top.sorted { counts[$0.identity, default: 0] > counts[$1.identity, default: 0] }.prefix(12))
        artists = artistCounts.keys.sorted { artistCounts[$0, default: 0] > artistCounts[$1, default: 0] }.prefix(10).map { $0 }
    }
}

struct HomeScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @EnvironmentObject private var player: Player
    let libraryAction: () -> Void
    let search: () -> Void

    static func greeting(hour: Int) -> String {
        switch hour {
        case 6..<12: "Buenos días"
        case 12..<20: "Buenas tardes"
        default: "Buenas noches"
        }
    }

    var body: some View {
        let library = catalog.library
        let saved = catalog.demo ? library.songs : library.songs.filter(downloads.contains)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 32) {
                VStack(alignment: .leading, spacing: 4) {
                    TimelineView(.periodic(from: .now, by: 60)) { context in
                        let greeting = Self.greeting(hour: Calendar.current.component(.hour, from: context.date))
                        Text(greeting + (catalog.profile == nil ? "" : ", \(catalog.name)"))
                            .font(.system(size: 48, weight: .bold)).tracking(-1.44).lineSpacing(10)
                            .fixedSize(horizontal: false, vertical: true).padding(.vertical, 7)
                            .accessibilityAddTraits(.isHeader)
                    }
                    Text("¿Qué quieres escuchar hoy?").foregroundStyle(RQ.muted)
                }
                if catalog.offline {
                    Button("Biblioteca local · Reintentar conexión", systemImage: "wifi.slash") {
                        Task { await catalog.refresh() }
                    }.font(.subheadline)
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 180), spacing: 8)], spacing: 8) {
                    Button(action: libraryAction) { tile("Tu biblioteca", icon: "Library") }
                    ForEach(library.playlists.prefix(5)) { list in
                        NavigationLink(value: Destination.playlist(list.id)) {
                            tile(list.name, icon: list.is_favorites ? "Heart" : "Music", url: list.cover_url)
                        }
                    }
                }.buttonStyle(PressStyle())
                HomeStats(store: catalog.streaks)
                let resume = catalog.summary.unfinished
                let current = player.queue.current.map { [$0] } ?? []
                Shelf(title: "Continúa escuchando", subtitle: "Retoma donde lo dejaste",
                      songs: current + resume.filter { $0.identity != current.first?.identity }, resume: true)
                Shelf(title: "Tus más escuchados", subtitle: "Últimos 30 días", songs: catalog.summary.top)
                ForEach(catalog.mixes) { mix in
                    Shelf(title: mix.title, subtitle: mix.subtitle, songs: mix.songs)
                }
                if !catalog.summary.artists.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        SectionTitle(title: "Tus artistas", subtitle: "Los que más escuchas")
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(spacing: 16) {
                                ForEach(catalog.summary.artists, id: \.self) { artist in
                                    NavigationLink(value: Destination.artist(artist)) {
                                        VStack {
                                            Art(url: library.artists[artist]?.compactMap(\.portrait).first, icon: "User", pixels: 420)
                                                .frame(width: 132, height: 132).clipShape(Circle())
                                            Text(artist).font(.subheadline.bold()).lineLimit(1)
                                        }.frame(width: 132)
                                    }.buttonStyle(PressStyle())
                                }
                            }
                        }
                    }
                }
                Shelf(title: "Descargados", subtitle: "Disponibles sin conexión", songs: Array(saved.prefix(12)))
                if library.songs.isEmpty && catalog.summary.top.isEmpty {
                    Button(action: search) {
                        HStack(spacing: 12) {
                            Icon("Music").foregroundStyle(RQ.muted)
                            VStack(alignment: .leading, spacing: 6) {
                                Text("Aún no has escuchado nada").font(.headline)
                                Text("Busca una canción para empezar.").font(.subheadline).foregroundStyle(RQ.muted)
                            }
                        }.frame(maxWidth: .infinity, alignment: .leading).padding(16)
                            .background(RQ.accent.opacity(0.10), in: .rect(cornerRadius: 8))
                            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(RQ.accent.opacity(0.55), style: StrokeStyle(dash: [4, 3])))
                    }.buttonStyle(PressStyle())
                } else if saved.isEmpty && catalog.summary.top.isEmpty {
                    Shelf(title: "Tu biblioteca", subtitle: "Añadidas recientemente", songs: Array(library.songs.prefix(12)))
                }
            }.padding(.horizontal, 12).padding(.top, 28).padding(.bottom, 32)
        }.musicBackground().refreshable { await catalog.refresh() }
            .task(id: catalog.summary.latest?.identity) { await catalog.loadMixes() }
    }

    private func tile(_ title: String, icon: String, url: String? = nil) -> some View {
        HStack(spacing: 8) {
            Art(url: url, icon: icon, colorful: true).frame(width: 44, height: 44)
            Text(title).font(.system(size: 14, weight: .semibold)).lineLimit(1)
            Spacer(minLength: 0)
        }.padding(9).padding(.trailing, 6).background(RQ.text.opacity(0.06), in: .rect(cornerRadius: 4))
    }
}

struct SectionTitle: View {
    let title: String
    var subtitle: String? = nil
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: 18, weight: .bold)).accessibilityAddTraits(.isHeader)
            if let subtitle { Text(subtitle).font(.subheadline).foregroundStyle(RQ.muted) }
        }
    }
}

struct Shelf: View {
    @EnvironmentObject private var player: Player
    let title: String
    let subtitle: String
    let songs: [Song]
    var resume = false
    var body: some View {
        if !songs.isEmpty {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    SectionTitle(title: title, subtitle: subtitle)
                    Spacer()
                    Button { player.start(songs, at: 0) } label: {
                        Icon("Play", 14, filled: true).foregroundStyle(.white).frame(width: 32, height: 32)
                            .background(RQ.accent, in: Circle()).frame(width: 44, height: 44)
                    }.buttonStyle(PressStyle()).accessibilityLabel("Reproducir \(title)")
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 12) {
                        ForEach(songs.indices, id: \.self) { i in
                            let song = songs[i]
                            Button {
                                if resume && player.queue.current?.identity == song.identity { player.toggle() }
                                else { player.start(songs, at: i) }
                            } label: {
                                VStack(alignment: .leading, spacing: 10) {
                                    Art(url: song.artwork, pixels: 420).frame(width: 132, height: 132)
                                        .overlay(alignment: .bottomTrailing) {
                                            let playing = resume && player.playing && player.queue.current?.identity == song.identity
                                            Icon(playing ? "Pause" : "Play", 14, filled: true).foregroundStyle(.white)
                                                .frame(width: 32, height: 32).background(RQ.accent, in: Circle()).padding(8)
                                        }
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(song.title).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                                        Text(song.artist ?? "—").font(.caption).lineLimit(1).foregroundStyle(RQ.muted)
                                    }
                                }.padding(9).frame(width: 150, alignment: .leading)
                                    .background(RQ.text.opacity(0.03), in: .rect(cornerRadius: 8))
                            }.buttonStyle(PressStyle())
                        }
                    }.scrollTargetLayout()
                }.scrollTargetBehavior(.viewAligned)
            }
        }
    }
}
