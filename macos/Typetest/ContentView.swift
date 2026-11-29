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
            VStack(spacing: 24) {
                TypingView(model: model)
                if model.state != .typing {
                    ResultsView(state: model.state, metrics: model.metrics)
                }
            }
            .padding(32)
        }
    }
}
