import AppKit
import GlassboxCore
import SwiftUI

/// Native code editor: TextKit 2 `NSTextView` + line-number gutter + Rust-powered highlighting.
///
/// The text view owns the live buffer; edits flow out to `EditorDocument`. Use
/// `.id(document.id)` so each document gets a fresh view (and its own undo stack).
struct CodeEditorView: NSViewRepresentable {
    let document: EditorDocument
    let theme: Theme
    let font: NSFont
    let showsLineNumbers: Bool
    var wrapsLines = false
    /// Passed in (rather than read from `document`) so SwiftUI re-runs `updateNSView`.
    var revealRequest: RevealRequest?
    var contentRevision = 0
    /// 0-based lines to flag in the gutter (issues from the run panel).
    var issueLines: [Int: NSColor] = [:]

    func makeCoordinator() -> Coordinator {
        Coordinator(document: document)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let textView = CodeTextView(usingTextLayoutManager: true)
        configure(textView)

        let scrollView = NSScrollView()
        scrollView.drawsBackground = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.documentView = textView

        let ruler = LineNumberRulerView(textView: textView, scrollView: scrollView)
        scrollView.verticalRulerView = ruler
        scrollView.hasVerticalRuler = true
        scrollView.rulersVisible = showsLineNumbers

        let coordinator = context.coordinator
        coordinator.textView = textView
        coordinator.ruler = ruler
        textView.delegate = coordinator

        coordinator.apply(theme: theme, font: font)
        coordinator.setWrapsLines(wrapsLines)
        coordinator.loadDocumentText()
        ruler.lineMarks = issueLines
        if let revealRequest {
            DispatchQueue.main.async { coordinator.reveal(revealRequest) }
        }
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        scrollView.rulersVisible = showsLineNumbers
        let coordinator = context.coordinator
        coordinator.apply(theme: theme, font: font)
        coordinator.setWrapsLines(wrapsLines)
        coordinator.syncContent(revision: contentRevision)
        coordinator.ruler?.lineMarks = issueLines
        if let revealRequest {
            coordinator.reveal(revealRequest)
        }
    }

    static func dismantleNSView(_ scrollView: NSScrollView, coordinator: Coordinator) {
        coordinator.saveViewState(scrollView: scrollView)
        coordinator.cancelHighlighting()
    }

    private func configure(_ textView: CodeTextView) {
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        textView.isGrammarCheckingEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.drawsBackground = false
        textView.textContainerInset = NSSize(width: 6, height: 10)

        // No soft wrap: code scrolls horizontally.
        textView.isHorizontallyResizable = true
        textView.isVerticallyResizable = true
        textView.autoresizingMask = [.width, .height]
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.textContainer?.widthTracksTextView = false
        textView.textContainer?.containerSize = NSSize(
            width: CGFloat.greatestFiniteMagnitude,
            height: CGFloat.greatestFiniteMagnitude
        )
    }

    // MARK: - Coordinator

    final class Coordinator: NSObject, NSTextViewDelegate {
        let document: EditorDocument
        weak var textView: CodeTextView?
        weak var ruler: LineNumberRulerView?

        private var lineIndex = LineIndex()
        private var theme: Theme?
        private var font = NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        private var hasAppliedFont = false
        private var wrapsLines = false
        private var spans: [HighlightSpan] = []
        private var revision = 0
        private var highlightTask: Task<Void, Never>?
        private var contentRevision: Int
        private var lastRevealID: UUID?

        init(document: EditorDocument) {
            self.document = document
            contentRevision = document.contentRevision
        }

        // MARK: Lifecycle

        func loadDocumentText() {
            guard let textView else { return }
            textView.string = document.text
            lineIndex = LineIndex(document.text)
            ruler?.lineIndex = lineIndex
            applyBaseAttributes()

            let length = (document.text as NSString).length
            let selection = document.savedSelection
            if NSMaxRange(selection) <= length {
                textView.setSelectedRange(selection)
            }
            if document.savedScrollOrigin != .zero {
                DispatchQueue.main.async { [weak textView, origin = document.savedScrollOrigin] in
                    textView?.scroll(origin)
                }
            }
            updateCursor()
            scheduleHighlight(debounce: false)
        }

        /// Picks up a buffer replaced from disk, keeping the caret roughly where it was.
        func syncContent(revision newRevision: Int) {
            guard newRevision != contentRevision, let textView else { return }
            contentRevision = newRevision
            let selection = textView.selectedRange()
            let origin = textView.enclosingScrollView?.contentView.bounds.origin
            textView.string = document.text
            document.undoManager.removeAllActions()
            self.revision += 1
            lineIndex = LineIndex(document.text)
            ruler?.lineIndex = lineIndex
            applyBaseAttributes()
            let length = (document.text as NSString).length
            textView.setSelectedRange(NSRange(location: min(selection.location, length), length: 0))
            if let origin { textView.scroll(origin) }
            // Replacing the text drops rendering attributes; keep an agent's highlight.
            if let tinted = textView.tintedRange, NSMaxRange(tinted) > length {
                textView.tintedRange = nil
            }
            ruler?.needsDisplay = true
            updateCursor()
            scheduleHighlight(debounce: false)
        }

        /// Selects and scrolls to the requested lines, once per request.
        func reveal(_ request: RevealRequest) {
            guard request.id != lastRevealID, let textView else { return }
            lastRevealID = request.id
            let starts = lineIndex.starts
            let length = (textView.string as NSString).length
            let first = min(max(request.lines.lowerBound, 1), starts.count) - 1
            let last = min(max(request.lines.upperBound, request.lines.lowerBound), starts.count) - 1
            let start = starts[first]
            var end = last + 1 < starts.count ? starts[last + 1] : length
            if end > start, end <= length, (textView.string as NSString).character(at: end - 1) == 0x0A {
                end -= 1
            }
            let range = NSRange(location: start, length: max(0, end - start))
            if request.selects {
                tint(nil)
                textView.window?.makeFirstResponder(textView)
                textView.setSelectedRange(range)
            } else {
                tint(range)
            }
            textView.scrollRangeToVisible(range)
            textView.showFindIndicator(for: range)
            document.revealRequest = nil
        }

        /// Tint whole lines without selecting them (cleared by the next reveal).
        private func tint(_ range: NSRange?) {
            guard let textView else { return }
            if let theme { textView.tintColor = theme.selection.withAlphaComponent(0.3) }
            textView.tintedRange = range
        }

        func saveViewState(scrollView: NSScrollView) {
            if let textView {
                document.savedSelection = textView.selectedRange()
            }
            document.savedScrollOrigin = scrollView.contentView.bounds.origin
        }

        func cancelHighlighting() {
            highlightTask?.cancel()
        }

        // MARK: Appearance

        /// Soft wrap at the view's width, or one line per line with horizontal scrolling.
        func setWrapsLines(_ wraps: Bool) {
            guard wraps != wrapsLines || !hasAppliedWrap, let textView, let container = textView.textContainer,
                  let scrollView = textView.enclosingScrollView else { return }
            wrapsLines = wraps
            hasAppliedWrap = true
            if wraps {
                scrollView.hasHorizontalScroller = false
                textView.isHorizontallyResizable = false
                textView.setFrameSize(NSSize(width: scrollView.contentSize.width, height: textView.frame.height))
                container.containerSize = NSSize(width: scrollView.contentSize.width, height: .greatestFiniteMagnitude)
                container.widthTracksTextView = true
            } else {
                container.widthTracksTextView = false
                container.containerSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
                textView.isHorizontallyResizable = true
                scrollView.hasHorizontalScroller = true
            }
            textView.needsLayout = true
            textView.needsDisplay = true
        }

        private var hasAppliedWrap = false


        func apply(theme newTheme: Theme, font newFont: NSFont) {
            guard let textView else { return }
            let themeChanged = theme?.renderKey != newTheme.renderKey
            let fontChanged = !hasAppliedFont || font != newFont
            guard themeChanged || fontChanged else { return }
            theme = newTheme
            font = newFont
            hasAppliedFont = true
            let newSize = newFont.pointSize

            let paragraph = NSMutableParagraphStyle()
            let spaceWidth = (" " as NSString).size(withAttributes: [.font: font]).width
            paragraph.defaultTabInterval = spaceWidth * 4
            paragraph.tabStops = []
            paragraph.lineHeightMultiple = 1.15

            textView.font = font
            textView.defaultParagraphStyle = paragraph
            textView.typingAttributes = [
                .font: font,
                .foregroundColor: newTheme.text,
                .paragraphStyle: paragraph,
            ]
            textView.insertionPointColor = newTheme.caret
            textView.selectedTextAttributes = [.backgroundColor: newTheme.selection]
            textView.currentLineColor = newTheme.currentLine
            textView.enclosingScrollView?.backgroundColor = newTheme.editorBackground

            ruler?.font = .monospacedDigitSystemFont(ofSize: max(9, newSize - 2), weight: .regular)
            ruler?.textColor = newTheme.gutterText
            ruler?.activeTextColor = newTheme.gutterActiveText

            applyBaseAttributes()
            applyHighlights()
        }

        private func applyBaseAttributes() {
            guard let textView, let storage = textView.textStorage, let theme else { return }
            let full = NSRange(location: 0, length: storage.length)
            storage.beginEditing()
            storage.setAttributes([
                .font: font,
                .foregroundColor: theme.text,
                .paragraphStyle: textView.defaultParagraphStyle ?? .default,
            ], range: full)
            storage.endEditing()
        }

        // MARK: Highlighting

        private func scheduleHighlight(debounce: Bool) {
            highlightTask?.cancel()
            guard let language = document.language, let textView else {
                spans = []
                return
            }
            let source = textView.string
            let requestRevision = revision
            highlightTask = Task { [weak self] in
                if debounce {
                    try? await Task.sleep(for: .milliseconds(90))
                }
                guard !Task.isCancelled else { return }
                let result = (try? await CoreService.highlight(source, language: language)) ?? []
                guard !Task.isCancelled, let self, self.revision == requestRevision else { return }
                self.spans = result
                self.applyHighlights()
            }
        }

        /// Colors the text from `spans`, touching only the ranges whose color actually changes:
        /// re-coloring the whole document on every keystroke makes TextKit lay it all out again.
        private func applyHighlights() {
            guard let textView, let storage = textView.textStorage, let theme else { return }
            let length = storage.length
            var runs: [(range: NSRange, color: NSColor)] = []
            var cursor = 0
            for span in spans {
                let start = max(Int(span.start), cursor)
                let end = min(Int(span.end), length)
                guard start < end else { continue }
                if start > cursor {
                    runs.append((NSRange(location: cursor, length: start - cursor), theme.text))
                }
                runs.append((NSRange(location: start, length: end - start), theme.color(for: span.kind)))
                cursor = end
            }
            if cursor < length {
                runs.append((NSRange(location: cursor, length: length - cursor), theme.text))
            }
            storage.beginEditing()
            for run in runs {
                var current = NSRange()
                let color = storage.attribute(
                    .foregroundColor, at: run.range.location, longestEffectiveRange: &current, in: run.range
                ) as? NSColor
                if color == run.color, NSEqualRanges(current, run.range) { continue }
                storage.addAttribute(.foregroundColor, value: run.color, range: run.range)
            }
            storage.endEditing()
        }

        // MARK: NSTextViewDelegate

        func textDidChange(_ notification: Notification) {
            guard let textView else { return }
            revision += 1
            let text = textView.string
            document.updateText(text)
            lineIndex = LineIndex(text)
            ruler?.lineIndex = lineIndex
            ruler?.needsDisplay = true
            scheduleHighlight(debounce: true)
        }

        func textViewDidChangeSelection(_ notification: Notification) {
            updateCursor()
            ruler?.needsDisplay = true
        }

        func undoManager(for view: NSTextView) -> UndoManager? {
            document.undoManager
        }

        private func updateCursor() {
            guard let textView else { return }
            let selection = textView.selectedRange()
            let start = lineIndex.position(of: selection.location)
            var info = CursorInfo(line: start.line, column: start.column, selectedLength: selection.length)
            info.selection = selection
            if selection.length > 0 {
                // A selection ending right after a newline doesn't include the next line.
                let endOffset = max(selection.location, NSMaxRange(selection) - 1)
                info.selectedLines = start.line...lineIndex.position(of: endOffset).line
            }
            if document.cursor != info {
                document.cursor = info
            }
        }
    }
}
