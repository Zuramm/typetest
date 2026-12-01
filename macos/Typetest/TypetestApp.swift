import AppKit
import SwiftUI

@main
struct TypetestApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @State private var model = TypingModel(arguments: LaunchArguments.parse(CommandLine.arguments))
    @State private var config = ConfigStore()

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
        }

        Settings {
            SettingsView(store: config)
        }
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
