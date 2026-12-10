import Foundation
import GlassboxCore
import Observation

/// Caret / selection info for the status bar and, later, selection-aware questions.
struct CursorInfo: Equatable {
    /// 1-based.
    var line = 1
    /// 1-based, in UTF-16 units (what AppKit reports).
    var column = 1
    var selectedLength = 0
    /// 1-based inclusive line span of the selection, when something is selected.
    var selectedLines: ClosedRange<Int>?
}

/// An open file in the editor.
@Observable
final class EditorDocument: Identifiable {
    /// Project-relative path.
    let id: String
    let name: String
    let language: SourceLanguage?

    /// Current buffer contents. Updated by the editor on every edit. Views should not read
    /// this in `body` (it changes on every keystroke).
    private(set) var text: String
    private(set) var isDirty = false
    var cursor = CursorInfo()
    /// When set, the file can't be shown (binary, too large, …) and this explains why.
    let unavailableReason: String?

    @ObservationIgnored private var savedText: String
    /// Per-document undo history, so switching tabs doesn't mix undo stacks.
    @ObservationIgnored let undoManager = UndoManager()
    /// Restored when the editor view is recreated (e.g. switching tabs).
    @ObservationIgnored var savedSelection = NSRange(location: 0, length: 0)
    @ObservationIgnored var savedScrollOrigin: CGPoint = .zero

    var relativePath: String { id }

    init(file: TextFile) {
        id = file.relativePath
        name = (file.relativePath as NSString).lastPathComponent
        language = file.language
        text = file.text
        savedText = file.text
        unavailableReason = nil
    }

    init(relativePath: String, unavailableReason: String) {
        id = relativePath
        name = (relativePath as NSString).lastPathComponent
        language = nil
        text = ""
        savedText = ""
        self.unavailableReason = unavailableReason
    }

    func updateText(_ newText: String) {
        text = newText
        let dirty = newText != savedText
        if dirty != isDirty { isDirty = dirty }
    }

    func markSaved(_ savedText: String) {
        self.savedText = savedText
        isDirty = text != savedText
    }
}
