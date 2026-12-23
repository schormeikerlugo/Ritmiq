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

struct FriendsScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.scenePhase) private var phase
    @State private var section = "Amigos"
    @State private var selected: Profile?
    @State private var removing = false
    private var social: CommunityState { catalog.social }
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                HStack {
                    Text("Amigos").font(.system(size: 24, weight: .bold)).accessibilityAddTraits(.isHeader)
                    Spacer()
                    if !catalog.demo {
                        Circle().fill(catalog.liveConnected ? RQ.success : RQ.subtle).frame(width: 7, height: 7)
                        Text(catalog.liveConnected ? "En vivo" : "Reconectando…").font(.caption).foregroundStyle(RQ.muted)
                    }
                }
                JamCard(store: catalog.jam)
                FilterChips(labels: ["Amigos", "Actividad", "Solicitudes", "Buscar", "Compartido"], selected: $section, social: true)
                Divider()
                if !catalog.socialAvailable {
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
        }.musicBackground().task { await catalog.loadSocial(); await catalog.loadFeed() }
            .onChange(of: phase) { _, value in
                if value == .active { Task { await catalog.loadSocial() } }
            }
            .refreshable { await catalog.loadSocial(); await catalog.loadFeed() }
            .sheet(item: $selected) { person in
                VStack(spacing: 12) {
                    Avatar(name: person.name, url: person.avatar_url, size: 80)
                    Text(person.name).font(.title2.bold())
                    if let handle = person.username { Text("@\(handle)").foregroundStyle(RQ.muted) }
                    if let song = social.activity.first(where: { $0.user_id == person.id })?.song {
                        SongRows(songs: [song])
                    }
                    Button("Eliminar de mis amigos", role: .destructive) { removing = true }
                        .disabled(catalog.socialBusy)
                        .confirmationDialog("¿Eliminar a \(person.name) de tus amigos?", isPresented: $removing, titleVisibility: .visible) {
                            Button("Eliminar amistad", role: .destructive) {
                                Task { if await catalog.friendship(.remove(person)) { selected = nil } }
                            }
                            Button("Cancelar", role: .cancel) {}
                        }
                }.padding(24).presentationDetents([.medium]).presentationDragIndicator(.visible)
                    .presentationBackground(RQ.base).catalogFeedback()
            }
    }

    @ViewBuilder private var content: some View {
        switch section {
        case "Actividad":
            if catalog.feedError {
                Button("Reintentar avisos") { Task { await catalog.loadFeed() } }
            }
            if !catalog.feed.notices.isEmpty {
                HStack {
                    Text("Notificaciones").font(.headline)
                    Spacer()
                    if catalog.feed.notices.contains(where: { $0.read_at == nil }) {
                        Button("Marcar como leídas") { Task { await catalog.markNoticesRead() } }
                            .font(.caption.bold()).foregroundStyle(RQ.hover)
                    }
                }
                ForEach(catalog.feed.notices) { notice in
                    let person = notice.actor_id.flatMap { catalog.feed.people[$0] }
                    HStack(spacing: 12) {
                        Avatar(name: person?.name ?? "Ritmiq", url: person?.avatar_url, size: 40)
                        VStack(alignment: .leading, spacing: 5) {
                            Text("\(person?.name ?? "Alguien") \(notice.title)").font(.subheadline)
                            Text(String(notice.created_at.prefix(10))).font(.caption).foregroundStyle(RQ.muted)
                        }
                        Spacer()
                        if notice.read_at == nil { Circle().fill(RQ.accent).frame(width: 8, height: 8).accessibilityLabel("Sin leer") }
                        if let id = notice.data?.playlistId, catalog.library.playlists.contains(where: { $0.id == id }) {
                            NavigationLink(value: Destination.playlist(id)) {
                                Image(systemName: "chevron.right").frame(width: 32, height: 44)
                            }.accessibilityLabel("Ver playlist")
                        }
                    }
                }
                Text("Escuchando ahora").font(.headline)
            }
            ForEach(social.activity) { presence in
                if let friend = social.friends.first(where: { $0.id == presence.user_id }) {
                    Text(friend.name).font(.subheadline.bold())
                    if let song = presence.song { SongRows(songs: [song]) }
                    else { Text(presence.title ?? "Escuchando música").foregroundStyle(RQ.muted) }
                }
            }
            if social.activity.isEmpty { empty("Ningún amigo está escuchando música ahora.") }
        case "Compartido":
            ForEach(social.inbox) { item in InboxCard(item: item, sender: social.person(item.sender_id)) }
            if social.inbox.isEmpty { empty("No tienes música compartida") }
        case "Solicitudes":
            ForEach(catalog.feed.invitations) { invite in
                JamInvitationRow(store: catalog.jam, invitation: invite)
            }
            if !social.incoming.isEmpty { Text("Recibidas").font(.headline) }
            ForEach(social.incoming) { row in InvitationRow(row: row, incoming: true) }
            if !social.outgoing.isEmpty { Text("Enviadas").font(.headline) }
            ForEach(social.outgoing) { row in InvitationRow(row: row, incoming: false) }
            if social.incoming.isEmpty && social.outgoing.isEmpty && catalog.feed.invitations.isEmpty {
                empty("No tienes solicitudes pendientes")
            }
        case "Buscar":
            PeopleSearch(section: $section)
        default:
            ForEach(social.friends) { person in
                Button { selected = person } label: {
                    HStack(spacing: 12) {
                        PersonLabel(person: person)
                        if social.activity.contains(where: { $0.user_id == person.id }) {
                            Icon("Headphones", 18).foregroundStyle(RQ.success)
                        }
                    }.contentShape(Rectangle())
                }.buttonStyle(PressStyle())
            }
            if social.friends.isEmpty {
                empty("Todavía no tienes amigos en Ritmiq.")
                Button("Buscar personas") { section = "Buscar" }.foregroundStyle(RQ.hover)
            }
        }
    }
    @ViewBuilder private func empty(_ message: String) -> some View {
        if !catalog.loadingFriends && !catalog.socialError { Text(message).foregroundStyle(RQ.muted) }
    }
}

struct PersonLabel: View {
    let person: Profile
    var body: some View {
        HStack(spacing: 12) {
            Avatar(name: person.name, url: person.avatar_url, size: 44)
            VStack(alignment: .leading, spacing: 3) {
                Text(person.name).font(.subheadline.bold()).foregroundStyle(RQ.text)
                if let handle = person.username { Text("@\(handle)").font(.caption).foregroundStyle(RQ.muted) }
            }.lineLimit(1)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct InvitationRow: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var confirming = false
    let row: Invitation
    let incoming: Bool
    var body: some View {
        let person = catalog.social.person(incoming ? row.requester : row.addressee)
        HStack(spacing: 8) {
            PersonLabel(person: person)
            if incoming {
                Button { Task { _ = await catalog.friendship(.accept(row)) } } label: {
                    Icon("CircleCheck", 22).frame(width: 44, height: 44)
                        .foregroundStyle(.white).background(RQ.accent, in: Circle())
                }.accessibilityLabel("Aceptar a \(person.name)")
            } else {
                Text("Pendiente").font(.caption).foregroundStyle(RQ.muted)
            }
            Button { confirming = true } label: {
                Icon("X", 18).frame(width: 44, height: 44).background(RQ.card, in: Circle())
            }.accessibilityLabel(incoming ? "Rechazar a \(person.name)" : "Cancelar solicitud a \(person.name)")
                .confirmationDialog(incoming ? "¿Rechazar la solicitud de \(person.name)?" : "¿Retirar la solicitud a \(person.name)?",
                                    isPresented: $confirming, titleVisibility: .visible) {
                    Button(incoming ? "Rechazar" : "Retirar solicitud", role: .destructive) {
                        Task { _ = await catalog.friendship(incoming ? .reject(row) : .cancel(row)) }
                    }
                    Button("Volver", role: .cancel) {}
                }
        }.buttonStyle(PressStyle()).disabled(catalog.socialBusy)
    }
}

private struct PeopleSearch: View {
    @EnvironmentObject private var catalog: Catalog
    @Binding var section: String
    @State private var term = ""
    @State private var submitted = ""
    @State private var results = [PersonResult]()
    @State private var loading = false
    @State private var failed = false
    @State private var request = UUID()
    private var query: String { term.trimmingCharacters(in: .whitespacesAndNewlines) }
    private func search() {
        guard query.count >= 2 else { return }
        submitted = query
        request = UUID()
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 8) {
                SearchBox(text: $term, prompt: "@usuario o correo exacto", submit: search)
                    .textInputAutocapitalization(.never).keyboardType(.emailAddress)
                Button(action: search) {
                    Image(systemName: "arrow.right").font(.headline).frame(width: 44, height: 44)
                        .foregroundStyle(.white).background(RQ.accent, in: Circle())
                }.disabled(query.count < 2 || loading).opacity(query.count < 2 ? 0.45 : 1)
                    .accessibilityLabel("Buscar personas")
            }
            if loading { ProgressView("Buscando…") }
            else if failed { Button("No pudimos buscar. Reintentar", action: search).foregroundStyle(RQ.hover) }
            else if !submitted.isEmpty && results.isEmpty { Text("No se encontraron personas").foregroundStyle(RQ.muted) }
            else if submitted.isEmpty { Text("Busca por nombre de usuario o escribe el correo completo.").font(.subheadline).foregroundStyle(RQ.muted) }
            ForEach(results) { match in
                HStack(spacing: 8) {
                    PersonLabel(person: match.profile)
                    if catalog.social.friends.contains(where: { $0.id == match.id }) || match.friendshipStatus == "accepted" {
                        Text("Amigos").font(.caption.bold()).foregroundStyle(RQ.success)
                    } else if catalog.social.outgoing.contains(where: { $0.addressee == match.id }) || match.friendshipStatus == "pending_sent" {
                        Text("Enviada").font(.caption).foregroundStyle(RQ.muted)
                    } else if catalog.social.incoming.contains(where: { $0.requester == match.id }) || match.friendshipStatus == "pending_received" {
                        Button("Recibida") { section = "Solicitudes" }.font(.caption.bold()).foregroundStyle(RQ.hover)
                    } else if match.canInvite {
                        Button("Añadir") { Task { _ = await catalog.friendship(.invite(match.profile)) } }
                            .font(.subheadline.bold()).foregroundStyle(.white).padding(.horizontal, 14)
                            .frame(height: 40).background(RQ.accent, in: Capsule())
                            .accessibilityLabel("Añadir a \(match.profile.name)").disabled(catalog.socialBusy)
                    }
                }
            }
        }
        .onChange(of: term) { _, _ in
            submitted = ""
            results = []
            loading = false
            failed = false
            request = UUID()
        }
        .task(id: request) {
            guard !submitted.isEmpty else { return }
            let id = request
            failed = false
            loading = true
            defer { if request == id { loading = false } }
            do {
                let people = try await catalog.searchPeople(submitted)
                guard request == id, !Task.isCancelled else { return }
                results = people
            } catch { if request == id && !Task.isCancelled { failed = true } }
        }
    }
}

struct SettingsScreen: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @AppStorage("ritmiq.theme") private var theme: Theme = .dark
    @AppStorage("ritmiq.intensity") private var intensity: VisualIntensity = .balanced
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
                VStack(alignment: .leading, spacing: 8) {
                    Text("Intensidad visual").font(.subheadline.bold())
                    Picker("Intensidad visual", selection: $intensity) {
                        ForEach(VisualIntensity.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }.pickerStyle(.segmented)
                    Text("Ajusta el fondo y el pulso de la carátula. Se respeta Reducir movimiento.")
                        .font(.caption).foregroundStyle(RQ.muted)
                }
                Divider()
                if !catalog.demo {
                    PushSettings()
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
