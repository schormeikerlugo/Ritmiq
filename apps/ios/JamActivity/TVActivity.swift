import ActivityKit
import AppIntents

struct TVActivity: ActivityAttributes {
    // Opaque per-connection identifier. The widget never receives the Jam code,
    // the Supabase topic or the user's credentials.
    let connection: String

    struct ContentState: Codable, Hashable {
        let title: String
        let artist: String
        let playing: Bool
    }
}

// LiveActivityIntent executes in the app process, including while locked.
struct TVCommandIntent: LiveActivityIntent {
    static var title: LocalizedStringResource = "Controlar la TV de Ritmiq"
    static var isDiscoverable: Bool { false }
    static var authenticationPolicy: IntentAuthenticationPolicy { .alwaysAllowed }
    @MainActor static var dispatch: ((String, String) async -> Void)?

    @Parameter(title: "Conexión") var connection: String
    @Parameter(title: "Control") var command: String

    init() {}
    init(_ command: String, connection: String) {
        self.command = command
        self.connection = connection
    }

    @MainActor func perform() async throws -> some IntentResult {
        await Self.dispatch?(connection, command)
        return .result()
    }
}
