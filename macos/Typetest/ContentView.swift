import SwiftUI

struct ContentView: View {
    let model: TypingModel

    var body: some View {
        if let error = model.error {
            Text(error)
                .font(.system(.body, design: .monospaced))
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .padding()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            switch model.screen {
            case .picker:
                ProfilePicker(model: model)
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
                    if let title = model.title {
                        Text(title)
                            .font(.headline)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    TypingView(model: model)
                    if model.state != .typing {
                        ResultsView(state: model.state, metrics: model.metrics, inProfile: model.profileName != nil)
                    }
                }
                .padding(32)
            }
        }
    }
}

/// The start screen: the profiles from `config.toml`, ⌘1 to ⌘9 for the first nine.
struct ProfilePicker: View {
    let model: TypingModel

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
            if model.profiles.isEmpty {
                Text("Add a [[profiles]] entry to config.toml to start one here,\nor run the app with a file: run.sh <file> [random <n>]")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            } else {
                VStack(spacing: 8) {
                    ForEach(Array(model.profiles.enumerated()), id: \.element.id) { index, profile in
                        let button = Button(profile.name) { model.startProfile(profile) }
                            .frame(minWidth: 240)
                        if index < 9 {
                            button.keyboardShortcut(KeyEquivalent(Character(String(index + 1))), modifiers: .command)
                        } else {
                            button
                        }
                    }
                }
                Text("⌘1 to ⌘9 · esc ends a profile")
                    .font(.caption)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
