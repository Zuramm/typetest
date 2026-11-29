import AppKit
import Observation

/// The app's state around one `Session` from Rust. All typing rules live in Rust; this only
/// forwards keystrokes and keeps the latest `Display` for the view.
@Observable
final class TypingModel {
    enum State {
        case typing
        case done
        case failed
    }

    private(set) var error: String?
    /// Shown above the text for the whole test, from the input header.
    private(set) var title: String?
    /// Language of the test text, from the input header.
    private(set) var language: String?
    private(set) var display = Display(runs: [], cursorUtf16: 0)
    private(set) var state = State.typing
    private(set) var metrics: Metrics?

    private let arguments: LaunchArguments?
    /// Speed of the pace caret from `config.toml`; `nil` when it is off.
    private let paceWpm: Double?
    /// What the hit error bar measures against, from `config.toml`; `nil` when it is off.
    let hitReference: HitReference?
    /// Labels for the hit error bar's early and late edge.
    let hitEdgeLabels: HitEdgeLabels?
    /// The bar as the test ended: no ticks, the pointer at the whole test's average.
    @ObservationIgnored private var finalHitBar: HitBar?
    /// The whole test's timing for the heatmap that replaces the bar once the test is over.
    private(set) var hitSummary: HitSummary?
    @ObservationIgnored private var session: Session?
    /// Matches the keyboard layout to `language` while a test runs and the app is in front.
    @ObservationIgnored private var keyboard: KeyboardSwitch?
    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    init(arguments: Result<LaunchArguments, LaunchError>) {
        let settings: AppSettings
        do {
            settings = try loadSettings()
        } catch {
            self.arguments = nil
            self.paceWpm = nil
            self.hitReference = nil
            self.hitEdgeLabels = nil
            self.error = Self.message(for: error)
            return
        }
        paceWpm = settings.paceWpm
        hitReference = settings.hitReference
        hitEdgeLabels = settings.hitReference.map { Typetest.hitEdgeLabels(reference: $0) }

        switch arguments {
        case .success(let arguments):
            self.arguments = arguments
            restart()
        case .failure(let error):
            self.arguments = nil
            self.error = error.message
        }
        observeApp()
    }

    /// The hit error bar right now, when it is turned on: live while a test runs, then frozen
    /// with the pointer at the test's average.
    func hitBar(window: TimeInterval) -> HitBar? {
        guard let session, let hitReference else { return nil }
        if state != .typing {
            return finalHitBar
        }
        return session.hitBar(reference: hitReference, windowMs: window * 1000)
    }

    /// Where the pace caret is right now, while a test runs and it is turned on.
    func pace() -> Pace? {
        guard let session, let paceWpm, state == .typing else { return nil }
        return session.pace(wpm: paceWpm)
    }

    /// The layout switch is system-wide, so it only applies while this app is active.
    private func observeApp() {
        let center = NotificationCenter.default
        let on = { (name: Notification.Name, action: @escaping (TypingModel) -> Void) in
            center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                if let self { action(self) }
            }
        }
        observers = [
            on(NSApplication.didBecomeActiveNotification) { $0.updateKeyboard() },
            on(NSApplication.didResignActiveNotification) { $0.keyboard?.deactivate() },
            on(NSApplication.willTerminateNotification) { $0.keyboard?.deactivate() },
        ]
    }

    private func updateKeyboard() {
        // `NSApp` is still nil while the first test is prepared during launch.
        if state == .typing && NSApp?.isActive == true {
            keyboard?.activate()
        } else {
            keyboard?.deactivate()
        }
    }

    /// Starts over with a freshly prepared test, so random word lists are re-rolled.
    func restart() {
        guard let arguments else { return }
        do {
            let test = try prepareTest(path: arguments.path, randomWords: arguments.randomWords)
            let session = Session(text: test.text)
            self.session = session
            title = test.title
            language = test.language
            display = session.display()
            state = .typing
            metrics = nil
            finalHitBar = nil
            hitSummary = nil
            error = nil
            keyboard?.deactivate()
            keyboard = KeyboardSwitch(language: test.language)
        } catch {
            session = nil
            self.error = Self.message(for: error)
            keyboard?.deactivate()
            keyboard = nil
        }
        updateKeyboard()
    }

    func type(_ text: String) {
        guard let session, state == .typing else { return }
        apply(session.keyChar(text: text), session)
    }

    func backspace() {
        guard let session, state == .typing else { return }
        apply(session.backspace(), session)
    }

    func deleteWord() {
        guard let session, state == .typing else { return }
        apply(session.deleteWord(), session)
    }

    private func apply(_ step: Step, _ session: Session) {
        switch step {
        case .unchanged:
            return
        case .changed:
            display = session.display()
        case .done:
            display = session.display()
            finish(.done, session)
        case .failed:
            finish(.failed, session)
        }
    }

    private func finish(_ state: State, _ session: Session) {
        metrics = session.metrics()
        finalHitBar = hitReference.map { reference in
            let bar = session.hitBar(reference: reference, windowMs: 0)
            return HitBar(ticks: [], drift: bar.average, average: bar.average)
        }
        hitSummary = hitReference.map { session.hitSummary(reference: $0, samples: TypingNSView.heatmapSamples) }
        self.state = state
        updateKeyboard()
    }

    private static func message(for error: Error) -> String {
        switch error {
        case FfiError.ReadFile(let path, let message):
            return "failed to read \(path): \(message)"
        case FfiError.EmptyFile(let path):
            return "\(path) is empty"
        case FfiError.NotAWordList:
            return "a word list needs more than one word"
        case FfiError.Settings(let message):
            return message
        default:
            return error.localizedDescription
        }
    }
}
