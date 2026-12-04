import Charts
import SwiftUI

struct ResultsView: View {
    let state: TypingModel.State
    let metrics: Metrics?
    /// When each key was pressed.
    let keystrokePlot: KeystrokePlot?
    /// In a profile, Return moves on and Esc stops it; otherwise ⌘R restarts and Esc quits.
    let inProfile: Bool

    var body: some View {
        VStack(spacing: 12) {
            if state == .failed {
                Text("Test failed")
                    .font(.headline)
                    .foregroundStyle(.red)
            } else if state == .canceled {
                Text("Test ended early")
                    .font(.headline)
                    .foregroundStyle(.secondary)
            }
            if let metrics {
                HStack(spacing: 40) {
                    stat("wpm", String(format: "%.2f", metrics.wpm))
                    stat("accuracy", String(format: "%.2f%%", metrics.accuracy * 100))
                    stat("consistency", String(format: "%.2f%%", metrics.consistency))
                }
            }
            if let keystrokePlot, keystrokePlot.keys.count > 1 {
                KeystrokeChart(plot: keystrokePlot)
            }
            Text(inProfile ? (state == .canceled ? "⏎ try again · esc stop" : "⏎ next test · esc stop") : "⌘R restart · esc quit")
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

/// A tick for every keystroke along the test's time, so bursts show as dense stretches and
/// hesitations as gaps. Ticks are colored like the letters they typed, deletions are gray with
/// a dot on top, and pauses over 2 s shrink to a narrow hatched band.
struct KeystrokeChart: View {
    let plot: KeystrokePlot

    var body: some View {
        Chart {
            ForEach(plot.keys.indices, id: \.self) { index in
                let key = plot.keys[index]
                RuleMark(x: .value("Time", key.atMs / 1000))
                    .lineStyle(StrokeStyle(lineWidth: 1))
                    .foregroundStyle(Self.color(for: key.kind))
                if key.kind == nil {
                    PointMark(x: .value("Time", key.atMs / 1000), y: .value("Top", 1))
                        .symbol(.circle)
                        .symbolSize(12)
                        .foregroundStyle(Self.color(for: nil))
                }
            }
        }
        .chartXScale(domain: 0...max(plot.keys.last?.atMs ?? 0, 1) / 1000)
        .chartYScale(domain: 0...1.1)
        .chartBackground { proxy in
            GeometryReader { geometry in
                if let plotFrame = proxy.plotFrame {
                    let frame = geometry[plotFrame]
                    ForEach(plot.pauses.indices, id: \.self) { index in
                        let pause = plot.pauses[index]
                        if let start = proxy.position(forX: pause.startMs / 1000),
                           let end = proxy.position(forX: pause.endMs / 1000)
                        {
                            Hatch()
                                .frame(width: end - start, height: frame.height)
                                .offset(x: frame.minX + start, y: frame.minY)
                                .help("Paused \(pause.lengthMs / 1000, format: .number.precision(.fractionLength(1))) s")
                        }
                    }
                }
            }
        }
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
        .help("Every keystroke over the test's time, without pauses over 2 s")
    }

    /// The colors the typed letters get; a deletion types no letter.
    private static func color(for kind: Kind?) -> Color {
        switch kind {
        case .correct: Color(nsColor: .labelColor).opacity(0.6)
        case .incorrect, .additional: Color(nsColor: .systemRed)
        case .missed, nil: Color(nsColor: .tertiaryLabelColor)
        }
    }
}

/// Diagonal lines filling a pause's band.
private struct Hatch: View {
    var body: some View {
        Canvas { context, size in
            var lines = Path()
            let spacing: CGFloat = 4
            var x = -size.height
            while x < size.width {
                lines.move(to: CGPoint(x: x, y: size.height))
                lines.addLine(to: CGPoint(x: x + size.height, y: 0))
                x += spacing
            }
            context.clip(to: Path(CGRect(origin: .zero, size: size)))
            context.stroke(lines, with: .color(.secondary.opacity(0.5)), lineWidth: 1)
        }
    }
}
