import AppIntents

/// A profile from `config.toml`, for Shortcuts, Spotlight and Siri.
struct ProfileEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Profile"
    static let defaultQuery = ProfileQuery()

    var id: String
    var name: String

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(name)")
    }
}

/// Reads the profiles from the config each time, so edits show up without restarting.
struct ProfileQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [ProfileEntity] {
        try profiles().filter { identifiers.contains($0.id) }
    }

    func entities(matching string: String) async throws -> [ProfileEntity] {
        try profiles().filter { $0.name.localizedCaseInsensitiveContains(string) }
    }

    func suggestedEntities() async throws -> [ProfileEntity] {
        try profiles()
    }

    private func profiles() throws -> [ProfileEntity] {
        try loadLibrary().profiles.map { ProfileEntity(id: $0.id, name: $0.name) }
    }
}

/// Starts a profile the way the Dock menu does: a running run ends first.
struct StartProfileIntent: AppIntent {
    static let title: LocalizedStringResource = "Start Profile"
    static let description = IntentDescription("Starts a Typetest profile.")
    static let supportedModes: IntentModes = .foreground

    @Parameter(title: "Profile")
    var profile: ProfileEntity

    /// The app's model, set as the app starts.
    @MainActor static var model: TypingModel?

    static var parameterSummary: some ParameterSummary {
        Summary("Start \(\.$profile)")
    }

    @MainActor
    func perform() async throws -> some IntentResult {
        Self.model?.refreshLibrary()
        Self.model?.startProfile(id: profile.id)
        return .result()
    }
}

struct TypetestShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: StartProfileIntent(),
            phrases: [
                "Start \(\.$profile) in \(.applicationName)",
                "Practise \(\.$profile) in \(.applicationName)",
            ],
            shortTitle: "Start Profile",
            systemImageName: "keyboard"
        )
    }
}
