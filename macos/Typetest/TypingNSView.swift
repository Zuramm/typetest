import AppKit

/// Draws the test text with the typed input over it and turns key events into keystrokes.
///
/// Keys go through `interpretKeyEvents`, so the system's key bindings and input methods apply:
/// dead keys and IME composition arrive as marked text and are committed via `insertText`, which
/// is the only thing forwarded as typed characters.
final class TypingNSView: NSView, NSTextInputClient {
    /// Each gets how many seconds ago its key was pressed.
    var onInsert: (String, TimeInterval) -> Void = { _, _ in }
    var onBackspace: (TimeInterval) -> Void = { _ in }
    var onDeleteWord: (TimeInterval) -> Void = { _ in }
    var onReturn: () -> Void = {}
    var onEscape: () -> Void = {}
    /// Current pace caret position, polled every frame; `nil` hides it.
    var pace: () -> Pace? = { nil }
    /// Before the first keystroke, how lit the pace dot is (0...1), polled every frame; `nil` hides it.
    var paceBeat: () -> Double? = { nil }
    /// Whether to reserve room for the hit error bar under the text.
    var showsHitBar = false {
        didSet {
            paceLink?.isPaused = !isAcceptingInput && !showsHitBar
            needsDisplay = true
        }
    }
    /// Current hit error bar, polled every frame; `nil` draws an empty track.
    var hitBar: () -> HitBar? = { nil }
    var hitEdgeLabels: HitEdgeLabels? {
        didSet { needsDisplay = true }
    }
    /// The finished test's timing; while set, a heatmap replaces the live bar.
    var hitSummary: HitSummary? {
        didSet {
            guard hitSummary != oldValue else { return }
            needsDisplay = true
        }
    }

    /// Density samples across the heatmap: one per 2pt at its widest.
    static let heatmapSamples: UInt32 = 210

    /// How long a tick is drawn; it fades exponentially to about 5% by then.
    static let tickFade: TimeInterval = 2

    var display = Display(runs: [], cursorUtf16: 0) {
        didSet {
            guard display != oldValue else { return }
            rebuildText()
        }
    }

    var isAcceptingInput = true {
        didSet {
            guard isAcceptingInput != oldValue else { return }
            if !isAcceptingInput {
                markedText = ""
                inputContext?.discardMarkedText()
                rebuildText()
            }
            paceLink?.isPaused = !isAcceptingInput && !showsHitBar
            needsDisplay = true
        }
    }

    private static let maxColumns: CGFloat = 80
    private let font = NSFont.monospacedSystemFont(ofSize: 22, weight: .regular)
    private let textStorage = NSTextStorage()
    private let layoutManager = NSLayoutManager()
    private let textContainer = NSTextContainer()
    private var markedText = ""
    private var paceLink: CADisplayLink?
    private var currentPace: Pace?
    private var currentPaceBeat: Double?
    private var currentHitBar: HitBar?
    /// Drift pointer as drawn; eases toward the real drift each frame.
    private var shownDrift: Double?
    /// The drift's value, shown over the pointer.
    private var driftLabel: String?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        textContainer.lineFragmentPadding = 0
        layoutManager.addTextContainer(textContainer)
        textStorage.addLayoutManager(layoutManager)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.makeFirstResponder(self)

        paceLink?.invalidate()
        paceLink = nil
        if window != nil {
            // Fires once per screen refresh, so the pace caret glides instead of stepping.
            let link = displayLink(target: self, selector: #selector(paceTick))
            link.isPaused = !isAcceptingInput && !showsHitBar
            link.add(to: .main, forMode: .common)
            paceLink = link
        }
    }

    @objc private func paceTick(_ link: CADisplayLink) {
        let pace = isAcceptingInput ? pace() : nil
        if pace != currentPace {
            currentPace = pace
            needsDisplay = true
        }
        let beat = isAcceptingInput ? paceBeat() : nil
        if beat != currentPaceBeat {
            currentPaceBeat = beat
            needsDisplay = true
        }

        guard showsHitBar else { return }
        let bar = hitBar()
        let drift = bar?.drift?.position
        let easedDrift = drift.map { target in
            shownDrift.map { $0 + (target - $0) * 0.15 } ?? target
        }
        // Ticks fade continuously, so redraw while any is visible or the pointer moves.
        if bar != currentHitBar || !(bar?.ticks.isEmpty ?? true) || easedDrift != shownDrift {
            currentHitBar = bar
            shownDrift = easedDrift
            driftLabel = bar?.drift?.label
            needsDisplay = true
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        textContainer.size = NSSize(width: textWidth, height: .greatestFiniteMagnitude)
        needsDisplay = true
    }

    // MARK: - Keyboard

    override func keyDown(with event: NSEvent) {
        // Ctrl-W, as in the terminal frontends; it has no standard AppKit binding to delete a word.
        if event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .control,
           event.charactersIgnoringModifiers == "w" {
            if isAcceptingInput { onDeleteWord(pressedAgo) }
            return
        }
        interpretKeyEvents([event])
    }

    /// How long ago the key being handled was pressed, from the time the system stamped on its
    /// event. Keys are handled in step with the display, so the time they are handled at would
    /// make every gap between keys a whole number of frames.
    private var pressedAgo: TimeInterval {
        guard let event = NSApp.currentEvent, event.type == .keyDown else { return 0 }
        return max(0, ProcessInfo.processInfo.systemUptime - event.timestamp)
    }

    override func doCommand(by selector: Selector) {
        switch selector {
        case #selector(deleteBackward(_:)):
            if isAcceptingInput { onBackspace(pressedAgo) }
        case #selector(deleteWordBackward(_:)):
            if isAcceptingInput { onDeleteWord(pressedAgo) }
        case #selector(cancelOperation(_:)):
            onEscape()
        case #selector(insertNewline(_:)):
            onReturn()
        case #selector(insertTab(_:)):
            // Not part of any test text; ignore instead of beeping.
            break
        default:
            break
        }
    }

    // MARK: - NSTextInputClient

    func insertText(_ string: Any, replacementRange: NSRange) {
        let text = Self.plainString(string)
        markedText = ""
        if isAcceptingInput, !text.isEmpty {
            onInsert(text, pressedAgo)
        }
        rebuildText()
    }

    func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        guard isAcceptingInput else { return }
        markedText = Self.plainString(string)
        rebuildText()
    }

    func unmarkText() {
        markedText = ""
        rebuildText()
    }

    func selectedRange() -> NSRange {
        NSRange(location: cursorIndex, length: 0)
    }

    func markedRange() -> NSRange {
        markedText.isEmpty
            ? NSRange(location: NSNotFound, length: 0)
            : NSRange(location: Int(display.cursorUtf16), length: markedText.utf16.count)
    }

    func hasMarkedText() -> Bool {
        !markedText.isEmpty
    }

    func attributedSubstring(forProposedRange range: NSRange, actualRange: NSRangePointer?) -> NSAttributedString? {
        nil
    }

    func validAttributesForMarkedText() -> [NSAttributedString.Key] {
        []
    }

    /// Where input methods place their candidate window: at the caret, in screen coordinates.
    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer?) -> NSRect {
        guard let window else { return .zero }
        let rect = convert(caretRect(at: cursorIndex), to: nil)
        return window.convertToScreen(rect)
    }

    func characterIndex(for point: NSPoint) -> Int {
        NSNotFound
    }

    // MARK: - Drawing

    override func draw(_ dirtyRect: NSRect) {
        let glyphs = layoutManager.glyphRange(for: textContainer)
        let origin = textOrigin
        layoutManager.drawBackground(forGlyphRange: glyphs, at: origin)
        layoutManager.drawGlyphs(forGlyphRange: glyphs, at: origin)

        if isAcceptingInput, let pace = currentPace {
            var index = Int(pace.cursorUtf16)
            if index >= Int(display.cursorUtf16) {
                index += markedText.utf16.count
            }
            var rect = caretRect(at: index)
            rect.origin.x += CGFloat(pace.fraction) * characterWidth
            NSColor.secondaryLabelColor.setFill()
            rect.fill()
        }

        if isAcceptingInput {
            NSColor.controlAccentColor.setFill()
            caretRect(at: cursorIndex).fill()
        }

        // Left of the text, in the margin, so it moves nothing.
        if isAcceptingInput, let beat = currentPaceBeat, beat > 0 {
            let caret = caretRect(at: cursorIndex)
            let size: CGFloat = 6
            let dot = NSRect(x: caret.minX - 10 - size / 2, y: caret.midY - size / 2, width: size, height: size)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current?.cgContext.setAlpha(CGFloat(beat))
            NSColor.secondaryLabelColor.setFill()
            NSBezierPath(ovalIn: dot).fill()
            NSGraphicsContext.restoreGraphicsState()
        }

        if showsHitBar {
            if let summary = hitSummary {
                drawHeatmap(summary, in: hitBarRect)
            } else {
                drawHitBar(in: hitBarRect)
            }
        }
    }

    // MARK: - Hit error bar

    private static let hitBarGap: CGFloat = 28
    private static let valueHeight: CGFloat = 14
    private static let pointerHeight: CGFloat = 8
    private static let tickHeight: CGFloat = 18
    private static let bandHeight: CGFloat = 6
    private static let labelHeight: CGFloat = 14
    private static let hitBarHeight = valueHeight + pointerHeight + 2 + tickHeight + 4 + labelHeight
    private static let heatHeight: CGFloat = 30
    private static let hitTickHeight: CGFloat = 6
    private static let bracketHeight: CGFloat = 14
    private static let heatmapHeight =
        valueHeight + pointerHeight + 2 + heatHeight + 3 + hitTickHeight + 4 + bracketHeight + labelHeight
    private static let labelFont = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .regular)

    /// The live bar while typing, the taller heatmap once the test is over.
    private var barHeight: CGFloat {
        hitSummary == nil ? Self.hitBarHeight : Self.heatmapHeight
    }

    /// Under the text block, centered, at most 420pt wide.
    private var hitBarRect: NSRect {
        let origin = textOrigin
        let textHeight = max(layoutManager.usedRect(for: textContainer).height, font.boundingRectForFont.height)
        let width = min(textWidth, 420)
        return NSRect(
            x: (bounds.width - width) / 2,
            y: origin.y + textHeight + Self.hitBarGap,
            width: width,
            height: barHeight
        )
    }

    private func drawHitBar(in rect: NSRect) {
        // Ticks, marks and the center line share this strip; the zone bands are a thinner pill
        // through its middle.
        let strip = NSRect(
            x: rect.minX,
            y: rect.minY + Self.valueHeight + Self.pointerHeight + 2,
            width: rect.width,
            height: Self.tickHeight
        )
        let half = strip.width / 2
        let x = { (position: Double) in strip.midX + CGFloat(position) * half }
        let ends = hitZoneEnds()

        // Widest first, so each narrower zone is a pill on top of the wider one. The track is
        // logarithmic, from double speed to half speed; `end` is in track units.
        let zones: [(end: Double, zone: HitZone)] = [
            (1, .offBeat), (ends.acceptable, .acceptable), (ends.perfect, .perfect),
        ]
        for (end, zone) in zones {
            let width = CGFloat(end) * half * 2
            let band = NSRect(x: strip.midX - width / 2, y: strip.midY - Self.bandHeight / 2, width: width, height: Self.bandHeight)
            color(for: zone).blended(withFraction: 0.55, of: .windowBackgroundColor)?.setFill()
            NSBezierPath(roundedRect: band, xRadius: Self.bandHeight / 2, yRadius: Self.bandHeight / 2).fill()
        }

        // Small unlabelled marks under the bands, where each zone ends.
        NSColor.secondaryLabelColor.setFill()
        let markY = strip.midY + Self.bandHeight / 2 + 2
        for end in [ends.perfect, ends.acceptable, 1] {
            for side in [-1.0, 1.0] {
                let markX = min(max(x(side * end), strip.minX + 0.5), strip.maxX - 0.5)
                NSRect(x: markX - 0.5, y: markY, width: 1, height: 4).fill()
            }
        }

        NSColor.white.setFill()
        NSRect(x: strip.midX - 1, y: strip.minY - 2, width: 2, height: strip.height + 4).fill()

        for tick in currentHitBar?.ticks ?? [] {
            // Exponential: bright right after the keystroke, a faint trace by `tickFade`.
            let alpha = exp(-3 * tick.ageMs / (Self.tickFade * 1000))
            let bright = color(for: tick.zone).blended(withFraction: 0.35, of: .white) ?? color(for: tick.zone)
            bright.withAlphaComponent(CGFloat(alpha)).setFill()
            let tickRect = NSRect(x: x(tick.position) - 0.75, y: strip.minY, width: 1.5, height: strip.height)
            NSBezierPath(roundedRect: tickRect, xRadius: 0.75, yRadius: 0.75).fill()
        }

        // Where a key pressed now would land: the next keystroke leaves its tick here and the
        // cursor starts over from the early edge.
        if let sweep = currentHitBar?.sweep {
            NSColor.labelColor.withAlphaComponent(0.85).setFill()
            let cursor = NSRect(x: x(sweep) - 1.5, y: strip.minY - 3, width: 3, height: strip.height + 6)
            NSBezierPath(roundedRect: cursor, xRadius: 1.5, yRadius: 1.5).fill()
        }

        drawPointer(over: strip, in: rect)
        drawEdgeLabels(under: strip, at: strip.maxY + 4)
    }

    /// The drift pointer just above `strip`, with its value over it.
    private func drawPointer(over strip: NSRect, in rect: NSRect) {
        guard let drift = shownDrift else { return }
        let tip = NSPoint(x: strip.midX + CGFloat(drift) * strip.width / 2, y: strip.minY - 2)
        let pointer = NSBezierPath()
        pointer.move(to: tip)
        pointer.line(to: NSPoint(x: tip.x - 5, y: tip.y - Self.pointerHeight))
        pointer.line(to: NSPoint(x: tip.x + 5, y: tip.y - Self.pointerHeight))
        pointer.close()
        NSColor.labelColor.setFill()
        pointer.fill()

        if let label = driftLabel {
            drawValue(label, centeredAt: tip.x, top: rect.minY, within: rect)
        }
    }

    private func drawEdgeLabels(under strip: NSRect, at y: CGFloat) {
        drawLabel("0ms", at: NSPoint(x: strip.midX, y: y), alignment: .center)
        if let labels = hitEdgeLabels {
            drawLabel(labels.early, at: NSPoint(x: strip.minX, y: y), alignment: .left)
            drawLabel(labels.late, at: NSPoint(x: strip.maxX, y: y), alignment: .right)
        }
    }

    // MARK: - End-of-test heatmap

    /// Replaces the live bar once the test is over: the kernel density of all hits as a colored
    /// pill, a tick under it per hit, a bracket for one standard deviation around the mean, and
    /// the pointer at the average above it.
    private func drawHeatmap(_ summary: HitSummary, in rect: NSRect) {
        let heat = NSRect(
            x: rect.minX,
            y: rect.minY + Self.valueHeight + Self.pointerHeight + 2,
            width: rect.width,
            height: Self.heatHeight
        )
        let x = { (position: Double) in heat.midX + CGFloat(position) * heat.width / 2 }

        NSGraphicsContext.saveGraphicsState()
        let pill = NSBezierPath(roundedRect: heat, xRadius: 6, yRadius: 6)
        pill.addClip()
        heatColor(0).setFill()
        heat.fill()
        let count = summary.density.count
        for (i, value) in summary.density.enumerated() {
            // Each sample covers the span halfway to its neighbours.
            let center = count > 1 ? Double(i) / Double(count - 1) * 2 - 1 : 0
            let half = count > 1 ? 1 / Double(count - 1) : 1
            let left = x(center - half), right = x(center + half)
            heatColor(value).setFill()
            NSRect(x: left, y: heat.minY, width: right - left + 0.5, height: heat.height).fill()
        }
        NSGraphicsContext.restoreGraphicsState()

        NSColor.white.withAlphaComponent(0.8).setFill()
        NSRect(x: heat.midX - 0.5, y: heat.minY, width: 1, height: heat.height).fill()

        let ticksY = heat.maxY + 3
        NSColor.labelColor.withAlphaComponent(0.55).setFill()
        for position in summary.positions {
            NSRect(x: x(position) - 0.5, y: ticksY, width: 1, height: Self.hitTickHeight).fill()
        }

        let bracketY = ticksY + Self.hitTickHeight + 4
        if let spread = summary.spread {
            drawBracket(
                from: x(spread.meanPosition - spread.stdPosition),
                to: x(spread.meanPosition + spread.stdPosition),
                y: bracketY,
                label: spread.label,
                within: rect
            )
        }

        drawPointer(over: heat, in: rect)
        drawEdgeLabels(under: heat, at: bracketY + Self.bracketHeight)
    }

    /// `├──┤` from `from` to `to` (clamped to the bar), its label beside it where there is room.
    private func drawBracket(from: CGFloat, to: CGFloat, y: CGFloat, label: String, within rect: NSRect) {
        let left = max(from, rect.minX), right = min(to, rect.maxX)
        let mid = y + 4
        NSColor.labelColor.setFill()
        NSRect(x: left, y: mid - 0.5, width: max(right - left, 1), height: 1).fill()
        NSRect(x: left, y: y, width: 1, height: 8).fill()
        NSRect(x: right - 1, y: y, width: 1, height: 8).fill()

        let attributes: [NSAttributedString.Key: Any] = [
            .font: Self.labelFont,
            .foregroundColor: NSColor.secondaryLabelColor,
        ]
        let size = (label as NSString).size(withAttributes: attributes)
        let labelX = right + 6 + size.width <= rect.maxX ? right + 6 : left - 6 - size.width
        (label as NSString).draw(at: NSPoint(x: max(labelX, rect.minX), y: mid - size.height / 2), withAttributes: attributes)
    }

    /// Density 0 (background) through blue to yellow at the busiest point.
    private func heatColor(_ value: Double) -> NSColor {
        let background = NSColor.windowBackgroundColor.blended(withFraction: 0.12, of: .labelColor) ?? .windowBackgroundColor
        let t = CGFloat(min(max(value, 0), 1))
        if t < 0.5 {
            return background.blended(withFraction: t * 2, of: .systemBlue) ?? .systemBlue
        }
        return NSColor.systemBlue.blended(withFraction: (t - 0.5) * 2, of: .systemYellow) ?? .systemYellow
    }

    /// The drift's value over the pointer, kept inside the bar at its edges.
    private func drawValue(_ text: String, centeredAt x: CGFloat, top: CGFloat, within rect: NSRect) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: Self.labelFont,
            .foregroundColor: NSColor.labelColor,
        ]
        let size = (text as NSString).size(withAttributes: attributes)
        let left = min(max(x - size.width / 2, rect.minX), rect.maxX - size.width)
        (text as NSString).draw(at: NSPoint(x: left, y: top), withAttributes: attributes)
    }

    private func drawLabel(_ text: String, at point: NSPoint, alignment: NSTextAlignment) {
        let attributes: [NSAttributedString.Key: Any] = [
            .font: Self.labelFont,
            .foregroundColor: NSColor.secondaryLabelColor,
        ]
        let size = (text as NSString).size(withAttributes: attributes)
        let x: CGFloat
        switch alignment {
        case .center: x = point.x - size.width / 2
        case .right: x = point.x - size.width
        default: x = point.x
        }
        (text as NSString).draw(at: NSPoint(x: x, y: point.y), withAttributes: attributes)
    }

    private func color(for zone: HitZone) -> NSColor {
        switch zone {
        case .perfect: return .systemBlue
        case .acceptable: return .systemGreen
        case .offBeat: return .systemOrange
        }
    }

    private var characterWidth: CGFloat {
        ("M" as NSString).size(withAttributes: [.font: font]).width
    }

    private var textWidth: CGFloat {
        max(1, min(bounds.width, characterWidth * Self.maxColumns))
    }

    /// Text block centered in the view.
    private var textOrigin: NSPoint {
        layoutManager.ensureLayout(for: textContainer)
        let used = layoutManager.usedRect(for: textContainer)
        var height = max(used.height, font.boundingRectForFont.height)
        if showsHitBar {
            height += Self.hitBarGap + barHeight
        }
        return NSPoint(
            x: ((bounds.width - textWidth) / 2).rounded(),
            y: max(0, ((bounds.height - height) / 2).rounded())
        )
    }

    /// Typing caret position: after the typed text and any marked text.
    private var cursorIndex: Int {
        Int(display.cursorUtf16) + markedText.utf16.count
    }

    /// A 2pt caret in front of the character at UTF-16 `index`, or after the last one.
    private func caretRect(at index: Int) -> NSRect {
        let origin = textOrigin
        let length = textStorage.length
        let lineHeight = layoutManager.defaultLineHeight(for: font)
        guard length > 0 else {
            return NSRect(x: origin.x, y: origin.y, width: 2, height: lineHeight)
        }

        let index = min(index, length)
        let x: CGFloat
        let line: NSRect
        if index < length {
            let glyph = layoutManager.glyphIndexForCharacter(at: index)
            line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            x = line.minX + layoutManager.location(forGlyphAt: glyph).x
        } else {
            let glyph = layoutManager.glyphIndexForCharacter(at: length - 1)
            line = layoutManager.lineFragmentRect(forGlyphAt: glyph, effectiveRange: nil)
            x = layoutManager.boundingRect(forGlyphRange: NSRange(location: glyph, length: 1), in: textContainer).maxX
        }
        return NSRect(x: origin.x + x - 1, y: origin.y + line.minY, width: 2, height: line.height)
    }

    private func rebuildText() {
        let text = NSMutableAttributedString()
        for run in display.runs {
            text.append(NSAttributedString(string: run.text, attributes: attributes(for: run.kind)))
        }
        if !markedText.isEmpty {
            let marked = NSAttributedString(string: markedText, attributes: [
                .font: font,
                .foregroundColor: NSColor.labelColor,
                .underlineStyle: NSUnderlineStyle.single.rawValue,
            ])
            text.insert(marked, at: min(Int(display.cursorUtf16), text.length))
        }
        textStorage.setAttributedString(text)
        needsDisplay = true
    }

    private func attributes(for kind: Kind) -> [NSAttributedString.Key: Any] {
        switch kind {
        case .correct:
            return [.font: font, .foregroundColor: NSColor.labelColor]
        case .incorrect, .additional:
            return [
                .font: font,
                .foregroundColor: NSColor.systemRed,
                .underlineStyle: NSUnderlineStyle.single.rawValue,
            ]
        case .missed:
            return [.font: font, .foregroundColor: NSColor.tertiaryLabelColor]
        }
    }

    private static func plainString(_ string: Any) -> String {
        switch string {
        case let attributed as NSAttributedString:
            return attributed.string
        case let plain as String:
            return plain
        default:
            return ""
        }
    }
}
