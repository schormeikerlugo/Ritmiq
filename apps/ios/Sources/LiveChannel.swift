import Foundation

// Phoenix JSON v1. One channel per socket keeps social and Jam lifetimes independent.
struct LiveSubscription {
    let table: String
    var filter: String? = nil
    var event = "*"
    var parameters: [String: String] {
        var fields = ["event": event, "schema": "public", "table": table]
        fields["filter"] = filter
        return fields
    }
}

struct LiveFrame {
    typealias Fields = [String: Any]
    let topic: String
    let event: String
    let payload: Fields
    let ref: String?

    init?(_ bytes: Data) {
        guard let obj = try? JSONSerialization.jsonObject(with: bytes) as? Fields,
              let topic = obj["topic"] as? String, let event = obj["event"] as? String,
              let payload = obj["payload"] as? Fields else { return nil }
        self.topic = topic
        self.event = event
        self.payload = payload
        ref = obj["ref"] as? String
    }

    static func encode(topic: String, event: String, payload: Fields, ref: String) throws -> String {
        var obj: Fields = ["topic": topic, "event": event, "payload": payload, "ref": ref]
        if topic != "phoenix" { obj["join_ref"] = "1" }
        return String(decoding: try JSONSerialization.data(withJSONObject: obj), as: UTF8.self)
    }
}

@MainActor
final class LiveChannel {
    typealias Fields = LiveFrame.Fields
    private let client: Client
    private let owner: String
    private let topic: String
    private let subscriptions: [LiveSubscription]
    #if targetEnvironment(simulator)
    var testPort: UInt16?
    #endif
    private var socket: URLSessionWebSocketTask?
    private var worker: Task<Void, Never>?
    private var serial = 1
    private var ping: String?
    private(set) var joined = false
    var connection: (Bool) -> Void = { _ in }
    var change: (String, String, Fields) -> Void = { _, _, _ in }
    var broadcast: (String, Fields) -> Void = { _, _ in }

    init(client: Client, owner: String, name: String, subscriptions: [LiveSubscription]) {
        self.client = client
        self.owner = owner
        topic = "realtime:" + name
        self.subscriptions = subscriptions
    }

    func start() {
        guard worker == nil else { return }
        worker = Task {
            var delay = 1
            while !Task.isCancelled, client.owner == owner {
                do { try await connect() } catch {}
                if Task.isCancelled { break }
                if joined { delay = 1 }
                joined = false
                connection(false)
                try? await Task.sleep(for: .seconds(delay))
                delay = min(delay * 2, 30)
            }
        }
    }

    func stop() {
        worker?.cancel()
        worker = nil
        socket?.cancel(with: .goingAway, reason: nil)
        socket = nil
        joined = false
    }

    private func connect() async throws {
        let (endpoint, token) = try await client.realtimeCredentials(owner: owner)
        try Task.checkCancellation()
        var url = endpoint
        #if targetEnvironment(simulator)
        if let testPort, endpoint.host == "ritmiq.invalid" { url = URL(string: "ws://127.0.0.1:\(testPort)/")! }
        #endif
        let ws = URLSession.shared.webSocketTask(with: url)
        socket = ws
        serial = 1
        ping = nil
        ws.resume()
        let heartbeat = Task {
            do {
                try await Task.sleep(for: .seconds(12))
                guard joined else { throw ClientError.connection }
                var previous = token
                while !Task.isCancelled, socket === ws {
                    guard ping == nil else { throw ClientError.connection }
                    let id = reference()
                    ping = id
                    try await ws.send(.string(LiveFrame.encode(topic: "phoenix", event: "heartbeat", payload: [:], ref: id)))
                    let (_, next) = try await client.realtimeCredentials(owner: owner)
                    if previous != next {
                        try await ws.send(.string(LiveFrame.encode(topic: topic, event: "access_token",
                            payload: ["access_token": next], ref: reference())))
                        previous = next
                    }
                    try await Task.sleep(for: .seconds(24))
                }
            } catch { ws.cancel(with: .goingAway, reason: nil) }
        }
        defer {
            heartbeat.cancel()
            ws.cancel(with: .goingAway, reason: nil)
            if socket === ws { socket = nil }
        }
        let config: Fields = ["broadcast": ["self": false, "ack": false], "presence": ["key": ""],
                              "postgres_changes": subscriptions.map(\.parameters), "private": false]
        try await ws.send(.string(LiveFrame.encode(topic: topic, event: "phx_join",
            payload: ["config": config, "access_token": token], ref: "1")))
        while !Task.isCancelled {
            let message = try await ws.receive()
            guard socket === ws, owner == client.owner, !Task.isCancelled else { return }
            let bytes: Data
            switch message {
            case .data(let data): bytes = data
            case .string(let text): bytes = Data(text.utf8)
            @unknown default: continue
            }
            guard let frame = LiveFrame(bytes) else { continue }
            if frame.topic == "phoenix", frame.event == "phx_reply", frame.ref == ping { ping = nil; continue }
            guard frame.topic == topic else { continue }
            switch frame.event {
            case "phx_reply":
                guard frame.payload["status"] as? String == "ok" else { throw ClientError.connection }
                if frame.ref == "1" { joined = true; connection(true) }
            case "phx_error", "phx_close": throw ClientError.connection
            case "system":
                if frame.payload["status"] as? String == "error" { throw ClientError.connection }
            case "postgres_changes" where joined:
                guard let data = frame.payload["data"] as? Fields, let table = data["table"] as? String,
                      subscriptions.contains(where: { $0.table == table }), let type = data["type"] as? String else { continue }
                change(table, type, data[type == "DELETE" ? "old_record" : "record"] as? Fields ?? [:])
            case "broadcast" where joined:
                if let name = frame.payload["event"] as? String, let fields = frame.payload["payload"] as? Fields {
                    broadcast(name, fields)
                }
            default: break
            }
        }
    }

    private func reference() -> String { serial += 1; return String(serial) }

    func send(_ event: String, _ payload: Fields) async throws {
        guard joined, let socket, client.owner == owner else { throw ClientError.connection }
        let fields: Fields = ["type": "broadcast", "event": event, "payload": payload]
        try await socket.send(.string(LiveFrame.encode(topic: topic, event: "broadcast", payload: fields, ref: reference())))
    }
}
