import SwiftUI
import Network

struct MusicEndpoint: Codable, Equatable {
    let url: URL
    let token: String
    // Same service as ritmiq.org on the home network. Only the server's
    // public LAN media routes are used; never forward a persistent token.
    static let home = MusicEndpoint(url: URL(string: "http://192.168.50.10:3939")!, token: "")
    var isHome: Bool { url == Self.home.url }
    func authorize(_ request: inout URLRequest) {
        if isHome {
            request.allowsCellularAccess = false
            request.httpShouldHandleCookies = false
        } else if !token.isEmpty {
            request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
    }

    static func address(_ input: String) -> URL? {
        let text = input.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard var parts = URLComponents(string: text.contains("://") ? text : "http://" + text),
              parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
              ["", "/"].contains(parts.path), let host = parts.host, !host.isEmpty,
              !text.contains("%"), (1...65535).contains(parts.port ?? 3939) else { return nil }
        let ip = host.split(separator: ".", omittingEmptySubsequences: false).compactMap { UInt8($0) }
        let lan = ip.count == 4 && ip.map(String.init).joined(separator: ".") == host &&
            (ip[0] == 10 || (ip[0] == 192 && ip[1] == 168) || (ip[0] == 172 && (16...31).contains(ip[1])))
        let local = host.range(of: #"^[a-z0-9][a-z0-9-]*\.local$"#, options: .regularExpression) != nil
        if parts.scheme == "http" {
            guard lan || local else { return nil }
            if parts.port == nil { parts.port = 3939 }
        } else if parts.scheme != "https" { return nil }
        parts.path = ""
        return parts.url
    }
}

final class RejectRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

@MainActor final class MusicRoutes: ObservableObject {
    enum Mode: String, CaseIterable {
        case auto = "Automático", local = "Solo local", remote = "Solo remoto", pc = "Priorizar mi PC", fast = "Más rápido"
    }
    @Published private(set) var link: MusicEndpoint?
    @Published private(set) var mode = Mode.auto
    @Published private(set) var usingPC = false
    @Published private(set) var serverMS: Int?
    @Published private(set) var pcMS: Int?
    @Published private(set) var homeMS: Int?
    @Published private(set) var usingHome = false
    @Published private(set) var cellular = false
    @Published private(set) var connected = true
    private(set) var wifi = true
    var onChange: (() -> Void)?
    private var monitor: NWPathMonitor?
    private var preparation: Task<Void, Never>?
    private var preparationID = UUID()
    private var wifiBlockedUntil = Date.distantPast
    private var server: MusicEndpoint?
    private var lastTest = Date.distantPast
    private var revision = UUID()
    private let http: URLSession
    init(http: URLSession) { self.http = http }
    deinit { monitor?.cancel() }
    var hasHome: Bool { server?.url.host == "ritmiq.org" }
    var name: String { usingHome ? "Red local" : usingPC ? "Mi ordenador" : mode == .local ? "Local sin conexión" : "Servidor 24/7" }
    var current: MusicEndpoint? {
        if usingHome { return .home }
        if mode == .local { return nil }
        return usingPC ? link : server
    }
    var alternate: MusicEndpoint? {
        guard mode != .remote, mode != .local else { return nil }
        return usingPC || usingHome ? server : link
    }
    var remoteHost: String { server?.url.host ?? "—" }
    func monitorNetwork() {
        guard monitor == nil else { return }
        let monitor = NWPathMonitor()
        self.monitor = monitor
        monitor.pathUpdateHandler = { [weak self] path in
            Task { @MainActor [weak self] in
                self?.networkChanged(wifi: path.usesInterfaceType(.wifi) || path.usesInterfaceType(.wiredEthernet),
                                     cellular: path.usesInterfaceType(.cellular), connected: path.status == .satisfied)
            }
        }
        monitor.start(queue: DispatchQueue(label: "org.ritmiq.routes"))
    }
    func networkChanged(wifi: Bool, cellular: Bool, connected: Bool) {
        self.wifi = wifi
        self.cellular = cellular
        self.connected = connected
        wifiBlockedUntil = .distantPast
        select(mode)
        if connected { refreshIfNeeded() }
    }
    func configure(server: MusicEndpoint?, link: MusicEndpoint?) {
        guard server != self.server || link != self.link else { return }
        revision = UUID()
        self.server = server
        self.link = link
        serverMS = nil
        pcMS = nil
        homeMS = nil
        wifiBlockedUntil = .distantPast
        select(Mode(rawValue: UserDefaults.standard.string(forKey: "ritmiq.route") ?? "") ?? .auto)
    }
    func select(_ mode: Mode) {
        revision = UUID()
        preparation?.cancel()
        preparation = nil
        wifiBlockedUntil = .distantPast
        self.mode = mode
        usingHome = false
        usingPC = link != nil && (mode == .pc || server == nil)
        lastTest = .distantPast
        onChange?()
    }
    func refreshIfNeeded() {
        guard (link != nil || hasHome), Date().timeIntervalSince(lastTest) > 45 else { return }
        Task { await prepare() }
    }
    // Wait for a single shared decision, including when a playlist is
    // submitted at the same time as the path monitor reports a change.
    func prepare() async {
        if let preparation { await preparation.value; return }
        guard connected, mode != .remote, Date().timeIntervalSince(lastTest) > 45 else { return }
        let version = revision
        let id = UUID()
        preparationID = id
        let job = Task { @MainActor in
            guard version == revision, !Task.isCancelled else { return }
            if mode == .fast || mode == .pc || (!hasHome && link != nil) {
                _ = await probe()
                return
            }
            let result = await Self.ping(homeAddress, http: http)
            guard version == revision, !Task.isCancelled else { return }
            homeMS = result
            usingHome = result != nil
            usingPC = false
            lastTest = Date()
        }
        preparation = job
        await job.value
        if preparationID == id { preparation = nil }
    }
    private var homeAddress: URL? {
        guard hasHome, wifi, !cellular, connected, mode != .remote, Date() >= wifiBlockedUntil else { return nil }
        return MusicEndpoint.home.url
    }
    func failed(_ url: URL) {
        guard let active = current, alternate != nil, url.host == active.url.host,
              url.port == active.url.port, url.scheme == active.url.scheme else { return }
        if usingHome {
            usingHome = false
            wifiBlockedUntil = Date().addingTimeInterval(45)
        } else { usingPC.toggle() }
        lastTest = Date()
        revision = UUID()
    }
    // Several tasks may fail on the same route together. Only the first
    // failure should switch routes; its siblings can use that same retry.
    func retryAfterFailure(_ url: URL) -> Bool {
        if !connected { return true }
        failed(url)
        guard let active = current?.url else { return false }
        return active.host != url.host || active.port != url.port || active.scheme != url.scheme
    }
    private nonisolated static func ping(_ url: URL?, http: URLSession) async -> Int? {
        struct Health: Decodable { let ok: Bool; let service: String }
        guard let url else { return nil }
        let start = ProcessInfo.processInfo.systemUptime
        var req = URLRequest(url: url.appending(path: "health"), cachePolicy: .reloadIgnoringLocalCacheData,
                             timeoutInterval: url == MusicEndpoint.home.url ? 1.2 : 3)
        if url == MusicEndpoint.home.url { MusicEndpoint.home.authorize(&req) }
        guard let (data, response) = try? await http.data(for: req, delegate: RejectRedirect()),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let result = try? JSONDecoder().decode(Health.self, from: data), result.ok, result.service == "ritmiq" else { return nil }
        return max(1, Int((ProcessInfo.processInfo.systemUptime - start) * 1000))
    }
    func probe() async -> String? {
        let version = revision
        wifiBlockedUntil = .distantPast
        let cloud = mode == .local ? nil : server?.url
        let pc = mode == .remote || mode == .local ? nil : link?.url
        let home = homeAddress
        async let a = Self.ping(cloud, http: http)
        async let b = Self.ping(pc, http: http)
        async let c = Self.ping(home, http: http)
        let (first, second, direct) = await (a, b, c)
        guard version == revision, !Task.isCancelled else { return nil }
        serverMS = first
        pcMS = second
        homeMS = direct
        lastTest = Date()
        let previous = current
        usingHome = direct != nil && (mode == .fast
            ? (direct ?? .max) <= min(first ?? .max, second ?? .max)
            : mode != .pc || second == nil)
        usingPC = !usingHome && second != nil && (first == nil || mode == .pc || (mode == .fast && (second ?? .max) < (first ?? .max)))
        if previous != current { onChange?() }
        if usingHome { return direct.map { "\($0) ms" } }
        return (usingPC ? second : first).map { "\($0) ms" }
    }
    func cachedIDs(_ ids: [String], at endpoint: MusicEndpoint, wifiOnly: Bool = false) async throws -> Set<String> {
        struct Response: Decodable { let cached: [String] }
        guard !ids.isEmpty, ids.count <= 100, endpoint == current else { throw ClientError.connection }
        let url = endpoint.url.appending(path: "shared-cache/check")
            .appending(queryItems: [.init(name: "yt", value: ids.joined(separator: ","))])
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 3)
        request.allowsCellularAccess = !wifiOnly
        endpoint.authorize(&request)
        let (data, response) = try await http.data(for: request, delegate: RejectRedirect())
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ClientError.connection }
        return Set(try JSONDecoder().decode(Response.self, from: data).cached).intersection(ids)
    }
    struct Pending {
        let url: URL
        let id = UUID().uuidString.lowercased()
        let pin = String(Int.random(in: 1000...9999))
    }
    func pair(_ pending: Pending, checking: Bool) async throws -> MusicEndpoint? {
        struct Reply: Decodable { let status: String; let deviceToken: String? }
        let version = revision
        let url = pending.url
        guard MusicEndpoint.address(url.absoluteString) == url, url != server?.url, url != MusicEndpoint.home.url else { throw ClientError.connection }
        var request: URLRequest
        if checking {
            request = URLRequest(url: url.appending(path: "pair/status").appending(queryItems: [.init(name: "device_id", value: pending.id)]))
        } else {
            guard await Self.ping(url, http: http) != nil, version == revision else { throw ClientError.connection }
            request = URLRequest(url: url.appending(path: "pair"))
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: [
                "device_id": pending.id, "display_name": "Ritmiq · iPhone", "pin": pending.pin])
        }
        request.timeoutInterval = 6
        request.cachePolicy = .reloadIgnoringLocalCacheData
        let (data, response) = try await http.data(for: request, delegate: RejectRedirect())
        try Task.checkCancellation()
        guard version == revision, (response as? HTTPURLResponse)?.statusCode == 200 else { throw ClientError.connection }
        let reply = try JSONDecoder().decode(Reply.self, from: data)
        if reply.status == "pending" { return nil }
        guard reply.status == "approved", let token = reply.deviceToken, !token.isEmpty else { throw ClientError.pending }
        return MusicEndpoint(url: url, token: token)
    }
}

private final class NearbyComputers: NSObject, ObservableObject, NetServiceBrowserDelegate, NetServiceDelegate {
    private let browser = NetServiceBrowser()
    private var services = [NetService]()
    @Published var addresses = [String]()
    @Published var searching = false
    func start() {
        stop()
        addresses.removeAll()
        browser.delegate = self
        searching = true
        browser.searchForServices(ofType: "_ritmiq._tcp.", inDomain: "local.")
    }
    func stop() {
        browser.stop()
        services.forEach { $0.stop() }
        services.removeAll()
        searching = false
    }
    func netServiceBrowser(_ browser: NetServiceBrowser, didFind service: NetService, moreComing: Bool) {
        services.append(service)
        service.delegate = self
        service.resolve(withTimeout: 5)
    }
    func netServiceBrowser(_ browser: NetServiceBrowser, didNotSearch errorDict: [String: NSNumber]) { stop() }
    func netServiceDidResolveAddress(_ sender: NetService) {
        guard let host = sender.hostName?.trimmingCharacters(in: CharacterSet(charactersIn: ".")),
              let url = MusicEndpoint.address("\(host):\(sender.port)"), !addresses.contains(url.absoluteString) else { return }
        addresses.append(url.absoluteString)
    }
}

struct NetworkPreferences: View {
    @EnvironmentObject private var catalog: Catalog
    var body: some View {
        if catalog.demo {
            PreferenceGroup("Prueba local") { Text("Inicia sesión para vincular tu ordenador o probar el servidor 24/7.") }
        } else { RouteControls(routes: catalog.client.routes) }
    }
}

private struct RouteControls: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @ObservedObject var routes: MusicRoutes
    @StateObject private var nearby = NearbyComputers()
    @State private var address = ""
    @State private var pending: MusicRoutes.Pending?
    @State private var notice = ""
    @State private var busy = false
    @State private var confirm = false
    @State private var youtube = ""
    var body: some View {
        PreferenceGroup("Servidor de Ritmiq") {
            HStack(spacing: 12) {
                Image(systemName: routes.usingHome ? "wifi" : "network")
                    .font(.title2).foregroundStyle(RQ.trackAccent)
                VStack(alignment: .leading, spacing: 3) {
                    Text(routes.connected ? routes.name : "Sin conexión").font(.headline)
                    Text(routes.usingHome ? "Acceso directo por Wi-Fi" : "Ruta para nuevas solicitudes").preferenceHint()
                }
            }
            Divider()
            Picker("Modo", selection: Binding(get: { routes.mode }, set: { mode in
                UserDefaults.standard.set(mode.rawValue, forKey: "ritmiq.route")
                routes.select(mode)
                probe()
            })) {
                ForEach(MusicRoutes.Mode.allCases.filter { mode in
                    (mode != .pc || routes.link != nil || routes.mode == .pc) && (mode != .local || routes.hasHome)
                }, id: \.self) { Text($0.rawValue).tag($0) }
            }.disabled(busy)
            Text("Automático intenta primero la red local y usa la conexión remota fuera de casa. Solo local y Solo remoto fijan la ruta.").preferenceHint()
            if routes.hasHome {
                LabeledContent("192.168.50.10:3939", value: routes.homeMS.map { "\($0) ms" } ?? "—")
                Text("La ruta local usa HTTP sin cifrar. En redes que no sean de confianza, elige Solo remoto.").preferenceHint()
            }
            LabeledContent(routes.remoteHost, value: routes.serverMS.map { "\($0) ms" } ?? "—")
            if routes.link != nil { LabeledContent("Mi ordenador", value: routes.pcMS.map { "\($0) ms" } ?? "—") }
            if downloads.rate.bytesPerSecond > 0 {
                LabeledContent("Última velocidad", value: downloads.rate.speedLabel)
            }
            Button("Probar conexión") { probe() }.disabled(busy)
        }.task { if !busy { _ = await routes.probe() } }
        PreferenceGroup("Otro ordenador") {
            if let link = routes.link {
                Text(link.url.absoluteString).textSelection(.enabled)
                Button("Desvincular de este iPhone", role: .destructive) {
                    do { try catalog.client.storeLink(nil, owner: catalog.owner); notice = "Se olvidó el ordenador. Puedes revocar el acceso desde él." }
                    catch { notice = "No se pudo actualizar el llavero." }
                }
            } else if let pending {
                Text(pending.pin).font(.largeTitle.bold().monospacedDigit()).foregroundStyle(RQ.trackAccent)
                Text("Comprueba el PIN en Ritmiq Desktop y aprueba la solicitud allí.").preferenceHint()
                Button("Comprobar autorización") { pair(pending, checking: true) }
                Button("Cancelar", role: .cancel) { self.pending = nil; notice = "" }
            } else {
                Button(nearby.searching ? "Detener búsqueda" : "Buscar en mi red", systemImage: "wifi") {
                    if nearby.searching { nearby.stop() } else { nearby.start() }
                }
                ForEach(nearby.addresses, id: \.self) { value in Button(value) { address = value; nearby.stop() } }
                TextField("192.168.1.10:3939 o URL HTTPS", text: $address).keyboardType(.URL)
                    .autocorrectionDisabled().textInputAutocapitalization(.never).textFieldStyle(.roundedBorder)
                Text("Usa la dirección de Ritmiq Desktop o su túnel HTTPS. El servidor debe admitir vinculación por PIN.").preferenceHint()
                if MusicEndpoint.address(address) == MusicEndpoint.home.url {
                    Text("Esta dirección ya está incluida en Automático. No requiere otro PIN.").preferenceHint()
                }
                Button("Vincular ordenador") { confirm = true }
                    .disabled(MusicEndpoint.address(address) == nil || MusicEndpoint.address(address) == MusicEndpoint.home.url)
                    .confirmationDialog("¿Confías en este ordenador?", isPresented: $confirm, titleVisibility: .visible) {
                        Button("Solicitar vinculación") {
                            if let url = MusicEndpoint.address(address) { nearby.stop(); pair(.init(url: url), checking: false) }
                        }
                    } message: {
                        Text("Comprueba la dirección. En HTTP local, el permiso de reproducción y las búsquedas viajan sin cifrar. Úsalo solo en una red privada de confianza.")
                    }
            }
        }.disabled(busy)
        if busy { ProgressView() }
        if !notice.isEmpty { Text(notice).preferenceHint() }
        PreferenceGroup("YouTube · servidor 24/7") {
            Text("La sesión de YouTube se gestiona en el servidor por dispositivo. La vinculación de la PWA no se comparte automáticamente.").preferenceHint()
            Button("Consultar vinculación") {
                busy = true
                Task {
                    defer { busy = false }
                    if let linked = try? await catalog.client.youtubeLinked() {
                        youtube = linked ? "Sesión propia vinculada al iPhone" : "Se usa la configuración del servidor"
                    } else { youtube = "No se pudo consultar la vinculación." }
                }
            }.disabled(busy)
            if !youtube.isEmpty { Text(youtube).preferenceHint() }
        }
        .onDisappear { nearby.stop() }
    }
    private func probe() {
        busy = true
        Task {
            notice = await routes.probe() == nil ? "Sin respuesta. Revisa tu conexión." : "Conexión disponible."
            busy = false
        }
    }
    private func pair(_ request: MusicRoutes.Pending, checking: Bool) {
        busy = true
        Task {
            defer { busy = false }
            do {
                if let link = try await routes.pair(request, checking: checking) {
                    try catalog.client.storeLink(link, owner: catalog.owner)
                    pending = nil
                    notice = "Ordenador vinculado."
                    _ = await routes.probe()
                } else { pending = request; notice = "Esperando autorización." }
            } catch { notice = "Comprueba la dirección, el permiso de red local y la autorización del ordenador." }
        }
    }
}
