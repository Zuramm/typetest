import AppKit
import Foundation
import Observation

// The settings window's view of `config.toml`. Rust reads and writes the file (keeping its
// comments and formatting, and checking every change like a config being loaded); these types
// mirror its JSON, which has the shape of the TOML itself.

extension Notification.Name {
    /// Posted after the settings window saved a change to `config.toml`.
    static let configChanged = Notification.Name("typetest.configChanged")
}

/// A parameter value or argument: `true`, `25`, `0.3` or `"word"`.
enum ConfigValue: Codable, Equatable {
    case bool(Bool)
    case int(Int64)
    case double(Double)
    case text(String)

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let value = try? container.decode(Bool.self) {
            self = .bool(value)
        } else if let value = try? container.decode(Int64.self) {
            self = .int(value)
        } else if let value = try? container.decode(Double.self) {
            self = .double(value)
        } else {
            self = .text(try container.decode(String.self))
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .bool(let value): try container.encode(value)
        case .int(let value): try container.encode(value)
        case .double(let value): try container.encode(value)
        case .text(let value): try container.encode(value)
        }
    }

    init(_ value: ParamValue) {
        switch value {
        case .boolean(let value): self = .bool(value)
        case .integer(let value): self = .int(value)
        case .number(let value): self = .double(value)
        case .text(let value): self = .text(value)
        }
    }

    var paramValue: ParamValue {
        switch self {
        case .bool(let value): .boolean(value: value)
        case .int(let value): .integer(value: value)
        case .double(let value): .number(value: value)
        case .text(let value): .text(value: value)
        }
    }

    var display: String {
        switch self {
        case .bool(let value): value ? "on" : "off"
        case .int(let value): String(value)
        case .double(let value): value.formatted()
        case .text(let value): value
        }
    }
}

/// `pace_caret`: `"off"`, `"requirement"` or a wpm number.
enum PaceCaretSetting: Codable, Equatable {
    case off
    case requirement
    case wpm(Double)

    init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let wpm = try? container.decode(Double.self) {
            self = .wpm(wpm)
        } else {
            self = try container.decode(String.self) == "requirement" ? .requirement : .off
        }
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .off: try container.encode("off")
        case .requirement: try container.encode("requirement")
        case .wpm(let wpm): try container.encode(wpm)
        }
    }

    var display: String {
        switch self {
        case .off: "off"
        case .requirement: "min wpm"
        case .wpm(let wpm): "\(wpm.formatted()) wpm"
        }
    }
}

struct InputSettings: Codable, Equatable {
    var difficulty: String
    var deleteWordOnMistake: Bool
    var deleteWordOnBackspace: Bool
    var deleteWordMode: String
    var deleteWordStopAtPunctuation: Bool
    var stopOnError: String
    var correction: String

    enum CodingKeys: String, CodingKey {
        case difficulty
        case deleteWordOnMistake = "delete_word_on_mistake"
        case deleteWordOnBackspace = "delete_word_on_backspace"
        case deleteWordMode = "delete_word_mode"
        case deleteWordStopAtPunctuation = "delete_word_stop_at_punctuation"
        case stopOnError = "stop_on_error"
        case correction
    }
}

struct RequirementSettings: Codable, Equatable {
    var minWpm: Double
    var minAccuracy: Double
    var minConsistency: Double

    enum CodingKeys: String, CodingKey {
        case minWpm = "min_wpm"
        case minAccuracy = "min_accuracy"
        case minConsistency = "min_consistency"
    }
}

struct DisplaySettings: Codable, Equatable {
    var paceCaret: PaceCaretSetting
    var smoothPaceCaret: Bool
    var hitErrorBar: String

    enum CodingKeys: String, CodingKey {
        case paceCaret = "pace_caret"
        case smoothPaceCaret = "smooth_pace_caret"
        case hitErrorBar = "hit_error_bar"
    }
}

struct TextSettings: Codable, Equatable {
    var standardizeTypography: Bool

    enum CodingKeys: String, CodingKey {
        case standardizeTypography = "standardize_typography"
    }
}

struct HistorySettings: Codable, Equatable {
    var enabled: Bool
}

struct LibrarySettings: Codable, Equatable {
    var dir: String?
}

/// `[input]`, `[requirements]`, `[display]`, `[text]`, `[history]` and `[library]`.
struct GeneralSettings: Codable, Equatable {
    var input: InputSettings
    var requirements: RequirementSettings
    var display: DisplaySettings
    var text: TextSettings
    var history: HistorySettings
    var library: LibrarySettings
}

struct SourceEntry: Codable, Equatable, Identifiable {
    var id: String
    var name: String?
    var language: String?
    var category: String
    var file: String

    var title: String { name ?? id }
}

/// A parameter of a generator or drill: its type, default and range or options.
struct ParamSpec: Codable, Equatable {
    enum Kind: String, Codable, CaseIterable {
        case integer, number, boolean, choice
    }

    var kind: Kind
    var defaultValue: ConfigValue
    var min: Double?
    var max: Double?
    var options: [String]?

    enum CodingKeys: String, CodingKey {
        case kind = "type"
        case defaultValue = "default"
        case min, max, options
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(kind, forKey: .kind)
        try container.encode(defaultValue, forKey: .defaultValue)
        // Integer ranges are integers in the file.
        if kind == .integer {
            try container.encodeIfPresent(min.map { Int64($0) }, forKey: .min)
            try container.encodeIfPresent(max.map { Int64($0) }, forKey: .max)
        } else if kind == .number {
            try container.encodeIfPresent(min, forKey: .min)
            try container.encodeIfPresent(max, forKey: .max)
        }
        if kind == .choice {
            try container.encode(options ?? [], forKey: .options)
        }
    }
}

struct GeneratorEntry: Codable, Equatable, Identifiable {
    var id: String
    var name: String?
    var accepts: [String]?
    var produces: String?
    var script: String?
    var parameters: [String: ParamSpec]

    var title: String { name ?? id }

    init(id: String, name: String? = nil, accepts: [String]? = nil, produces: String? = nil, script: String? = nil, parameters: [String: ParamSpec] = [:]) {
        self.id = id
        self.name = name
        self.accepts = accepts
        self.produces = produces
        self.script = script
        self.parameters = parameters
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name)
        accepts = try c.decodeIfPresent([String].self, forKey: .accepts)
        produces = try c.decodeIfPresent(String.self, forKey: .produces)
        script = try c.decodeIfPresent(String.self, forKey: .script)
        parameters = try c.decodeIfPresent([String: ParamSpec].self, forKey: .parameters) ?? [:]
    }
}

struct DrillEntry: Codable, Equatable, Identifiable {
    var id: String
    var name: String?
    var accepts: [String]?
    var drives: [String]
    var script: String
    var parameters: [String: ParamSpec]

    var title: String { name ?? id }

    init(id: String, name: String? = nil, accepts: [String]? = nil, drives: [String] = [], script: String = "", parameters: [String: ParamSpec] = [:]) {
        self.id = id
        self.name = name
        self.accepts = accepts
        self.drives = drives
        self.script = script
        self.parameters = parameters
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name)
        accepts = try c.decodeIfPresent([String].self, forKey: .accepts)
        drives = try c.decodeIfPresent([String].self, forKey: .drives) ?? []
        script = try c.decode(String.self, forKey: .script)
        parameters = try c.decodeIfPresent([String: ParamSpec].self, forKey: .parameters) ?? [:]
    }
}

/// The keys of `[input]` a profile overrides.
struct RulesOverride: Codable, Equatable {
    var difficulty: String?
    var deleteWordOnMistake: Bool?
    var deleteWordOnBackspace: Bool?
    var deleteWordMode: String?
    var deleteWordStopAtPunctuation: Bool?
    var stopOnError: String?
    var correction: String?

    enum CodingKeys: String, CodingKey {
        case difficulty
        case deleteWordOnMistake = "delete_word_on_mistake"
        case deleteWordOnBackspace = "delete_word_on_backspace"
        case deleteWordMode = "delete_word_mode"
        case deleteWordStopAtPunctuation = "delete_word_stop_at_punctuation"
        case stopOnError = "stop_on_error"
        case correction
    }

    var isEmpty: Bool { self == RulesOverride() }
}

/// The keys of `[requirements]` a profile overrides.
struct RequirementsOverride: Codable, Equatable {
    var minWpm: Double?
    var minAccuracy: Double?
    var minConsistency: Double?

    enum CodingKeys: String, CodingKey {
        case minWpm = "min_wpm"
        case minAccuracy = "min_accuracy"
        case minConsistency = "min_consistency"
    }

    var isEmpty: Bool { self == RequirementsOverride() }
}

struct ProfileEntry: Codable, Equatable, Identifiable {
    var name: String
    /// Always set for profiles read from the config; for a new one, derived from the name
    /// when left empty.
    var id: String
    var source: String
    var generator: String?
    var drill: String?
    var args: [String: ConfigValue]
    var drillArgs: [String: ConfigValue]
    var title: String?
    var rules: RulesOverride?
    var requirements: RequirementsOverride?
    var paceCaret: PaceCaretSetting?
    var hitErrorBar: String?
    var standardizeTypography: Bool?

    enum CodingKeys: String, CodingKey {
        case name, id, source, generator, drill, args, title, rules, requirements
        case drillArgs = "drill_args"
        case paceCaret = "pace_caret"
        case hitErrorBar = "hit_error_bar"
        case standardizeTypography = "standardize_typography"
    }

    init(name: String, id: String, source: String) {
        self.name = name
        self.id = id
        self.source = source
        args = [:]
        drillArgs = [:]
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        id = try c.decodeIfPresent(String.self, forKey: .id) ?? ""
        source = try c.decode(String.self, forKey: .source)
        generator = try c.decodeIfPresent(String.self, forKey: .generator)
        drill = try c.decodeIfPresent(String.self, forKey: .drill)
        args = try c.decodeIfPresent([String: ConfigValue].self, forKey: .args) ?? [:]
        drillArgs = try c.decodeIfPresent([String: ConfigValue].self, forKey: .drillArgs) ?? [:]
        title = try c.decodeIfPresent(String.self, forKey: .title)
        rules = try c.decodeIfPresent(RulesOverride.self, forKey: .rules)
        requirements = try c.decodeIfPresent(RequirementsOverride.self, forKey: .requirements)
        paceCaret = try c.decodeIfPresent(PaceCaretSetting.self, forKey: .paceCaret)
        hitErrorBar = try c.decodeIfPresent(String.self, forKey: .hitErrorBar)
        standardizeTypography = try c.decodeIfPresent(Bool.self, forKey: .standardizeTypography)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        if !id.isEmpty { try c.encode(id, forKey: .id) }
        try c.encode(source, forKey: .source)
        try c.encodeIfPresent(generator, forKey: .generator)
        try c.encodeIfPresent(drill, forKey: .drill)
        if !args.isEmpty { try c.encode(args, forKey: .args) }
        if !drillArgs.isEmpty { try c.encode(drillArgs, forKey: .drillArgs) }
        try c.encodeIfPresent(title, forKey: .title)
        try c.encodeIfPresent(rules.flatMap { $0.isEmpty ? nil : $0 }, forKey: .rules)
        try c.encodeIfPresent(requirements.flatMap { $0.isEmpty ? nil : $0 }, forKey: .requirements)
        try c.encodeIfPresent(paceCaret, forKey: .paceCaret)
        try c.encodeIfPresent(hitErrorBar, forKey: .hitErrorBar)
        try c.encodeIfPresent(standardizeTypography, forKey: .standardizeTypography)
    }
}

struct ConfigSnapshot: Decodable {
    var path: String
    var libraryDir: String
    var general: GeneralSettings
    var sources: [SourceEntry]
    var generators: [GeneratorEntry]
    var builtinGenerators: [GeneratorEntry]
    var drills: [DrillEntry]
    var profiles: [ProfileEntry]

    enum CodingKeys: String, CodingKey {
        case path, general, sources, generators, drills, profiles
        case libraryDir = "library_dir"
        case builtinGenerators = "builtin_generators"
    }

    var allGenerators: [GeneratorEntry] { builtinGenerators + generators }
}

/// Reads `config.toml` for the settings window and saves its changes. A save starts from the
/// file as it is on disk, so edits made in an editor meanwhile are kept.
@Observable
final class ConfigStore {
    private(set) var snapshot: ConfigSnapshot?
    /// What fits together and the parameters, as on the start screen.
    private(set) var library = Library(sources: [], generators: [], drills: [], profiles: [])
    /// Why the config couldn't be read.
    private(set) var loadError: String?
    @ObservationIgnored private var observer: NSObjectProtocol?

    init() {
        reload()
        // Picks up edits made in an editor when coming back to the app.
        observer = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in self?.reload() }
    }

    func reload() {
        do {
            let json = try readConfig()
            snapshot = try JSONDecoder().decode(ConfigSnapshot.self, from: Data(json.utf8))
            library = try loadLibrary()
            loadError = nil
        } catch {
            loadError = Self.message(for: error)
        }
    }

    /// Saves and reloads; returns why it failed, if it did.
    @discardableResult
    func saveGeneral(_ general: GeneralSettings) -> String? {
        perform { try saveGeneralSettings(json: try Self.json(general)) }
    }

    @discardableResult
    func save<Entry: Encodable>(_ entry: Entry, as kind: ConfigEntry, create: Bool) -> String? {
        perform { try saveConfigEntry(kind: kind, json: try Self.json(entry), create: create) }
    }

    @discardableResult
    func delete(_ kind: ConfigEntry, id: String) -> String? {
        perform { try deleteConfigEntry(kind: kind, id: id) }
    }

    @discardableResult
    func moveProfile(from: Int, to: Int) -> String? {
        perform { try moveConfigProfile(from: UInt32(from), to: UInt32(to)) }
    }

    /// A library path (a source file, a script) as an absolute path.
    func absolutePath(_ path: String) -> String {
        libraryFile(libraryDir: snapshot?.libraryDir ?? "", path: path)
    }

    /// `path` relative to the library directory when it is inside it, so the config stays
    /// portable; otherwise as it is.
    func libraryRelative(_ path: String) -> String {
        guard let dir = snapshot?.libraryDir else { return path }
        let prefix = dir.hasSuffix("/") ? dir : dir + "/"
        return path.hasPrefix(prefix) ? String(path.dropFirst(prefix.count)) : path
    }

    private func perform(_ change: () throws -> Void) -> String? {
        do {
            try change()
        } catch {
            return Self.message(for: error)
        }
        reload()
        NotificationCenter.default.post(name: .configChanged, object: nil)
        return nil
    }

    private static func json<T: Encodable>(_ value: T) throws -> String {
        String(decoding: try JSONEncoder().encode(value), as: UTF8.self)
    }

    static func message(for error: Error) -> String {
        switch error {
        case FfiError.Settings(let message), FfiError.Profile(let message):
            message
        default:
            error.localizedDescription
        }
    }
}
