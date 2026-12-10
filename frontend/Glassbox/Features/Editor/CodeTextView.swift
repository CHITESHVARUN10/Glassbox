import AppKit

/// `NSTextView` configured for code, with a current-line highlight and optional tinted lines
/// (code an agent or a diagram step is pointing at).
final class CodeTextView: NSTextView {
    var currentLineColor: NSColor? {
        didSet { needsDisplay = true }
    }

    /// UTF-16 range whose lines get a full-width tint band.
    var tintedRange: NSRange? {
        didSet { needsDisplay = true }
    }
    var tintColor: NSColor = .selectedTextBackgroundColor.withAlphaComponent(0.3) {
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
        drawTint(in: rect)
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

    private func drawTint(in rect: NSRect) {
        guard let range = tintedRange, range.length > 0,
              let layoutManager = textLayoutManager,
              let contentManager = layoutManager.textContentManager,
              let start = contentManager.location(contentManager.documentRange.location, offsetBy: range.location),
              let end = contentManager.location(start, offsetBy: range.length),
              let textRange = NSTextRange(location: start, end: end)
        else { return }
        var band: NSRect?
        layoutManager.enumerateTextLayoutFragments(from: start, options: [.ensuresLayout]) { fragment in
            guard fragment.rangeInElement.location.compare(end) == .orderedAscending else { return false }
            if fragment.rangeInElement.intersects(textRange) {
                let frame = fragment.layoutFragmentFrame
                band = band.map { $0.union(frame) } ?? frame
            }
            return true
        }
        guard var band else { return }
        band.origin.x = 0
        band.origin.y += textContainerOrigin.y
        band.size.width = bounds.width
        guard band.intersects(rect) else { return }
        tintColor.setFill()
        band.fill()
        // An accent bar at the leading edge marks the start of the band.
        tintColor.withAlphaComponent(min(1, tintColor.alphaComponent * 3)).setFill()
        NSRect(x: 0, y: band.minY, width: 3, height: band.height).fill()
    }
}
