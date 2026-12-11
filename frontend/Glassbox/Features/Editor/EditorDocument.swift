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
    /// The selected UTF-16 range.
    var selection = NSRange(location: 0, length: 0)
}

/// Ask the editor to scroll to some lines: select them (a `path:line` link the user clicked) or
/// only tint them (an agent pointing at code, a diagram step playing), leaving the selection alone.
struct RevealRequest: Equatable {
    let id = UUID()
    /// 1-based, inclusive.
    let lines: ClosedRange<Int>
    var selects = true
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
    /// Markdown files can switch between source and a rendered preview.
    var showsPreview = false
    /// Pending scroll-to-lines request, consumed by the editor.
    var revealRequest: RevealRequest?
    /// Bumped when the buffer is replaced from disk (e.g. after an agent edited the file).
    private(set) var contentRevision = 0
    /// The file changed on disk while this buffer had unsaved edits: what's on disk now. The
    /// editor offers to reload it or keep the edits (saving then overwrites the disk version).
    private(set) var diskConflict: String?
    /// When set, the file can't be shown (binary, too large, …) and this explains why.
    let unavailableReason: String?

    @ObservationIgnored private var savedText: String
    /// Per-document undo history, so switching tabs doesn't mix undo stacks.
    @ObservationIgnored let undoManager = UndoManager()
    /// Restored when the editor view is recreated (e.g. switching tabs).
    @ObservationIgnored var savedSelection = NSRange(location: 0, length: 0)
    @ObservationIgnored var savedScrollOrigin: CGPoint = .zero

    var relativePath: String { id }

    var isMarkdown: Bool {
        ["md", "markdown", "mdown", "mkd"].contains((name as NSString).pathExtension.lowercased())
    }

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

    /// Replace the buffer with the file's new contents on disk (discarding unsaved edits).
    func reloadFromDisk(_ newText: String) {
        text = newText
        savedText = newText
        isDirty = false
        diskConflict = nil
        contentRevision += 1
    }

    func markSaved(_ savedText: String) {
        self.savedText = savedText
        isDirty = text != savedText
        diskConflict = nil
    }

    /// What's on disk now, for a document with unsaved edits.
    func noteDiskText(_ diskText: String) {
        let conflict = diskText == savedText || diskText == text ? nil : diskText
        if conflict != diskConflict { diskConflict = conflict }
    }

    /// Keep the unsaved edits; the next save replaces the disk version.
    func keepEditsOverDiskVersion() {
        if let diskConflict { savedText = diskConflict }
        isDirty = text != savedText
        diskConflict = nil
    }

    func reloadDiskVersion() {
        if let diskConflict { reloadFromDisk(diskConflict) }
    }
}
