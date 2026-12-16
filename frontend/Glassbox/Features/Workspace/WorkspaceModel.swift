import AppKit
import Foundation
import GlassboxCore
import Observation

/// State for one open project: file tree, open tabs and panels.
@Observable
final class WorkspaceModel {
    let project: ProjectRecord
    let fileTree: FileTreeModel
    let assistant: AssistantModel
    let run: RunModel
    private let core: CoreService

    private(set) var documents: [EditorDocument] = []
    var activeDocumentID: String?
    var showsAssistant = true
    /// The diagram open in the explain canvas above the editor.
    var diagram: DiagramPresentation? {
        didSet {
            if diagram != nil { changes = nil }
            if diagram?.id != oldValue?.id {
                diagramShowsCode = false
                tracedAnchors = [:]
            }
        }
    }
    /// Where the open diagram's code references are now (see `traceDiagramAnchors`).
    private(set) var tracedAnchors: [CodeAnchor: TracedAnchor] = [:]
    /// Bumped whenever files may have changed on disk (watcher, agent turn, revert).
    private(set) var diskRevision = 0
    /// Show the editor under the diagram (by default the diagram gets the whole area).
    var diagramShowsCode = false
    /// A turn's changes open for review above the editor (replaces the canvas).
    var changes: ChangeReview? {
        didSet { if changes != nil { diagram = nil } }
    }
    var showsRunPanel = false
    /// The reader (an article or PDF) takes the editor's place.
    var showsReader = false
    /// A clip from the reader waiting for the user's question.
    var pendingClip: ReaderClip?
    /// The reader, created the first time it's opened.
    @ObservationIgnored private(set) lazy var reader: ReaderModel = {
        let reader = ReaderModel()
        reader.onClip = { [weak self] clip in self?.pendingClip = clip }
        return reader
    }()
    /// What an agent said about the code it highlighted, shown briefly over the editor.
    var codeNote: CodeNote?
    /// Document waiting for a save / discard decision before closing.
    var documentPendingClose: EditorDocument?
    var errorMessage: String?
    @ObservationIgnored private var watcher: ProjectWatcher?
    @ObservationIgnored private var isSyncing = false
    @ObservationIgnored private var syncAgain = false

    init(project: ProjectRecord, core: CoreService, agents: AgentCenter) {
        self.project = project
        self.core = core
        fileTree = FileTreeModel(projectID: project.id, core: core)
        assistant = AssistantModel(projectID: project.id, center: agents, core: core)
        run = RunModel(projectID: project.id, core: core, center: agents)
        agents.setWorkspaceHandler(projectID: project.id) { [weak self] signal in
            self?.handle(signal)
        }
        // Files changed outside the editor (an agent, a terminal, git): refresh the tree and
        // open files.
        watcher = ProjectWatcher(root: project.rootPath) { [weak self] _ in
            Task { await self?.syncWithDisk() }
        }
    }

    var activeDocument: EditorDocument? {
        documents.first { $0.id == activeDocumentID }
    }

    var hasUnsavedChanges: Bool {
        documents.contains(where: \.isDirty)
    }

    // MARK: Opening & closing

    // MARK: Reading

    /// Show the reader, opening `address` (a link or a PDF path) if given.
    func openReader(_ address: String? = nil) {
        showsReader = true
        if let address { reader.open(address) }
    }

    /// Ask the assistant about a clip from the reader.
    func ask(_ question: String, about clip: ReaderClip) async {
        showsAssistant = true
        if await assistant.send(text: question, selection: nil, clip: clip) {
            if pendingClip?.id == clip.id { pendingClip = nil }
        }
    }

    func openFile(at relativePath: String) async {
        // Opening another file goes back to the code (re-selecting the active one, as the
        // file tree does after any switch, doesn't).
        if activeDocumentID != relativePath { showsReader = false }
        if documents.contains(where: { $0.id == relativePath }) {
            activeDocumentID = relativePath
            return
        }
        let document: EditorDocument
        do {
            document = EditorDocument(file: try await core.readFile(projectID: project.id, relativePath: relativePath))
        } catch let error as GlassboxError {
            switch error {
            case .BinaryFile, .FileTooLarge:
                document = EditorDocument(relativePath: relativePath, unavailableReason: error.userMessage)
            default:
                errorMessage = error.userMessage
                return
            }
        } catch {
            errorMessage = error.userMessage
            return
        }
        // Another open may have raced us while reading.
        if !documents.contains(where: { $0.id == relativePath }) {
            documents.append(document)
        }
        activeDocumentID = relativePath
    }

    func requestClose(_ document: EditorDocument) {
        if document.isDirty {
            documentPendingClose = document
        } else {
            close(document)
        }
    }

    func close(_ document: EditorDocument) {
        guard let index = documents.firstIndex(where: { $0.id == document.id }) else { return }
        documents.remove(at: index)
        if activeDocumentID == document.id {
            let next = documents.indices.contains(index) ? index : documents.index(before: index)
            activeDocumentID = documents.indices.contains(next) ? documents[next].id : nil
        }
    }

    // MARK: Saving

    @discardableResult
    func save(_ document: EditorDocument) async -> Bool {
        guard document.isDirty, document.unavailableReason == nil else { return true }
        let text = document.text
        do {
            try await core.writeFile(projectID: project.id, relativePath: document.relativePath, text: text)
            document.markSaved(text)
            return true
        } catch {
            errorMessage = "Couldn't save \(document.name): \(error.userMessage)"
            return false
        }
    }

    func saveActiveDocument() {
        guard let document = activeDocument else { return }
        Task { await save(document) }
    }

    func saveAllDocuments() {
        Task { await saveAll() }
    }

    /// Returns `true` if everything saved.
    func saveAll() async -> Bool {
        var ok = true
        for document in documents where document.isDirty {
            ok = await save(document) && ok
        }
        return ok
    }

    // MARK: Agents

    /// The active editor selection, sent along with a question.
    func selectionContext() -> SelectionContext? {
        guard let document = activeDocument, document.unavailableReason == nil,
              let lines = document.cursor.selectedLines else { return nil }
        let text = document.text as NSString
        let range = document.cursor.selection
        guard range.length > 0, NSMaxRange(range) <= text.length else { return nil }
        var selected = text.substring(with: range)
        let limit = 20_000
        if selected.utf16.count > limit {
            selected = String(selected.prefix(limit)) + "\n…"
        }
        return SelectionContext(
            path: document.relativePath,
            startLine: UInt32(lines.lowerBound),
            endLine: UInt32(lines.upperBound),
            text: selected
        )
    }

    /// Tell the agents' Glassbox MCP tools what the user is looking at.
    func publishEditorContext() {
        core.setEditorContext(projectID: project.id, context: EditorContext(
            activePath: activeDocument?.relativePath,
            openPaths: documents.map(\.id),
            selection: selectionContext()
        ))
    }

    /// Opens a file and scrolls to the lines: selecting them (links the user clicks) or only
    /// tinting them (`selects: false`, for agents pointing at code and diagram steps).
    func reveal(path: String, lines: ClosedRange<Int>?, selects: Bool = true) async {
        var relative = path
        let root = project.rootPath.hasSuffix("/") ? project.rootPath : project.rootPath + "/"
        if relative.hasPrefix(root) { relative.removeFirst(root.count) }
        if relative.hasPrefix("./") { relative.removeFirst(2) }
        // Directory links (e.g. `#anchor` links in a preview resolve to the folder) do nothing.
        var isDirectory: ObjCBool = false
        let absolute = (root as NSString).appendingPathComponent(relative)
        guard FileManager.default.fileExists(atPath: absolute, isDirectory: &isDirectory) else {
            errorMessage = "\(path) isn't a file in this project."
            return
        }
        guard !isDirectory.boolValue else { return }
        await openFile(at: relative)
        guard let lines, let document = documents.first(where: { $0.id == relative }) else { return }
        document.revealRequest = RevealRequest(lines: lines, selects: selects)
    }

    /// Up to 16 lines of a file around `lines`, from the open tab if there is one.
    func snippet(path: String, lines: ClosedRange<Int>?, revision: String? = nil) async -> [(number: Int, text: String)]? {
        var relative = path
        let root = project.rootPath.hasSuffix("/") ? project.rootPath : project.rootPath + "/"
        if relative.hasPrefix(root) { relative.removeFirst(root.count) }
        if relative.hasPrefix("./") { relative.removeFirst(2) }
        let text: String
        if let revision {
            // An earlier version (a compare diagram's "before" side).
            guard let old = try? await core.fileAtCommit(projectID: project.id, commit: revision, path: relative) else {
                return nil
            }
            text = old
        } else if let document = documents.first(where: { $0.id == relative }) {
            text = document.text
        } else if let file = try? await core.readFile(projectID: project.id, relativePath: relative) {
            text = file.text
        } else {
            return nil
        }
        let all = text.split(separator: "\n", omittingEmptySubsequences: false)
        let range = lines ?? 1...min(all.count, 12)
        let start = max(1, range.lowerBound)
        let end = min(all.count, range.upperBound, start + 15)
        guard start <= end else { return nil }
        return (start...end).map { ($0, String(all[$0 - 1]).replacingOccurrences(of: "\t", with: "    ")) }
    }

    // MARK: Following code that moved

    /// The open diagram's code reference as it is now: lines shifted or edited since the
    /// diagram was drawn are followed to where they went.
    func currentAnchor(_ anchor: CodeAnchor) -> CodeAnchor {
        tracedAnchors[anchor]?.anchor ?? anchor
    }

    func drift(of anchor: CodeAnchor) -> TracedAnchor? {
        tracedAnchors[anchor].flatMap { $0.drift == .unchanged ? nil : $0 }
    }

    /// Follow the open diagram's line references through edits made since it was drawn (by
    /// the agent in later turns, or by hand), using the snapshot taken when its turn ended.
    func traceDiagramAnchors() async {
        guard let diagram, let origin = diagram.origin, !diagram.layout.isCompare else { return }
        let anchors = Array(Set(diagram.layout.allAnchors.filter { !$0.isHistorical && $0.startLine != nil }))
        guard !anchors.isEmpty else { return }
        let ranges = anchors.map {
            LineRange(path: $0.path, startLine: $0.startLine ?? 1, endLine: max($0.endLine ?? $0.startLine ?? 1, $0.startLine ?? 1))
        }
        guard let traced = try? await core.traceLines(threadID: origin.threadID, sinceMs: origin.createdAt, ranges: ranges),
              traced.count == anchors.count, self.diagram?.id == diagram.id
        else { return }
        var result: [CodeAnchor: TracedAnchor] = [:]
        for (anchor, range) in zip(anchors, traced) {
            let moved = CodeAnchor(path: anchor.path, startLine: range.startLine, endLine: range.endLine, revision: nil)
            result[anchor] = TracedAnchor(anchor: moved, original: anchor, drift: range.drift)
        }
        if result != tracedAnchors { tracedAnchors = result }
    }

    /// The run panel's issues in one file: 0-based line → color of the most severe.
    func issueLines(for path: String) -> [Int: NSColor] {
        var worst: [Int: IssueSeverity] = [:]
        for issue in run.issues where issue.path == path {
            let line = Int(issue.line) - 1
            if worst[line].map({ issue.severity.rank < $0.rank }) ?? true { worst[line] = issue.severity }
        }
        return worst.mapValues(\.nsColor)
    }

    // MARK: Agent requests

    private func handle(_ signal: WorkspaceSignal) {
        switch signal {
        case .highlight(let path, let lines, let note):
            Task {
                await reveal(path: path, lines: lines, selects: false)
                let label = note.flatMap { $0.isEmpty ? nil : $0 }
                codeNote = CodeNote(path: path, lines: lines, text: label)
            }
        case .showDiagram(let source, let autoplay, let threadID):
            if case .ready(let layout) = DiagramCache.outcome(for: source) {
                diagram = DiagramPresentation(
                    layout: layout,
                    source: source,
                    autoplay: autoplay,
                    origin: DiagramOrigin(threadID: threadID, createdAt: Int64(Date.now.timeIntervalSince1970 * 1000))
                )
            }
        }
    }

    // MARK: Checkpoints

    func review(threadID: String, itemID: String, path: String?) {
        changes = ChangeReview(threadID: threadID, itemID: itemID, selectedPath: path)
    }

    func checkpointDiff(threadID: String, itemID: String, path: String?) async throws -> String {
        try await core.checkpointDiff(threadID: threadID, itemID: itemID, path: path)
    }

    /// Put files a turn changed back (all, or `paths`), then reload them in the editor.
    func revert(threadID: String, itemID: String, paths: [String]?) async {
        do {
            _ = try await core.revertCheckpoint(threadID: threadID, itemID: itemID, paths: paths)
        } catch {
            errorMessage = "Couldn't revert: \(error.userMessage)"
        }
        await syncWithDisk()
    }

    /// After an agent turn or a change on disk: refresh the tree and reload open files that
    /// changed. Files with unsaved edits keep them; their editor offers the disk version.
    /// Overlapping calls coalesce into one more pass.
    func syncWithDisk() async {
        if isSyncing {
            syncAgain = true
            return
        }
        isSyncing = true
        defer { isSyncing = false }
        repeat {
            syncAgain = false
            await syncOnce()
        } while syncAgain
    }

    private func syncOnce() async {
        diskRevision += 1
        await fileTree.refresh()
        for document in documents where document.isDirty && document.unavailableReason == nil {
            if let file = try? await core.readFile(projectID: project.id, relativePath: document.relativePath) {
                document.noteDiskText(file.text)
            }
        }
        for document in documents where !document.isDirty && document.unavailableReason == nil {
            let file: TextFile
            do {
                file = try await core.readFile(projectID: project.id, relativePath: document.relativePath)
            } catch let error as GlassboxError {
                // Deleted on disk (e.g. a reverted new file): close its clean tab.
                if case .NotFound = error, !document.isDirty { close(document) }
                continue
            } catch {
                continue
            }
            guard !document.isDirty, file.text != document.text else { continue }
            document.reloadFromDisk(file.text)
        }
    }
}

/// A short note an agent attached to highlighted code.
struct CodeNote: Equatable, Identifiable {
    let id = UUID()
    let path: String
    let lines: ClosedRange<Int>
    let text: String?
}
