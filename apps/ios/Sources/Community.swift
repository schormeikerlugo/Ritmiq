import SwiftUI

struct Profile: Decodable, Identifiable {
    let user_id: String
    let username: String?
    let display_name: String?
    let avatar_url: String?
    let show_activity: Bool?
    var id: String { user_id }
    var name: String {
        if let display_name, !display_name.isEmpty { return display_name }
        return username ?? "Ritmiq"
    }
}

struct Presence: Decodable, Identifiable {
    let user_id: String
    let title: String?
    let artist: String?
    let yt_id: String?
    let cover_url: String?
    let expires_at: String
    var id: String { user_id }
    var song: Song? {
        guard let yt_id, !yt_id.isEmpty else { return nil }
        return Song(id: "yt:" + yt_id, title: title ?? "Sin título", artist: artist, cover_url: cover_url,
                    yt_id: yt_id, duration_seconds: nil)
    }
}

struct SharedItem: Decodable, Identifiable {
    let id: String
    let title: String?
    let artist: String?
    let yt_id: String?
    let cover_url: String?
    let playlist_name: String?
    let read_at: String?
    var song: Song? {
        guard let yt_id, !yt_id.isEmpty else { return nil }
        return Song(id: "yt:" + yt_id, title: title ?? "Sin título", artist: artist, cover_url: cover_url,
                    yt_id: yt_id, duration_seconds: nil)
    }
}

struct FriendsScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var section = "Amigos"
    @State private var term = ""
    @State private var selected: Profile?
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                Text("Amigos").font(.system(size: 24, weight: .bold)).accessibilityAddTraits(.isHeader)
                HStack(spacing: 12) {
                    Icon("Radio", 22).foregroundStyle(RQ.hover).frame(width: 40, height: 40)
                        .background(RQ.accent.opacity(0.25), in: Circle())
                    VStack(alignment: .leading, spacing: 3) {
                        Text("Escuchen juntos").font(.subheadline.bold())
                        Text("Jam disponible en la PWA").font(.caption).foregroundStyle(RQ.muted)
                    }
                    Spacer(minLength: 0)
                    Link("Abrir web", destination: URL(string: "https://ritmiq.app")!)
                        .font(.subheadline.bold()).padding(.horizontal, 12).frame(height: 36)
                        .foregroundStyle(.white).background(RQ.accent, in: Capsule())
                }.padding(12).background(RQ.accent.opacity(0.12), in: .rect(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(RQ.accent.opacity(0.25)))
                FilterChips(labels: ["Amigos", "Actividad", "Solicitudes", "Buscar", "Compartido"], selected: $section, social: true)
                Divider()
                if catalog.demo {
                    Text("Inicia sesión con tu cuenta para ver a tus amigos y su actividad.").foregroundStyle(RQ.muted)
                } else {
                    if catalog.loadingFriends { ProgressView("Actualizando…") }
                    if catalog.socialError {
                        Button("Reintentar carga de Amigos", systemImage: "arrow.clockwise") {
                            Task { await catalog.loadSocial() }
                        }.foregroundStyle(RQ.accent)
                    }
                    content
                }
            }.padding(.horizontal, 24).padding(.top, 44).padding(.bottom)
        }.musicBackground().task { await catalog.loadSocial() }
            .refreshable { await catalog.loadSocial() }
            .sheet(item: $selected) { person in
                VStack(spacing: 12) {
                    Avatar(name: person.name, url: person.avatar_url, size: 80)
                    Text(person.name).font(.title2.bold())
                    if let handle = person.username { Text("@\(handle)").foregroundStyle(RQ.muted) }
                    if let song = catalog.activity.first(where: { $0.user_id == person.id })?.song {
                        SongRows(songs: [song])
                    }
                }.padding(24).presentationDetents([.medium]).presentationDragIndicator(.visible)
                    .presentationBackground(RQ.base).catalogFeedback()
            }
    }

    @ViewBuilder private var content: some View {
        switch section {
        case "Actividad":
            ForEach(catalog.activity) { presence in
                if let friend = catalog.friends.first(where: { $0.id == presence.user_id }) {
                    Text(friend.name).font(.subheadline.bold())
                    if let song = presence.song { SongRows(songs: [song]) }
                    else { Text(presence.title ?? "Escuchando música").foregroundStyle(RQ.muted) }
                }
            }
            if catalog.activity.isEmpty { empty("Sin actividad reciente") }
        case "Compartido":
            ForEach(catalog.inbox) { item in
                if let song = item.song { SongRows(songs: [song]) }
                else { Label(item.playlist_name ?? "Playlist compartida", systemImage: "music.note.list") }
            }
            if catalog.inbox.isEmpty { empty("No tienes música compartida") }
        default:
            if section == "Buscar" { SearchBox(text: $term, prompt: "Buscar entre tus amigos") }
            let friends = section == "Solicitudes" ? catalog.incoming : catalog.friends
            let visible = friends.filter { person in
                section != "Buscar" || term.isEmpty || "\(person.name) @\(person.username ?? "")".localizedStandardContains(term)
            }
            ForEach(visible) { person in
                Button { selected = person } label: {
                    HStack(spacing: 12) {
                        Avatar(name: person.name, url: person.avatar_url, size: 48)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(person.name).font(.headline)
                            if let handle = person.username { Text("@\(handle)").font(.subheadline).foregroundStyle(RQ.muted) }
                        }
                        Spacer()
                        if catalog.activity.contains(where: { $0.user_id == person.id }) {
                            Icon("Headphones", 18).foregroundStyle(RQ.success)
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(PressStyle())
            }
            if visible.isEmpty { empty(section == "Solicitudes" ? "No tienes solicitudes pendientes" : "No se encontraron amigos") }
        }
    }
    @ViewBuilder private func empty(_ message: String) -> some View {
        if !catalog.loadingFriends && !catalog.socialError { Text(message).foregroundStyle(RQ.muted) }
    }
}

struct SettingsScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @AppStorage("ritmiq.theme") private var theme: Theme = .dark
    @State private var editing = false
    @State private var name = ""
    let signOut: () -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                Text("Ajustes").font(.system(size: 32, weight: .bold)).accessibilityAddTraits(.isHeader)
                Text("Cuenta").font(.headline).padding(.top, 8)
                HStack(spacing: 12) {
                    Avatar(name: catalog.name, url: catalog.profile?.avatar_url, size: 56)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(catalog.name).font(.headline).lineLimit(1)
                        Text(catalog.profile?.username.map { "@\($0)" } ?? (catalog.demo ? "Sesión local" : "Mi cuenta"))
                            .font(.subheadline).foregroundStyle(RQ.muted)
                    }
                    Spacer()
                    if let profile = catalog.profile {
                        Button("Editar", systemImage: "pencil") {
                            name = profile.name
                            editing = true
                        }.font(.caption.bold()).foregroundStyle(RQ.accent).padding(10)
                            .overlay(Capsule().strokeBorder(RQ.accent)).disabled(catalog.working)
                    }
                }.padding(16).background(RQ.nav, in: .rect(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(RQ.border))
                if !catalog.demo {
                    if let email = catalog.client.email {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Correo electrónico").font(.subheadline.bold())
                            Text(email).font(.subheadline).foregroundStyle(RQ.muted)
                        }
                    }
                    if let sharing = catalog.profile?.show_activity {
                        Divider()
                        Toggle(isOn: Binding(get: { sharing }, set: { catalog.saveProfile(sharing: $0) })) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text("Compartir actividad").font(.subheadline.bold())
                                Text("Controla la visibilidad de tu actividad de escucha en Ritmiq.")
                                    .font(.caption).foregroundStyle(RQ.muted)
                            }
                        }.disabled(catalog.working)
                    }
                }
                Text("Apariencia").font(.headline).padding(.top, 8)
                HStack {
                    Text("Tema").font(.subheadline.bold())
                    Spacer()
                    Picker("Tema", selection: $theme) {
                        ForEach(Theme.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented).frame(maxWidth: 250)
                }
                Divider()
                if !catalog.demo {
                    LabeledContent("Descargas", value: ByteCountFormatter.string(fromByteCount: downloads.files.values.reduce(0, +), countStyle: .file))
                    Button("Actualizar biblioteca", systemImage: "arrow.clockwise") {
                        Task { await catalog.refresh() }
                    }.disabled(catalog.working)
                }
                Button(catalog.demo ? "Salir de la prueba" : "Cerrar sesión", role: .destructive, action: signOut)
                    .foregroundStyle(RQ.danger)
            }.padding(.horizontal, 12).padding(.top, 28).padding(.bottom, 32)
        }.musicBackground()
        .alert("Editar nombre", isPresented: $editing) {
            TextField("Nombre", text: $name)
            Button("Cancelar", role: .cancel) {}
            Button("Guardar") { catalog.saveProfile(name: name.trimmingCharacters(in: .whitespacesAndNewlines)) }
                .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }
}
