import SwiftUI

struct JamCard: View {
    @EnvironmentObject private var catalog: Catalog
    @ObservedObject var store: JamStore
    var body: some View {
        Button { store.presented = true } label: {
            HStack(spacing: 12) {
                Icon("Radio", 22).foregroundStyle(RQ.hover).frame(width: 40, height: 40)
                    .background(RQ.accent.opacity(0.25), in: Circle())
                VStack(alignment: .leading, spacing: 3) {
                    Text(store.room == nil ? "Escuchen juntos" : "Jam · \(store.room?.code ?? "")").font(.subheadline.bold())
                    Text(store.room == nil ? "Crea una Jam o únete con código" :
                            store.remote ? "TV conectada" : "\(store.roster.members.count) participantes")
                        .font(.caption).foregroundStyle(RQ.muted)
                }
                Spacer(minLength: 0)
                Text(store.room == nil ? "Jam" : "Abrir").font(.subheadline.bold()).padding(.horizontal, 16)
                    .frame(height: 36).foregroundStyle(.white).background(RQ.accent, in: Capsule())
            }.padding(12).background(RQ.accent.opacity(0.12), in: .rect(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(RQ.accent.opacity(0.25)))
        }.buttonStyle(PressStyle()).accessibilityLabel("Abrir Jam").disabled(!catalog.socialAvailable)
    }
}

struct JamInvitationRow: View {
    @EnvironmentObject private var catalog: Catalog
    @ObservedObject var store: JamStore
    let invitation: JamInvite
    @State private var rejecting = false
    var body: some View {
        let person = catalog.feed.people[invitation.sender_id] ?? catalog.social.person(invitation.sender_id)
        VStack(alignment: .leading, spacing: 10) {
            PersonLabel(person: person)
            Text("Te invita a la Jam \(invitation.code)").font(.subheadline).foregroundStyle(RQ.muted)
            HStack {
                Button("Unirme") {
                    store.join(invitation.code, invite: invitation) { Task { await catalog.loadFeed() } }
                }.buttonStyle(.borderedProminent).disabled(store.room != nil)
                Button("Rechazar", role: .destructive) { rejecting = true }.buttonStyle(.bordered)
            }.disabled(store.busy)
            if let warning = store.warning { Text(warning).font(.caption).foregroundStyle(RQ.warning) }
        }.padding(14).background(RQ.nav, in: .rect(cornerRadius: 12))
            .confirmationDialog("¿Rechazar esta invitación?", isPresented: $rejecting, titleVisibility: .visible) {
                Button("Rechazar", role: .destructive) {
                    store.decline(invitation) { Task { await catalog.loadFeed() } }
                }
            }
    }
}

struct JamPresenter: ViewModifier {
    @ObservedObject var store: JamStore
    let enabled: Bool
    func body(content: Content) -> some View {
        content.sheet(isPresented: Binding(get: { enabled && store.presented }, set: { store.presented = $0 })) {
            JamPanel(store: store)
        }
    }
}

struct JamMenu: View {
    @ObservedObject var store: JamStore
    let song: Song
    var body: some View {
        if store.room != nil && song.yt_id != nil {
            Button("Sugerir en la Jam", systemImage: "text.badge.plus") {
                store.suggest(song)
                store.presented = true
            }.disabled(store.busy)
        }
        Button(store.room == nil ? "Jam" : "Ver Jam", systemImage: "antenna.radiowaves.left.and.right") {
            store.presented = true
        }
    }
}

private struct JamPanel: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @ObservedObject var store: JamStore
    @State private var code = ""
    @State private var kind = JamKind.sync
    @State private var confirm = false
    @State private var query = ""
    @State private var firstTab = "Crear"
    @State private var section = "Cola"
    @State private var changingCode = false
    @State private var transferTarget: JamMember?
    @State private var removalTarget: JamMember?
    private func name(_ member: JamMember) -> String {
        store.roster.profiles[member.id]?.name ?? "este participante"
    }
    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 18) {
                    if let error = store.warning { Text(error).font(.subheadline).foregroundStyle(RQ.warning) }
                    if let room = store.room { session(room) } else { start }
                    if store.busy { ProgressView().frame(maxWidth: .infinity) }
                }.padding(20)
            }.musicBackground().navigationTitle("Jam").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Listo") { dismiss() } }
                .onChange(of: store.hosting) { _, hosting in
                    if !hosting && section == "Invitar" { section = "Personas" }
                    changingCode = false
                    transferTarget = nil
                    removalTarget = nil
                    confirm = false
                }
                .onChange(of: store.room?.id) { _, _ in section = "Cola"; query = "" }
                .confirmationDialog("¿Cambiar el código de la Jam?", isPresented: $changingCode, titleVisibility: .visible) {
                    Button("Generar código nuevo", role: .destructive) { store.rotateCode() }
                } message: {
                    Text("El enlace anterior dejará de funcionar. Quienes ya están en la sala seguirán dentro y las personas expulsadas podrán volver con el código nuevo.")
                }
                .confirmationDialog("Transferir el control", isPresented: Binding(
                    get: { transferTarget != nil }, set: { if !$0 { transferTarget = nil } }),
                    titleVisibility: .visible, presenting: transferTarget) { member in
                    Button("Transferir", role: .destructive) { store.transfer(to: member.id) }
                } message: { member in
                    Text("\(name(member)) podrá gestionar la cola, expulsar participantes y finalizar la Jam. Tú pasarás a ser invitado.")
                }
                .confirmationDialog("Expulsar de la Jam", isPresented: Binding(
                    get: { removalTarget != nil }, set: { if !$0 { removalTarget = nil } }),
                    titleVisibility: .visible, presenting: removalTarget) { member in
                    Button("Expulsar", role: .destructive) { store.expel(member.id) }
                } message: { member in
                    Text("¿Expulsar a \(name(member))? No podrá volver a entrar hasta que cambies el código.")
                }
                .refreshable { store.scheduleReload(); await store.discoverSpeakers(); await catalog.loadSocial() }
                .task(id: phase == .active && store.room == nil) {
                    guard phase == .active, store.room == nil else { return }
                    while !Task.isCancelled {
                        await store.discoverSpeakers()
                        do { try await Task.sleep(for: .seconds(15)) } catch { return }
                    }
                }
                .task { if !catalog.socialLoaded { await catalog.loadSocial() } }
        }.presentationDragIndicator(.visible)
    }

    private var start: some View {
        VStack(spacing: 20) {
            Icon("Radio", 36).foregroundStyle(RQ.hover).frame(width: 76, height: 76)
                .background(RQ.accent.opacity(0.18), in: Circle()).shadow(color: RQ.accent.opacity(0.4), radius: 16)
            Text("Escuchen juntos").font(.title2.bold())
            ForEach(store.speakers) { speaker in
                Button { store.connectSpeaker(speaker) } label: {
                    HStack(spacing: 14) {
                        Image(systemName: "tv").font(.title2).foregroundStyle(RQ.hover)
                        VStack(alignment: .leading, spacing: 5) {
                            Text("Conectar a mi TV").font(.headline)
                            Text("\(speaker.current_track?.title ?? "Altavoz disponible") · \(speaker.code)")
                                .font(.subheadline).foregroundStyle(RQ.muted).lineLimit(1)
                        }.frame(maxWidth: .infinity, alignment: .leading)
                        Icon("ChevronRight", 18).foregroundStyle(RQ.hover)
                    }.padding(16).background(RQ.accent.opacity(0.14), in: .rect(cornerRadius: 14))
                }.buttonStyle(PressStyle()).accessibilityIdentifier("jam.tv.\(speaker.code)")
            }
            if store.discoveryFailed {
                Button("Reintentar búsqueda de TV") { Task { await store.discoverSpeakers() } }
                    .font(.subheadline).foregroundStyle(RQ.hover)
            }
            Picker("Jam", selection: $firstTab) {
                Text("Crear").tag("Crear")
                Text("Unirme").tag("Unirme")
            }.pickerStyle(.segmented)
            if firstTab == "Crear" {
                choice(.sync, "Sincronizada", "Cada participante escucha desde su dispositivo. Tú controlas la reproducción.", icon: "Headphones")
                choice(.speaker, "Altavoz", "Solo suena este iPhone. La sala puede controlar el audio y añadir canciones.", icon: "Radio")
                Text("Comparte el código solo con personas de confianza. La Jam publica la música que reproduzcas y no es una sala privada.")
                    .font(.caption).foregroundStyle(RQ.muted).frame(maxWidth: .infinity, alignment: .leading)
                primary("Iniciar Jam") { store.create(kind) }
            } else {
                Text("Introduce el código de seis caracteres o pega el enlace de invitación.")
                    .foregroundStyle(RQ.muted).multilineTextAlignment(.center)
                TextField("ABC123", text: $code).textInputAutocapitalization(.characters).autocorrectionDisabled()
                    .font(.title2.monospaced().bold()).multilineTextAlignment(.center)
                    .padding().background(RQ.card, in: .rect(cornerRadius: 12))
                primary("Unirme a la Jam") { store.join(code) }
                    .disabled(JamRoom.normalize(code) == nil).opacity(JamRoom.normalize(code) == nil ? 0.45 : 1)
            }
        }.disabled(store.busy)
    }
    private func choice(_ value: JamKind, _ title: String, _ detail: String, icon: String) -> some View {
        Button { kind = value } label: {
            HStack(spacing: 14) {
                Icon(icon, 22).foregroundStyle(RQ.hover)
                VStack(alignment: .leading, spacing: 5) {
                    Text(title).font(.headline)
                    Text(detail).font(.subheadline).foregroundStyle(RQ.muted)
                }.frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: kind == value ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(kind == value ? RQ.hover : RQ.subtle)
            }.padding(16).background(kind == value ? RQ.accent.opacity(0.12) : RQ.nav, in: .rect(cornerRadius: 14))
                .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(kind == value ? RQ.accent : RQ.border))
        }.buttonStyle(PressStyle()).accessibilityAddTraits(kind == value ? .isSelected : [])
    }
    private func primary(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.headline).frame(maxWidth: .infinity, minHeight: 50)
                .foregroundStyle(.white).background(RQ.accent, in: Capsule())
        }.buttonStyle(PressStyle())
    }
    @ViewBuilder private func session(_ room: JamRoom) -> some View {
        VStack(spacing: 8) {
            Text(store.connected ? (store.hosting ? "Anfitrión" : store.remote ? "Mando" : "Invitado") : "Conectando…")
                .font(.caption.bold()).foregroundStyle(store.connected ? RQ.hover : RQ.muted)
            HStack(spacing: 16) {
                Button { UIPasteboard.general.string = room.code } label: {
                    Text(room.code).font(.system(size: 32, weight: .bold, design: .monospaced)).tracking(4)
                }.accessibilityLabel("Copiar código \(room.code)")
                ShareLink(item: "https://ritmiq.app/jam/\(room.code)") {
                    Image(systemName: "square.and.arrow.up").font(.title3)
                }.accessibilityLabel("Compartir enlace")
                if store.canManage {
                    Button { changingCode = true } label: {
                        Image(systemName: "arrow.triangle.2.circlepath").font(.title3).frame(width: 40, height: 44)
                    }.accessibilityLabel("Cambiar código").disabled(store.busy)
                }
            }
            Text(room.kind == .speaker ? "Modo altavoz" : "Reproducción sincronizada").font(.caption).foregroundStyle(RQ.muted)
        }.frame(maxWidth: .infinity).padding(.vertical, 16).background(RQ.accent.opacity(0.10), in: .rect(cornerRadius: 16))
        let current = player.queue.current
        if let current {
            HStack(spacing: 12) {
                Art(url: current.cover_url, radius: 8).frame(width: 54, height: 54)
                Caption(song: current)
            }
        } else { Text("Elige una canción desde la biblioteca o la cola.").font(.subheadline).foregroundStyle(RQ.muted) }
        if store.hosting || store.remote {
            let playing = player.playing
            HStack(spacing: 28) {
                Button { store.control("prev") } label: { Icon("SkipBack", 22, filled: true).frame(width: 44, height: 44) }
                    .accessibilityLabel("Anterior")
                Button { store.control(playing ? "pause" : "play") } label: {
                    Icon(playing ? "Pause" : "Play", 24, filled: true).foregroundStyle(.white)
                        .frame(width: 52, height: 52).background(RQ.accent, in: Circle())
                }.accessibilityLabel(playing ? "Pausar Jam" : "Reproducir Jam")
                Button { store.control("next") } label: { Icon("SkipForward", 22, filled: true).frame(width: 44, height: 44) }
                    .accessibilityLabel("Siguiente")
            }.frame(maxWidth: .infinity).disabled(!store.connected && !store.remote)
        }
        if store.remote { LockStatus(store: store, live: store.tvActivity) }
        if store.hosting, let round = store.round, !round.started {
            Button("Esperando a \(round.waiting.count) · Iniciar ahora") { store.startIfReady(force: true) }
                .font(.subheadline.bold()).foregroundStyle(RQ.hover)
        }
        Picker("Sala", selection: $section) {
            Text("Cola").tag("Cola")
            Text("Personas (\(store.roster.members.count))").tag("Personas")
            if store.hosting { Text("Invitar").tag("Invitar") }
        }.pickerStyle(.segmented)
        switch section {
        case "Personas":
            ForEach(store.roster.members) { member in
                HStack {
                    if let person = store.roster.profiles[member.id] { PersonLabel(person: person) }
                    else { Text(member.id == store.owner ? "Tú" : "Participante") }
                    Spacer()
                    if room.host_id == member.id { Text("Anfitrión").font(.caption.bold()).foregroundStyle(RQ.hover) }
                    if store.canManageMember(member.id) {
                        Menu {
                            Button("Transferir control", systemImage: "crown") { transferTarget = member }
                                .disabled(store.round != nil)
                            Button("Expulsar de la Jam", systemImage: "person.badge.minus", role: .destructive) {
                                removalTarget = member
                            }
                        } label: {
                            Image(systemName: "ellipsis").frame(width: 44, height: 44)
                        }.accessibilityLabel("Gestionar a \(name(member))").disabled(store.busy)
                    }
                }
            }
        case "Invitar" where store.hosting:
            if catalog.social.friends.isEmpty { Text("No hay amigos disponibles.").foregroundStyle(RQ.muted) }
            ForEach(catalog.social.friends) { person in
                let here = store.roster.members.contains { $0.id == person.id }
                let sent = store.invited.contains(person.id)
                HStack {
                    PersonLabel(person: person)
                    Button(here ? "En la sala" : sent ? "Invitado" : "Invitar") { store.invite(person.id) }
                        .buttonStyle(.bordered).disabled(here || sent || store.busy)
                }
            }
        default: queue
        }
        Button(store.hosting ? "Finalizar Jam" : "Salir de la Jam", role: .destructive) { confirm = true }
            .frame(maxWidth: .infinity, minHeight: 44).disabled(store.busy)
            .confirmationDialog(store.hosting ? "¿Finalizar la Jam para todos?" : "¿Salir de la Jam?",
                                isPresented: $confirm, titleVisibility: .visible) {
                Button(store.hosting ? "Finalizar" : "Salir", role: .destructive) {
                    section = "Cola"
                    store.leave()
                }
            }
    }
    @ViewBuilder private var queue: some View {
        SearchBox(text: $query, prompt: "Sugerir desde tu biblioteca")
        if !query.isEmpty {
            ForEach(catalog.library.songs.filter { $0.matches(query) && $0.yt_id != nil }.prefix(15)) { song in
                Button { store.suggest(song); query = "" } label: {
                    HStack { Caption(song: song, compact: true); Spacer(); Icon("Plus") }
                }.disabled(store.busy)
            }
        } else if store.roster.queue.isEmpty {
            Text("La cola está vacía. También puedes sugerir canciones desde el menú de cada pista.")
                .font(.subheadline).foregroundStyle(RQ.muted)
        }
        ForEach(Array(store.roster.queue.enumerated()), id: \.element.id) { index, entry in
            if let song = entry.track.song {
                HStack(spacing: 8) {
                    Art(url: song.cover_url).frame(width: 42, height: 42)
                    VStack(alignment: .leading, spacing: 3) {
                        Caption(song: song, compact: true)
                        if let name = store.roster.profiles[entry.suggested_by]?.name {
                            Text("De \(name)").font(.caption2).foregroundStyle(RQ.hover)
                        }
                    }
                    Spacer()
                    if store.hosting {
                        Button { store.use(entry, play: true) } label: { Icon("Play", 18, filled: true).frame(width: 36, height: 44) }
                            .accessibilityLabel("Reproducir \(song.title)")
                    }
                    if store.canManage && store.roster.queue.count > 1 {
                        Menu {
                            if index > 0 {
                                Button("Subir", systemImage: "arrow.up") { store.move(entry, to: index - 1) }
                            }
                            if index + 1 < store.roster.queue.count {
                                Button("Bajar", systemImage: "arrow.down") { store.move(entry, to: index + 1) }
                            }
                            if index > 1 {
                                Button("Mover al principio", systemImage: "arrow.up.to.line") { store.move(entry, to: 0) }
                            }
                            if index + 2 < store.roster.queue.count {
                                Button("Mover al final", systemImage: "arrow.down.to.line") {
                                    store.move(entry, to: store.roster.queue.count - 1)
                                }
                            }
                            Button("Quitar de la cola", systemImage: "minus.circle", role: .destructive) {
                                store.use(entry, play: false)
                            }
                        } label: {
                            Image(systemName: "ellipsis").frame(width: 40, height: 44)
                        }.accessibilityLabel("Ordenar \(song.title)")
                    } else if store.hosting || entry.suggested_by == store.owner {
                        Button { store.use(entry, play: false) } label: { Icon("X", 16).frame(width: 36, height: 44) }
                            .accessibilityLabel("Quitar \(song.title)")
                    }
                }.disabled(store.busy)
            }
        }
    }
}

private struct LockStatus: View {
    @ObservedObject var store: JamStore
    @ObservedObject var live: TVLiveControls

    var body: some View {
        VStack(spacing: 8) {
            if live.status == .active {
                Label("Mando activo en la pantalla bloqueada", systemImage: "lock.fill")
                    .accessibilityIdentifier("jam.lock.active")
            } else {
                if live.status == .disabled {
                    Text("Para ver el mando al bloquear, activa Actividades en vivo para Ritmiq en Ajustes.")
                    if let url = URL(string: UIApplication.openSettingsURLString) {
                        Link("Abrir Ajustes", destination: url).foregroundStyle(RQ.hover)
                    }
                } else {
                    Button("Mostrar mando en la pantalla bloqueada") {
                        Task {
                            if store.lockControls { await store.toggleLockControls() }
                            live.begin(store)
                        }
                    }.foregroundStyle(RQ.hover)
                }
                if !store.demo {
                    Button(store.lockControls ? "Desactivar aviso de mando" : "Usar un aviso con controles") {
                        Task { await store.toggleLockControls() }
                    }.foregroundStyle(RQ.hover)
                    if store.lockControls { Text("Mantén pulsado el aviso de Ritmiq para ver los botones.") }
                }
            }
        }.font(.subheadline).foregroundStyle(RQ.muted).multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
    }
}
