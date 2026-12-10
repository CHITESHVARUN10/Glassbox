import Foundation
import GlassboxCore
import Observation

/// State for one open project: file tree, open tabs and panels.
@Observable
final class WorkspaceModel {
    let project: ProjectRecord
    let fileTree: FileTreeModel
    let assistant: AssistantModel
    private let core: CoreService

    private(set) var documents: [EditorDocument] = []
    var activeDocumentID: String?
    var showsAssistant = true
    /// The diagram open in the explain canvas above the editor.
    var diagram: DiagramPresentation?
    /// Document waiting for a save / discard decision before closing.
    var documentPendingClose: EditorDocument?
    var errorMessage: String?

    init(project: ProjectRecord, core: CoreService, agents: AgentCenter) {
        self.project = project
        self.core = core
        fileTree = FileTreeModel(projectID: project.id, core: core)
        assistant = AssistantModel(projectID: project.id, center: agents, core: core)
    }

    var activeDocument: EditorDocument? {
        documents.first { $0.id == activeDocumentID }
    }

    var hasUnsavedChanges: Bool {
        documents.contains(where: \.isDirty)
    }

    // MARK: Opening & closing

    func openFile(at relativePath: String) async {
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

    /// Opens a file mentioned by an agent and highlights the lines.
    func reveal(path: String, lines: ClosedRange<Int>?) async {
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
        document.revealRequest = RevealRequest(lines: lines)
    }

    /// After an agent turn: refresh the tree and reload open files the agent changed on disk.
    /// Files with unsaved edits are left alone.
    func syncWithDisk() async {
        await fileTree.refresh()
        for document in documents where !document.isDirty && document.unavailableReason == nil {
            guard let file = try? await core.readFile(projectID: project.id, relativePath: document.relativePath),
                  !document.isDirty, file.text != document.text else { continue }
            document.reloadFromDisk(file.text)
        }
    }
}
