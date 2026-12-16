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

    @concurrent func outputIssues(projectID: String, output: String) async throws -> [OutputIssue] {
        try engine.outputIssues(projectId: projectID, output: output)
    }

    @concurrent func traceLines(threadID: String, sinceMs: Int64, ranges: [LineRange]) async throws -> [TracedRange]? {
        try engine.traceLines(threadId: threadID, sinceMs: sinceMs, ranges: ranges)
    }

    @concurrent func writeFile(projectID: String, relativePath: String, text: String) async throws {
        try engine.writeFile(projectId: projectID, relativePath: relativePath, text: text)
    }

    // MARK: Agents

    /// Events stream through `listener` on a background thread, in order.
    func setAgentListener(_ listener: AgentEventListener) {
        engine.setAgentListener(listener: listener)
    }

    /// Stop all agent processes (app quit).
    func shutdownAgents() {
        engine.shutdownAgents()
    }

    @concurrent func agentProviders() async -> [ProviderStatus] {
        engine.agentProviders()
    }

    @concurrent func agentThreads(projectID: String) async throws -> [AgentThread] {
        try engine.agentThreads(projectId: projectID)
    }

    @concurrent func createAgentThread(
        projectID: String, provider: AgentProvider, level: PermissionLevel, model: String?, effort: String?
    ) async throws -> AgentThread {
        try engine.createAgentThread(projectId: projectID, provider: provider, permissionLevel: level, model: model, effort: effort)
    }

    @concurrent func agentModels(provider: AgentProvider, refresh: Bool = false) async throws -> [ModelInfo] {
        try engine.agentModels(provider: provider, refresh: refresh)
    }

    @concurrent func setAgentModel(threadID: String, model: String?, effort: String?) async throws {
        try engine.setAgentModel(threadId: threadID, model: model, effort: effort)
    }

    @concurrent func agentItems(threadID: String) async throws -> [TranscriptItem] {
        try engine.agentThreadItems(threadId: threadID)
    }

    @concurrent func sendAgentMessage(threadID: String, text: String, selection: SelectionContext?, clip: ReadingClip? = nil) async throws {
        try engine.sendAgentMessage(threadId: threadID, text: text, selection: selection, clip: clip)
    }

    @concurrent func externalSessions(projectID: String) async throws -> [ExternalSession] {
        try engine.externalAgentSessions(projectId: projectID)
    }

    @concurrent func importSession(projectID: String, session: ExternalSession, level: PermissionLevel) async throws -> AgentThread {
        try engine.importAgentSession(projectId: projectID, session: session, permissionLevel: level)
    }

    @concurrent func compareCommits(threadID: String, from: String, to: String?, focus: String?) async throws {
        try engine.compareCommits(threadId: threadID, from: from, to: to, focus: focus)
    }

    @concurrent func interruptAgent(threadID: String) async {
        engine.interruptAgent(threadId: threadID)
    }

    @concurrent func compactAgentThread(threadID: String) async throws {
        try engine.compactAgentThread(threadId: threadID)
    }

    @concurrent func respondToPermission(requestID: String, decision: PermissionDecision) async {
        engine.respondToPermission(requestId: requestID, decision: decision)
    }

    @concurrent func setAgentPermissionLevel(threadID: String, level: PermissionLevel) async throws {
        try engine.setAgentPermissionLevel(threadId: threadID, level: level)
    }

    @concurrent func renameAgentThread(threadID: String, title: String) async throws {
        try engine.renameAgentThread(threadId: threadID, title: title)
    }

    @concurrent func deleteAgentThread(threadID: String) async throws {
        try engine.deleteAgentThread(threadId: threadID)
    }

    // MARK: Editor context, command rules

    /// What the user is looking at (read by the agents' Glassbox MCP tools). Cheap.
    func setEditorContext(projectID: String, context: EditorContext) {
        engine.setEditorContext(projectId: projectID, context: context)
    }

    @concurrent func commandRules(projectID: String) async throws -> [String] {
        try engine.commandRules(projectId: projectID)
    }

    @concurrent func addCommandRule(projectID: String, pattern: String) async throws {
        try engine.addCommandRule(projectId: projectID, pattern: pattern)
    }

    @concurrent func removeCommandRule(projectID: String, pattern: String) async throws {
        try engine.removeCommandRule(projectId: projectID, pattern: pattern)
    }

    // MARK: Checkpoints

    @concurrent func checkpointDiff(threadID: String, itemID: String, path: String?) async throws -> String {
        try engine.checkpointDiff(threadId: threadID, itemId: itemID, path: path)
    }

    @concurrent func revertCheckpoint(threadID: String, itemID: String, paths: [String]?) async throws -> [String] {
        try engine.revertCheckpoint(threadId: threadID, itemId: itemID, paths: paths)
    }

    // MARK: Run panel

    @concurrent func startRun(projectID: String, command: String) async throws -> String {
        try engine.startRun(projectId: projectID, command: command)
    }

    @concurrent func stopRun(runID: String) async {
        engine.stopRun(runId: runID)
    }

    // MARK: Git

    @concurrent func commits(projectID: String, limit: UInt32 = 200) async throws -> [GitCommit] {
        try engine.commits(projectId: projectID, limit: limit)
    }

    @concurrent func changedFiles(projectID: String, from: String, to: String?) async throws -> [GitChangedFile] {
        try engine.changedFiles(projectId: projectID, from: from, to: to)
    }

    @concurrent func fileAtCommit(projectID: String, commit: String, path: String) async throws -> String? {
        try engine.fileAtCommit(projectId: projectID, commit: commit, relativePath: path)
    }

    // MARK: Highlighting

    /// Stateless; spans are in UTF-16 offsets, directly usable as `NSRange`s. Cancelling the
    /// task stops the Rust work too (it throws once it notices).
    @concurrent static func highlight(_ source: String, language: SourceLanguage) async throws -> [HighlightSpan] {
        let cancellation = HighlightCancellation()
        return try await withTaskCancellationHandler {
            try highlightCancellable(source: source, language: language, cancellation: cancellation)
        } onCancel: {
            cancellation.cancel()
        }
    }
}
