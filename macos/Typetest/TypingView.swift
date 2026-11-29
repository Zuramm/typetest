import AppKit
import SwiftUI

/// Hosts the AppKit typing view, which owns keyboard input and text drawing.
struct TypingView: NSViewRepresentable {
    let model: TypingModel

    func makeNSView(context: Context) -> TypingNSView {
        let view = TypingNSView()
        view.onInsert = { model.type($0) }
        view.onBackspace = { model.backspace() }
        view.onDeleteWord = { model.deleteWord() }
        view.pace = { model.pace() }
        view.showsHitBar = model.hitReference != nil
        view.hitEdgeLabels = model.hitEdgeLabels
        view.hitBar = { model.hitBar(window: TypingNSView.tickFade) }
        return view
    }

    func updateNSView(_ view: TypingNSView, context: Context) {
        view.hitSummary = model.hitSummary
        view.isAcceptingInput = model.state == .typing
        view.display = model.display
    }
}
