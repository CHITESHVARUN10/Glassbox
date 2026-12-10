import Foundation
import GlassboxCore

/// Async facade over the Rust engine.
///
/// The engine's methods block (disk I/O, `git clone`), so every call here is `@concurrent` and
/// runs on the global executor, never the main actor. `GlassboxEngine` is thread-safe.
nonisolated final class CoreService: Sendable {
    private let engine: GlassboxEngine

    init(engine: GlassboxEngine) {
        self.engine = engine
    }

    /// An engine backed by an in-memory database, for previews and tests.
    static func inMemory() throws -> CoreService {
        CoreService(engine: try GlassboxEngine.inMemory())
    }

    // MARK: Projects

    @concurrent func recentProjects(limit: UInt32 = 30) async throws -> [ProjectRecord] {
        try engine.recentProjects(limit: limit)
    }

    @concurrent func openFolder(path: String) async throws -> ProjectRecord {
        try engine.openFolder(path: path)
    }

    @concurrent func cloneRepository(url: String, parentDir: String) async throws -> ProjectRecord {
        try engine.cloneRepository(url: url, parentDir: parentDir)
    }

    @concurrent func reopenProject(id: String) async throws -> ProjectRecord {
        try engine.reopenProject(projectId: id)
    }

    @concurrent func forgetProject(id: String) async throws {
        try engine.forgetProject(projectId: id)
    }

    // MARK: Files

    @concurrent func listDirectory(projectID: String, relativePath: String) async throws -> [DirEntry] {
        try engine.listDir(projectId: projectID, relativeDir: relativePath)
    }

    @concurrent func readFile(projectID: String, relativePath: String) async throws -> TextFile {
        try engine.readFile(projectId: projectID, relativePath: relativePath)
    }

    @concurrent func writeFile(projectID: String, relativePath: String, text: String) async throws {
        try engine.writeFile(projectId: projectID, relativePath: relativePath, text: text)
    }

    // MARK: Highlighting

    /// Stateless; spans are in UTF-16 offsets, directly usable as `NSRange`s.
    @concurrent static func highlight(_ source: String, language: SourceLanguage) async throws -> [HighlightSpan] {
        try GlassboxCore.highlight(source: source, language: language)
    }
}
