import Charts
import SwiftUI

struct ResultsView: View {
    let state: TypingModel.State
    let metrics: Metrics?
    /// When each key was pressed, in ms since the first one.
    let keystrokeTimes: [Double]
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
            if keystrokeTimes.count > 1 {
                KeystrokePlot(times: keystrokeTimes)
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

/// A tick for every keystroke along the test's time, so pauses and bursts show as gaps and
/// dense stretches.
struct KeystrokePlot: View {
    let times: [Double]

    var body: some View {
        Chart(times.indices, id: \.self) { index in
            RuleMark(x: .value("Time", times[index] / 1000))
                .lineStyle(StrokeStyle(lineWidth: 1))
                .foregroundStyle(.primary.opacity(0.6))
        }
        .chartXScale(domain: 0...max(times.last ?? 0, 1) / 1000)
        .chartXAxis {
            AxisMarks { value in
                AxisGridLine()
                AxisTick()
                AxisValueLabel {
                    if let seconds = value.as(Double.self) {
                        Text("\(seconds, format: .number.precision(.fractionLength(0)))s")
                    }
                }
            }
        }
        .chartYAxis(.hidden)
        .frame(maxWidth: 640)
        .frame(height: 56)
        .help("Every keystroke over the test's time")
    }
}
