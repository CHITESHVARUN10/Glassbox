import AppKit

/// Line-number gutter for a TextKit 2 `NSTextView`.
///
/// Draws one number per paragraph (TextKit 2 layout fragment), using a cached [`LineIndex`] to
/// map fragment offsets to line numbers in O(log n).
final class LineNumberRulerView: NSRulerView {
    var lineIndex = LineIndex() {
        didSet { updateThickness() }
    }
    var font: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .regular) {
        didSet { updateThickness(); needsDisplay = true }
    }
    var textColor: NSColor = .tertiaryLabelColor { didSet { needsDisplay = true } }
    var activeTextColor: NSColor = .secondaryLabelColor { didSet { needsDisplay = true } }
    var backgroundColor: NSColor = .clear { didSet { needsDisplay = true } }
    /// 0-based lines to flag (issues from the run panel), with their color.
    var lineMarks: [Int: NSColor] = [:] {
        didSet { if lineMarks != oldValue { needsDisplay = true } }
    }

    private weak var textView: NSTextView?

    init(textView: NSTextView, scrollView: NSScrollView) {
        self.textView = textView
        super.init(scrollView: scrollView, orientation: .verticalRuler)
        clientView = textView
        updateThickness()
    }

    @available(*, unavailable)
    required init(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    override var isFlipped: Bool { true }

    private func updateThickness() {
        let digits = max(3, String(lineIndex.lineCount).count)
        let sample = String(repeating: "8", count: digits) as NSString
        let width = sample.size(withAttributes: [.font: font]).width
        let thickness = ceil(width + 22)
        if abs(ruleThickness - thickness) > 0.5 {
            ruleThickness = thickness
        }
    }

    override func drawHashMarksAndLabels(in rect: NSRect) {
        backgroundColor.setFill()
        bounds.fill()

        guard let textView,
              let layoutManager = textView.textLayoutManager,
              let contentManager = layoutManager.textContentManager
        else { return }

        let visible = textView.visibleRect
        let documentStart = contentManager.documentRange.location
        let caretLine = lineIndex.line(containing: textView.selectedRange().location)
        let startLocation = layoutManager
            .textLayoutFragment(for: CGPoint(x: 0, y: visible.minY))?
            .rangeInElement.location ?? documentStart

        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .right
        let rightInset: CGFloat = 10

        layoutManager.enumerateTextLayoutFragments(from: startLocation, options: [.ensuresLayout]) { fragment in
            let frame = fragment.layoutFragmentFrame
            if frame.minY > visible.maxY { return false }

            let offset = contentManager.offset(from: documentStart, to: fragment.rangeInElement.location)
            let line = lineIndex.line(containing: offset)
            let isActive = line == caretLine

            // Align the number with the first line fragment's baseline.
            let firstLine = fragment.textLineFragments.first
            let lineHeight = firstLine?.typographicBounds.height ?? frame.height
            let yInText = frame.minY + textView.textContainerOrigin.y
            let y = convert(NSPoint(x: 0, y: yInText), from: textView).y
            let numberHeight = font.ascender - font.descender
            let drawRect = NSRect(
                x: 0,
                y: y + (lineHeight - numberHeight) / 2,
                width: ruleThickness - rightInset,
                height: numberHeight + 2
            )
            let marker = lineMarks[line]
            if let marker {
                marker.setFill()
                NSBezierPath(
                    roundedRect: NSRect(x: 2, y: y + 1, width: 3, height: max(4, lineHeight - 2)),
                    xRadius: 1.5, yRadius: 1.5
                ).fill()
            }
            ("\(line + 1)" as NSString).draw(in: drawRect, withAttributes: [
                .font: font,
                .foregroundColor: marker ?? (isActive ? activeTextColor : textColor),
                .paragraphStyle: paragraph,
            ])
            return true
        }
    }
}
