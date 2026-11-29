import AppKit

/// Draws the test text with the typed input over it and turns key events into keystrokes.
///
/// Keys go through `interpretKeyEvents`, so the system's key bindings and input methods apply:
/// dead keys and IME composition arrive as marked text and are committed via `insertText`, which
/// is the only thing forwarded as typed characters.
final class TypingNSView: NSView, NSTextInputClient {
    var onInsert: (String) -> Void = { _ in }
    var onBackspace: () -> Void = {}
    var onDeleteWord: () -> Void = {}
    /// Current pace caret position, polled every frame; `nil` hides it.
    var pace: () -> Pace? = { nil }
    /// Whether to reserve room for the hit error bar under the text.
    var showsHitBar = false {
        didSet { needsDisplay = true }
    }
    /// Current hit error bar, polled every frame; `nil` draws an empty track.
    var hitBar: () -> HitBar? = { nil }

    /// How long a tick takes to fade out.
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
            paceLink?.isPaused = !isAcceptingInput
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
    private var currentHitBar: HitBar?
    /// Drift pointer as drawn; eases toward the real drift each frame.
    private var shownDrift: Double?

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
            link.isPaused = !isAcceptingInput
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

        guard showsHitBar else { return }
        let bar = isAcceptingInput ? hitBar() : nil
        let drift = bar?.drift
        let easedDrift = drift.map { target in
            shownDrift.map { $0 + (target - $0) * 0.15 } ?? target
        }
        // Ticks fade continuously, so redraw while any is visible or the pointer moves.
        if bar != currentHitBar || !(bar?.ticks.isEmpty ?? true) || easedDrift != shownDrift {
            currentHitBar = bar
            shownDrift = easedDrift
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
            if isAcceptingInput { onDeleteWord() }
            return
        }
        interpretKeyEvents([event])
    }

    override func doCommand(by selector: Selector) {
        switch selector {
        case #selector(deleteBackward(_:)):
            if isAcceptingInput { onBackspace() }
        case #selector(deleteWordBackward(_:)):
            if isAcceptingInput { onDeleteWord() }
        case #selector(cancelOperation(_:)):
            NSApp.terminate(nil)
        case #selector(insertNewline(_:)), #selector(insertTab(_:)):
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
            onInsert(text)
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

        if showsHitBar {
            drawHitBar(in: hitBarRect)
        }
    }

    // MARK: - Hit error bar

    private static let hitBarGap: CGFloat = 28
    private static let hitBarHeight: CGFloat = 30
    private static let pointerHeight: CGFloat = 8

    /// Under the text block, centered, at most 420pt wide.
    private var hitBarRect: NSRect {
        let origin = textOrigin
        let textHeight = max(layoutManager.usedRect(for: textContainer).height, font.boundingRectForFont.height)
        let width = min(textWidth, 420)
        return NSRect(
            x: (bounds.width - width) / 2,
            y: origin.y + textHeight + Self.hitBarGap,
            width: width,
            height: Self.hitBarHeight
        )
    }

    private func drawHitBar(in rect: NSRect) {
        let track = NSRect(x: rect.minX, y: rect.minY + Self.pointerHeight + 2, width: rect.width, height: rect.height - Self.pointerHeight - 2)
        let half = track.width / 2
        let x = { (position: Double) in track.midX + CGFloat(position) * half }

        // Zones are shares of the reference interval; the track's edge is TRACK_SHARE.
        let zones: [(share: Double, color: NSColor)] = [
            (0.50, .systemOrange),
            (0.25, .systemGreen),
            (0.10, .systemBlue),
        ]
        for zone in zones {
            let width = CGFloat(zone.share / 0.50) * half
            zone.color.withAlphaComponent(0.28).setFill()
            NSRect(x: track.midX - width, y: track.minY, width: width * 2, height: track.height).fill()
        }

        NSColor.white.setFill()
        NSRect(x: track.midX - 1, y: track.minY - 2, width: 2, height: track.height + 4).fill()

        for tick in currentHitBar?.ticks ?? [] {
            let alpha = max(0, 1 - tick.ageMs / (Self.tickFade * 1000))
            color(for: tick.zone).withAlphaComponent(CGFloat(alpha)).setFill()
            NSRect(x: x(tick.position) - 1.5, y: track.minY, width: 3, height: track.height).fill()
        }

        if let drift = shownDrift {
            let tip = NSPoint(x: x(drift), y: track.minY - 2)
            let pointer = NSBezierPath()
            pointer.move(to: tip)
            pointer.line(to: NSPoint(x: tip.x - 5, y: tip.y - Self.pointerHeight))
            pointer.line(to: NSPoint(x: tip.x + 5, y: tip.y - Self.pointerHeight))
            pointer.close()
            NSColor.labelColor.setFill()
            pointer.fill()
        }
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
            height += Self.hitBarGap + Self.hitBarHeight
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
