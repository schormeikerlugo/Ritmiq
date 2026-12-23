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
                .environmentObject(player)
                .preferredColorScheme(theme.scheme)
                .tint(RQ.accent)
                .onChange(of: phase) { _, value in
                    if value != .active { player.persist() }
                }
        }
    }
}

private struct RootView: View {
    @EnvironmentObject private var player: Player
    @State private var catalog: Catalog?
    @State private var restoring = true
    @State private var failure: String?

    var body: some View {
        Group {
            if let catalog {
                MusicTabs {
                    player.clear()
                    if !catalog.demo { player.client.signOut() }
                    self.catalog = nil
                }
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
        Downloads.shared.activate(owner)
        player.restore(library, owner: owner)
        catalog = Catalog(library, owner: owner, client: player.client)
        player.streaks = catalog?.streaks
    }
}
