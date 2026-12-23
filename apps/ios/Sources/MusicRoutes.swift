import SwiftUI

struct MusicEndpoint: Codable, Equatable {
    let url: URL
    let token: String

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
    enum Mode: String, CaseIterable { case auto = "Automático", pc = "Priorizar mi PC", fast = "Más rápido" }
    @Published private(set) var link: MusicEndpoint?
    @Published private(set) var mode = Mode.auto
    @Published private(set) var usingPC = false
    @Published private(set) var serverMS: Int?
    @Published private(set) var pcMS: Int?
    private var server: MusicEndpoint?
    private var lastTest = Date.distantPast
    private var revision = UUID()
    private let http: URLSession
    init(http: URLSession) { self.http = http }
    var name: String { usingPC ? "Mi ordenador" : "Servidor 24/7" }
    var current: MusicEndpoint? { usingPC ? link : server }
    var alternate: MusicEndpoint? { usingPC ? server : link }
    func configure(server: MusicEndpoint?, link: MusicEndpoint?) {
        guard server != self.server || link != self.link else { return }
        revision = UUID()
        self.server = server
        self.link = link
        serverMS = nil
        pcMS = nil
        select(Mode(rawValue: UserDefaults.standard.string(forKey: "ritmiq.route") ?? "") ?? .auto)
    }
    func select(_ mode: Mode) {
        revision = UUID()
        self.mode = mode
        usingPC = link != nil && (mode == .pc || server == nil)
        lastTest = .distantPast
    }
    func refreshIfNeeded() {
        guard link != nil, Date().timeIntervalSince(lastTest) > 45 else { return }
        lastTest = Date()
        Task { _ = await probe() }
    }
    func failed(_ url: URL) {
        guard let active = current, alternate != nil, url.host == active.url.host,
              url.port == active.url.port, url.scheme == active.url.scheme else { return }
        usingPC.toggle()
        lastTest = Date()
        revision = UUID()
    }
    private nonisolated static func ping(_ url: URL?, http: URLSession) async -> Int? {
        struct Health: Decodable { let ok: Bool; let service: String }
        guard let url else { return nil }
        let start = ProcessInfo.processInfo.systemUptime
        let req = URLRequest(url: url.appending(path: "health"), cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 3)
        guard let (data, response) = try? await http.data(for: req, delegate: RejectRedirect()),
              (response as? HTTPURLResponse)?.statusCode == 200,
              let result = try? JSONDecoder().decode(Health.self, from: data), result.ok, result.service == "ritmiq" else { return nil }
        return max(1, Int((ProcessInfo.processInfo.systemUptime - start) * 1000))
    }
    func probe() async -> String? {
        let version = revision
        let cloud = server?.url, pc = link?.url
        async let a = Self.ping(cloud, http: http)
        async let b = Self.ping(pc, http: http)
        let (first, second) = await (a, b)
        guard version == revision, !Task.isCancelled else { return nil }
        serverMS = first
        pcMS = second
        lastTest = Date()
        usingPC = second != nil && (first == nil || mode == .pc || (mode == .fast && (second ?? .max) < (first ?? .max)))
        return (usingPC ? second : first).map { "\($0) ms" }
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
        guard MusicEndpoint.address(url.absoluteString) == url, url != server?.url else { throw ClientError.connection }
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
    @ObservedObject var routes: MusicRoutes
    @StateObject private var nearby = NearbyComputers()
    @State private var address = ""
    @State private var pending: MusicRoutes.Pending?
    @State private var notice = ""
    @State private var busy = false
    @State private var confirm = false
    @State private var youtube = ""
    var body: some View {
        PreferenceGroup("Conexión") {
            LabeledContent("Ruta preferida", value: routes.name)
            Picker("Modo", selection: Binding(get: { routes.mode }, set: { mode in
                UserDefaults.standard.set(mode.rawValue, forKey: "ritmiq.route")
                routes.select(mode)
                probe()
            })) {
                ForEach(MusicRoutes.Mode.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }.disabled(busy)
            Text("Automático prioriza el servidor 24/7. El modo más rápido compara la latencia de ambos. Las descargas del iPhone siempre van primero.").preferenceHint()
            LabeledContent("Servidor 24/7", value: routes.serverMS.map { "\($0) ms" } ?? "—")
            if routes.link != nil { LabeledContent("Mi ordenador", value: routes.pcMS.map { "\($0) ms" } ?? "—") }
            Button("Probar conexión") { probe() }.disabled(busy)
        }
        PreferenceGroup("Mi ordenador") {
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
                Button("Vincular ordenador") { confirm = true }.disabled(MusicEndpoint.address(address) == nil)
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
