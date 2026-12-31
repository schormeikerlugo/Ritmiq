import SwiftUI

enum MusicTab: String, CaseIterable {
    case home = "Inicio", search = "Buscar", library = "Biblioteca", friends = "Amigos", settings = "Ajustes"
    var icon: String {
        switch self {
        case .home: "Home"
        case .search: "Search"
        case .library: "Library"
        case .friends: "Users"
        case .settings: "Settings"
        }
    }
}

enum Destination: Hashable {
    case preferences(PreferencePage)
    case stats
    case downloads
    case playlist(String)
    case artist(String)
    case album(String, ArtistProfile.Album)
}

struct MusicTabs: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var player: Player
    @Environment(\.scenePhase) private var phase
    @Environment(\.motion) private var motion
    @Namespace private var playerTransition
    @State private var tab = MusicTab.home
    @State private var path: [Destination] = []
    @State private var expanded = false
    @State private var requestedArtist: String?
    @State private var filter = "Playlists"
    @State private var search = ""
    let signOut: () -> Void

    private var screens: some View {
        NavigationStack(path: $path) {
            ZStack {
                switch tab {
                case .home:
                    HomeScreen {
                        filter = "Playlists"
                        tab = .library
                    } search: { tab = .search }
                case .search: SearchScreen(query: $search)
                case .library: LibraryView(filter: $filter) { tab = .settings }
                case .friends: FriendsScreen()
                case .settings: SettingsScreen(signOut: signOut)
                }
            }
            .animation(motion.standard(0.2), value: tab)
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: Destination.self) { target in
                switch target {
                case .preferences(let page): PreferenceDetail(page: page)
                case .playlist(let id):
                    if let list = catalog.library.playlists.first(where: { $0.id == id }) {
                        PlaylistView(playlist: list, songs: list.songs(in: catalog.library.lookup))
                    } else { ContentUnavailableView("Playlist no disponible", systemImage: "music.note.list") }
                case .artist(let artist): ArtistScreen(artist: artist)
                case .album(let artist, let album): AlbumScreen(artist: artist, album: album)
                case .stats: ActivityScreen(store: catalog.streaks)
                case .downloads: DownloadScreen(query: "").musicBackground().navigationTitle("Descargados").musicNavigationBar()
                }
            }
        }
    }

    var body: some View {
        let activity = PresenceUpdate(allowed: phase == .active ? catalog.profile?.show_activity : false,
            playing: player.playing && !player.controllingTV, buffering: player.buffering, song: player.queue.current)
        // Give every destination its own viewport. The bar takes its actual
        // height (tabs alone, or tabs + player), including after a queue change.
        VStack(spacing: 0) {
            screens.frame(maxWidth: .infinity, maxHeight: .infinity)
                .transformEnvironment(\.motion) { if expanded { $0.active = false } }
            VStack(spacing: 6) {
                MiniPlayer(expanded: $expanded)
                    .animation(motion.emphasized(0.24), value: player.queue.current != nil)
                    .transformEnvironment(\.motion) { if expanded { $0.active = false } }
                    .playerSource(playerTransition)
                HStack(spacing: 0) {
                    ForEach(MusicTab.allCases, id: \.self) { item in
                        let active = tab == item && path.isEmpty
                        Button {
                            path.removeAll()
                            tab = item
                        } label: {
                            VStack(spacing: 2) {
                                Group {
                                    if item == .settings && !catalog.demo {
                                        Avatar(name: catalog.name, url: catalog.profile?.avatar_url, size: 24)
                                    } else { Icon(item.icon, 22, filled: active) }
                                }.frame(height: 24)
                                    .overlay(alignment: .topTrailing) {
                                        if item == .library { LibraryTransferBadge() }
                                        if item == .friends && catalog.badge > 0 {
                                            Text(catalog.badge > 9 ? "9+" : "\(catalog.badge)")
                                                .font(.system(size: 10, weight: .bold)).foregroundStyle(.white)
                                                .frame(width: 17, height: 17).background(RQ.danger, in: Circle()).offset(x: 9, y: -5)
                                        }
                                    }
                                Text(item.rawValue).font(.system(size: 10, weight: active ? .semibold : .regular)).tracking(0.2)
                            }
                            .frame(maxWidth: .infinity).frame(height: 60).contentShape(Rectangle())
                            .foregroundStyle(active ? RQ.text : RQ.muted)
                            .animation(motion.standard(0.12), value: active)
                        }
                        .buttonStyle(PressStyle(scale: 0.94)).accessibilityLabel(item.rawValue)
                        .accessibilityIdentifier("tab.\(item.icon)").accessibilityAddTraits(active ? .isSelected : [])
                    }
                }
                .padding(.horizontal, 8)
                .background(RQ.nav.ignoresSafeArea(edges: .bottom))
                .overlay(alignment: .top) { RQ.border.frame(height: 1) }
            }.padding(.top, 12).fixedSize(horizontal: false, vertical: true)
        }
        .overlay(alignment: .top) { if !expanded { SocialBanner() } }
        .overlay {
            if !expanded { CelebrationLayer(store: catalog.streaks) }
        }
        .modifier(JamPresenter(store: catalog.jam, enabled: !expanded))
        .fullScreenCover(isPresented: $expanded, onDismiss: {
            if let artist = requestedArtist {
                requestedArtist = nil
                path.append(.artist(artist))
            }
        }) {
            NowPlaying(openArtist: { artist in
                requestedArtist = artist
                expanded = false
            }).overlay(alignment: .top) { SocialBanner() }
                .modifier(JamPresenter(store: catalog.jam, enabled: true))
                .overlay { CelebrationLayer(store: catalog.streaks) }.catalogFeedback()
                .playerDestination(playerTransition, zoom: !motion.reduced)
                // The zoom transition also recognizes horizontal dismissals.
                // Keep dismissal on the header so cover gestures change tracks.
                .interactiveDismissDisabled()
        }
        .catalogFeedback(enabled: !expanded)
        .onChange(of: player.queue.current == nil) { _, empty in if empty { expanded = false } }
        .onReceive(catalog.$library) { library in player.reconcileMetadata(library) }
        .task { if !catalog.working { await catalog.loadPersonalization() } }
        .onChange(of: phase, initial: true) { _, value in
            player.updateRemoteClock(visible: value == .active)
            catalog.streaks.setActive(value == .active)
            if value == .active {
                TVLockControls.shared.hide()
                catalog.live.activate(catalog)
                catalog.jam.attach(player)
            } else if value == .background {
                catalog.live.stop()
                TVLockControls.shared.show()
            }
        }
        .task(id: activity) {
            guard !catalog.demo else { return }
            repeat {
                catalog.live.publish(activity.song, position: player.progress.seconds)
                guard activity.song != nil else { return }
                do { try await Task.sleep(for: .seconds(30)) } catch { return }
            } while !Task.isCancelled
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.significantTimeChangeNotification)) { _ in
            catalog.streaks.refresh()
        }
    }
}

// Leave the system back item and interactive pop gesture intact. The material
// extends into the navigation safe area without covering the first row.
private struct MusicNavigationBar: ViewModifier {
    @Environment(\.accessibilityReduceTransparency) private var opaque
    @Environment(\.motion) private var motion
    let compact: Bool

    func body(content: Content) -> some View {
        content
            .navigationBarTitleDisplayMode(.inline)
            .toolbar(.visible, for: .navigationBar)
            .toolbarBackground(.hidden, for: .navigationBar)
            .overlay(alignment: .top) {
                Color.clear.frame(height: 1)
                    .background(opaque ? AnyShapeStyle(RQ.nav) : AnyShapeStyle(.thinMaterial), ignoresSafeAreaEdges: .top)
                    .opacity(compact ? (opaque ? 1 : 0.88) : 0)
                    .animation(motion.standard(0.18), value: compact)
                    .allowsHitTesting(false).accessibilityHidden(true)
            }
    }
}

private struct Feedback: ViewModifier {
    @EnvironmentObject private var catalog: Catalog
    let enabled: Bool
    func body(content: Content) -> some View {
        content.alert("Ritmiq", isPresented: Binding(get: { enabled && catalog.message != nil },
            set: { if !$0 { catalog.message = nil } })) {
            Button("Aceptar") { catalog.message = nil }
        } message: { Text(catalog.message ?? "") }
    }
}

extension View {
    func musicNavigationBar(compact: Bool = true) -> some View {
        modifier(MusicNavigationBar(compact: compact))
    }

    @ViewBuilder fileprivate func playerSource(_ namespace: Namespace.ID) -> some View {
        if #available(iOS 18.0, *) {
            matchedTransitionSource(id: "player", in: namespace)
        } else { self }
    }

    @ViewBuilder fileprivate func playerDestination(_ namespace: Namespace.ID, zoom: Bool) -> some View {
        if #available(iOS 18.0, *), zoom {
            navigationTransition(.zoom(sourceID: "player", in: namespace))
        } else { self }
    }

    func catalogFeedback(enabled: Bool = true) -> some View { modifier(Feedback(enabled: enabled)) }
    func musicBackground() -> some View {
        frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(RQ.base.ignoresSafeArea()).foregroundStyle(RQ.text)
    }
}
