import AppKit
import SwiftUI

/// Hosts the AppKit typing view, which owns keyboard input and text drawing.
struct TypingView: NSViewRepresentable {
    let model: TypingModel

    func makeNSView(context: Context) -> TypingNSView {
        let view = TypingNSView()
        view.onInsert = { model.type($0, pressedAgo: $1) }
        view.onBackspace = { model.backspace(pressedAgo: $0) }
        view.onDeleteWord = { model.deleteWord(pressedAgo: $0) }
        view.onReturn = { model.next() }
        view.onEscape = { model.escape() }
        view.pace = { model.pace() }
        view.paceBeat = { model.paceBeat() }
        view.hitBar = { model.hitBar(window: TypingNSView.tickFade) }
        return view
    }

    func updateNSView(_ view: TypingNSView, context: Context) {
        // Per test: a profile can turn the bar on or off and change its reference.
        view.showsHitBar = model.hitReference != nil
        view.hitEdgeLabels = model.hitEdgeLabels
        view.hitSummary = model.hitSummary
        view.isAcceptingInput = model.state == .typing
        view.display = model.display
    }
}
