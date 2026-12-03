import SwiftUI

struct ContentView: View {
    @Bindable var model: TypingModel

    var body: some View {
        screen.errorSheet($model.errorReport)
    }

    @ViewBuilder
    private var screen: some View {
        if let error = model.error {
            VStack(alignment: .leading, spacing: 12) {
                Label("Typetest can't continue", systemImage: "exclamationmark.triangle.fill")
                    .font(.headline)
                    .symbolRenderingMode(.multicolor)
                ErrorDetails(message: error)
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            switch model.screen {
            case .picker:
                StartScreen(model: model)
            case .loading:
                VStack(spacing: 12) {
                    ProgressView()
                    Text("Preparing the next test…")
                        .foregroundStyle(.secondary)
                    Button("Stop") { model.escape() }
                        .keyboardShortcut(.cancelAction)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .test:
                VStack(spacing: 24) {
                    if model.title != nil || model.timerText != nil {
                        ZStack {
                            if let title = model.title {
                                Text(title)
                                    .font(.headline)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                    .padding(.horizontal, 110)
                            }
                            if let timer = model.timerText {
                                Text(timer)
                                    .font(.system(.callout, design: .monospaced))
                                    .foregroundStyle(.tertiary)
                                    .frame(maxWidth: .infinity, alignment: .trailing)
                                    .help("Typing time of this run / its timer")
                            }
                        }
                    }
                    TypingView(model: model)
                    if model.state != .typing {
                        ResultsView(
                            state: model.state,
                            metrics: model.metrics,
                            keystrokeTimes: model.keystrokeTimes,
                            inProfile: model.runName != nil
                        )
                    }
                }
                .padding(32)
            }
        }
    }
}

/// The start screen: a profile fills in source, generator, drill and parameters, which can be
/// changed before starting. The Profiles menu starts one as it is (⌘1 to ⌘9 for the first nine).
struct StartScreen: View {
    @Bindable var model: TypingModel

    var body: some View {
        VStack(spacing: 16) {
            Text("Typetest")
                .font(.largeTitle)
            if let notice = model.notice {
                Text(notice)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .textSelection(.enabled)
            }
            if model.library.sources.isEmpty {
                Text("Add [[sources]] and [[profiles]] to config.toml to practise here,\nor run the app with a file: run.sh <file> [random <n>]")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            } else {
                form
                Button("Start") { model.start() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.generatorId == nil)
                Text("⏎ start · ⌘1 to ⌘9 start a profile · esc ends a run")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay(alignment: .bottomTrailing) {
            Text("\(BuildInfo.commit) \(BuildInfo.subject)")
                .font(.caption2.monospaced())
                .foregroundStyle(.tertiary)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: 240, alignment: .trailing)
                .padding(8)
                .help("Built from \(BuildInfo.commit) “\(BuildInfo.subject)”; + means uncommitted changes")
                .textSelection(.enabled)
        }
    }

    /// The grouped form's measured height can come out a few points short of its content,
    /// which left a tiny scroll range. So the form doesn't scroll while it fits, and only a
    /// window too short for it gets the scrolling one.
    private var form: some View {
        ViewThatFits(in: .vertical) {
            fields
                .scrollDisabled(true)
                .scrollIndicators(.never)
                .fixedSize(horizontal: false, vertical: true)
            fields
        }
        .frame(maxWidth: 460)
    }

    private var fields: some View {
        Form {
            Section {
                Picker("Profile", selection: Binding(
                    get: { model.profileId },
                    set: { id in
                        if let profile = model.library.profiles.first(where: { $0.id == id }) {
                            model.selectProfile(profile)
                        } else {
                            model.clearProfile()
                        }
                    }
                )) {
                    Text("None").tag(String?.none)
                    ForEach(model.library.profiles, id: \.id) { profile in
                        Text(profile.name).tag(Optional(profile.id))
                    }
                }
                Picker("Source", selection: Binding(
                    get: { model.sourceId ?? "" },
                    set: { model.selectSource($0) }
                )) {
                    ForEach(model.library.sources, id: \.id) { source in
                        Text(sourceLabel(source)).tag(source.id)
                    }
                }
                Picker("Generator", selection: Binding(
                    get: { model.generatorId ?? "" },
                    set: { model.selectGenerator($0) }
                )) {
                    ForEach(model.generators, id: \.id) { generator in
                        Text(generator.name).tag(generator.id)
                    }
                }
                Picker("Drill", selection: Binding(
                    get: { model.drillId },
                    set: { model.selectDrill($0) }
                )) {
                    Text("None").tag(String?.none)
                    ForEach(model.drills, id: \.id) { drill in
                        Text(drill.name).tag(Optional(drill.id))
                    }
                }
                .disabled(model.drills.isEmpty)
                TimerPicker(model: model)
            }
            if !model.generatorParams.isEmpty {
                Section(model.generator?.name ?? "Generator") {
                    ForEach(model.generatorParams, id: \.name) { param in
                        ParamControl(param: param, value: $model.args[param.name])
                    }
                }
            }
            if let drill = model.drill, !drill.params.isEmpty {
                Section(drill.name) {
                    ForEach(drill.params, id: \.name) { param in
                        ParamControl(param: param, value: $model.drillArgs[param.name])
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    private func sourceLabel(_ source: SourceInfo) -> String {
        [source.name, source.language].compactMap { $0 }.joined(separator: " · ")
    }
}

/// A control for one generator or drill parameter, by its type.
struct ParamControl: View {
    let param: Param
    @Binding var value: ParamValue?

    var body: some View {
        let label = param.name.replacingOccurrences(of: "_", with: " ")
        switch param.kind {
        case .integer(let min, let max):
            let range = Int(min ?? Int64(Int32.min))...Int(max ?? Int64(Int32.max))
            let binding = Binding<Int>(
                get: { if case .integer(let v) = value ?? param.defaultValue { Int(v) } else { 0 } },
                set: { value = .integer(value: Int64(Swift.min(Swift.max($0, range.lowerBound), range.upperBound))) }
            )
            LabeledContent(label) {
                HStack(spacing: 4) {
                    TextField(label, value: binding, format: .number)
                        .labelsHidden()
                        .multilineTextAlignment(.trailing)
                        .frame(width: 80)
                    Stepper(label, value: binding, in: range)
                        .labelsHidden()
                }
            }
        case .number(let min, let max):
            let binding = Binding<Double>(
                get: {
                    switch value ?? param.defaultValue {
                    case .number(let v): v
                    case .integer(let v): Double(v)
                    default: 0
                    }
                },
                set: { value = .number(value: Swift.min(Swift.max($0, min ?? -.infinity), max ?? .infinity)) }
            )
            LabeledContent(label) {
                TextField(label, value: binding, format: .number)
                    .labelsHidden()
                    .multilineTextAlignment(.trailing)
                    .frame(width: 80)
            }
        case .boolean:
            Toggle(label, isOn: Binding(
                get: { if case .boolean(let v) = value ?? param.defaultValue { v } else { false } },
                set: { value = .boolean(value: $0) }
            ))
        case .choice(let options):
            Picker(label, selection: Binding(
                get: { if case .text(let v) = value ?? param.defaultValue { v } else { "" } },
                set: { value = .text(value: $0) }
            )) {
                ForEach(options, id: \.self) { Text($0).tag($0) }
            }
        }
    }
}

/// How long a run lasts: it ends after the test in which this much typing time is reached.
struct TimerPicker: View {
    @Bindable var model: TypingModel

    private static let choices: [Double] = [5, 10, 15, 20, 30, 45, 60]

    var body: some View {
        Picker("Timer", selection: $model.timerMinutes) {
            Text("Off").tag(Double?.none)
            ForEach(Self.choices, id: \.self) { minutes in
                Text("\(Int(minutes)) min").tag(Double?.some(minutes))
            }
        }
        .pickerStyle(.menu)
    }
}
