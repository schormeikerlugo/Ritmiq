import SwiftUI

struct SongEditor: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.dismiss) private var dismiss
    let song: Song
    @State private var draft: MetadataDraft
    @State private var access: MetadataAccess?
    @State private var share = false
    @State private var busy = false
    @State private var searching = false
    @State private var notice: String?
    @State private var matches = [MusicCandidate]()
    @State private var restore = false
    @State private var identifying = false

    init(song: Song) {
        self.song = song
        _draft = State(initialValue: MetadataDraft(song))
    }

    private var ready: Bool {
        (catalog.demo || access != nil) && !busy && !searching && draft.valid &&
        (share ? !draft.cleanArtist.isEmpty : draft.changed(song))
    }
    private var preview: String? { draft.cover == song.cover_url ? song.artwork : draft.cover }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    HStack(spacing: 16) {
                        Art(url: preview, pixels: 420, radius: 10).frame(width: 92, height: 92)
                        VStack(alignment: .leading, spacing: 5) {
                            Text(draft.cleanTitle.isEmpty ? "Sin título" : draft.cleanTitle).font(.title3.bold()).lineLimit(3)
                            Text(draft.cleanArtist.isEmpty ? "Sin artista" : draft.cleanArtist).foregroundStyle(RQ.muted)
                            if let seconds = song.duration_seconds { Text(time(seconds)).font(.caption.monospacedDigit()) }
                        }
                    }
                    VStack(alignment: .leading, spacing: 14) {
                        field("Título", value: $draft.title)
                        field("Artista", value: $draft.artist)
                        field("Álbum", value: $draft.album)
                    }
                    if !catalog.demo {
                        actions
                        if !matches.isEmpty { candidates }
                        if let access, song.yt_id != nil {
                            Toggle(access.can_edit ? "Publicar en el catálogo" : "Proponer al administrador", isOn: $share)
                            Text(share ? "Se comparten título, artista y álbum. Tu portada es personal." :
                                "Los cambios se guardarán solo en tu biblioteca.").preferenceHint()
                            if share && draft.cleanArtist.isEmpty { Text("Añade el artista para compartir.").preferenceHint() }
                        }
                        if access?.can_restore == true {
                            Button("Restaurar original", role: .destructive) { restore = true }.frame(minHeight: 44)
                        }
                    }
                    if let notice { Text(notice).font(.subheadline).foregroundStyle(RQ.muted) }
                    if busy || searching { ProgressView() }
                }.padding(20).disabled(busy || searching)
            }
            .scrollDismissesKeyboard(.interactively).musicBackground()
            .navigationTitle("Editar canción").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancelar") { dismiss() }.disabled(busy) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Guardar") { save(share ? (access?.can_edit == true ? "catalog" : "suggest") : "personal") }
                        .disabled(!ready)
                }
            }
            .confirmationDialog("¿Recuperar los datos originales de tu biblioteca?", isPresented: $restore, titleVisibility: .visible) {
                Button("Restaurar original", role: .destructive) { save("restore") }
            }
            .task {
                guard !catalog.demo else { return }
                do {
                    let value: MetadataAccess = try await catalog.client.liveRows("rpc/music_access", owner: catalog.owner,
                        body: ["p_track": song.id])
                    guard value.title == song.title, value.artist == song.artist, value.album == song.album,
                          value.cover_url == song.cover_url else { throw ClientError.conflict }
                    access = value
                } catch { notice = "Actualiza la biblioteca y vuelve a abrir el editor." }
            }
        }.interactiveDismissDisabled(busy)
    }

    private func field(_ label: String, value: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.subheadline.bold()).foregroundStyle(RQ.muted)
            TextField(label, text: value, axis: .vertical).autocorrectionDisabled().lineLimit(1...4)
                .padding(13).background(RQ.nav, in: .rect(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(RQ.border))
        }
    }

    private var actions: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { search(true) } label: {
                Label("Identificar automáticamente", systemImage: "sparkles")
                    .frame(maxWidth: .infinity, minHeight: 32)
            }.buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
            Button("Buscar portada", systemImage: "magnifyingglass") { search(false) }.frame(minHeight: 44)
            if let yt = song.yt_id, song.hasCustomCover || draft.cover != song.cover_url {
                Button("Usar la automática") { draft.cover = "https://i.ytimg.com/vi/\(yt)/hqdefault.jpg" }
                    .frame(minHeight: 44)
            }
        }.disabled(!draft.valid)
    }

    private var candidates: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(identifying ? "Elige la versión correcta" : "Elige una portada").font(.headline)
            Text("Comprueba los cambios antes de guardar.").preferenceHint()
            ForEach(Array(matches.enumerated()), id: \.offset) { _, item in
                Button {
                    if identifying {
                        draft.title = item.title
                        draft.artist = item.artist
                        draft.album = item.album ?? draft.album
                        if !song.hasCustomCover && draft.cover == song.cover_url { draft.cover = item.cover }
                    } else { draft.cover = item.cover }
                } label: {
                    HStack(spacing: 12) {
                        Art(url: item.coverSmall ?? item.cover, pixels: 180, radius: 6).frame(width: 58, height: 58)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.title).font(.subheadline.bold())
                            Text([item.artist, item.album, item.durationSeconds.map(time)].compactMap { $0 }.joined(separator: " · "))
                                .font(.caption).foregroundStyle(RQ.muted)
                        }
                        Spacer()
                        if draft.cover == item.cover { Image(systemName: "checkmark.circle.fill").foregroundStyle(RQ.trackAccent) }
                    }.multilineTextAlignment(.leading).contentShape(Rectangle())
                }.buttonStyle(PressStyle())
            }
        }
    }

    private func search(_ identify: Bool) {
        searching = true; notice = nil; matches = []; identifying = identify
        Task {
            defer { searching = false }
            do {
                matches = try await catalog.client.candidates(draft, duration: song.duration_seconds)
                if matches.isEmpty { notice = "Sin coincidencias. Prueba otro título o artista." }
            } catch { notice = "No se pudo consultar el servidor de música." }
        }
    }

    private func save(_ action: String) {
        busy = true
        Task {
            defer { busy = false }
            do {
                try await catalog.edit(song, draft: draft, access: access, action: action)
                dismiss()
            } catch { notice = "No se guardaron los cambios. Actualiza la biblioteca y vuelve a intentarlo." }
        }
    }
}

struct MusicReview: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var analysis: MusicAnalysis?
    @State private var selection = [MusicAnalysis.Change]()
    @State private var decision: MusicAnalysis.Proposal?
    @State private var showing = "safe"
    @State private var notice: String?
    @State private var busy = false
    @State private var edit: Song?
    @State private var query = ""
    private var matches: [MusicAnalysis.Change] {
        (analysis?.changes ?? []).filter {
            $0.kind == showing && (query.isEmpty || "\($0.title) \($0.artist ?? "") \($0.proposed) \($0.performer ?? "")".localizedStandardContains(query))
        }
    }
    var body: some View {
        LazyVStack(alignment: .leading, spacing: 15) {
            if busy { ProgressView("Revisando biblioteca…") }
            if let notice { Text(notice).font(.subheadline).foregroundStyle(RQ.muted) }
            if let report = analysis {
                summary(report)
                if showing == "inbox" {
                    ForEach(report.inbox) { item in
                        Button { decision = item } label: {
                            comparison(before: item.previous ?? item.yt_id, artist: item.previous_artist,
                                       after: item.title, performer: [item.artist,item.album].compactMap { $0 }.joined(separator: " · "))
                        }.buttonStyle(PressStyle())
                    }
                } else {
                    let visible = matches
                    SearchBox(text: $query, prompt: "Buscar título o artista")
                    if visible.isEmpty { Text("No hay cambios en esta sección.").preferenceHint() }
                    if showing == "safe" && visible.count > 1 {
                        Button("Aplicar \(visible.count) correcciones visibles") { selection = visible }
                            .buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                    }
                    ForEach(visible) { change in
                        VStack(alignment: .leading, spacing: 5) {
                            comparison(before: change.title, artist: change.artist, after: change.proposed, performer: change.performer)
                            HStack {
                                Button("Aplicar") { selection = [change] }.buttonStyle(.bordered)
                                if let song = catalog.library.lookup[change.id] { Button("Editar") { edit = song } }
                            }.frame(minHeight: 44)
                        }
                        Divider()
                    }
                }
            } else if !busy { Button("Volver a consultar") { Task { await load() } } }
        }.disabled(busy)
        .task { await load() }
        .sheet(item: $edit, onDismiss: { Task { await load() } }) { SongEditor(song: $0) }
        .confirmationDialog("¿Aplicar \(selection.count) correcciones a tu biblioteca?",
            isPresented: Binding(get: { !selection.isEmpty }, set: { if !$0 { selection = [] } }),
            titleVisibility: .visible, presenting: selection) { items in
                Button("Confirmar") { perform { try await catalog.apply(items) } }
            } message: { _ in Text("Podrás recuperar los datos originales desde Editar canción.") }
        .confirmationDialog("Revisar propuesta para el catálogo",
            isPresented: Binding(get: { decision != nil }, set: { if !$0 { decision = nil } }),
            titleVisibility: .visible, presenting: decision) { item in
                Button("Publicar") { decide(item, true) }
                Button("Descartar", role: .destructive) { decide(item, false) }
            } message: { item in Text("\(item.artist) · \(item.title)") }
    }
    @ViewBuilder private func summary(_ report: MusicAnalysis) -> some View {
        let safe = report.changes.filter { $0.kind == "safe" }.count
        PreferenceGroup("\(report.total) canciones analizadas") {
            LabeledContent("Identificadas", value: "\(report.matched)")
            LabeledContent("Ediciones protegidas", value: "\(report.protected)")
            LabeledContent("Sin identificar", value: "\(report.unknown)")
            Text("Solo se aplican los cambios que apruebes. La música descargada se conserva.").preferenceHint()
        }
        Picker("Revisión", selection: $showing) {
            Text("Seguras · \(safe)").tag("safe")
            Text("Revisar · \(report.changes.count - safe)").tag("review")
            if !report.inbox.isEmpty { Text("Propuestas · \(report.inbox.count)").tag("inbox") }
        }.pickerStyle(.segmented)
    }
    private func comparison(before: String, artist: String?, after: String, performer: String?) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text([before,artist].compactMap { $0 }.joined(separator: " · ")).font(.footnote).foregroundStyle(RQ.muted)
            Label([after,performer].compactMap { $0 }.joined(separator: " · "), systemImage: "arrow.turn.down.right")
                .font(.body.weight(.medium)).foregroundStyle(RQ.text)
        }.frame(maxWidth: .infinity, alignment: .leading).multilineTextAlignment(.leading)
    }
    private func load() async {
        busy = true
        defer { busy = false }
        do {
            analysis = try await catalog.client.liveRows("rpc/music_review", owner: catalog.owner, body: [:])
            if showing == "inbox" && analysis?.inbox.isEmpty == true { showing = "safe" }
        } catch { notice = "No se pudo consultar la biblioteca."; analysis = nil }
    }
    private func perform(_ action: @escaping @MainActor () async throws -> Void) {
        busy = true
        Task {
            do { try await action(); notice = "Cambios guardados." }
            catch { notice = "No se aplicaron los cambios. Revisa la lista actualizada." }
            await load()
        }
    }
    private func decide(_ proposal: MusicAnalysis.Proposal, _ approve: Bool) {
        perform {
            try await catalog.client.live("rpc/music_decide", owner: catalog.owner,
                body: ["p_id": proposal.id, "p_approve": approve])
        }
    }
}
