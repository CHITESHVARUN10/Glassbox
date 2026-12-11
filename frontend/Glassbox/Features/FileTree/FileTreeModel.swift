import GlassboxCore
import Observation

/// One node in the lazily-loaded project tree.
@Observable
final class FileNode: Identifiable {
    let entry: DirEntry
    /// `nil` until the directory has been listed.
    fileprivate(set) var children: [FileNode]?
    var isExpanded = false
    fileprivate(set) var loadError: String?

    var id: String { entry.relativePath }
    var name: String { entry.name }
    var isDirectory: Bool { entry.kind == .directory }

    init(entry: DirEntry) {
        self.entry = entry
    }
}

/// The project file tree. Directories are listed on demand when expanded.
@Observable
final class FileTreeModel {
    private let projectID: String
    private let core: CoreService

    private(set) var roots: [FileNode] = []
    private(set) var isLoading = false
    private(set) var errorMessage: String?

    init(projectID: String, core: CoreService) {
        self.projectID = projectID
        self.core = core
    }

    func loadRoot() async {
        isLoading = true
        defer { isLoading = false }
        do {
            let entries = try await core.listDirectory(projectID: projectID, relativePath: "")
            roots = merge(entries, into: roots)
            errorMessage = nil
        } catch {
            errorMessage = error.userMessage
        }
    }

    func setExpanded(_ node: FileNode, _ expanded: Bool) {
        node.isExpanded = expanded
        if expanded, node.children == nil {
            Task { await load(node) }
        }
    }

    func load(_ node: FileNode) async {
        do {
            let entries = try await core.listDirectory(projectID: projectID, relativePath: node.entry.relativePath)
            node.children = merge(entries, into: node.children ?? [])
            node.loadError = nil
        } catch {
            node.children = []
            node.loadError = error.userMessage
        }
    }

    /// Re-list the root and every expanded directory, keeping expansion state. Each level's
    /// folders are listed concurrently.
    func refresh() async {
        await loadRoot()
        var level = roots.filter { $0.isDirectory && $0.isExpanded }
        while !level.isEmpty {
            await withTaskGroup(of: Void.self) { group in
                for node in level {
                    group.addTask { await self.load(node) }
                }
            }
            level = level.flatMap { $0.children ?? [] }.filter { $0.isDirectory && $0.isExpanded }
        }
    }

    /// Reuse existing nodes (and so their expansion state) for entries that still exist.
    private func merge(_ entries: [DirEntry], into existing: [FileNode]) -> [FileNode] {
        let byID = Dictionary(existing.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return entries.map { entry in
            if let node = byID[entry.relativePath], node.entry.kind == entry.kind { return node }
            return FileNode(entry: entry)
        }
    }
}
