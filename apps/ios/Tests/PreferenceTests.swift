import XCTest
import UIKit
@testable import Ritmiq

final class PreferenceTests: XCTestCase {
    func testAddressValidation() {
        XCTAssertEqual(MusicEndpoint.address("192.168.10.12")?.absoluteString, "http://192.168.10.12:3939")
        XCTAssertEqual(MusicEndpoint.address("Home.local:4810")?.port, 4810)
        XCTAssertNotNil(MusicEndpoint.address("https://tunnel.example.org"))
        for bad in ["http://example.org", "http://127.0.0.1", "http://172.32.1.1", "http://10.1.2.3.example.org",
                    "http://010.1.2.3", "https://user@example.org", "http://pc.local/admin", "http://10.1.1.1?token=x"] {
            XCTAssertNil(MusicEndpoint.address(bad), bad)
        }
    }
    func testProfileAndPhoto() throws {
        let profile = Profile(user_id: "local", username: "a_b", display_name: nil, avatar_url: nil, show_activity: true)
        var draft = AccountDraft(profile)
        XCTAssertTrue(draft.valid)
        draft.username = " Nombre_24 "
        XCTAssertEqual(draft.handle, "nombre_24")
        draft.bio = String(repeating: "a", count: 201)
        XCTAssertFalse(draft.valid)
        draft.bio = ""
        draft.username = "a.b"
        XCTAssertFalse(draft.valid)
        let input = UIGraphicsImageRenderer(size: CGSize(width: 620, height: 540)).pngData { ctx in
            UIColor.purple.setFill()
            ctx.fill(CGRect(x: 0, y: 0, width: 620, height: 540))
        }
        let photos = try ProfilePhoto.prepare(input)
        XCTAssertEqual(UIImage(data: photos.small)?.size, CGSize(width: 96, height: 96))
        XCTAssertEqual(UIImage(data: photos.large)?.size, CGSize(width: 512, height: 512))
        XCTAssertThrowsError(try ProfilePhoto.prepare(Data()))
    }
    #if targetEnvironment(simulator)
    @MainActor func testAccountChangesAndPaginatedActivityUseOwnSession() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [AccountAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "fixture")
        let original = Profile(user_id: "fixture", username: "ana", display_name: nil, avatar_url: nil, show_activity: true)
        var draft = AccountDraft(original)
        draft.username = "ANA_24"
        draft.bio = "Jazz"
        draft.photo = ProfilePhoto(large: Data([1]), small: Data([2]))
        let result = try await client.saveAccount(draft, original: original)
        XCTAssertEqual(result.username, "ana_24")
        XCTAssertEqual(result.bio, "Jazz")
        XCTAssertEqual(result.show_activity, true)
        let other = Profile(user_id: "someone", username: "other", display_name: nil, avatar_url: nil, show_activity: true)
        do {
            _ = try await client.saveAccount(draft, original: other)
            XCTFail("Escritura de otra cuenta")
        } catch is CancellationError {}
        let events = try await client.history(days: 365)
        XCTAssertEqual(events.count, 501)
        let recent = try await client.history()
        XCTAssertEqual(recent.count, 500)
        let cache = try await client.checkCache()
        XCTAssertEqual(cache, "Sin entrada")
    }

    @MainActor func testRemovingDownloadsPreservesActivityAndOtherAccounts() async throws {
        let first = UUID().uuidString, second = UUID().uuidString
        let a = try LocalMusic.prepare(first), b = try LocalMusic.prepare(second)
        defer {
            try? FileManager.default.removeItem(at: a)
            try? FileManager.default.removeItem(at: b)
        }
        for dir in [a,b] {
            try Data([0]).write(to: dir.appending(component: "audio.m4a"))
            try Data([1]).write(to: dir.appending(component: "activity.json"))
        }
        let downloads = Downloads.shared
        downloads.activate(first)
        defer { downloads.activate("demo") }
        do { try await downloads.removeAll(for: second); XCTFail("Cuenta incorrecta") }
        catch ClientError.download {}
        try await downloads.removeAll(for: first)
        XCTAssertTrue(downloads.files.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: a.appending(component: "audio.m4a").path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: a.appending(component: "activity.json").path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: b.appending(component: "audio.m4a").path))
    }

    @MainActor func testLocalPairAndFailoverWithoutSendingAccountCredentials() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [RouteAPI.self]
        let client = Client(testSession: URLSession(configuration: config), owner: "fixture")
        let routes = client.routes
        let server = try XCTUnwrap(routes.current)
        let pending = MusicRoutes.Pending(url: try XCTUnwrap(MusicEndpoint.address("192.168.1.22")))
        let waiting = try await routes.pair(pending, checking: false)
        XCTAssertNil(waiting)
        let local = try await routes.pair(pending, checking: true)
        XCTAssertEqual(local?.token, "local-only")
        routes.configure(server: server, link: local)
        routes.select(.pc)
        _ = await routes.probe()
        XCTAssertTrue(routes.usingPC)
        let song = Song(id: "track", title: "test", artist: nil, cover_url: nil, yt_id: "one", duration_seconds: 10)
        let original = UserDefaults.standard.object(forKey: "ritmiq.wifiOnly")
        defer { UserDefaults.standard.set(original, forKey: "ritmiq.wifiOnly") }
        UserDefaults.standard.set(true, forKey: "ritmiq.wifiOnly")
        XCTAssertFalse(try client.downloadRequest(song).allowsCellularAccess)
        UserDefaults.standard.set(false, forKey: "ritmiq.wifiOnly")
        XCTAssertTrue(try client.downloadRequest(song).allowsCellularAccess)
        XCTAssertEqual(client.source(song)?.host, "192.168.1.22")
        XCTAssertEqual(try client.downloadRequest(song).value(forHTTPHeaderField: "Authorization"), "Bearer local-only")
        _ = try await client.search("failover")
        XCTAssertFalse(routes.usingPC)
        XCTAssertEqual(try client.downloadRequest(song).value(forHTTPHeaderField: "Authorization"), "Bearer device-test")
        routes.configure(server: nil, link: nil)
        XCTAssertNil(routes.current)
        XCTAssertNil(routes.alternate)
    }
    #endif
}

#if targetEnvironment(simulator)
private final class AccountAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        let params = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func param(_ name: String) -> String? { params.first { $0.name == name }?.value }
        XCTAssertEqual(url.host, "ritmiq.invalid")
        XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer test")
        XCTAssertEqual(request.value(forHTTPHeaderField: "apikey"), "test")
        let data: Data
        var status = 200
        if url.path.hasPrefix("/storage/v1/object/avatars/fixture/avatar-") {
            XCTAssertEqual(url.pathExtension, "png")
            XCTAssertEqual(request.httpMethod, "POST")
            XCTAssertEqual(request.value(forHTTPHeaderField: "Content-Type"), "image/png")
            data = Data("{}".utf8)
        } else if url.path == "/rest/v1/profiles" {
            XCTAssertEqual(request.httpMethod, "PATCH")
            XCTAssertEqual(param("user_id"), "eq.fixture")
            XCTAssertEqual(request.value(forHTTPHeaderField: "Prefer"), "return=representation")
            data = Data(#"[{"user_id":"fixture","username":"ana_24","bio":"Jazz","show_activity":true}]"#.utf8)
        } else if url.path == "/rest/v1/play_history" {
            XCTAssertEqual(param("user_id"), "eq.fixture")
            let offset = param("offset")
            XCTAssertTrue(["0","500"].contains(offset ?? ""))
            if offset == "500" { XCTAssertTrue(param("played_at")?.hasPrefix("gte.") == true) }
            let rows = Array(repeating: ["played_at": "2026-12-20T14:00:00Z"], count: offset == "0" ? 500 : 1)
            data = try! JSONSerialization.data(withJSONObject: rows)
        } else {
            XCTAssertEqual(url.path, "/functions/v1/get-stream-url")
            status = 404
            data = Data(#"{"url":null}"#.utf8)
        }
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
}

private final class RouteAPI: URLProtocol {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        let auth = request.value(forHTTPHeaderField: "Authorization")
        let body: String
        var status = 200
        switch url.path {
        case "/health":
            XCTAssertNil(auth)
            body = #"{"ok":true,"service":"ritmiq"}"#
        case "/pair":
            XCTAssertNil(auth)
            XCTAssertEqual(request.httpMethod, "POST")
            body = #"{"status":"pending"}"#
        case "/pair/status":
            XCTAssertNil(auth)
            body = #"{"status":"approved","deviceToken":"local-only"}"#
        case "/yt/search":
            let pc = url.host == "192.168.1.22"
            XCTAssertEqual(auth, pc ? "Bearer local-only" : "Bearer device-test")
            if pc { status = 503 }
            body = #"{"items":[]}"#
        default: XCTFail(url.path); body = "{}"
        }
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
#endif
