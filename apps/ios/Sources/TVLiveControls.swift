import ActivityKit
import SwiftUI

@MainActor
final class TVLiveControls: ObservableObject {
    typealias Remote = Activity<TVActivity>
    enum Status { case idle, active, disabled, unavailable, dismissed }
    @Published private(set) var status = Status.idle
    private var activity: Remote?
    private var observer: Task<Void, Never>?
    private var updateTask: Task<Void, Never>?
    private var lastState: TVActivity.ContentState?
    private var connection: String?
    private weak var store: JamStore?

    static func removeOrphans() async {
        for old in Remote.activities {
            await old.end(nil, dismissalPolicy: .immediate)
        }
    }

    func begin(_ store: JamStore) {
        guard store.remote, let room = store.room, activity == nil else { return }
        #if targetEnvironment(simulator)
        if store.demo && !ProcessInfo.processInfo.arguments.contains("-ritmiq-tv-test") { return }
        #endif
        guard UIApplication.shared.applicationState == .active else { return }
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { status = .disabled; return }
        let token = UUID().uuidString
        let state = Self.display(room)
        do {
            let item = try Remote.request(attributes: TVActivity(connection: token),
                content: ActivityContent(state: state, staleDate: nil), pushType: nil)
            self.store = store
            connection = token
            activity = item
            lastState = state
            status = .active
            TVCommandIntent.dispatch = { [weak self] key, action in
                await self?.perform(key: key, action: action)
            }
            observer = Task { [weak self] in
                for await state in item.activityStateUpdates {
                    guard !Task.isCancelled, self?.connection == token else { return }
                    if state == .dismissed || state == .ended {
                        self?.stop()
                        self?.status = .dismissed
                        return
                    }
                }
            }
        } catch { status = .unavailable }
    }

    static func display(_ room: JamRoom) -> TVActivity.ContentState {
        let song = room.current_track?.song
        return .init(title: String((song?.title ?? "TV conectada").prefix(100)),
                     artist: String((song?.artist ?? "Ritmiq").prefix(70)),
                     playing: song != nil && room.is_playing)
    }

    // The host broadcasts every three seconds. Only refresh the lock screen
    // when the displayed metadata or transport state actually changes.
    func update(_ room: JamRoom) {
        guard let activity else { return }
        let state = Self.display(room)
        guard state != lastState else { return }
        lastState = state
        let previous = updateTask
        updateTask = Task {
            await previous?.value
            guard !Task.isCancelled else { return }
            await activity.update(ActivityContent(state: state, staleDate: nil))
        }
    }

    private func perform(key: String, action: String) async {
        guard key == connection, let store, store.remote, status == .active,
              ["play", "pause", "prev", "next"].contains(action) else { return }
        store.control(action, fromLockScreen: true)
        await store.finishCommands()
        await updateTask?.value
    }

    func stop() {
        observer?.cancel()
        observer = nil
        updateTask?.cancel()
        updateTask = nil
        if connection != nil { TVCommandIntent.dispatch = nil }
        connection = nil
        store = nil
        lastState = nil
        status = .idle
        if let activity {
            self.activity = nil
            Task { await activity.end(nil, dismissalPolicy: .immediate) }
        }
    }
}
