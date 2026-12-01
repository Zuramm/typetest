import Foundation

/// Apps started from the Dock or the Finder get launchd's bare `PATH` (`/usr/bin:/bin:…`), so
/// commands that scripts run, like `node` from Homebrew, weren't found. This takes `PATH` from
/// the user's shell, as a terminal has it, before any script runs.
enum ShellPath {
    private static let loaded = DispatchGroup()
    private static let marker = "__TYPETEST_PATH__"

    /// Starts reading the shell's `PATH` in the background.
    static func load() {
        loaded.enter()
        DispatchQueue.global(qos: .userInitiated).async {
            defer { loaded.leave() }
            if let path = read() {
                setenv("PATH", path, 1)
            }
        }
    }

    /// Waits until `PATH` is read, at most a few seconds. Call it off the main thread.
    static func wait() {
        _ = loaded.wait(timeout: .now() + 5)
    }

    /// `PATH` from an interactive login shell, so both `.zprofile` and `.zshrc` count.
    /// The markers keep it apart from anything the shell's startup files print.
    private static func read() -> String? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: shell())
        process.arguments = ["-ilc", "printf '\(marker)%s\(marker)' \"$PATH\""]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        process.standardInput = FileHandle.nullDevice
        do {
            try process.run()
        } catch {
            return nil
        }
        // A startup file that waits for something mustn't hold up the scripts.
        DispatchQueue.global().asyncAfter(deadline: .now() + 4) {
            if process.isRunning { process.terminate() }
        }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()

        let text = String(decoding: data, as: UTF8.self)
        let parts = text.components(separatedBy: marker)
        guard parts.count >= 3, !parts[1].isEmpty else { return nil }
        return parts[1]
    }

    /// The login shell from the user database; `SHELL` isn't always set for apps.
    private static func shell() -> String {
        if let entry = getpwuid(getuid()), let shell = entry.pointee.pw_shell {
            return String(cString: shell)
        }
        return ProcessInfo.processInfo.environment["SHELL"] ?? "/bin/zsh"
    }
}
