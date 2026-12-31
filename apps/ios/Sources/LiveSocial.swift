import SwiftUI

struct ActivityNotice: Decodable, Identifiable {
    struct Detail: Decodable {
        let playlistId: String?
        let playlistName: String?
    }
    let id: String
    let actor_id: String?
    let type: String
    let data: Detail?
    let created_at: String
    var read_at: String?
    var title: String {
        type == "playlist_pulled" ? "guardó tu playlist \(data?.playlistName ?? "")" : "tiene una novedad para ti"
    }
}

struct JamInvite: Decodable, Identifiable {
    let id: String
    let session_id: String
    let sender_id: String
    let code: String
}

struct SocialFeed {
    var notices = [ActivityNotice]()
    var invitations = [JamInvite]()
    var people = [String: Profile]()
    var unread: Int { invitations.count + notices.filter { $0.read_at == nil }.count }
}

extension Client {
    func people(_ ids: Set<String>, owner: String) async throws -> [String: Profile] {
        var profiles = [String: Profile]()
        let keys = Array(ids)
        for start in stride(from: 0, to: keys.count, by: 60) {
            let batch = keys.dropFirst(start).prefix(60).joined(separator: ",")
            let rows: [Profile] = try await liveRows("profiles", owner: owner, params: [
                "select": "user_id,username,display_name,avatar_url", "user_id": "in.(\(batch))"
            ])
            for row in rows { profiles[row.id] = row }
        }
        return profiles
    }

    func socialFeed(owner: String) async throws -> SocialFeed {
        async let notices: [ActivityNotice] = liveRows("notifications", owner: owner, params: [
            "select": "id,actor_id,type,data,created_at,read_at", "user_id": "eq.\(owner)",
            "order": "created_at.desc", "limit": "50"
        ])
        async let invites: [JamInvite] = liveRows("jam_invites", owner: owner, params: [
            "select": "id,session_id,sender_id,code", "receiver_id": "eq.\(owner)",
            "status": "eq.pending", "order": "created_at.desc"
        ])
        var result = try await SocialFeed(notices: notices, invitations: invites)
        result.people = try await people(Set(result.notices.compactMap(\.actor_id) + result.invitations.map(\.sender_id)), owner: owner)
        return result
    }
}

struct PresenceUpdate: Equatable {
    let song: Song?
    init(allowed: Bool?, playing: Bool, buffering: Bool, song: Song?) {
        self.song = allowed == true && playing && !buffering && song?.demoFile == nil ? song : nil
    }
}

@MainActor
final class LiveSocial {
    weak var catalog: Catalog?
    private var channel: LiveChannel?
    private var refresh: Task<Void, Never>?
    private var ticking: Task<Void, Never>?
    private var presenceWriter: Task<Void, Never>?
    private var nextPresence: (song: Song?, position: Double)?
    private var publishedUntil: String?
    private var pending = Set<String>()
    private var updatedSongs = [String: Song]()
    private var bannerTimer: Task<Void, Never>?

    func activate(_ catalog: Catalog) {
        guard channel == nil, !catalog.demo, catalog.socialAvailable else { return }
        self.catalog = catalog
        let owner = catalog.owner
        let socket = LiveChannel(client: catalog.client, owner: owner, name: "ios-social:\(owner)", subscriptions: [
            .init(table: "presence"), .init(table: "friendships"),
            .init(table: "profiles", filter: "user_id=eq.\(owner)", event: "UPDATE"),
            .init(table: "tracks", filter: "user_id=eq.\(owner)", event: "UPDATE"),
            .init(table: "shared_items", filter: "receiver_id=eq.\(owner)"),
            .init(table: "jam_invites", filter: "receiver_id=eq.\(owner)"),
            .init(table: "notifications", filter: "user_id=eq.\(owner)")
        ])
        socket.connection = { [weak self] connected in
            self?.catalog?.liveConnected = connected
            if connected { self?.schedule("all") }
        }
        socket.change = { [weak self] table, type, record in
            guard let self else { return }
            if table == "presence", record["user_id"] as? String == owner { return }
            if table == "tracks" {
                guard record["user_id"] as? String == owner, self.catalog?.owner == owner,
                      let bytes = try? JSONSerialization.data(withJSONObject: record),
                      let song = try? JSONDecoder().decode(Song.self, from: bytes),
                      let previous = self.catalog?.library.lookup[song.id], previous.yt_id == song.yt_id else { return }
                updatedSongs[song.id] = song
            }
            if type == "INSERT" {
                switch table {
                case "friendships" where record["addressee"] as? String == owner: show("Nueva solicitud de amistad")
                case "shared_items" where record["receiver_id"] as? String == owner: show("Te han compartido música")
                case "jam_invites" where record["receiver_id"] as? String == owner: show("Te han invitado a una Jam")
                case "notifications" where record["user_id"] as? String == owner: show("Nueva actividad en Amigos")
                default: break
                }
            }
            if table == "profiles", record["show_activity"] as? Bool == false { publish(nil, position: 0) }
            schedule(table)
        }
        channel = socket
        socket.start()
        schedule("all")
        ticking = Task { [weak self] in
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(30)) } catch { return }
                self?.schedule(self?.channel?.joined == true ? "presence" : "all")
            }
        }
    }

    private func show(_ text: String) {
        bannerTimer?.cancel()
        catalog?.liveBanner = text
        bannerTimer = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(5)) } catch { return }
            self?.catalog?.liveBanner = nil
        }
    }
    private func schedule(_ table: String) {
        pending.insert(table)
        guard refresh == nil else { return }
        refresh = Task { [weak self] in
            while let self, let catalog, !Task.isCancelled, !pending.isEmpty {
                do { try await Task.sleep(for: .milliseconds(300)) } catch { return }
                let tables = pending
                pending.removeAll()
                let all = tables.contains("all")
                if tables.contains("tracks") {
                    if catalog.working { pending.insert("tracks") }
                    else { catalog.replaceMetadata(Array(updatedSongs.values)); updatedSongs.removeAll() }
                }
                if all || tables.contains("profiles") { await catalog.refreshPrivacy() }
                if all || !tables.isDisjoint(with: ["notifications", "jam_invites"]) { await catalog.loadFeed() }
                if !tables.isDisjoint(with: ["friendships", "shared_items"]) || (all && catalog.socialLoaded) {
                    if catalog.loadingFriends || catalog.socialBusy { pending.insert("friendships") }
                    else { await catalog.loadSocial() }
                } else {
                    if all { await catalog.refreshBadge() }
                    if tables.contains("presence") { await catalog.refreshActivity() }
                }
            }
            self?.refresh = nil
        }
    }

    func publish(_ song: Song?, position: Double) {
        guard let catalog, !catalog.demo, catalog.socialAvailable else { return }
        nextPresence = (song, position)
        guard presenceWriter == nil else { return }
        presenceWriter = Task { [weak self, weak catalog] in
            guard let self, let catalog else { return }
            defer { presenceWriter = nil }
            while let next = nextPresence, catalog.socialAvailable, !Task.isCancelled {
                nextPresence = nil
                await writePresence(next.song, position: next.position, catalog: catalog)
            }
        }
    }
    private func writePresence(_ song: Song?, position: Double, catalog: Catalog) async {
        let owner = catalog.owner
        if let song, catalog.profile?.show_activity == true, song.demoFile == nil, channel != nil {
            let expiry = ISO8601DateFormatter().string(from: Date().addingTimeInterval(120))
            var fields: [String: Any] = ["user_id": owner, "title": song.title, "expires_at": expiry,
                "started_at": ISO8601DateFormatter().string(from: Date()), "position_seconds": Int(max(0, position))]
            fields["yt_id"] = song.yt_id.map { $0 as Any } ?? NSNull()
            fields["artist"] = song.artist.map { $0 as Any } ?? NSNull()
            fields["cover_url"] = song.cover_url.map { $0 as Any } ?? NSNull()
            fields["duration_seconds"] = song.duration_seconds.map { Int($0) as Any } ?? NSNull()
            publishedUntil = expiry
            _ = try? await catalog.client.live("presence", owner: owner, params: ["on_conflict": "user_id"],
                body: fields, prefer: "resolution=merge-duplicates,return=minimal")
        } else if let expiry = publishedUntil {
            // Avoid deleting a newer presence published by the PWA or TV.
            do {
                try await catalog.client.live("presence", owner: owner,
                    params: ["user_id": "eq.\(owner)", "expires_at": "eq.\(expiry)"], method: "DELETE", prefer: "return=minimal")
                publishedUntil = nil
            } catch {}
        }
    }
    func stop() {
        updatedSongs.removeAll()
        channel?.stop()
        channel = nil
        ticking?.cancel()
        bannerTimer?.cancel()
        refresh?.cancel()
        refresh = nil
        pending.removeAll()
        catalog?.liveConnected = false
        catalog?.liveBanner = nil
        publish(nil, position: 0)
    }
    func finishPresence() async { await presenceWriter?.value }
    func cancelPresence() { presenceWriter?.cancel() }
}

struct SocialBanner: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.motion) private var motion
    var body: some View {
        ZStack { banner }.animation(motion.emphasized(0.24), value: catalog.liveBanner)
    }

    @ViewBuilder private var banner: some View {
        if let message = catalog.liveBanner {
            HStack(spacing: 12) {
                Icon("Users", 20).foregroundStyle(RQ.hover)
                Text(message).font(.subheadline.bold()).foregroundStyle(RQ.text)
                Spacer()
                Button { catalog.liveBanner = nil } label: { Icon("X", 16).frame(width: 40, height: 40) }
                    .accessibilityLabel("Cerrar aviso")
            }.padding(.leading, 14).padding(.trailing, 4).padding(.vertical, 6)
                .background(RQ.nav, in: .rect(cornerRadius: 16))
                .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(RQ.accent.opacity(0.55)))
                .shadow(color: .black.opacity(0.25), radius: 12).padding(16)
                .transition(.opacity.combined(with: .offset(y: -8)))
        }
    }
}
