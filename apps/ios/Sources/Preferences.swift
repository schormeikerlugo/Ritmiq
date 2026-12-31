import SwiftUI
import ActivityKit

enum AppVersion {
    static let name = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "—"
    static let build = Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "—"
}

enum PreferencePage: String {
    case account = "Cuenta y seguridad", privacy = "Privacidad y avisos", effects = "Efectos y vibración"
    case audio = "Reproducción y sonido", equalizer = "Ecualizador", storage = "Descargas y sincronización"
    case network = "Servidor de reproducción", diagnostics = "Diagnóstico"
    case musicReview = "Revisar información musical"
    case activity = "Mi actividad", about = "Acerca de Ritmiq"
    var symbol: String {
        switch self {
        case .account: "person.crop.circle"
        case .privacy: "lock"
        case .effects: "sparkles"
        case .audio: "headphones"
        case .equalizer: "slider.vertical.3"
        case .storage: "arrow.down.circle"
        case .network: "network"
        case .musicReview: "text.magnifyingglass"
        case .diagnostics: "waveform.path.ecg"
        case .activity: "chart.bar"
        case .about: "info.circle"
        }
    }
}

struct PreferenceGroup<Content: View>: View {
    let title: String
    let content: Content
    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.headline).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: 10) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 14).padding(.vertical, 12)
                .background(RQ.nav, in: .rect(cornerRadius: 14))
                .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(RQ.border))
        }
    }
}

struct PreferenceLink: View {
    let page: PreferencePage
    let value: String?
    init(_ page: PreferencePage, value: String? = nil) { self.page = page; self.value = value }
    var body: some View {
        NavigationLink(value: Destination.preferences(page)) {
            HStack(spacing: 10) {
                Image(systemName: page.symbol).foregroundStyle(RQ.trackAccent).frame(width: 24)
                Text(page.rawValue).font(.body.weight(.medium)).multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if let value { Text(value).font(.caption).foregroundStyle(RQ.muted) }
                Icon("ChevronRight", 16).foregroundStyle(RQ.muted)
            }.frame(minHeight: 44).contentShape(Rectangle())
        }.buttonStyle(PressStyle(scale: 0.99)).accessibilityLabel(page.rawValue).accessibilityValue(value ?? "")
    }
}

struct PreferenceDetail: View {
    @EnvironmentObject private var catalog: Catalog
    let page: PreferencePage
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                switch page {
                case .account: AccountPreferences()
                case .effects: EffectPreferences()
                case .audio: AudioPreferences()
                case .equalizer: EqualizerPreferences()
                case .storage: StoragePreferences()
                case .network: NetworkPreferences()
                case .musicReview: MusicReview()
                case .diagnostics: DiagnosticPreferences()
                case .activity: PeriodActivity()
                case .privacy:
                    PreferenceGroup("Amigos") {
                        if let sharing = catalog.profile?.show_activity {
                            Toggle("Compartir actividad", isOn: Binding(get: { sharing }, set: { catalog.saveProfile(sharing: $0) }))
                                .disabled(catalog.working)
                            Text("Permite que tus amigos vean lo que escuchas en tiempo real.").preferenceHint()
                        } else { Text("Actualiza la biblioteca para consultar tu privacidad.").preferenceHint() }
                    }
                    PreferenceGroup("Notificaciones") {
                        PushSettings()
                        LabeledContent("Actividades en vivo", value: ActivityAuthorizationInfo().areActivitiesEnabled ? "Permitidas" : "Desactivadas")
                        if PushRegistration.shared.supported {
                            Link("Abrir ajustes de iOS", destination: URL(string: UIApplication.openNotificationSettingsURLString)!)
                        }
                    }
                case .about:
                    Image("RitmiqLogo").resizable().scaledToFit().frame(height: 60)
                        .frame(maxWidth: .infinity).padding(.vertical, 20).accessibilityLabel("Ritmiq")
                    PreferenceGroup("Ritmiq para iPhone") {
                        Text("Tu música, tus playlists y tus sesiones con amigos, también sin conexión para las canciones descargadas.")
                        LabeledContent("Versión", value: "\(AppVersion.name) (\(AppVersion.build))")
                        LabeledContent("Plataforma", value: "iOS nativo")
                        Link("schormeiker.com", destination: URL(string: "https://schormeiker.com")!)
                    }
                    PreferenceLink(.activity)
                }
            }.padding(16).padding(.bottom, 20)
        }.scrollDismissesKeyboard(.interactively).musicBackground().navigationTitle(page.rawValue).musicNavigationBar()
    }
}

struct DiagnosticPreferences: View {
    @EnvironmentObject private var player: Player
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @ObservedObject private var push = PushRegistration.shared
    @State private var busy = false
    @State private var cache = "Sin probar"
    @State private var search = "Sin probar"
    @State private var latency = "Sin probar"
    @State private var backend = "Sin probar"
    @State private var copied = false
    private var report: [(String, String)] {
        [
            ("Ritmiq iOS", "\(AppVersion.name) (\(AppVersion.build))"),
            ("Servidor", catalog.demo ? "Prueba local" : catalog.client.routes.name),
            ("Latencia", latency),
            ("Vinculación local", catalog.client.routes.link == nil ? "Inactiva" : "Activa"),
            ("Supabase", backend),
            ("Tiempo real", catalog.liveConnected ? "Conectado" : "Desconectado"),
            ("Biblioteca", catalog.offline ? "Sin conexión" : "Disponible"),
            ("Escuchas pendientes", "\(catalog.streaks.pendingCount)"),
            ("Origen de audio", player.sourceLabel),
            ("AVPlayer", player.problem != nil ? "Error" : player.buffering ? "Cargando" : player.playing ? "Activo" : "En pausa"),
            ("Descargas en curso", "\(downloads.transfers.count)"),
            ("Descargas fallidas", "\(downloads.failed.count)"),
            ("Avisos", push.supported && push.enabled ? "Remotos" : "Internos"),
            ("Búsqueda", search), ("Caché global", cache)
        ]
    }
    var body: some View {
        PreferenceGroup("Estado de la aplicación") {
            ForEach(report, id: \.0) { key, value in LabeledContent(key, value: value).font(.subheadline) }
        }
        PreferenceGroup("Comprobaciones") {
            if !catalog.demo {
                Button(busy ? "Comprobando…" : "Probar conexión, búsqueda y caché") {
                    busy = true
                    Task {
                        defer { busy = false }
                        let client = catalog.client
                        latency = await client.routes.probe() ?? "Sin respuesta"
                        backend = (try? await client.profile()) != nil ? "Disponible" : "Sin respuesta"
                        search = (try? await client.search("music")) != nil ? "Disponible" : "Sin respuesta"
                        cache = (try? await client.checkCache()) ?? "Sin respuesta"
                    }
                }.disabled(busy)
            }
            Button(copied ? "Informe copiado" : "Copiar informe de diagnóstico", systemImage: "doc.on.doc") {
                let text = report.map { "\($0.0): \($0.1)" }.joined(separator: "\n")
                UIPasteboard.general.setItems([["public.utf8-plain-text": text]], options: [.localOnly: true, .expirationDate: Date().addingTimeInterval(300)])
                copied = true
            }
            Text("El informe omite nombres, direcciones, identificadores, canciones y credenciales. Se borra del portapapeles a los cinco minutos.").preferenceHint()
        }
    }
}

extension View {
    func preferenceHint() -> some View { font(.footnote).foregroundStyle(RQ.muted).fixedSize(horizontal: false, vertical: true) }
}

private struct EffectPreferences: View {
    @AppStorage("ritmiq.reduce") private var reduce = false
    @AppStorage("ritmiq.ambient") private var ambient = true
    @AppStorage("ritmiq.pulse") private var pulse = true
    @AppStorage("ritmiq.vinyl") private var vinyl = true
    @AppStorage("ritmiq.visualizer") private var visualizer = false
    @AppStorage("ritmiq.haptics") private var haptics = true
    @Environment(\.motion) private var motion
    var body: some View {
        PreferenceGroup("Movimiento") {
            Toggle("Reducir efectos", isOn: $reduce)
            Text("El ahorro de batería y Reducir movimiento de iOS tienen prioridad. Tus preferencias se conservan.").preferenceHint()
        }
        PreferenceGroup("Reproductor") {
            Toggle("Fondo en movimiento", isOn: $ambient)
            Toggle("Pulso de la carátula", isOn: $pulse)
            Toggle("Vinilo giratorio", isOn: $vinyl)
            Toggle("Visualizador", isOn: $visualizer)
            if !motion.loops { Text("Los efectos continuos están en pausa.").preferenceHint() }
        }
        PreferenceGroup("Al tocar") {
            Toggle("Respuesta háptica", isOn: $haptics)
            Text("Al marcar Favoritas o cambiar de pista desde la carátula.").preferenceHint()
        }
    }
}

private struct PeriodActivity: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var days = 30
    @State private var result: ListeningSummary?
    @State private var failed = false
    @State private var retry = 0
    var body: some View {
        Picker("Período", selection: $days) {
            Text("Semana").tag(7); Text("Mes").tag(30); Text("3 meses").tag(90); Text("Año").tag(365)
        }.pickerStyle(.segmented)
        if let result {
            PreferenceGroup("Últimos \(days) días") {
                Text("\(result.playedSeconds / 3600) h \(result.playedSeconds / 60 % 60) min")
                    .font(.largeTitle.bold()).monospacedDigit().foregroundStyle(RQ.trackAccent)
                Text("Tiempo de escucha registrado").preferenceHint()
            }
            if !result.top.isEmpty {
                SectionTitle(title: "Top canciones")
                SongRows(songs: result.top)
            }
            if !result.artists.isEmpty {
                SectionTitle(title: "Top artistas")
                ForEach(result.artists, id: \.self) { ArtistRow(artist: $0) }
            }
        } else if failed { Button("Reintentar carga") { retry += 1 } }
        else { ProgressView("Consultando escuchas…") }
        NavigationLink("Rachas y trofeos", value: Destination.stats)
            .frame(minHeight: 44)
            .task(id: "\(days)-\(retry)") {
                result = nil
                failed = false
                let period = days
                do {
                    if catalog.demo { result = catalog.summary; return }
                    let events = try await catalog.client.history(days: period)
                    let library = catalog.library
                    let summary = await Task.detached(priority: .userInitiated) {
                        ListeningSummary(events, library: library, days: period)
                    }.value
                    try Task.checkCancellation()
                    result = summary
                } catch { if !Task.isCancelled { failed = true } }
            }
    }
}
