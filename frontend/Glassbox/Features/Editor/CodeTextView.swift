import AppKit

/// `NSTextView` configured for code, with a current-line highlight.
final class CodeTextView: NSTextView {
    var currentLineColor: NSColor? {
        didSet { needsDisplay = true }
    }

    override func setSelectedRanges(
        _ ranges: [NSValue],
        affinity: NSSelectionAffinity,
        stillSelecting: Bool
    ) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        needsDisplay = true
    }

    override func drawBackground(in rect: NSRect) {
        super.drawBackground(in: rect)
        guard let color = currentLineColor,
              selectedRange().length == 0,
              let layoutManager = textLayoutManager,
              let contentManager = layoutManager.textContentManager
        else { return }

        let documentStart = contentManager.documentRange.location
        guard let caret = contentManager.location(documentStart, offsetBy: selectedRange().location),
              let fragment = layoutManager.textLayoutFragment(for: caret)
        else { return }

        var lineRect = fragment.layoutFragmentFrame
        lineRect.origin.x = 0
        lineRect.origin.y += textContainerOrigin.y
        lineRect.size.width = bounds.width
        guard lineRect.intersects(rect) else { return }
        color.setFill()
        lineRect.fill()
    }
}
