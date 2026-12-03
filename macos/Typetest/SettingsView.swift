import AppKit
import SwiftUI

/// The settings window (⌘,): the test settings of `config.toml` and its practice library.
/// Every change is saved straight to the file by Rust, which keeps its comments and formatting
/// and refuses a change that would make the config invalid.
struct SettingsView: View {
    let store: ConfigStore

    var body: some View {
        Group {
            if let error = store.loadError {
                VStack(alignment: .leading, spacing: 12) {
                    Label("config.toml can't be read", systemImage: "exclamationmark.triangle.fill")
                        .font(.headline)
                        .symbolRenderingMode(.multicolor)
                    ErrorDetails(message: error)
                    Button("Try Again") { store.reload() }
                }
                .padding(24)
            } else if store.snapshot != nil {
                TabView {
                    GeneralTab(store: store)
                        .tabItem { Label("Test", systemImage: "keyboard") }
                    ProfilesTab(store: store)
                        .tabItem { Label("Profiles", systemImage: "list.star") }
                    SourcesTab(store: store)
                        .tabItem { Label("Sources", systemImage: "doc.text") }
                    GeneratorsTab(store: store)
                        .tabItem { Label("Generators", systemImage: "wand.and.stars") }
                    DrillsTab(store: store)
                        .tabItem { Label("Drills", systemImage: "figure.run") }
                }
            }
        }
        .frame(width: 760, height: 600)
    }
}

// MARK: - Choices

/// The values the settings take, with their labels.
enum Choices {
    static let difficulty = [("normal", "Normal"), ("expert", "Expert"), ("master", "Master")]
    static let deleteWordMode = [("text", "Typed text"), ("expected", "Expected word")]
    static let stopOnError = [("off", "Off"), ("letter", "Letter"), ("word", "Word")]
    static let correction = [("letter", "Letter by letter"), ("word", "Word by word")]
    static let hitErrorBar = [("off", "Off"), ("on", "On"), ("core", "Core")]

    static func label(_ value: String, in choices: [(String, String)]) -> String {
        choices.first { $0.0 == value }?.1 ?? value
    }
}

struct ChoicePicker: View {
    let title: String
    @Binding var selection: String
    let choices: [(String, String)]

    var body: some View {
        Picker(title, selection: $selection) {
            ForEach(choices, id: \.0) { value, label in
                Text(label).tag(value)
            }
        }
    }
}

/// Off, the min wpm requirement, or a wpm number.
struct PaceCaretControl: View {
    let title: String
    @Binding var value: PaceCaretSetting

    private enum Mode: Hashable { case off, requirement, wpm }

    var body: some View {
        LabeledContent(title) {
            HStack {
                Picker(title, selection: Binding<Mode>(
                    get: {
                        switch value {
                        case .off: .off
                        case .requirement: .requirement
                        case .wpm: .wpm
                        }
                    },
                    set: { mode in
                        switch mode {
                        case .off: value = .off
                        case .requirement: value = .requirement
                        case .wpm:
                            if case .wpm = value {} else { value = .wpm(60) }
                        }
                    }
                )) {
                    Text("Off").tag(Mode.off)
                    Text("Min wpm").tag(Mode.requirement)
                    Text("Speed").tag(Mode.wpm)
                }
                .labelsHidden()
                .fixedSize()
                if case .wpm(let wpm) = value {
                    TextField("wpm", value: Binding(get: { wpm }, set: { value = .wpm(max($0, 1)) }), format: .number)
                        .labelsHidden()
                        .multilineTextAlignment(.trailing)
                        .frame(width: 60)
                    Text("wpm").foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct NumberField: View {
    let title: String
    @Binding var value: Double
    var unit: String?

    var body: some View {
        LabeledContent(title) {
            HStack(spacing: 4) {
                TextField(title, value: $value, format: .number)
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 70)
                if let unit {
                    Text(unit).foregroundStyle(.secondary)
                }
            }
        }
    }
}

// MARK: - Test settings

struct GeneralTab: View {
    let store: ConfigStore
    @State private var general: GeneralSettings?
    @State private var error: String?

    var body: some View {
        VStack(spacing: 0) {
            if let general = Binding($general) {
                Form {
                    Section("Input") {
                        ChoicePicker(title: "Difficulty", selection: general.input.difficulty, choices: Choices.difficulty)
                        ChoicePicker(title: "Correction", selection: general.input.correction, choices: Choices.correction)
                        ChoicePicker(title: "Stop on error", selection: general.input.stopOnError, choices: Choices.stopOnError)
                        Toggle("Delete the word on a mistake", isOn: general.input.deleteWordOnMistake)
                        Toggle("Backspace deletes the word", isOn: general.input.deleteWordOnBackspace)
                        ChoicePicker(title: "Deleting a word removes", selection: general.input.deleteWordMode, choices: Choices.deleteWordMode)
                        Toggle("Deleting a word stops at punctuation", isOn: general.input.deleteWordStopAtPunctuation)
                    }
                    Section("Requirements") {
                        NumberField(title: "Min wpm", value: general.requirements.minWpm)
                        NumberField(title: "Min accuracy", value: general.requirements.minAccuracy, unit: "%")
                        NumberField(title: "Min consistency", value: general.requirements.minConsistency, unit: "%")
                    }
                    Section("Display") {
                        PaceCaretControl(title: "Pace caret", value: general.display.paceCaret)
                        Toggle("Smooth pace caret", isOn: general.display.smoothPaceCaret)
                            .help("Off: the caret jumps to each character at the moment to type it")
                        ChoicePicker(title: "Hit error bar", selection: general.display.hitErrorBar, choices: Choices.hitErrorBar)
                        Toggle("Standardize typography", isOn: general.text.standardizeTypography)
                    }
                    Section("Files") {
                        Toggle("Record history", isOn: general.history.enabled)
                        LabeledContent("Library folder") {
                            HStack {
                                Text(general.wrappedValue.library.dir ?? "next to config.toml")
                                    .foregroundStyle(general.wrappedValue.library.dir == nil ? .secondary : .primary)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Button("Choose…") {
                                    if let path = chooseFile(directory: true) {
                                        general.wrappedValue.library.dir = abbreviateHome(path)
                                    }
                                }
                                if general.wrappedValue.library.dir != nil {
                                    Button("Reset") { general.wrappedValue.library.dir = nil }
                                }
                            }
                        }
                        LabeledContent("Config file") {
                            Button(store.snapshot?.path ?? "") {
                                if let path = store.snapshot?.path {
                                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
                                }
                            }
                            .buttonStyle(.link)
                        }
                    }
                }
                .formStyle(.grouped)
            }
            ErrorFooter(error: error, popsUp: false)
        }
        .onAppear { general = store.snapshot?.general }
        .onChange(of: store.snapshot?.general) { _, saved in general = saved }
        .onChange(of: general) { old, new in
            guard old != nil, let new, new != store.snapshot?.general else { return }
            error = store.saveGeneral(new)
        }
    }
}

/// The last error in one line, with its whole message a click away. It pops up on its own
/// after an explicit save; changes saved as they are made only show the line.
struct ErrorFooter: View {
    let error: String?
    var popsUp = true
    @State private var report: ErrorReport?

    var body: some View {
        Group {
            if let error {
                HStack {
                    Text(error)
                        .foregroundStyle(.red)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer()
                    Button("Details…") { show(error) }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 8)
            }
        }
        .onChange(of: error) { _, error in
            if popsUp, let error { show(error) }
        }
        .errorSheet($report)
    }

    private func show(_ error: String) {
        report = ErrorReport(title: "The change couldn't be saved", message: error)
    }
}

// MARK: - Lists with an editor

/// A list on the left, the selected entry's editor on the right, and + / − below the list.
struct EntrySplit<Row: View, Editor: View>: View {
    let ids: [String]
    @Binding var selection: String?
    var onAdd: (() -> Void)?
    var onMove: ((Int, Int) -> Void)?
    @ViewBuilder var row: (String) -> Row
    @ViewBuilder var editor: () -> Editor

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                List(selection: $selection) {
                    ForEach(ids, id: \.self) { id in
                        row(id).tag(id)
                    }
                    .onMove(perform: onMove.map { move in
                        { (from: IndexSet, to: Int) in
                            guard let source = from.first else { return }
                            // SwiftUI counts `to` before the item is taken out.
                            move(source, to > source ? to - 1 : to)
                        }
                    })
                }
                if let onAdd {
                    HStack {
                        Button(action: onAdd) { Image(systemName: "plus") }
                            .buttonStyle(.borderless)
                        Spacer()
                    }
                    .padding(8)
                }
            }
            .frame(width: 210)
            Divider()
            editor()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// Save, Revert and Delete under an editor, with the last error.
struct EditorFooter: View {
    let error: String?
    let changed: Bool
    let isNew: Bool
    let save: () -> Void
    let revert: () -> Void
    let delete: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            ErrorFooter(error: error)
            HStack {
                if !isNew {
                    Button("Delete", role: .destructive, action: delete)
                }
                Spacer()
                Button(isNew ? "Cancel" : "Revert", action: revert)
                    .disabled(!changed && !isNew)
                Button(isNew ? "Add" : "Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!changed && !isNew)
            }
            .padding(12)
        }
    }
}

/// What an entry editor needs: the draft, whether it is new, and the last error.
struct Draft<Entry: Equatable> {
    var entry: Entry
    var original: Entry?
    var error: String?

    var isNew: Bool { original == nil }
    var changed: Bool { entry != original }
}

// MARK: - Profiles

struct ProfilesTab: View {
    let store: ConfigStore
    @State private var selection: String?
    @State private var draft: Draft<ProfileEntry>?

    private var profiles: [ProfileEntry] { store.snapshot?.profiles ?? [] }

    var body: some View {
        EntrySplit(
            ids: profiles.map(\.id),
            selection: $selection,
            onAdd: add,
            onMove: { from, to in draft?.error = store.moveProfile(from: from, to: to) },
            row: { id in Text(profiles.first { $0.id == id }?.name ?? id) },
            editor: {
                if let binding = Binding($draft) {
                    VStack(spacing: 0) {
                        ProfileEditor(draft: binding.entry, isNew: binding.wrappedValue.isNew, store: store)
                            .id(binding.wrappedValue.original?.id ?? "new")
                        EditorFooter(
                            error: binding.wrappedValue.error,
                            changed: binding.wrappedValue.changed,
                            isNew: binding.wrappedValue.isNew,
                            save: save,
                            revert: revert,
                            delete: delete
                        )
                    }
                } else {
                    Text(profiles.isEmpty ? "Add a profile with +" : "Pick a profile")
                        .foregroundStyle(.secondary)
                }
            }
        )
        .onChange(of: selection) { _, id in select(id) }
        .onAppear { select(selection ?? profiles.first?.id) }
    }

    private func select(_ id: String?) {
        if selection != id { selection = id }
        guard let id, let profile = profiles.first(where: { $0.id == id }) else {
            if draft?.isNew != true { draft = nil }
            return
        }
        draft = Draft(entry: profile, original: profile)
    }

    private func add() {
        guard let source = store.library.sources.first else {
            draft = Draft(entry: ProfileEntry(name: "New profile", id: "", source: ""), original: nil,
                          error: "Add a source first.")
            return
        }
        selection = nil
        var entry = ProfileEntry(name: "New profile", id: "", source: source.id)
        entry.generator = source.generators.first
        draft = Draft(entry: entry, original: nil)
    }

    private func save() {
        guard var current = draft else { return }
        if current.entry.id.isEmpty {
            current.entry.id = slug(current.entry.name)
        }
        if current.entry.title?.isEmpty == true {
            current.entry.title = nil
        }
        if let error = store.save(current.entry, as: .profile, create: current.isNew) {
            draft?.error = error
            return
        }
        selection = current.entry.id
        select(current.entry.id)
    }

    private func revert() {
        if let original = draft?.original {
            draft = Draft(entry: original, original: original)
        } else {
            draft = nil
            select(profiles.first?.id)
        }
    }

    private func delete() {
        guard let id = draft?.original?.id else { return }
        if let error = store.delete(.profile, id: id) {
            draft?.error = error
            return
        }
        draft = nil
        select(profiles.first?.id)
    }
}

/// The id the config derives from a name: lower case, other characters than letters and
/// digits turned into one `-`.
func slug(_ name: String) -> String {
    var id = ""
    for character in name.lowercased() {
        if character.isLetter || character.isNumber {
            id.append(character)
        } else if !id.isEmpty && !id.hasSuffix("-") {
            id.append("-")
        }
    }
    while id.hasSuffix("-") { id.removeLast() }
    return id
}

extension ProfileEntry {
    subscript(ruleChoice key: WritableKeyPath<RulesOverride, String?>) -> String? {
        get { rules?[keyPath: key] }
        set { setRule { $0[keyPath: key] = newValue } }
    }

    subscript(ruleFlag key: WritableKeyPath<RulesOverride, Bool?>) -> Bool? {
        get { rules?[keyPath: key] }
        set { setRule { $0[keyPath: key] = newValue } }
    }

    private mutating func setRule(_ change: (inout RulesOverride) -> Void) {
        var rules = rules ?? RulesOverride()
        change(&rules)
        self.rules = rules.isEmpty ? nil : rules
    }

    subscript(requirement key: WritableKeyPath<RequirementsOverride, Double?>) -> Double? {
        get { requirements?[keyPath: key] }
        set {
            var requirements = requirements ?? RequirementsOverride()
            requirements[keyPath: key] = newValue
            self.requirements = requirements.isEmpty ? nil : requirements
        }
    }
}

/// One option of a profile: ticked, the profile saves it; unticked, the global setting
/// applies and the control shows it greyed. Changing the control ticks it. The title labels
/// the control, so clicking it works the control (`labelAction`, e.g. flipping a toggle), not
/// the checkbox.
struct OverrideRow<Control: View>: View {
    let title: String
    @Binding var isSet: Bool
    let global: String
    var labelAction: (() -> Void)?
    @ViewBuilder var control: () -> Control

    var body: some View {
        HStack {
            Toggle("Save in this profile", isOn: $isSet)
                .toggleStyle(.checkbox)
                .labelsHidden()
                .help(isSet ? "Saved in this profile" : "Not saved: the test setting applies (\(global))")
            LabeledContent {
                control()
                    .labelsHidden()
                    // Inside LabeledContent the automatic style is a checkbox; settings are
                    // switches, the checkbox at the left only says whether it is saved.
                    .toggleStyle(.switch)
                    .opacity(isSet ? 1 : 0.45)
            } label: {
                Text(title)
                    .contentShape(Rectangle())
                    .onTapGesture { labelAction?() }
            }
        }
    }
}

struct ProfileEditor: View {
    @Binding var draft: ProfileEntry
    let isNew: Bool
    let store: ConfigStore

    private var library: Library { store.library }
    private var general: GeneralSettings? { store.snapshot?.general }
    private var source: SourceInfo? { library.sources.first { $0.id == draft.source } }
    private var generatorId: String { draft.generator ?? "random" }
    private var generator: GeneratorInfo? { library.generators.first { $0.id == generatorId } }
    private var drill: DrillInfo? { library.drills.first { $0.id == draft.drill } }

    var body: some View {
        Form {
            Section {
                TextField("Name", text: $draft.name)
                if isNew {
                    TextField("Id", text: $draft.id, prompt: Text(slug(draft.name)))
                } else {
                    LabeledContent("Id", value: draft.id)
                }
            } footer: {
                if isNew {
                    Text("For --profile in the terminal and history; it can't change later.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Section("Practice") {
                Picker("Source", selection: Binding(get: { draft.source }, set: setSource)) {
                    ForEach(library.sources, id: \.id) { Text($0.name).tag($0.id) }
                }
                Picker("Generator", selection: Binding(get: { generatorId }, set: setGenerator)) {
                    ForEach(library.generators.filter { source?.generators.contains($0.id) == true }, id: \.id) {
                        Text($0.name).tag($0.id)
                    }
                }
                Picker("Drill", selection: Binding(get: { draft.drill }, set: setDrill)) {
                    Text("None").tag(String?.none)
                    ForEach(library.drills.filter { generator?.drills.contains($0.id) == true }, id: \.id) {
                        Text($0.name).tag(Optional($0.id))
                    }
                }
            }
            let driven = drill?.drives ?? []
            let params = (generator?.params ?? []).filter { !driven.contains($0.name) }
            if !params.isEmpty {
                Section(generator?.name ?? "Generator") {
                    ForEach(params, id: \.name) { param in
                        paramRow(param, in: \.args)
                    }
                }
            }
            if let drill, !drill.params.isEmpty {
                Section(drill.name) {
                    ForEach(drill.params, id: \.name) { param in
                        paramRow(param, in: \.drillArgs)
                    }
                }
            }
            if let general {
                testOptions(general)
            }
        }
        .formStyle(.grouped)
    }

    @ViewBuilder
    private func testOptions(_ general: GeneralSettings) -> some View {
        Section("Test options") {
            OverrideRow(title: "Title", isSet: isSet(\.title, global: ""), global: "source · generator · drill") {
                TextField("Title", text: value(\.title, global: ""))
                    .frame(width: 220)
            }
            rule("Difficulty", \.difficulty, global: general.input.difficulty, choices: Choices.difficulty)
            rule("Correction", \.correction, global: general.input.correction, choices: Choices.correction)
            rule("Stop on error", \.stopOnError, global: general.input.stopOnError, choices: Choices.stopOnError)
            ruleToggle("Delete the word on a mistake", \.deleteWordOnMistake, global: general.input.deleteWordOnMistake)
            ruleToggle("Backspace deletes the word", \.deleteWordOnBackspace, global: general.input.deleteWordOnBackspace)
            rule("Deleting a word removes", \.deleteWordMode, global: general.input.deleteWordMode, choices: Choices.deleteWordMode)
            ruleToggle("Deleting a word stops at punctuation", \.deleteWordStopAtPunctuation,
                       global: general.input.deleteWordStopAtPunctuation)
            requirement("Min wpm", \.minWpm, global: general.requirements.minWpm)
            requirement("Min accuracy", \.minAccuracy, global: general.requirements.minAccuracy, unit: "%")
            requirement("Min consistency", \.minConsistency, global: general.requirements.minConsistency, unit: "%")
            OverrideRow(title: "Pace caret", isSet: isSet(\.paceCaret, global: general.display.paceCaret),
                        global: general.display.paceCaret.display) {
                PaceCaretControl(title: "Pace caret", value: value(\.paceCaret, global: general.display.paceCaret))
            }
            OverrideRow(title: "Hit error bar", isSet: isSet(\.hitErrorBar, global: general.display.hitErrorBar),
                        global: Choices.label(general.display.hitErrorBar, in: Choices.hitErrorBar)) {
                ChoicePicker(title: "Hit error bar", selection: value(\.hitErrorBar, global: general.display.hitErrorBar),
                             choices: Choices.hitErrorBar)
                    .fixedSize()
            }
            OverrideRow(title: "Standardize typography",
                        isSet: isSet(\.standardizeTypography, global: general.text.standardizeTypography),
                        global: general.text.standardizeTypography ? "on" : "off",
                        labelAction: { flip(value(\.standardizeTypography, global: general.text.standardizeTypography)) }) {
                Toggle("Standardize typography", isOn: value(\.standardizeTypography, global: general.text.standardizeTypography))
            }
        }
    }

    // MARK: Pieces

    private func setSource(_ id: String) {
        draft.source = id
        let fitting = library.sources.first { $0.id == id }?.generators ?? []
        if !fitting.contains(generatorId) {
            setGenerator(fitting.first ?? "random")
        }
    }

    private func setGenerator(_ id: String) {
        draft.generator = id
        let known = Set(generator?.params.map(\.name) ?? [])
        draft.args = draft.args.filter { known.contains($0.key) }
        if let drill = draft.drill, generator?.drills.contains(drill) != true {
            setDrill(nil)
        }
    }

    private func setDrill(_ id: String?) {
        draft.drill = id
        let known = Set(drill?.params.map(\.name) ?? [])
        draft.drillArgs = draft.drillArgs.filter { known.contains($0.key) }
    }

    // MARK: Rows

    private func paramRow(_ param: Param, in key: WritableKeyPath<ProfileEntry, [String: ConfigValue]>) -> some View {
        let set = Binding<Bool>(
            get: { draft[keyPath: key][param.name] != nil },
            set: { draft[keyPath: key][param.name] = $0 ? ConfigValue(param.defaultValue) : nil }
        )
        let value = Binding<ParamValue?>(
            get: { draft[keyPath: key][param.name]?.paramValue },
            set: { draft[keyPath: key][param.name] = $0.map(ConfigValue.init) }
        )
        var flipValue: (() -> Void)?
        if case .boolean = param.kind {
            flipValue = {
                let current = value.wrappedValue ?? param.defaultValue
                if case .boolean(let on) = current { value.wrappedValue = .boolean(value: !on) }
            }
        }
        return OverrideRow(title: param.name.replacingOccurrences(of: "_", with: " "), isSet: set,
                           global: ConfigValue(param.defaultValue).display, labelAction: flipValue) {
            ParamControl(param: param, value: value)
        }
    }

    private func flip(_ binding: Binding<Bool>) {
        binding.wrappedValue.toggle()
    }

    private func value<T>(_ key: WritableKeyPath<ProfileEntry, T?>, global: T) -> Binding<T> {
        Binding(get: { draft[keyPath: key] ?? global }, set: { draft[keyPath: key] = $0 })
    }

    private func isSet<T>(_ key: WritableKeyPath<ProfileEntry, T?>, global: T) -> Binding<Bool> {
        Binding(get: { draft[keyPath: key] != nil }, set: { draft[keyPath: key] = $0 ? global : nil })
    }

    private func rule(_ title: String, _ key: WritableKeyPath<RulesOverride, String?>, global: String,
                      choices: [(String, String)]) -> some View {
        let path = \ProfileEntry.[ruleChoice: key]
        return OverrideRow(title: title, isSet: isSet(path, global: global), global: Choices.label(global, in: choices)) {
            ChoicePicker(title: title, selection: value(path, global: global), choices: choices)
                .fixedSize()
        }
    }

    private func ruleToggle(_ title: String, _ key: WritableKeyPath<RulesOverride, Bool?>, global: Bool) -> some View {
        let path = \ProfileEntry.[ruleFlag: key]
        let on = value(path, global: global)
        return OverrideRow(title: title, isSet: isSet(path, global: global), global: global ? "on" : "off",
                           labelAction: { flip(on) }) {
            Toggle(title, isOn: on)
        }
    }

    private func requirement(_ title: String, _ key: WritableKeyPath<RequirementsOverride, Double?>, global: Double,
                             unit: String? = nil) -> some View {
        let path = \ProfileEntry.[requirement: key]
        return OverrideRow(title: title, isSet: isSet(path, global: global),
                           global: global.formatted() + (unit ?? "")) {
            NumberField(title: title, value: value(path, global: global), unit: unit)
        }
    }
}

// MARK: - Sources

struct SourcesTab: View {
    let store: ConfigStore
    @State private var selection: String?
    @State private var draft: Draft<SourceEntry>?

    private var sources: [SourceEntry] { store.snapshot?.sources ?? [] }

    var body: some View {
        EntrySplit(
            ids: sources.map(\.id),
            selection: $selection,
            onAdd: {
                selection = nil
                draft = Draft(entry: SourceEntry(id: "", category: "words", file: ""), original: nil)
            },
            row: { id in Text(sources.first { $0.id == id }?.title ?? id) },
            editor: {
                if let binding = Binding($draft) {
                    VStack(spacing: 0) {
                        SourceEditor(draft: binding.entry, isNew: binding.wrappedValue.isNew, store: store)
                        EditorFooter(
                            error: binding.wrappedValue.error,
                            changed: binding.wrappedValue.changed,
                            isNew: binding.wrappedValue.isNew,
                            save: { save(binding.wrappedValue) },
                            revert: { revert() },
                            delete: { delete() }
                        )
                    }
                } else {
                    Text(sources.isEmpty ? "Add a source with +" : "Pick a source")
                        .foregroundStyle(.secondary)
                }
            }
        )
        .onChange(of: selection) { _, id in select(id) }
        .onAppear { select(selection ?? sources.first?.id) }
    }

    private func select(_ id: String?) {
        if selection != id { selection = id }
        guard let id, let source = sources.first(where: { $0.id == id }) else {
            if draft?.isNew != true { draft = nil }
            return
        }
        draft = Draft(entry: source, original: source)
    }

    private func save(_ current: Draft<SourceEntry>) {
        var entry = current.entry
        entry.name = entry.name?.isEmpty == true ? nil : entry.name
        entry.language = entry.language?.isEmpty == true ? nil : entry.language
        if let error = store.save(entry, as: .source, create: current.isNew) {
            draft?.error = error
            return
        }
        select(entry.id)
    }

    private func revert() {
        if let original = draft?.original {
            draft = Draft(entry: original, original: original)
        } else {
            draft = nil
            select(sources.first?.id)
        }
    }

    private func delete() {
        guard let id = draft?.original?.id else { return }
        if let error = store.delete(.source, id: id) {
            draft?.error = error
            return
        }
        draft = nil
        select(sources.first?.id)
    }
}

/// A text field with a menu of values already in use (categories, languages).
struct SuggestingField: View {
    let title: String
    @Binding var text: String
    let suggestions: [String]

    var body: some View {
        LabeledContent(title) {
            HStack(spacing: 4) {
                TextField(title, text: $text)
                    .labelsHidden()
                if !suggestions.isEmpty {
                    Menu {
                        ForEach(suggestions, id: \.self) { suggestion in
                            Button(suggestion) { text = suggestion }
                        }
                    } label: {
                        Image(systemName: "chevron.down")
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
            }
        }
    }
}

/// A path in the library with Choose… (stored relative to the library folder when inside it).
struct LibraryPathField: View {
    let title: String
    @Binding var path: String
    let store: ConfigStore
    var canOpen = false

    var body: some View {
        LabeledContent(title) {
            HStack(spacing: 6) {
                TextField(title, text: $path)
                    .labelsHidden()
                Button("Choose…") {
                    if let chosen = chooseFile(directory: false, startingAt: store.snapshot?.libraryDir) {
                        path = store.libraryRelative(chosen)
                    }
                }
                if canOpen {
                    Button("Open") {
                        let url = URL(fileURLWithPath: store.absolutePath(path))
                        if !NSWorkspace.shared.open(url) {
                            NSWorkspace.shared.activateFileViewerSelecting([url])
                        }
                    }
                    .disabled(path.isEmpty)
                }
            }
        }
    }
}

struct SourceEditor: View {
    @Binding var draft: SourceEntry
    let isNew: Bool
    let store: ConfigStore

    var body: some View {
        let sources = store.snapshot?.sources ?? []
        Form {
            Section {
                if isNew {
                    TextField("Id", text: $draft.id, prompt: Text("en-10k"))
                } else {
                    LabeledContent("Id", value: draft.id)
                }
                TextField("Name", text: optionalText($draft.name), prompt: Text(draft.id))
                SuggestingField(title: "Language", text: optionalText($draft.language),
                                suggestions: Array(Set(sources.compactMap(\.language))).sorted())
                SuggestingField(title: "Category", text: $draft.category,
                                suggestions: Array(Set(sources.map(\.category))).sorted())
                LibraryPathField(title: "File", path: $draft.file, store: store)
            } footer: {
                Text("One entry per line. Generators list the categories they take.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

// MARK: - Generators and drills

struct GeneratorsTab: View {
    let store: ConfigStore
    @State private var selection: String?
    @State private var draft: Draft<GeneratorEntry>?

    private var generators: [GeneratorEntry] { store.snapshot?.generators ?? [] }
    private var builtin: [GeneratorEntry] { store.snapshot?.builtinGenerators ?? [] }

    var body: some View {
        EntrySplit(
            ids: builtin.map(\.id) + generators.map(\.id),
            selection: $selection,
            onAdd: {
                selection = nil
                draft = Draft(entry: GeneratorEntry(id: "", script: "generators/"), original: nil)
            },
            row: { id in
                if let entry = builtin.first(where: { $0.id == id }) {
                    Text("\(entry.title) (built in)").foregroundStyle(.secondary)
                } else {
                    Text(generators.first { $0.id == id }?.title ?? id)
                }
            },
            editor: {
                if let selection, let entry = builtin.first(where: { $0.id == selection }) {
                    Form {
                        LabeledContent("Id", value: entry.id)
                        LabeledContent("Parameters", value: entry.parameters.keys.sorted().joined(separator: ", "))
                        Text("Built into Typetest; it can't be changed.")
                            .foregroundStyle(.secondary)
                    }
                    .formStyle(.grouped)
                } else if let binding = Binding($draft) {
                    VStack(spacing: 0) {
                        Form {
                            PieceFields(id: binding.entry.id, name: binding.entry.name, isNew: binding.wrappedValue.isNew)
                            Section("Fits") {
                                TextField("Takes sources", text: listText(binding.entry.accepts), prompt: Text("any category"))
                                TextField("Category", text: optionalText(binding.entry.produces), prompt: Text("none"))
                            }
                            Section("Script") {
                                LibraryPathField(title: "Script", path: optionalText(binding.entry.script), store: store, canOpen: true)
                            }
                            ParametersEditor(parameters: binding.entry.parameters)
                                .id(binding.wrappedValue.original?.id ?? "new")
                        }
                        .formStyle(.grouped)
                        EditorFooter(
                            error: binding.wrappedValue.error,
                            changed: binding.wrappedValue.changed,
                            isNew: binding.wrappedValue.isNew,
                            save: { save(binding.wrappedValue) },
                            revert: { revert() },
                            delete: { delete() }
                        )
                    }
                } else {
                    Text("Pick a generator").foregroundStyle(.secondary)
                }
            }
        )
        .onChange(of: selection) { _, id in select(id) }
    }

    private func select(_ id: String?) {
        if selection != id { selection = id }
        guard let id, let entry = generators.first(where: { $0.id == id }) else {
            if draft?.isNew != true || id != nil { draft = nil }
            return
        }
        draft = Draft(entry: entry, original: entry)
    }

    private func save(_ current: Draft<GeneratorEntry>) {
        var entry = current.entry
        entry.name = entry.name?.isEmpty == true ? nil : entry.name
        if let error = store.save(entry, as: .generator, create: current.isNew) {
            draft?.error = error
            return
        }
        select(entry.id)
    }

    private func revert() {
        if let original = draft?.original {
            draft = Draft(entry: original, original: original)
        } else {
            draft = nil
        }
    }

    private func delete() {
        guard let id = draft?.original?.id else { return }
        if let error = store.delete(.generator, id: id) {
            draft?.error = error
            return
        }
        draft = nil
        selection = nil
    }
}

struct DrillsTab: View {
    let store: ConfigStore
    @State private var selection: String?
    @State private var draft: Draft<DrillEntry>?

    private var drills: [DrillEntry] { store.snapshot?.drills ?? [] }

    var body: some View {
        EntrySplit(
            ids: drills.map(\.id),
            selection: $selection,
            onAdd: {
                selection = nil
                draft = Draft(entry: DrillEntry(id: "", script: "drills/"), original: nil)
            },
            row: { id in Text(drills.first { $0.id == id }?.title ?? id) },
            editor: {
                if let binding = Binding($draft) {
                    VStack(spacing: 0) {
                        Form {
                            PieceFields(id: binding.entry.id, name: binding.entry.name, isNew: binding.wrappedValue.isNew)
                            Section("Fits") {
                                TextField("Takes generators", text: listText(binding.entry.accepts), prompt: Text("any (*)"))
                                TextField("Sets parameters", text: listText(optionalList(binding.entry.drives)), prompt: Text("none"))
                            }
                            Section("Script") {
                                LibraryPathField(title: "Script", path: binding.entry.script, store: store, canOpen: true)
                            }
                            ParametersEditor(parameters: binding.entry.parameters)
                                .id(binding.wrappedValue.original?.id ?? "new")
                        }
                        .formStyle(.grouped)
                        EditorFooter(
                            error: binding.wrappedValue.error,
                            changed: binding.wrappedValue.changed,
                            isNew: binding.wrappedValue.isNew,
                            save: { save(binding.wrappedValue) },
                            revert: { revert() },
                            delete: { delete() }
                        )
                    }
                } else {
                    Text(drills.isEmpty ? "Add a drill with +" : "Pick a drill")
                        .foregroundStyle(.secondary)
                }
            }
        )
        .onChange(of: selection) { _, id in select(id) }
        .onAppear { select(selection ?? drills.first?.id) }
    }

    private func select(_ id: String?) {
        if selection != id { selection = id }
        guard let id, let entry = drills.first(where: { $0.id == id }) else {
            if draft?.isNew != true { draft = nil }
            return
        }
        draft = Draft(entry: entry, original: entry)
    }

    private func save(_ current: Draft<DrillEntry>) {
        var entry = current.entry
        entry.name = entry.name?.isEmpty == true ? nil : entry.name
        if let error = store.save(entry, as: .drill, create: current.isNew) {
            draft?.error = error
            return
        }
        select(entry.id)
    }

    private func revert() {
        if let original = draft?.original {
            draft = Draft(entry: original, original: original)
        } else {
            draft = nil
            select(drills.first?.id)
        }
    }

    private func delete() {
        guard let id = draft?.original?.id else { return }
        if let error = store.delete(.drill, id: id) {
            draft?.error = error
            return
        }
        draft = nil
        select(drills.first?.id)
    }
}

/// Id (only while new) and name of a generator or drill.
struct PieceFields: View {
    @Binding var id: String
    @Binding var name: String?
    let isNew: Bool

    var body: some View {
        Section {
            if isNew {
                TextField("Id", text: $id)
            } else {
                LabeledContent("Id", value: id)
            }
            TextField("Name", text: optionalText($name), prompt: Text(id))
        }
    }
}

/// The parameters of a generator or drill, one row each: name, type, default, range or
/// options.
struct ParametersEditor: View {
    @Binding var parameters: [String: ParamSpec]
    @State private var rows: [Row] = []

    struct Row: Identifiable, Equatable {
        let id = UUID()
        var name: String
        var kind: ParamSpec.Kind
        var defaultText: String
        var minText: String
        var maxText: String
        var optionsText: String

        init(name: String, spec: ParamSpec) {
            self.name = name
            kind = spec.kind
            defaultText = switch spec.defaultValue {
            case .bool(let value): value ? "true" : "false"
            case .int(let value): String(value)
            case .double(let value): String(value)
            case .text(let value): value
            }
            minText = spec.min.map { $0.formatted(.number.grouping(.never)) } ?? ""
            maxText = spec.max.map { $0.formatted(.number.grouping(.never)) } ?? ""
            optionsText = spec.options?.joined(separator: ", ") ?? ""
        }

        var spec: ParamSpec {
            let number = { (text: String) in Double(text.trimmingCharacters(in: .whitespaces)) }
            let value: ConfigValue = switch kind {
            case .integer: .int(Int64(defaultText.trimmingCharacters(in: .whitespaces)) ?? 0)
            case .number: .double(number(defaultText) ?? 0)
            case .boolean: .bool(defaultText.trimmingCharacters(in: .whitespaces).lowercased() == "true")
            case .choice: .text(defaultText.trimmingCharacters(in: .whitespaces))
            }
            return ParamSpec(
                kind: kind,
                defaultValue: value,
                min: number(minText),
                max: number(maxText),
                options: kind == .choice ? splitList(optionsText) : nil
            )
        }
    }

    var body: some View {
        Section {
            ForEach($rows) { $row in
                HStack(spacing: 6) {
                    TextField("name", text: $row.name)
                        .frame(width: 110)
                    Picker("type", selection: $row.kind) {
                        ForEach(ParamSpec.Kind.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                    }
                    .labelsHidden()
                    .frame(width: 95)
                    TextField("default", text: $row.defaultText)
                        .frame(width: 70)
                    switch row.kind {
                    case .integer, .number:
                        TextField("min", text: $row.minText)
                            .frame(width: 55)
                        TextField("max", text: $row.maxText)
                            .frame(width: 55)
                    case .choice:
                        TextField("options, comma separated", text: $row.optionsText)
                    case .boolean:
                        EmptyView()
                    }
                    Spacer()
                    Button {
                        rows.removeAll { $0.id == row.id }
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.borderless)
                }
                .textFieldStyle(.roundedBorder)
            }
            Button("Add Parameter") {
                rows.append(Row(name: "", spec: ParamSpec(kind: .integer, defaultValue: .int(0))))
            }
        } header: {
            Text("Parameters")
        } footer: {
            Text("Name, type, default, and the range or options. Scripts see them in args.")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .onAppear {
            rows = parameters.keys.sorted().map { Row(name: $0, spec: parameters[$0]!) }
        }
        .onChange(of: rows) { _, rows in
            var updated: [String: ParamSpec] = [:]
            for row in rows where !row.name.trimmingCharacters(in: .whitespaces).isEmpty {
                updated[row.name.trimmingCharacters(in: .whitespaces)] = row.spec
            }
            if updated != parameters { parameters = updated }
        }
    }
}

// MARK: - Helpers

/// An optional text as a plain one: empty means `nil`.
func optionalText(_ binding: Binding<String?>) -> Binding<String> {
    Binding(get: { binding.wrappedValue ?? "" }, set: { binding.wrappedValue = $0.isEmpty ? nil : $0 })
}

/// A list that is left out of the file when empty.
func optionalList(_ binding: Binding<[String]>) -> Binding<[String]?> {
    Binding(get: { binding.wrappedValue.isEmpty ? nil : binding.wrappedValue }, set: { binding.wrappedValue = $0 ?? [] })
}

/// A list as comma separated text: empty means `nil`.
func listText(_ binding: Binding<[String]?>) -> Binding<String> {
    Binding(
        get: { binding.wrappedValue?.joined(separator: ", ") ?? "" },
        set: { binding.wrappedValue = splitList($0) }
    )
}

func splitList(_ text: String) -> [String]? {
    let items = text.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    return items.isEmpty ? nil : items
}

func chooseFile(directory: Bool, startingAt start: String? = nil) -> String? {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = directory
    panel.canChooseFiles = !directory
    panel.allowsMultipleSelection = false
    if let start {
        panel.directoryURL = URL(fileURLWithPath: start)
    }
    return panel.runModal() == .OK ? panel.url?.path : nil
}

/// `~/x` for paths in the home folder, as in a hand-written config.
func abbreviateHome(_ path: String) -> String {
    let home = FileManager.default.homeDirectoryForCurrentUser.path
    return path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
}
