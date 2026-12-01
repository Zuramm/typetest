import AppKit
import SwiftUI

@main
struct TypetestApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var model: TypingModel
    @State private var config = ConfigStore()

    init() {
        ShellPath.load()
        let model = TypingModel(arguments: LaunchArguments.parse(CommandLine.arguments))
        _model = State(initialValue: model)
        StartProfileIntent.model = model
    }

    var body: some Scene {
        Window("Typetest", id: "main") {
            ContentView(model: model)
                .frame(minWidth: 520, minHeight: 320)
                .onAppear { appDelegate.model = model }
        }
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("Restart Test") { model.restart() }
                    .keyboardShortcut("r")
            }
            CommandMenu("Profiles") {
                ProfilesMenu(model: model)
            }
        }

        Settings {
            SettingsView(store: config)
        }
    }
}

/// The profiles as they are in the config, the first nine on ⌘1 to ⌘9; the running one is
/// checked.
struct ProfilesMenu: View {
    let model: TypingModel

    var body: some View {
        if model.library.profiles.isEmpty {
            Text("No Profiles")
        }
        ForEach(Array(model.library.profiles.enumerated()), id: \.element.id) { index, profile in
            item(profile, shortcut: index < 9 ? shortcut(index + 1) : nil)
        }
        Divider()
        Button("Stop Run") { model.stopRun() }
            .keyboardShortcut(".")
            .disabled(model.runName == nil)
    }

    private func item(_ profile: ProfileInfo, shortcut: KeyboardShortcut?) -> some View {
        let running = Binding<Bool>(
            get: { model.runningProfileId == profile.id },
            set: { _ in model.startProfile(id: profile.id) }
        )
        return Toggle(profile.name, isOn: running).keyboardShortcut(shortcut)
    }

    private func shortcut(_ digit: Int) -> KeyboardShortcut {
        KeyboardShortcut(KeyEquivalent(Character(String(digit))), modifiers: .command)
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    /// For the Dock menu.
    var model: TypingModel?

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Launched straight from a terminal, the app would otherwise open behind it.
        NSApp.activate()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    /// The profiles, to start one from the Dock; the running one is checked.
    func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        guard let model, !model.library.profiles.isEmpty else { return nil }
        let menu = NSMenu()
        for profile in model.library.profiles {
            let item = NSMenuItem(title: profile.name, action: #selector(startProfile(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = profile.id
            item.state = profile.id == model.runningProfileId ? .on : .off
            menu.addItem(item)
        }
        return menu
    }

    @objc private func startProfile(_ item: NSMenuItem) {
        guard let id = item.representedObject as? String else { return }
        NSApp.activate()
        model?.startProfile(id: id)
    }
}

/// `Typetest <file> [random <n>]`, the same shape as the TUI's arguments.
struct LaunchArguments {
    static let usage = "usage: Typetest <file> [random <n>]"

    var path: String
    var randomWords: UInt32?

    /// `nil` without arguments: the app then starts on its profile picker.
    static func parse(_ arguments: [String]) -> Result<LaunchArguments?, LaunchError> {
        var positional: [String] = []
        var rest = arguments.dropFirst()[...]
        while let argument = rest.popFirst() {
            // AppKit and Xcode pass options like `-NSDocumentRevisionsDebugMode YES`.
            if argument.hasPrefix("-") {
                if let value = rest.first, !value.hasPrefix("-") {
                    rest.removeFirst()
                }
                continue
            }
            positional.append(argument)
        }

        switch positional.count {
        case 0:
            return .success(nil)
        case 1:
            return .success(LaunchArguments(path: positional[0]))
        case 3 where positional[1] == "random":
            guard let words = UInt32(positional[2]), words > 0 else {
                return .failure(LaunchError("invalid word count \(positional[2])\n\(usage)"))
            }
            return .success(LaunchArguments(path: positional[0], randomWords: words))
        default:
            return .failure(LaunchError(usage))
        }
    }
}

struct LaunchError: Error {
    var message: String

    init(_ message: String) {
        self.message = message
    }
}
