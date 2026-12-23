import SwiftUI

@main
struct RitmiqApp: App {
    @UIApplicationDelegateAdaptor(DownloadDelegate.self) private var appDelegate
    @StateObject private var player = Player()
    @AppStorage("ritmiq.theme") private var theme: Theme = .dark
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .modifier(MotionSettings())
                .environmentObject(player)
                .preferredColorScheme(theme.scheme)
                .tint(RQ.accent)
                .onChange(of: phase) { _, value in
                    if value != .active { player.persist() }
                    if value == .background { Downloads.shared.setBackground(true) }
                    if value == .active {
                        player.client.routes.refreshIfNeeded()
                        Downloads.shared.setBackground(false)
                    }
                }
                .onReceive(NotificationCenter.default.publisher(for: .NSProcessInfoPowerStateDidChange)) { _ in
                    Downloads.shared.preferencesChanged()
                }
        }
    }
}

private struct RootView: View {
    @EnvironmentObject private var player: Player
    @State private var catalog: Catalog?
    @State private var restoring = true
    @State private var signingOut = false
    @State private var failure: String?

    var body: some View {
        Group {
            if let catalog {
                MusicTabs {
                    guard !signingOut else { return }
                    signingOut = true
                    let room = catalog.jam.room
                    let hosting = catalog.jam.hosting
                    catalog.live.stop()
                    catalog.jam.stop()
                    player.clear()
                    Downloads.shared.activate("")
                    Task {
                        if !catalog.demo {
                            let cleanup = Task {
                                async let unsubscribe: Void = PushRegistration.shared.disable(signingOut: true)
                                if let room {
                                    try? await catalog.client.exitJam(room, hosting: hosting, owner: catalog.owner)
                                }
                                await catalog.live.finishPresence()
                                await unsubscribe
                            }
                            let timeout = Task {
                                do { try await Task.sleep(for: .seconds(2)) } catch { return }
                                cleanup.cancel()
                                catalog.live.cancelPresence()
                            }
                            await cleanup.value
                            timeout.cancel()
                            player.client.signOut()
                        }
                        self.catalog = nil
                        signingOut = false
                    }
                }
                .disabled(signingOut)
                .overlay { if signingOut { ProgressView("Cerrando sesión…") } }
                .environmentObject(catalog)
                .environmentObject(Downloads.shared)
            } else if restoring {
                ProgressView("Ritmiq")
            } else {
                AccessView(client: player.client, failure: $failure, open: open)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(RQ.base.ignoresSafeArea())
        .foregroundStyle(RQ.text)
        .task {
            guard restoring else { return }
            defer { restoring = false }
            await TVLiveControls.removeOrphans()
            #if targetEnvironment(simulator)
            if ProcessInfo.processInfo.arguments.contains("-ritmiq-demo-test") { return }
            #endif
            guard let owner = player.client.owner else { return }
            if let cached = await Catalog.cached(for: owner) {
                open(cached, owner)
                await catalog?.refresh()
            } else {
                do { open(try await player.client.connect(), owner) }
                catch { failure = (error as? ClientError ?? .connection).localizedDescription }
            }
        }
    }

    private func open(_ library: Library, _ owner: String) {
        failure = nil
        Downloads.shared.activate(owner, client: owner == "demo" ? nil : player.client)
        #if targetEnvironment(simulator)
        if owner == "demo", ProcessInfo.processInfo.arguments.contains("-ritmiq-scroll-test") {
            let transfers = ProcessInfo.processInfo.arguments.contains("-ritmiq-download-test")
            let karaoke = ProcessInfo.processInfo.arguments.contains("-ritmiq-karaoke-test")
            let tracks = (1...24).map { i in
                Song(id: "local\(i)", title: i == 2 ? "La canción con un nombre largo para comprobar el espacio disponible" : "Pista \(i)",
                     artist: "Ritmiq", cover_url: karaoke ? "ritmiq-test:cover\(i)" : nil,
                     yt_id: transfers ? "test\(i)" : nil, duration_seconds: 16, demoFile: "demo\(i % 3)")
            }
            if transfers { Downloads.shared.preview(tracks) }
            let list = Playlist(id: "test", name: "Recorrido", cover_url: nil, is_favorites: false,
                playlist_tracks: tracks.enumerated().map { .init(track_id: $0.element.id, position: $0.offset) })
            catalog = Catalog(Library(songs: tracks, playlists: [list]), owner: owner, client: player.client)
            return
        }
        #endif
        player.restore(library, owner: owner)
        catalog = Catalog(library, owner: owner, client: player.client)
        if let catalog { PushRegistration.shared.restore(catalog) }
        player.streaks = catalog?.streaks
    }
}
