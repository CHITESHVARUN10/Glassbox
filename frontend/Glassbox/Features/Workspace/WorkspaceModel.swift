import GlassboxCore
import Observation

/// State for one open project: file tree, open tabs and panels.
@Observable
final class WorkspaceModel {
    let project: ProjectRecord
    let fileTree: FileTreeModel
    private let core: CoreService

    private(set) var documents: [EditorDocument] = []
    var activeDocumentID: String?
    var showsAssistant = true
    /// Document waiting for a save / discard decision before closing.
    var documentPendingClose: EditorDocument?
    var errorMessage: String?

    init(project: ProjectRecord, core: CoreService) {
        self.project = project
        self.core = core
        fileTree = FileTreeModel(projectID: project.id, core: core)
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
}
