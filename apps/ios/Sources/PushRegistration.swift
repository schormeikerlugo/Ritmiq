import SwiftUI
import UserNotifications

@MainActor final class PushRegistration: ObservableObject {
    static let shared = PushRegistration()
    @Published private(set) var enabled = false
    @Published private(set) var busy = false
    @Published private(set) var problem: String?
    private weak var catalog: Catalog?
    private var revision = UUID()
    private var upload: Task<Void, Never>?
    private var requested = false
    private var environment: String? {
        guard let value = Bundle.main.object(forInfoDictionaryKey: "RitmiqPushEnvironment") as? String,
              ["development", "production"].contains(value) else { return nil }
        return value
    }
    var supported: Bool { environment != nil }
    private func key(_ owner: String) -> String { "ritmiq.push.\(owner)" }

    func restore(_ catalog: Catalog) {
        guard supported, !catalog.demo, self.catalog !== catalog else { return }
        self.catalog = catalog
        problem = nil
        if UserDefaults.standard.bool(forKey: key(catalog.owner)) { register(prompt: false) }
    }

    func register(prompt: Bool) {
        guard supported, let catalog, !busy else { return }
        busy = true
        problem = nil
        let current = revision
        Task {
            let center = UNUserNotificationCenter.current()
            let granted: Bool
            if prompt { granted = (try? await center.requestAuthorization(options: [.alert, .sound])) == true }
            else { granted = await center.notificationSettings().authorizationStatus == .authorized }
            guard current == revision, catalog === self.catalog else { return }
            guard granted else {
                busy = false
                problem = "Permite las notificaciones de Ritmiq en los ajustes de iOS."
                return
            }
            requested = true
            UIApplication.shared.registerForRemoteNotifications()
            try? await Task.sleep(for: .seconds(25))
            if current == revision && busy && upload == nil { failed() }
        }
    }

    func received(_ token: Data) {
        guard requested, let catalog, let environment else { return }
        let current = revision
        upload?.cancel()
        busy = true
        upload = Task {
            do {
                try await catalog.client.pushSubscription(token, environment: environment, owner: catalog.owner)
                guard current == revision, !Task.isCancelled else { return }
                UserDefaults.standard.set(true, forKey: key(catalog.owner))
                enabled = true
                problem = nil
                busy = false
                upload = nil
            } catch { if current == revision && !Task.isCancelled { failed() } }
        }
    }

    func failed() {
        guard requested else { return }
        problem = "No se pudo registrar este iPhone. Vuelve a intentarlo."
        busy = false
        upload = nil
    }

    func disable(signingOut: Bool) async {
        guard let catalog, let environment else { return }
        revision = UUID()
        upload?.cancel()
        upload = nil
        requested = false
        let key = key(catalog.owner)
        if signingOut { self.catalog = nil }
        if enabled || UserDefaults.standard.bool(forKey: key) || UIApplication.shared.isRegisteredForRemoteNotifications {
            UIApplication.shared.unregisterForRemoteNotifications()
            UNUserNotificationCenter.current().removeAllDeliveredNotifications()
            busy = true
            do {
                try await catalog.client.pushSubscription(nil, environment: environment, owner: catalog.owner)
                problem = nil
            } catch { problem = "Avisos desactivados aquí. No se pudo confirmar la baja en el servidor." }
        }
        UserDefaults.standard.removeObject(forKey: key)
        enabled = false
        busy = false
    }
}

struct PushSettings: View {
    @ObservedObject private var registration = PushRegistration.shared
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if registration.supported {
                Toggle("Notificaciones de Ritmiq", isOn: Binding(get: { registration.enabled }, set: { value in
                    if value { registration.register(prompt: true) }
                    else { Task { await registration.disable(signingOut: false) } }
                })).disabled(registration.busy)
                if registration.busy { ProgressView() }
                if let problem = registration.problem { Text(problem).font(.caption).foregroundStyle(RQ.warning) }
            } else {
                Text("Notificaciones").font(.subheadline.bold())
                Text("Los avisos de Amigos y Jam se muestran dentro de Ritmiq. Esta versión no admite avisos remotos de Apple.")
                    .font(.caption).foregroundStyle(RQ.muted)
            }
        }
    }
}
