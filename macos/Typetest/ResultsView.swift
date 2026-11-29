import SwiftUI

struct ResultsView: View {
    let state: TypingModel.State
    let metrics: Metrics?
    /// In a profile, Return moves on and Esc stops it; otherwise ⌘R restarts and Esc quits.
    let inProfile: Bool

    var body: some View {
        VStack(spacing: 12) {
            if state == .failed {
                Text("Test failed")
                    .font(.headline)
                    .foregroundStyle(.red)
            }
            if let metrics {
                HStack(spacing: 40) {
                    stat("wpm", String(format: "%.2f", metrics.wpm))
                    stat("accuracy", String(format: "%.2f%%", metrics.accuracy * 100))
                    stat("consistency", String(format: "%.2f%%", metrics.consistency))
                }
            }
            Text(inProfile ? "⏎ next test · esc stop" : "⌘R restart · esc quit")
                .font(.caption)
                .foregroundStyle(.tertiary)
        }
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(spacing: 4) {
            Text(value)
                .font(.system(.title, design: .monospaced))
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}
