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
        let text = reliable && synced?.isEmpty == false ? synced : (plain?.isEmpty == false ? plain : synced)
        var lines = [Line]()
        for raw in (text ?? "").components(separatedBy: .newlines) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            var times = [Double]()
            while line.first == "[", let end = line.firstIndex(of: "]") {
                let stamp = line[..<end].dropFirst().split(separator: ":")
                guard stamp.count == 2, let min = Int(stamp[0]), min >= 0,
                      let sec = Double(stamp[1]), (0..<60).contains(sec) else { break }
                times.append(Double(min) * 60 + sec)
                line = String(line[line.index(after: end)...]).trimmingCharacters(in: .whitespaces)
            }
            guard !line.isEmpty else { continue }
            if times.isEmpty || !reliable { lines.append(Line(seconds: nil, text: line)) }
            else { lines += times.map { Line(seconds: $0, text: line) } }
        }
        let timed = lines.filter { $0.seconds != nil }
        return timed.isEmpty ? lines : timed.sorted { ($0.seconds ?? 0) < ($1.seconds ?? 0) }
    }

    static func active(in lines: [Line], at seconds: Double) -> Int? {
        var low = 0, high = lines.count
        while low < high {
            let mid = (low + high) / 2
            if let time = lines[mid].seconds, time <= seconds { low = mid + 1 }
            else { high = mid }
        }
        return low > 0 ? low - 1 : nil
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
    @State private var active: Int?
    @State private var manual = false
    @Environment(\.accessibilityVoiceOverEnabled) private var voiceOver
    private var synced: Bool { lines.first?.seconds != nil }
    var body: some View {
        GeometryReader { geo in
            ScrollViewReader { proxy in
                ZStack(alignment: .bottom) {
                    if lines.isEmpty {
                        Text(status).font(.headline).foregroundStyle(RQ.muted)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        ScrollView(showsIndicators: false) {
                            LazyVStack(alignment: .leading, spacing: 8) {
                                ForEach(lines.indices, id: \.self) { i in
                                    line(i).id(i)
                                }
                            }.padding(.vertical, synced ? max(0, geo.size.height / 2 - 22) : 24)
                        }
                        .mask {
                            LinearGradient(stops: [
                                .init(color: .clear, location: 0),
                                .init(color: .black, location: 0.09),
                                .init(color: .black, location: manual ? 0.75 : 0.91),
                                .init(color: .clear, location: manual ? 0.92 : 1)
                            ], startPoint: .top, endPoint: .bottom)
                        }
                        .simultaneousGesture(DragGesture(minimumDistance: 10).onChanged { gesture in
                            if synced && abs(gesture.translation.height) > 8 { manual = true }
                        })
                        .onChange(of: active, initial: true) { _, index in
                            guard !manual, !voiceOver, let index else { return }
                            withAnimation(motion.standard(0.32)) { proxy.scrollTo(index, anchor: .center) }
                        }
                        if manual {
                            Button {
                                manual = false
                                withAnimation(motion.standard(0.32)) { proxy.scrollTo(active ?? 0, anchor: .center) }
                            } label: { Text("Volver a la letra actual").frame(minHeight: 32) }
                                .buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                                .font(.subheadline.bold()).padding(.bottom, 8)
                        }
                    }
                }
            }
        }.padding(.vertical, 12)
        .onChange(of: progress.seconds) { _, seconds in
            if !player.playing || player.controllingTV { update(seconds) }
        }
        .task(id: synced && motion.active && player.playing && !player.buffering && !player.controllingTV) {
            guard synced, motion.active, player.playing, !player.buffering, !player.controllingTV else { return }
            while !Task.isCancelled {
                update(player.lyricPosition)
                do { try await Task.sleep(for: .milliseconds(motion.lowPower ? 200 : 80)) } catch { return }
            }
        }
        .task {
            #if targetEnvironment(simulator)
            if catalog.demo && ProcessInfo.processInfo.arguments.contains("-ritmiq-karaoke-test") {
                lines = (0..<16).map { .init(seconds: Double($0), text: "Verso \($0 + 1) de \(song.title)") }
                update(progress.seconds)
                return
            }
            #endif
            guard !catalog.demo else { status = "Pista instrumental"; return }
            do {
                let data = try await catalog.client.lyrics(song)
                try Task.checkCancellation()
                lines = data.lines(for: song)
                update(progress.seconds)
                status = data.instrumental == true ? "Pista instrumental" : "Letra no disponible"
            } catch { status = "No se pudo cargar la letra." }
        }
    }

    private func update(_ seconds: Double) {
        let next = Lyrics.active(in: lines, at: seconds)
        if next != active { active = next }
    }

    @ViewBuilder private func line(_ i: Int) -> some View {
        let current = active == i
        let distant = synced && !manual && abs((active ?? 0) - i) > 2
        let text = Text(lines[i].text).font(.title2.bold()).multilineTextAlignment(.leading)
            .foregroundStyle(current || !synced ? RQ.text : RQ.muted)
            .opacity(distant ? 0.78 : 1)
            .shadow(color: current ? RQ.accent.opacity(0.35) : .clear, radius: 10)
            .scaleEffect(current || !motion.effects || !synced ? 1 : 0.92, anchor: .leading)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .animation(motion.standard(), value: current)
            .animation(motion.standard(), value: distant)
            .contentShape(Rectangle())
        if let seconds = lines[i].seconds, player.jam?.following != true {
            Button {
                manual = false
                player.seek(seconds)
                update(seconds)
            } label: { text }
                .accessibilityValue(time(seconds))
                .accessibilityAddTraits(current ? .isSelected : [])
        } else { text }
    }
}
