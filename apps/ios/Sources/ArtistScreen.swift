import SwiftUI

struct ArtistScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let artist: String
    @State private var profile: ArtistProfile?
    @State private var retry = 0
    @State private var failed = false
    @State private var expanded = false
    @State private var confirm = false
    @State private var progress: Int?
    @State private var result: String?
    @State private var saving: Task<Void, Never>?

    var body: some View {
        let local = catalog.library.songsBy(artist)
        let top = DiscoveryTrack.playable(profile?.topTracks ?? [], artist: artist, library: catalog.library)
        let songs = top.isEmpty ? local : top
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                header(profile?.image ?? local.compactMap(\.portrait).first)
                VStack(alignment: .leading, spacing: 18) {
                    if failed {
                        Button("Reintentar carga del perfil", systemImage: "arrow.clockwise") { retry += 1 }
                    } else if profile == nil && !catalog.demo { ProgressView("Cargando artista…") }
                    HStack(spacing: 14) {
                        Button { player.start(songs, at: 0) } label: {
                            Label("Reproducir", systemImage: "play.fill").font(.subheadline.bold()).padding(.vertical, 4)
                        }.buttonStyle(.borderedProminent).buttonBorderShape(.capsule).disabled(songs.isEmpty)
                        if let profile, !profile.albums.isEmpty {
                            if let progress {
                                Button("Cancelar · \(progress)/\(profile.albums.count)") { saving?.cancel() }
                            } else {
                                Button("Guardar discografía", systemImage: "plus") { confirm = true }
                                    .font(.subheadline.bold()).disabled(catalog.working)
                            }
                        }
                    }
                    if let result { Text(result).font(.footnote).foregroundStyle(RQ.muted) }
                    if !top.isEmpty {
                        SectionTitle(title: "Populares")
                        LazyVStack(spacing: 4) { SongRows(songs: top) }
                    }
                    if let profile, !profile.albums.isEmpty { albums(profile) }
                    if let bio = profile?.bio, !bio.isEmpty {
                        SectionTitle(title: "Acerca de")
                        Text(bio).font(.subheadline).lineSpacing(4).foregroundStyle(RQ.muted).lineLimit(expanded ? nil : 4)
                        if bio.count > 160 { Button(expanded ? "Ver menos" : "Leer más") { expanded.toggle() } }
                        BioSource(value: profile?.bioUrl)
                    }
                    if !local.isEmpty {
                        SectionTitle(title: "En tu biblioteca")
                        LazyVStack(spacing: 4) { SongRows(songs: local) }
                    } else if top.isEmpty && profile?.albums.isEmpty == true {
                        Text("No hay canciones disponibles para este artista.").foregroundStyle(RQ.muted)
                    }
                }.padding(.horizontal, 16)
            }.padding(.bottom, 24)
        }.musicBackground().musicNavigationBar()
            .task(id: retry) {
                guard profile == nil else { return }
                failed = false
                do {
                    let name = artist.hasSuffix(" - Topic") ? String(artist.dropLast(8)) : artist
                    profile = try await catalog.artistProfile(name)
                } catch { if !Task.isCancelled { failed = true } }
            }
            .confirmationDialog("Guardar discografía", isPresented: $confirm, titleVisibility: .visible) {
                Button("Guardar álbumes") { if let profile { save(profile) } }
            } message: {
                Text("Se creará una playlist por cada álbum disponible de \(artist) (\(profile?.albums.count ?? 0) en total). Los álbumes ya guardados se omitirán.")
            }
            .onDisappear { saving?.cancel() }
    }

    private func header(_ image: String?) -> some View {
        ZStack(alignment: .bottomLeading) {
            Art(url: image, icon: "User", pixels: 960, radius: 0, colorful: image == nil, square: false, alignTop: true)
                .frame(maxWidth: .infinity).frame(height: 254).clipped()
            LinearGradient(colors: [.clear, .black.opacity(0.86)], startPoint: .top, endPoint: .bottom)
            VStack(alignment: .leading, spacing: 8) {
                Text("ARTISTA").font(.caption.bold()).tracking(1.5)
                Text(profile?.name ?? artist).font(.largeTitle.bold()).lineLimit(2).minimumScaleFactor(0.7)
                if let tags = profile?.tags, !tags.isEmpty {
                    Text(tags.joined(separator: "  ·  ")).font(.subheadline).lineLimit(2)
                }
                if let listeners = profile?.listeners {
                    Text("\(listeners.formatted()) oyentes en Last.fm").font(.caption.weight(.medium))
                }
            }.foregroundStyle(.white).padding(18)
        }.frame(height: 254)
    }

    @ViewBuilder private func albums(_ value: ArtistProfile) -> some View {
        SectionTitle(title: "Álbumes")
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: 14) {
                ForEach(value.albums, id: \.self) { album in
                    NavigationLink(value: Destination.album(value.name, album)) {
                        VStack(alignment: .leading, spacing: 8) {
                            Art(url: album.coverUrl, icon: "Music", pixels: 420).frame(width: 142, height: 142)
                            Text(album.title).font(.subheadline.bold()).lineLimit(2)
                        }.frame(width: 142)
                    }.buttonStyle(PressStyle()).accessibilityLabel("Álbum \(album.title)")
                }
            }
        }
    }

    private func save(_ value: ArtistProfile) {
        progress = 0
        result = nil
        saving = Task {
            defer { progress = nil; saving = nil }
            var count = 0
            var errors = [String]()
            for (index, album) in value.albums.enumerated() {
                guard !Task.isCancelled else { break }
                do {
                    let detail = try await catalog.resolveAlbum(artist: value.name, title: album.title)
                    try Task.checkCancellation()
                    if !catalog.library.playlists.contains(where: { $0.name == "\(detail.artist) – \(detail.album)" }) {
                        try await catalog.saveAlbum(detail)
                        count += 1
                    }
                } catch { if !Task.isCancelled { errors.append(album.title) } }
                progress = index + 1
            }
            result = (Task.isCancelled ? "Guardado cancelado. " : "") + "Playlists creadas: \(count)." +
                (errors.isEmpty ? "" : " No se guardaron: " + errors.joined(separator: ", "))
        }
    }
}

struct AlbumScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let artist: String
    let album: ArtistProfile.Album
    @State private var detail: AlbumDetail?
    @State private var failed = false
    @State private var retry = 0
    @State private var saveFailed = false

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 16) {
                Art(url: detail?.coverUrl ?? album.coverUrl, icon: "Music", pixels: 720, radius: 12)
                    .frame(width: 216, height: 216)
                Text(detail?.album ?? album.title).font(.title.bold()).multilineTextAlignment(.center)
                Text(artist + ((detail?.year ?? album.year).map { " · \($0)" } ?? "")).foregroundStyle(RQ.muted)
                if let detail {
                    let songs = catalog.albumSongs(detail)
                    let saved = catalog.library.playlists.contains { $0.name == "\(detail.artist) – \(detail.album)" }
                    HStack {
                        Button("Reproducir", systemImage: "play.fill") { player.start(songs, at: 0) }
                            .buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                        Button(saved ? "Guardado" : "Guardar álbum", systemImage: saved ? "checkmark" : "plus") {
                            Task {
                                saveFailed = false
                                do { try await catalog.saveAlbum(detail) } catch { saveFailed = true }
                            }
                        }.disabled(catalog.working || saved)
                    }.disabled(songs.isEmpty)
                    if saveFailed { Text("No se pudo guardar el álbum. Inténtalo otra vez.").foregroundStyle(RQ.warning) }
                    LazyVStack(spacing: 4) { SongRows(songs: songs) }
                } else if failed {
                    Button("Reintentar carga del álbum", systemImage: "arrow.clockwise") { retry += 1 }
                } else { ProgressView("Buscando canciones…") }
            }.padding(16).padding(.bottom, 8)
        }.musicBackground().musicNavigationBar()
            .task(id: retry) {
                failed = false
                do { detail = try await catalog.resolveAlbum(artist: artist, title: album.title) }
                catch { if !Task.isCancelled { failed = true } }
            }
    }
}
