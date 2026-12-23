import Foundation

struct JamMove {
    struct Change {
        let id: String
        let before: Double
        let after: Double
    }
    let changes: [Change]
    let ordered: [JamEntry]

    init?(_ queue: [JamEntry], id: String, to destination: Int) {
        guard let source = queue.firstIndex(where: { $0.id == id }),
              queue.indices.contains(destination), source != destination else { return nil }
        var result = queue
        let moved = result.remove(at: source)
        result.insert(moved, at: destination)
        let previous = destination > 0 ? result[destination - 1].position : nil
        let next = destination + 1 < result.count ? result[destination + 1].position : nil
        var edits: [Change] = []
        func assign(_ index: Int, _ position: Double) {
            let entry = result[index]
            guard entry.position != position else { return }
            edits.append(Change(id: entry.id, before: entry.position, after: position))
            result[index].position = position
        }
        switch (previous, next) {
        case (nil, let right?): assign(destination, right - 1)
        case (let left?, nil): assign(destination, left + 1)
        case (let left?, let right?):
            let middle = left / 2 + right / 2
            if left < middle && middle < right {
                assign(destination, middle)
            } else {
                // Simultaneous suggestions can have the same position. Open just
                // enough space, from the end of the tied group towards the move.
                var end = destination
                while end + 1 < result.count && result[end + 1].position <= left + Double(end + 1 - destination) {
                    end += 1
                }
                for index in stride(from: end, through: destination, by: -1) {
                    assign(index, left + Double(index - destination + 1))
                }
            }
        case (nil, nil): return nil
        }
        guard !edits.isEmpty, edits.allSatisfy({ $0.after.isFinite }),
              zip(result, result.dropFirst()).allSatisfy({ $0.position <= $1.position }),
              destination == 0 || result[destination - 1].position < result[destination].position,
              destination == result.count - 1 || result[destination].position < result[destination + 1].position
        else { return nil }
        ordered = result
        changes = edits
    }
}

extension Client {
    func reorderJam(_ move: JamMove, room: JamRoom, owner: String) async throws {
        guard room.host_id == owner else { throw JamError.changed }
        for edit in move.changes {
            try Task.checkCancellation()
            let rows: [[String: String]] = try await liveRows("jam_queue", owner: owner, params: [
                "select": "id", "session_id": "eq.\(room.id)", "id": "eq.\(edit.id)",
                "played_at": "is.null", "position": "eq.\(edit.before)"
            ], body: ["position": edit.after], method: "PATCH")
            guard rows.first?["id"] == edit.id else { throw JamError.changed }
        }
    }

    func transferJam(_ room: JamRoom, to participant: String, owner: String) async throws {
        guard room.host_id == owner, participant != owner else { throw JamError.changed }
        try await live("rpc/jam_transfer_host", owner: owner,
            body: ["p_session_id": room.id, "p_new_host_id": participant], prefer: "return=minimal")
    }

    func removeJamParticipant(_ participant: String, room: JamRoom, owner: String) async throws {
        guard room.host_id == owner, participant != owner else { throw JamError.changed }
        // Ban before removing membership so the old code cannot be used to rejoin.
        // Both operations are scoped to this room and safe to retry independently.
        try await live("jam_bans", owner: owner, params: ["on_conflict": "session_id,user_id"],
            body: ["session_id": room.id, "user_id": participant],
            prefer: "resolution=merge-duplicates,return=minimal")
        do {
            try Task.checkCancellation()
            try await live("jam_participants", owner: owner, params: [
                "session_id": "eq.\(room.id)", "user_id": "eq.\(participant)"
            ], method: "DELETE", prefer: "return=minimal")
        } catch { throw JamError.pendingRemoval }
    }

    func rotateJamCode(_ room: JamRoom, owner: String) async throws -> String {
        guard room.host_id == owner else { throw JamError.changed }
        for _ in 0..<5 {
            let newCode = JamRoom.newCode()
            guard newCode != room.code else { continue }
            do {
                let result: [[String: String]] = try await liveRows("jam_sessions", owner: owner,
                    params: ["select": "id,code", "id": "eq.\(room.id)", "host_id": "eq.\(owner)", "code": "eq.\(room.code)"],
                    body: ["code": newCode], method: "PATCH")
                guard result.first?["id"] == room.id, result.first?["code"] == newCode else { throw JamError.changed }
                return newCode
            } catch ClientError.conflict { continue }
        }
        throw JamError.connection
    }

    func cancelOldJamInvitations(_ room: JamRoom, owner: String) async throws {
        guard room.host_id == owner else { throw JamError.changed }
        try await live("jam_invites", owner: owner, params: [
            "session_id": "eq.\(room.id)", "sender_id": "eq.\(owner)", "code": "eq.\(room.code)", "status": "eq.pending"
        ], body: ["status": "cancelled"], method: "PATCH", prefer: "return=minimal")
    }
}
