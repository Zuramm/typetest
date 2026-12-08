import AppKit
import Observation

/// The app's state around one `Session` from Rust. All typing rules live in Rust; this only
/// forwards keystrokes and keeps the latest `Display` for the view.
///
/// Tests come either from a file given on the command line, or from the practice library in
/// `config.toml`: a source, generator and drill picked on the start screen (usually through a
/// profile), whose scripts run between tests.
@Observable
final class TypingModel {
    enum Screen {
        /// The start screen: profiles, sources, generators, drills.
        case picker
        /// The scripts are preparing the next test.
        case loading
        case test
    }

    enum State {
        case typing
        case done
        case failed
        /// Ended early with Esc in a run; ⏎ offers the same test again.
        case canceled

        /// How the run records a test that ended in this state.
        var outcome: RunOutcome? {
            switch self {
            case .typing: nil
            case .done: .done
            case .failed: .failed
            case .canceled: .canceled
            }
        }
    }

    private(set) var screen = Screen.picker
    private(set) var error: String?
    /// The library in `config.toml`, for the start screen.
    private(set) var library = Library(sources: [], generators: [], drills: [], profiles: [])
    /// What the start screen will run. Picking a profile fills it in; the pieces and
    /// parameters can then be changed for this start (the profile's test options still apply).
    private(set) var profileId: String?
    private(set) var sourceId: String?
    private(set) var generatorId: String?
    private(set) var drillId: String?
    var args: [String: ParamValue] = [:]
    var drillArgs: [String: ParamValue] = [:]
    /// Shown on the start screen, e.g. that a run finished or failed.
    private(set) var notice: String?
    /// An error to show in a sheet, with its original message.
    var errorReport: ErrorReport?
    /// The running selection's name; `nil` for a test from a file.
    private(set) var runName: String?
    /// Minutes of typing after which a run ends; `nil` for no timer. Remembered between
    /// launches.
    var timerMinutes: Double? = UserDefaults.standard.object(forKey: "timerMinutes") as? Double {
        didSet { UserDefaults.standard.set(timerMinutes, forKey: "timerMinutes") }
    }

    /// Typing time of the run so far against its timer, `m:ss / m:ss`; `nil` without one.
    private(set) var timerText: String?
    /// Typing time of the run's earlier tests, in seconds.
    @ObservationIgnored private var typedBefore = 0.0
    /// The running run's timer in minutes.
    @ObservationIgnored private var runTimer: Double?

    /// Shown above the text for the whole test.
    private(set) var title: String?
    /// Language of the test text.
    private(set) var language: String?
    private(set) var display = Display(runs: [], cursorUtf16: 0)
    private(set) var state = State.typing
    private(set) var metrics: Metrics?

    /// Whether the pace caret glides through each character or jumps to it when it is due;
    /// read from `config.toml` as each test starts, so the settings window applies to the next.
    @ObservationIgnored private var smoothPaceCaret = true
    /// Speed of the pace caret for the current test; `nil` when it is off.
    private(set) var paceWpm: Double?
    /// When the test was shown, until its first keystroke: the pace dot beats from here.
    @ObservationIgnored private var waitingSince: Date?
    /// What the hit error bar measures against for the current test; `nil` when it is off.
    private(set) var hitReference: HitReference?
    /// Labels for the hit error bar's early and late edge.
    private(set) var hitEdgeLabels: HitEdgeLabels?
    /// The bar as the test ended: no ticks, the pointer at the whole test's average.
    @ObservationIgnored private var finalHitBar: HitBar?
    /// The whole test's timing for the heatmap that replaces the bar once the test is over.
    private(set) var hitSummary: HitSummary?
    /// When each key of the finished test was pressed, for the plot on the results.
    private(set) var keystrokePlot: KeystrokePlot?

    /// The test file from the command line; tests come from a profile when `nil`.
    private let arguments: LaunchArguments?
    /// `[display]` from `config.toml`, for tests from a file.
    private let fileSettings: AppSettings
    @ObservationIgnored private var run: ProfileRun?
    /// The run's next step, being prepared since the last test ended.
    @ObservationIgnored private var prepared: PreparedStep?
    @ObservationIgnored private var session: Session?
    /// Matches the keyboard layout to `language` while a test runs and the app is in front.
    @ObservationIgnored private var keyboard: KeyboardSwitch?
    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    init(arguments: Result<LaunchArguments?, LaunchError>) {
        do {
            fileSettings = try loadSettings()
        } catch {
            self.arguments = nil
            self.fileSettings = AppSettings(paceWpm: nil, hitReference: nil, smoothPaceCaret: true)
            self.error = Self.message(for: error)
            return
        }

        switch arguments {
        case .success(let arguments?):
            self.arguments = arguments
            restart()
        case .success(nil):
            self.arguments = nil
            refreshLibrary()
        case .failure(let error):
            self.arguments = nil
            self.error = error.message
        }
        observeApp()
    }

    // MARK: - Library

    /// Reads the library again, so edits to `config.toml` show up on the start screen. Keeps
    /// what is picked while it still exists.
    func refreshLibrary() {
        let profiles = library.profiles
        do {
            library = try Typetest.loadLibrary()
        } catch {
            self.error = Self.message(for: error)
            return
        }
        // The config may have been fixed since it last failed to load.
        self.error = nil
        if library.profiles != profiles {
            TypetestShortcuts.updateAppShortcutParameters()
        }
        if let sourceId, library.sources.contains(where: { $0.id == sourceId }),
           generators.contains(where: { $0.id == generatorId }) {
            return
        }
        let remembered = UserDefaults.standard.string(forKey: "profile")
        if let profile = library.profiles.first(where: { $0.id == remembered }) ?? library.profiles.first {
            selectProfile(profile)
        } else if sourceId == nil, let source = library.sources.first {
            selectSource(source.id)
        }
    }

    var source: SourceInfo? { library.sources.first { $0.id == sourceId } }
    var generator: GeneratorInfo? { library.generators.first { $0.id == generatorId } }
    var drill: DrillInfo? { library.drills.first { $0.id == drillId } }

    /// The generators that take the chosen source.
    var generators: [GeneratorInfo] {
        let ids = source?.generators ?? []
        return library.generators.filter { ids.contains($0.id) }
    }

    /// The drills that take the chosen generator.
    var drills: [DrillInfo] {
        let ids = generator?.drills ?? []
        return library.drills.filter { ids.contains($0.id) }
    }

    /// The generator's parameters the controls show: not those the drill sets itself.
    var generatorParams: [Param] {
        let driven = drill?.drives ?? []
        return (generator?.params ?? []).filter { !driven.contains($0.name) }
    }

    func selectProfile(_ profile: ProfileInfo) {
        profileId = profile.id
        UserDefaults.standard.set(profile.id, forKey: "profile")
        sourceId = profile.source
        generatorId = profile.generator
        drillId = profile.drill
        args = defaults(generator?.params).merging(profile.args) { $1 }
        drillArgs = defaults(drill?.params).merging(profile.drillArgs) { $1 }
    }

    /// No profile: only the pieces and parameters picked here, with the config's options.
    func clearProfile() {
        profileId = nil
        UserDefaults.standard.removeObject(forKey: "profile")
    }

    func selectSource(_ id: String) {
        sourceId = id
        if let generatorId, source?.generators.contains(generatorId) == true { return }
        selectGenerator(source?.generators.first)
    }

    func selectGenerator(_ id: String?) {
        guard id != generatorId else { return }
        generatorId = id
        args = defaults(generator?.params)
        if let drillId, generator?.drills.contains(drillId) == true { return }
        selectDrill(nil)
    }

    func selectDrill(_ id: String?) {
        guard id != drillId else { return }
        drillId = id
        drillArgs = defaults(drill?.params)
    }

    private func defaults(_ params: [Param]?) -> [String: ParamValue] {
        Dictionary(uniqueKeysWithValues: (params ?? []).map { ($0.name, $0.defaultValue) })
    }

    /// Starts a profile as it is in the config (Profiles menu, Dock menu, Shortcuts). A running
    /// run ends first, so a profile's saved state is written before it is read again.
    func startProfile(id: String) {
        guard arguments == nil, library.profiles.contains(where: { $0.id == id }) else { return }
        stopRun { [weak self] in
            guard let self, let profile = self.library.profiles.first(where: { $0.id == id }) else { return }
            self.selectProfile(profile)
            self.start()
        }
    }

    /// What the start screen would run; `nil` until a source and generator are picked.
    var selection: RunSelection? {
        guard let sourceId, let generatorId else { return nil }
        return RunSelection(
            profile: profileId,
            source: sourceId,
            generator: generatorId,
            drill: drillId,
            args: args,
            drillArgs: drillId == nil ? [:] : drillArgs
        )
    }

    // MARK: - Saved state

    /// What the selection's scripts keep with `typetest.state()`, as JSON; `nil` when there is
    /// none yet. It is saved by profile, or else by drill (or generator) and source.
    func savedState() -> String? {
        guard let selection else { return nil }
        do {
            return try Typetest.readState(selection: selection)
        } catch {
            errorReport = ErrorReport(title: "The saved state couldn't be read", message: Self.message(for: error))
            return nil
        }
    }

    /// Replaces the selection's saved state; the error's message if `json` isn't a JSON object
    /// or can't be written.
    func saveState(_ json: String) -> String? {
        guard let selection else { return nil }
        do {
            try Typetest.writeState(selection: selection, json: json)
            return nil
        } catch {
            return Self.message(for: error)
        }
    }

    /// Deletes the selection's saved state, so its scripts start afresh.
    func resetState() {
        guard let selection else { return }
        do {
            try Typetest.resetState(selection: selection)
        } catch {
            errorReport = ErrorReport(title: "The saved state couldn't be reset", message: Self.message(for: error))
        }
    }

    /// The running run's profile; `nil` on the start screen or without a profile.
    private(set) var runningProfileId: String?

    /// Runs what the start screen shows.
    func start() {
        guard let selection else { return }
        do {
            run = try ProfileRun(selection: selection, timer: timerMinutes)
        } catch {
            errorReport = ErrorReport(title: "The run couldn't start", message: Self.message(for: error))
            return
        }
        runName = run?.name()
        runningProfileId = profileId
        runTimer = timerMinutes
        notice = nil
        advance(nil)
    }

    /// Records how the test ended and lets the script prepare the next one. Scripts may run
    /// slow commands, so this happens off the main thread.
    private func advance(_ outcome: RunOutcome?) {
        guard run != nil else { return }
        endTest()
        screen = .loading
        prepareNext(outcome)
        prepared?.whenReady { [weak self] step in self?.show(step) }
    }

    /// Hands the finished test's result to the run and lets its scripts prepare the next test
    /// in the background, so a slow generator (a Wikipedia article) works while the results
    /// show. The drill gets the result it would get on ⏎ anyway.
    private func prepareNext(_ outcome: RunOutcome?) {
        guard let run else { return }
        let next = PreparedStep()
        prepared = next
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            // The scripts may run commands found through the shell's PATH.
            ShellPath.wait()
            let step = Result { try run.next(outcome: outcome) }
            DispatchQueue.main.async {
                guard let self, self.run === run, self.prepared === next else { return }
                next.finish(step)
            }
        }
    }

    private func show(_ step: Result<ProfileStep, Error>) {
        guard let run else { return }
        prepared = nil
        switch step {
        case .success(.test(let test)):
            begin(test)
        case .success(.finished):
            if run.timerReached(), let minutes = timerMinutes {
                backToPicker(notice: "\(Int(minutes)) minutes typed: the timer ended “\(run.name())”")
            } else if let message = run.finishedMessage() {
                backToPicker(notice: message)
            } else {
                backToPicker(notice: "“\(run.name())” finished")
            }
        case .failure(let error):
            errorReport = ErrorReport(title: "“\(run.name())” stopped with an error", message: Self.message(for: error))
            backToPicker(notice: "“\(run.name())” stopped with an error")
        }
    }

    private func begin(_ test: ProfileTest) {
        typedBefore = run?.typedSeconds() ?? 0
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
        prepared = nil
        session = nil
        runName = nil
        runningProfileId = nil
        runTimer = nil
        timerText = nil
        self.notice = notice
        screen = .picker
        refreshLibrary()
    }

    // MARK: - Keys around the test

    /// Return: the next test of a run, once this one is over.
    func next() {
        guard run != nil, screen == .test, state != .typing else { return }
        guard let prepared else {
            advance(state.outcome)
            return
        }
        if prepared.step == nil {
            endTest()
            screen = .loading
        }
        prepared.whenReady { [weak self] step in self?.show(step) }
    }

    /// Esc: in a run, the first ends the test being typed and shows its results, the next
    /// ends the run (recording the test as it ended); a test from a file quits the app.
    func escape() {
        guard run != nil else {
            NSApp.terminate(nil)
            return
        }
        if screen == .test, state == .typing, let session {
            finish(.canceled, session)
            return
        }
        stopRun()
    }

    /// Ends the run, recording the test as it ended, and calls `then` once its scripts have
    /// stopped.
    func stopRun(then: (() -> Void)? = nil) {
        guard let run else {
            then?()
            return
        }
        let outcome = screen == .test ? state.outcome : nil
        // Off the main thread: while the script prepares a test, stopping waits for it.
        DispatchQueue.global(qos: .userInitiated).async {
            run.stop(outcome: outcome)
            if let then { DispatchQueue.main.async(execute: then) }
        }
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
        smoothPaceCaret = (try? loadSettings())?.smoothPaceCaret ?? true
        waitingSince = Date()
        self.hitReference = hitReference
        hitEdgeLabels = hitReference.map { Typetest.hitEdgeLabels(reference: $0) }
        display = session.display()
        updateTimer(session)
        state = .typing
        metrics = nil
        finalHitBar = nil
        hitSummary = nil
        keystrokePlot = nil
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
        guard let session, let paceWpm, screen == .test, state == .typing,
              var pace = session.pace(wpm: paceWpm) else { return nil }
        if !smoothPaceCaret {
            // At the start of the character that is due, until the next one is.
            pace.fraction = 0
        }
        return pace
    }

    /// Before the first keystroke, with the pace caret on: how lit the dot beating the pace
    /// (one beat per character) is right now, from 1 at each beat fading to 0 by the next;
    /// `nil` hides it.
    func paceBeat() -> Double? {
        guard let waitingSince, let paceWpm, paceWpm > 0, screen == .test, state == .typing else { return nil }
        let beat = 60 / (paceWpm * 5)
        let phase = Date().timeIntervalSince(waitingSince).truncatingRemainder(dividingBy: beat) / beat
        return 1 - phase
    }

    /// `pressedAgo`: seconds since the key was pressed, from its event.
    func type(_ text: String, pressedAgo: TimeInterval) {
        guard let session, screen == .test, state == .typing else { return }
        apply(session.keyChar(text: text, pressedAgo: pressedAgo), session)
    }

    func backspace(pressedAgo: TimeInterval) {
        guard let session, screen == .test, state == .typing else { return }
        apply(session.backspace(pressedAgo: pressedAgo), session)
    }

    func deleteWord(pressedAgo: TimeInterval) {
        guard let session, screen == .test, state == .typing else { return }
        apply(session.deleteWord(pressedAgo: pressedAgo), session)
    }

    private func updateTimer(_ session: Session) {
        timerText = runTimer.map { "\(clock(seconds: typedBefore + session.typedSeconds())) / \(clock(seconds: $0 * 60))" }
    }

    private func apply(_ step: Step, _ session: Session) {
        if step != .unchanged {
            waitingSince = nil
            updateTimer(session)
        }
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
        keystrokePlot = session.keystrokePlot()
        finalHitBar = hitReference.map { reference in
            let bar = session.hitBar(reference: reference, windowMs: 0)
            return HitBar(ticks: [], drift: bar.average, average: bar.average, sweep: nil)
        }
        hitSummary = hitReference.map { session.hitSummary(reference: $0, samples: TypingNSView.heatmapSamples) }
        self.state = state
        updateKeyboard()
        if run != nil {
            prepareNext(state.outcome)
        }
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
            on(NSApplication.didBecomeActiveNotification) { model in
                model.updateKeyboard()
                if model.screen == .picker && model.arguments == nil { model.refreshLibrary() }
            },
            on(.configChanged) { model in
                if model.screen == .picker && model.arguments == nil { model.refreshLibrary() }
            },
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

/// A run's next step, prepared in the background: whoever waits for it is called once it is
/// there (right away if it already is).
private final class PreparedStep {
    private(set) var step: Result<ProfileStep, Error>?
    private var waiting: ((Result<ProfileStep, Error>) -> Void)?

    func finish(_ step: Result<ProfileStep, Error>) {
        self.step = step
        if let waiting {
            self.waiting = nil
            waiting(step)
        }
    }

    func whenReady(_ action: @escaping (Result<ProfileStep, Error>) -> Void) {
        if let step {
            action(step)
        } else {
            waiting = action
        }
    }
}
