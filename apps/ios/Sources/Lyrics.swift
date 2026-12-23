import SwiftUI

struct Lyrics: Decodable {
    let synced: String?
    let plain: String?
    let duration: Double?
    let instrumental: Bool?
    struct Line {
        let seconds: Double?
        let text: String
    }

    func lines(for song: Song) -> [Line] {
        let reliable = abs((duration ?? song.duration_seconds ?? 0) - (song.duration_seconds ?? duration ?? 0)) <= 3
        let text = reliable ? synced ?? plain : plain ?? synced
        return (text ?? "").components(separatedBy: .newlines).compactMap { raw in
            let parts = raw.split(separator: "]", maxSplits: 1, omittingEmptySubsequences: false)
            let line = String(parts.last ?? "").trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty else { return nil }
            if parts.count == 2, parts[0].first == "[" {
                let stamp = parts[0].dropFirst().split(separator: ":")
                if stamp.count == 2, let min = Double(stamp[0]), let sec = Double(stamp[1]) {
                    return Line(seconds: reliable ? min * 60 + sec : nil, text: line)
                }
                return nil
            }
            return Line(seconds: nil, text: line)
        }
    }
}

struct LyricsPanel: View {
    @Environment(\.motion) private var motion
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    let song: Song
    @ObservedObject var progress: PlaybackProgress
    @State private var lines = [Lyrics.Line]()
    @State private var status = "Buscando letra…"
    var body: some View {
        let active = lines.lastIndex { ($0.seconds ?? .infinity) <= progress.seconds }
        LazyVStack(alignment: .leading, spacing: 16) {
            if lines.isEmpty { Text(status).foregroundStyle(RQ.muted) }
            ForEach(lines.indices, id: \.self) { i in
                Button { if let seconds = lines[i].seconds { player.seek(seconds) } } label: {
                    Text(lines[i].text).font(.title3.bold()).multilineTextAlignment(.leading)
                        .foregroundStyle(active == i ? RQ.text : RQ.muted)
                        .animation(motion.standard(), value: active == i)
                }.disabled(lines[i].seconds == nil)
            }
        }.task {
            guard !catalog.demo else { status = "Pista instrumental"; return }
            do {
                let data = try await catalog.client.lyrics(song)
                lines = data.lines(for: song)
                status = data.instrumental == true ? "Pista instrumental" : "Letra no disponible"
            } catch { status = "No se pudo cargar la letra." }
        }
    }
}
