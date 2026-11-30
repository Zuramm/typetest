import AppKit
import Observation

/// The app's state around one `Session` from Rust. All typing rules live in Rust; this only
/// forwards keystrokes and keeps the latest `Display` for the view.
///
/// Tests come either from a file given on the command line, or from a profile in
/// `config.toml` picked on the start screen, which runs its script between tests.
@Observable
final class TypingModel {
    enum Screen {
        /// The start screen listing the profiles.
        case picker
        /// A profile's script is preparing the next test.
        case loading
        case test
    }

    enum State {
        case typing
        case done
        case failed
    }

    private(set) var screen = Screen.picker
    private(set) var error: String?
    /// Profiles in `config.toml`, for the start screen.
    private(set) var profiles: [ProfileInfo] = []
    /// Shown on the start screen, e.g. that a profile finished or failed.
    private(set) var notice: String?
    /// The running profile's name; `nil` for a test from a file.
    private(set) var profileName: String?
    /// Minutes of typing after which a profile session ends; `nil` for no timer. Remembered
    /// between launches.
    var timerMinutes: Double? = UserDefaults.standard.object(forKey: "timerMinutes") as? Double {
        didSet { UserDefaults.standard.set(timerMinutes, forKey: "timerMinutes") }
    }

    /// Shown above the text for the whole test.
    private(set) var title: String?
    /// Language of the test text.
    private(set) var language: String?
    private(set) var display = Display(runs: [], cursorUtf16: 0)
    private(set) var state = State.typing
    private(set) var metrics: Metrics?

    /// Speed of the pace caret for the current test; `nil` when it is off.
    private(set) var paceWpm: Double?
    /// What the hit error bar measures against for the current test; `nil` when it is off.
    private(set) var hitReference: HitReference?
    /// Labels for the hit error bar's early and late edge.
    private(set) var hitEdgeLabels: HitEdgeLabels?
    /// The bar as the test ended: no ticks, the pointer at the whole test's average.
    @ObservationIgnored private var finalHitBar: HitBar?
    /// The whole test's timing for the heatmap that replaces the bar once the test is over.
    private(set) var hitSummary: HitSummary?

    /// The test file from the command line; tests come from a profile when `nil`.
    private let arguments: LaunchArguments?
    /// `[display]` from `config.toml`, for tests from a file.
    private let fileSettings: AppSettings
    @ObservationIgnored private var run: ProfileRun?
    @ObservationIgnored private var session: Session?
    /// Matches the keyboard layout to `language` while a test runs and the app is in front.
    @ObservationIgnored private var keyboard: KeyboardSwitch?
    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    init(arguments: Result<LaunchArguments?, LaunchError>) {
        do {
            fileSettings = try loadSettings()
        } catch {
            self.arguments = nil
            self.fileSettings = AppSettings(paceWpm: nil, hitReference: nil)
            self.error = Self.message(for: error)
            return
        }

        switch arguments {
        case .success(let arguments?):
            self.arguments = arguments
            restart()
        case .success(nil):
            self.arguments = nil
            loadProfiles()
        case .failure(let error):
            self.arguments = nil
            self.error = error.message
        }
        observeApp()
    }

    // MARK: - Profiles

    private func loadProfiles() {
        do {
            profiles = try listProfiles()
        } catch {
            self.error = Self.message(for: error)
        }
    }

    func startProfile(_ profile: ProfileInfo) {
        do {
            run = try ProfileRun(id: profile.id, timer: timerMinutes)
        } catch {
            notice = Self.message(for: error)
            return
        }
        profileName = profile.name
        notice = nil
        advance(nil)
    }

    /// Records how the test ended and lets the script prepare the next one. Scripts may run
    /// slow commands, so this happens off the main thread.
    private func advance(_ outcome: RunOutcome?) {
        guard let run else { return }
        endTest()
        screen = .loading
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let step = Result { try run.next(outcome: outcome) }
            DispatchQueue.main.async {
                guard let self, self.run === run else { return }
                switch step {
                case .success(.test(let test)):
                    self.begin(test)
                case .success(.finished):
                    if run.timerReached(), let minutes = self.timerMinutes {
                        self.backToPicker(notice: "\(Int(minutes)) minutes typed: the timer ended “\(run.name())”")
                    } else {
                        self.backToPicker(notice: "“\(run.name())” finished")
                    }
                case .failure(let error):
                    self.backToPicker(notice: Self.message(for: error))
                }
            }
        }
    }

    private func begin(_ test: ProfileTest) {
        start(
            session: test.session,
            title: test.title,
            language: test.language,
            paceWpm: test.paceWpm,
            hitReference: test.hitReference
        )
    }

    private func backToPicker(notice: String?) {
        endTest()
        run = nil
        session = nil
        profileName = nil
        self.notice = notice
        screen = .picker
        loadProfiles()
    }

    // MARK: - Keys around the test

    /// Return: the next test of a profile, once this one is over.
    func next() {
        guard run != nil, screen == .test, state != .typing else { return }
        advance(state == .done ? .done : .failed)
    }

    /// Esc: a profile ends (recording the test as it ended); a test from a file quits the app.
    func escape() {
        guard let run else {
            NSApp.terminate(nil)
            return
        }
        let outcome: RunOutcome? = switch (screen, state) {
        case (.test, .done): .done
        case (.test, .failed): .failed
        default: nil
        }
        // Off the main thread: while the script prepares a test, stopping waits for it.
        DispatchQueue.global(qos: .userInitiated).async { run.stop(outcome: outcome) }
        backToPicker(notice: "“\(run.name())” stopped")
    }

    /// Starts over with a freshly prepared test from the file, so random word lists are
    /// re-rolled. Profiles decide their own next test.
    func restart() {
        guard let arguments, run == nil else { return }
        do {
            let test = try prepareTest(path: arguments.path, randomWords: arguments.randomWords)
            start(
                session: Session(text: test.text),
                title: test.title,
                language: test.language,
                paceWpm: fileSettings.paceWpm,
                hitReference: fileSettings.hitReference
            )
        } catch {
            endTest()
            session = nil
            self.error = Self.message(for: error)
        }
    }

    // MARK: - The test

    private func start(
        session: Session,
        title: String?,
        language: String?,
        paceWpm: Double?,
        hitReference: HitReference?
    ) {
        endTest()
        self.session = session
        self.title = title
        self.language = language
        self.paceWpm = paceWpm
        self.hitReference = hitReference
        hitEdgeLabels = hitReference.map { Typetest.hitEdgeLabels(reference: $0) }
        display = session.display()
        state = .typing
        metrics = nil
        finalHitBar = nil
        hitSummary = nil
        error = nil
        keyboard = KeyboardSwitch(language: language)
        screen = .test
        updateKeyboard()
    }

    /// Hands the keyboard layout back before anything else happens.
    private func endTest() {
        keyboard?.deactivate()
        keyboard = nil
    }

    /// The hit error bar right now, when it is turned on: live while a test runs, then frozen
    /// with the pointer at the test's average.
    func hitBar(window: TimeInterval) -> HitBar? {
        guard let session, let hitReference, screen == .test else { return nil }
        if state != .typing {
            return finalHitBar
        }
        return session.hitBar(reference: hitReference, windowMs: window * 1000)
    }

    /// Where the pace caret is right now, while a test runs and it is turned on.
    func pace() -> Pace? {
        guard let session, let paceWpm, screen == .test, state == .typing else { return nil }
        return session.pace(wpm: paceWpm)
    }

    func type(_ text: String) {
        guard let session, screen == .test, state == .typing else { return }
        apply(session.keyChar(text: text), session)
    }

    func backspace() {
        guard let session, screen == .test, state == .typing else { return }
        apply(session.backspace(), session)
    }

    func deleteWord() {
        guard let session, screen == .test, state == .typing else { return }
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

    // MARK: - Keyboard layout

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
            on(NSApplication.willTerminateNotification) { model in
                model.keyboard?.deactivate()
                model.run?.stop(outcome: nil)
            },
        ]
    }

    private func updateKeyboard() {
        // `NSApp` is still nil while the first test is prepared during launch.
        if screen == .test && state == .typing && NSApp?.isActive == true {
            keyboard?.activate()
        } else {
            keyboard?.deactivate()
        }
    }

    private static func message(for error: Error) -> String {
        switch error {
        case FfiError.ReadFile(let path, let message):
            return "failed to read \(path): \(message)"
        case FfiError.EmptyFile(let path):
            return "\(path) is empty"
        case FfiError.NotAWordList:
            return "a word list needs more than one word"
        case FfiError.Settings(let message), FfiError.Profile(let message):
            return message
        default:
            return error.localizedDescription
        }
    }
}
