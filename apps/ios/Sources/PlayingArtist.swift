import SwiftUI

struct BioSource: View {
    let value: String?
    var body: some View {
        if let value, let url = URL(string: value), url.scheme == "https",
           let host = url.host, ["es.wikipedia.org", "www.last.fm"].contains(host) {
            Link(host == "es.wikipedia.org" ? "Fuente: Wikipedia" : "Fuente: Last.fm", destination: url)
                .font(.caption).foregroundStyle(RQ.muted)
        }
    }
}

struct PlayingArtist: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    @State private var profile: ArtistProfile?
    @State private var expanded = false
    @State private var loading = true
    @ScaledMetric(relativeTo: .body) private var width: CGFloat = 142
    let name: String
    let open: (String) -> Void

    private func heading(_ text: String) -> some View {
        Text(text.uppercased()).font(.footnote.bold()).tracking(1.1).foregroundStyle(RQ.muted)
            .accessibilityAddTraits(.isHeader)
    }
    var body: some View {
        let local = catalog.library.songsBy(name)
        let active = player.queue.current?.identity
        let photo = profile?.image ?? local.compactMap(\.portrait).first
        VStack(alignment: .leading, spacing: 15) {
            heading("Acerca del artista")
            Button { open(name) } label: {
                VStack(alignment: .leading, spacing: 12) {
                    Art(url: photo, icon: "User", pixels: 1080, radius: 14, colorful: photo == nil, square: false, fade: true, alignTop: true)
                        .aspectRatio(1.6, contentMode: .fit)
                        .overlay {
                            LinearGradient(colors: [.black.opacity(0.52), .clear, .clear], startPoint: .top, endPoint: .bottom)
                                .clipShape(.rect(cornerRadius: 14))
                        }
                        .overlay(alignment: .topLeading) {
                            Text("ACERCA DEL ARTISTA").font(.caption2.bold()).tracking(1.1)
                                .foregroundStyle(.white).padding(14)
                        }
                    HStack(spacing: 8) {
                        Text(profile?.name ?? name).font(.title2.bold()).multilineTextAlignment(.leading)
                        Icon("ChevronRight", 18)
                    }
                }.contentShape(Rectangle())
            }.accessibilityLabel("Ver artista: \(name)")
            if let count = profile?.listeners, count > 0 {
                Text("\(count.formatted()) oyentes en Last.fm").font(.footnote).foregroundStyle(RQ.muted)
            }
            if let bio = profile?.bio, !bio.isEmpty {
                Text(bio).font(.subheadline).lineSpacing(4).foregroundStyle(RQ.muted)
                    .lineLimit(expanded ? nil : 4).fixedSize(horizontal: false, vertical: true)
                HStack {
                    if bio.count > 155 {
                        Button(expanded ? "Ver menos" : "Ver más") { expanded.toggle() }
                            .font(.subheadline.bold()).frame(minHeight: 44)
                    }
                    Spacer()
                    BioSource(value: profile?.bioUrl)
                }
            } else if loading {
                ProgressView("Cargando información…").font(.footnote)
            } else if profile?.listeners == nil {
                Text("Sin información disponible para este artista.").font(.subheadline).foregroundStyle(RQ.muted)
            }
            if !local.isEmpty {
                heading("Tus canciones de \(name)").padding(.top, 12)
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 14) {
                        ForEach(local.indices, id: \.self) { i in
                            let song = local[i]
                            let selected = active == song.identity
                            Button {
                                if selected { player.toggle() } else { player.start(local, at: i) }
                            } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    Art(url: song.artwork, pixels: 420, radius: 9)
                                        .frame(width: width, height: width)
                                        .overlay(alignment: .bottomTrailing) {
                                            if selected {
                                                Image(systemName: player.playing ? "pause.fill" : "play.fill")
                                                    .font(.body.bold()).foregroundStyle(.white)
                                                    .frame(width: 40, height: 40).background(RQ.accent, in: Circle()).padding(8)
                                            }
                                        }
                                    Text(song.title).font(.subheadline.bold()).lineLimit(1)
                                    Text(song.album ?? name).font(.caption).foregroundStyle(RQ.muted).lineLimit(1)
                                }.frame(width: width, alignment: .leading)
                            }.accessibilityLabel("\(selected && player.playing ? "Pausar" : "Reproducir") \(song.title)")
                        }
                    }
                }.scrollClipDisabled()
            }
            if let similar = profile?.similar, !similar.isEmpty {
                heading("Similar a \(name)").padding(.top, 12)
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: 14) {
                        ForEach(similar, id: \.name) { item in
                            Button { open(item.name) } label: {
                                VStack {
                                    Avatar(name: item.name, url: item.image, size: 96)
                                    Text(item.name).font(.subheadline.bold()).lineLimit(1)
                                }.frame(width: 114)
                            }
                        }
                    }
                }
            }
        }.frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 28)
            .task(id: name) {
                defer { loading = false }
                do {
                    try await Task.sleep(for: .milliseconds(350))
                    let value = try await catalog.artistProfile(name)
                    try Task.checkCancellation()
                    profile = value
                } catch { /* Offline: the local carousel remains playable. */ }
            }
    }
}
