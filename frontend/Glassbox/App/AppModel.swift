import Foundation
import GlassboxCore
import Observation

/// App-wide state: the core engine, recent projects and the open workspace.
@Observable
final class AppModel {
    let core: CoreService
    let agents: AgentCenter

    private(set) var recentProjects: [ProjectRecord] = []
    private(set) var workspace: WorkspaceModel?

    // UI requests that can come from menus as well as views.
    var isPickingFolder = false
    var isShowingCloneSheet = false
    var isConfirmingCloseProject = false
    var errorMessage: String?

    init() {
        let dataDir = URL.applicationSupportDirectory
            .appending(path: "Glassbox", directoryHint: .isDirectory)
        var startupError: String?
        let core: CoreService
        do {
            core = CoreService(engine: try GlassboxEngine(dataDir: dataDir.path(percentEncoded: false)))
        } catch {
            // Fall back to an in-memory store so the app stays usable; recents won't persist.
            // swiftlint:disable:next force_try
            core = CoreService(engine: try! GlassboxEngine.inMemory())
            startupError = "Couldn't open Glassbox's data folder, so recent projects won't be saved. \(error.userMessage)"
        }
        self.core = core
        agents = AgentCenter(core: core)
        errorMessage = startupError
        Task {
            await refreshRecents()
            await handleLaunchArguments()
        }
    }

    /// `--open <folder> [--file <relative path>] [--ask <question> [--provider <id>]]` opens a
    /// project (and file, and starts a chat) at launch.
    /// Handy for development: `open Glassbox.app --args --open ~/code/app --file src/main.rs`.
    private func handleLaunchArguments() async {
        let arguments = ProcessInfo.processInfo.arguments
        func value(after flag: String) -> String? {
            guard let index = arguments.firstIndex(of: flag), arguments.indices.contains(index + 1) else { return nil }
            return arguments[index + 1]
        }
        guard let folder = value(after: "--open") else { return }
        await openFolder(at: URL(filePath: (folder as NSString).expandingTildeInPath, directoryHint: .isDirectory))
        if let file = value(after: "--file") {
            await workspace?.openFile(at: file)
            // `--preview` shows a Markdown file rendered.
            if arguments.contains("--preview") { workspace?.activeDocument?.showsPreview = true }
            // `--canvas [--play]` opens the file's first ```glassbox diagram in the canvas.
            if arguments.contains("--canvas"), let text = workspace?.activeDocument?.text,
               let source = DiagramFence.firstDiagram(in: text),
               case .ready(let layout) = DiagramCache.outcome(for: source) {
                let interaction: DiagramStartInteraction? = if arguments.contains("--quiz") {
                    .quiz
                } else if arguments.contains("--simulate") {
                    .simulate
                } else if let scenario = value(after: "--scenario").flatMap(Int.init) {
                    .scenario(scenario)
                } else {
                    nil
                }
                workspace?.diagram = DiagramPresentation(
                    layout: layout,
                    source: source,
                    autoplay: arguments.contains("--play"),
                    interaction: interaction
                )
            }
            // `--export <path.png|svg|html>` exports that diagram (dark with `--dark`).
            if let path = value(after: "--export"), let text = workspace?.activeDocument?.text,
               let source = DiagramFence.firstDiagram(in: text),
               case .ready(let layout) = DiagramCache.outcome(for: source) {
                let url = URL(filePath: (path as NSString).expandingTildeInPath)
                let format: DiagramExporter.Format = switch url.pathExtension.lowercased() {
                case "png": .png
                case "html", "htm": .html
                default: .svg
                }
                await DiagramExporter.write(format, source: source, layout: layout, isDark: arguments.contains("--dark"), to: url)
            }
        }
        // `--review` opens the latest checkpoint of the most recent chat for review.
        if arguments.contains("--review"), let workspace {
            await workspace.assistant.load()
            if let thread = workspace.assistant.selectedThread,
               let item = thread.items.last(where: { if case .checkpoint = $0.content { true } else { false } }) {
                workspace.review(threadID: thread.id, itemID: item.id, path: nil)
            }
        }
        // `--run "<command>"` opens the run panel and runs it.
        if let command = value(after: "--run"), let workspace {
            workspace.showsRunPanel = true
            await workspace.run.run(command)
        }
        // `--level explain|ask|auto_edit|full_access` sets the new chat's permission level.
        if let level = value(after: "--level"), let workspace {
            let levels: [String: PermissionLevel] = [
                "explain": .explain, "ask": .ask, "auto_edit": .autoEdit, "full_access": .fullAccess,
            ]
            if let level = levels[level] { workspace.assistant.newThreadLevel = level }
        }
        // `--sessions` / `--compare-sheet` open the "Continue a Terminal Session" / "Compare
        // Versions" sheets.
        if arguments.contains("--sessions") { workspace?.assistant.sheet = .importSession }
        if arguments.contains("--compare-sheet") { workspace?.assistant.sheet = .compare }
        // `--import-session <id>` imports that outside session as a chat.
        if let id = value(after: "--import-session"), let workspace,
           let session = try? await workspace.assistant.externalSessions().first(where: { $0.sessionId == id }) {
            _ = await workspace.assistant.importSession(session)
        }
        // `--compare <from sha> [--to <sha>] [--focus "<text>"] [--provider id] [--model id]`
        // asks for a before/after explanation (no `--to`: the working tree).
        if let from = value(after: "--compare"), let workspace {
            if let provider = value(after: "--provider").flatMap(AgentProvider.init(storageKey:)) {
                workspace.assistant.prepareNewChat(provider: provider, model: value(after: "--model"), effort: value(after: "--effort"))
            }
            _ = await workspace.assistant.compare(from: from, to: value(after: "--to"), focus: value(after: "--focus"))
        }
        // `--ask "<question>" [--provider claude_code|codex|antigravity|opencode] [--model id] [--effort e]`
        // starts a chat. Use cheap models when testing, e.g. `--model haiku`.
        if let question = value(after: "--ask"), let workspace {
            let provider = value(after: "--provider").flatMap(AgentProvider.init(storageKey:))
                ?? workspace.assistant.activeProvider
            workspace.assistant.prepareNewChat(provider: provider, model: value(after: "--model"), effort: value(after: "--effort"))
            await workspace.assistant.send(text: question, selection: nil)
        }
    }

    /// For previews and tests.
    init(core: CoreService) {
        self.core = core
        agents = AgentCenter(core: core)
    }

    // MARK: Recents

    func refreshRecents() async {
        do {
            recentProjects = try await core.recentProjects()
        } catch {
            present(error)
        }
    }

    // MARK: Opening projects

    func openFolder(at url: URL) async {
        do {
            let project = try await core.openFolder(path: url.path(percentEncoded: false))
            show(project)
        } catch {
            present(error)
        }
    }

    func reopen(_ project: ProjectRecord) async {
        do {
            show(try await core.reopenProject(id: project.id))
        } catch {
            present(error)
            await refreshRecents()
        }
    }

    /// Clones and opens the repository. Errors are thrown so the clone sheet can show them inline.
    func cloneRepository(url: String, into parent: URL) async throws {
        let project = try await core.cloneRepository(url: url, parentDir: parent.path(percentEncoded: false))
        show(project)
    }

    func forget(_ project: ProjectRecord) async {
        do {
            try await core.forgetProject(id: project.id)
        } catch {
            present(error)
        }
        await refreshRecents()
    }

    private func show(_ project: ProjectRecord) {
        workspace = WorkspaceModel(project: project, core: core, agents: agents)
        Task { await refreshRecents() }
    }

    // MARK: Closing

    func requestCloseProject() {
        guard let workspace else { return }
        if workspace.hasUnsavedChanges {
            isConfirmingCloseProject = true
        } else {
            closeProject()
        }
    }

    func closeProject() {
        workspace = nil
        Task { await refreshRecents() }
    }

    // MARK: Errors

    func present(_ error: any Error) {
        errorMessage = error.userMessage
    }
}
