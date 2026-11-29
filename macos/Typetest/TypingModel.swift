import Foundation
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
    @ObservationIgnored private var session: Session?

    init(arguments: Result<LaunchArguments, LaunchError>) {
        switch arguments {
        case .success(let arguments):
            self.arguments = arguments
            restart()
        case .failure(let error):
            self.arguments = nil
            self.error = error.message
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
            error = nil
        } catch {
            session = nil
            self.error = Self.message(for: error)
        }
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
        self.state = state
    }

    private static func message(for error: Error) -> String {
        switch error {
        case FfiError.ReadFile(let path, let message):
            return "failed to read \(path): \(message)"
        case FfiError.EmptyFile(let path):
            return "\(path) is empty"
        case FfiError.NotAWordList:
            return "a word list needs more than one word"
        default:
            return error.localizedDescription
        }
    }
}
