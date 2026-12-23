import UIKit
import UserNotifications

// iOS can remove Now Playing when the phone itself is silent. Offer a quiet
// local notification with explicit commands for the current Jam only.
@MainActor
final class TVLockControls: NSObject, UNUserNotificationCenterDelegate {
    static let shared = TVLockControls()
    private let identifier = "ritmiq.tv.controls"
    private weak var store: JamStore?
    private var nonce = UUID()
    private let center = UNUserNotificationCenter.current()

    func enable(_ store: JamStore) async -> Bool {
        guard store.remote, let id = store.room?.id, !store.demo else { return false }
        let allowed = (try? await center.requestAuthorization(options: [.alert])) == true
        guard allowed, store.remote, store.room?.id == id else { return false }
        let actions = [("pause", "Pausar"), ("play", "Reproducir"), ("next", "Siguiente")].map {
            UNNotificationAction(identifier: $0.0, title: $0.1)
        }
        center.setNotificationCategories([UNNotificationCategory(identifier: identifier, actions: actions,
            intentIdentifiers: [], options: [])])
        center.delegate = self
        self.store = store
        nonce = UUID()
        return true
    }

    func clear() {
        guard store != nil else { return }
        hide()
        store = nil
        nonce = UUID()
    }

    func hide() {
        guard store != nil else { return }
        center.removePendingNotificationRequests(withIdentifiers: [identifier])
        center.removeDeliveredNotifications(withIdentifiers: [identifier])
    }

    func show() {
        guard let store, store.remote, store.lockControls else { return }
        let content = UNMutableNotificationContent()
        content.title = "Ritmiq · Mando de TV"
        content.body = "Mantén pulsado para controlar la reproducción."
        content.categoryIdentifier = identifier
        content.userInfo = ["session": nonce.uuidString]
        content.interruptionLevel = .active
        center.add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil)) { _ in }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                             withCompletionHandler completion: @escaping () -> Void) {
        let action = response.actionIdentifier
        let key = response.notification.request.content.userInfo["session"] as? String
        Task { @MainActor in
            defer { completion() }
            guard key == nonce.uuidString, let store, store.remote, store.lockControls,
                  ["play", "pause", "next"].contains(action) else { return }
            store.control(action)
            await store.finishCommands()
            if UIApplication.shared.applicationState != .active { show() }
        }
    }
}
