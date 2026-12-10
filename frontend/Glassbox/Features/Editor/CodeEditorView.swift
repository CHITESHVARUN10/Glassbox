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
    let fontSize: Double
    let showsLineNumbers: Bool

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

        coordinator.apply(theme: theme, fontSize: fontSize)
        coordinator.loadDocumentText()
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        scrollView.rulersVisible = showsLineNumbers
        context.coordinator.apply(theme: theme, fontSize: fontSize)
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
        private var fontSize: Double = 0
        private var font = NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        private var spans: [HighlightSpan] = []
        private var revision = 0
        private var highlightTask: Task<Void, Never>?

        init(document: EditorDocument) {
            self.document = document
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

        func apply(theme newTheme: Theme, fontSize newSize: Double) {
            guard let textView else { return }
            let themeChanged = theme?.id != newTheme.id
            let fontChanged = fontSize != newSize
            guard themeChanged || fontChanged else { return }
            theme = newTheme
            fontSize = newSize
            font = .monospacedSystemFont(ofSize: newSize, weight: .regular)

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

        private func applyHighlights() {
            guard let textView, let storage = textView.textStorage, let theme else { return }
            let length = storage.length
            storage.beginEditing()
            storage.addAttribute(.foregroundColor, value: theme.text, range: NSRange(location: 0, length: length))
            for span in spans {
                let start = Int(span.start)
                let end = min(Int(span.end), length)
                guard start < end else { continue }
                storage.addAttribute(
                    .foregroundColor,
                    value: theme.color(for: span.kind),
                    range: NSRange(location: start, length: end - start)
                )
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
