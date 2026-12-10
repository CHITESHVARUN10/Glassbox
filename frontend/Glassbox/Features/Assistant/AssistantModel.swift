import Foundation
import GlassboxCore
import Observation

/// The assistant for one open project: its threads, the selected one, and the composer.
@Observable
final class AssistantModel {
    let projectID: String
    let center: AgentCenter
    private let core: CoreService

    private(set) var threads: [ThreadState] = []
    private(set) var selectedThreadID: String?
    var draft = ""
    var includeSelection = true
    var errorMessage: String?
    private(set) var isLoading = false

    /// Permission level for the next new chat.
    var newThreadLevel: PermissionLevel = .explain
    /// The provider the user last picked (persisted).
    private var preferredProvider: AgentProvider? {
        didSet { UserDefaults.standard.set(preferredProvider?.storageKey, forKey: Self.providerKey) }
    }

    private static let providerKey = "assistant.defaultProvider"

    init(projectID: String, center: AgentCenter, core: CoreService) {
        self.projectID = projectID
        self.center = center
        self.core = core
        preferredProvider = UserDefaults.standard.string(forKey: Self.providerKey).flatMap(AgentProvider.init(storageKey:))
    }

    var selectedThread: ThreadState? {
        threads.first { $0.id == selectedThreadID }
    }

    /// Newest activity first.
    var sortedThreads: [ThreadState] {
        threads.sorted { $0.thread.updatedAt > $1.thread.updatedAt }
    }

    /// Sum of finished turns across threads; changes whenever any turn ends.
    var completedTurns: Int {
        threads.reduce(0) { $0 + $1.completedTurns }
    }

    /// The provider for new chats: last picked, else the first ready one.
    var defaultProvider: AgentProvider {
        get { preferredProvider ?? center.providers.first(where: \.ready)?.provider ?? .claudeCode }
        set { preferredProvider = newValue }
    }

    /// Provider of the selected chat, or of the next new one.
    var activeProvider: AgentProvider {
        selectedThread?.thread.provider ?? defaultProvider
    }

    /// Permission level of the selected chat, or of the next new one.
    var activeLevel: PermissionLevel {
        selectedThread?.thread.permissionLevel ?? newThreadLevel
    }

    /// Start the next message in a fresh chat.
    func startDraftThread(provider: AgentProvider) {
        selectedThreadID = nil
        defaultProvider = provider
    }

    // MARK: Loading

    func load() async {
        isLoading = true
        defer { isLoading = false }
        async let detection: Void = center.detectProviders()
        do {
            let records = try await core.agentThreads(projectID: projectID)
            threads = records.map { center.state(for: $0) }
            if selectedThreadID == nil, let first = sortedThreads.first {
                await select(first.id)
            }
        } catch {
            errorMessage = error.userMessage
        }
        await detection
    }

    func select(_ threadID: String) async {
        selectedThreadID = threadID
        guard let state = threads.first(where: { $0.id == threadID }), !state.hasLoadedItems else { return }
        do {
            state.replaceItems(try await core.agentItems(threadID: threadID))
        } catch {
            errorMessage = error.userMessage
        }
    }

    @discardableResult
    func newThread(provider: AgentProvider) async -> ThreadState? {
        do {
            let record = try await core.createAgentThread(projectID: projectID, provider: provider, level: newThreadLevel)
            let state = center.state(for: record)
            state.hasLoadedItems = true
            threads.append(state)
            selectedThreadID = state.id
            defaultProvider = provider
            return state
        } catch {
            errorMessage = error.userMessage
            return nil
        }
    }

    // MARK: Turns

    func send(selection: SelectionContext?) async {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        await send(text: text, selection: selection)
    }

    func send(text: String, selection: SelectionContext?) async {
        var thread = selectedThread
        if thread == nil {
            thread = await newThread(provider: defaultProvider)
        }
        guard let thread, !thread.isBusy else { return }
        let previousDraft = draft
        draft = ""
        thread.activity = .starting
        do {
            try await core.sendAgentMessage(threadID: thread.id, text: text, selection: includeSelection ? selection : nil)
            includeSelection = true
        } catch {
            thread.activity = .idle
            draft = previousDraft
            errorMessage = error.userMessage
        }
    }

    func stop() {
        guard let thread = selectedThread else { return }
        Task { await core.interruptAgent(threadID: thread.id) }
    }

    func compact() {
        guard let thread = selectedThread, !thread.isBusy else { return }
        Task {
            do { try await core.compactAgentThread(threadID: thread.id) } catch { errorMessage = error.userMessage }
        }
    }

    func respond(to request: PermissionRequest, with decision: PermissionDecision) {
        selectedThread?.removePermission(id: request.id)
        Task { await core.respondToPermission(requestID: request.id, decision: decision) }
    }

    func setPermissionLevel(_ level: PermissionLevel) {
        newThreadLevel = level
        guard let thread = selectedThread else { return }
        Task {
            do { try await core.setAgentPermissionLevel(threadID: thread.id, level: level) } catch { errorMessage = error.userMessage }
        }
    }

    func rename(_ thread: ThreadState, to title: String) {
        let title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !title.isEmpty else { return }
        Task {
            do { try await core.renameAgentThread(threadID: thread.id, title: title) } catch { errorMessage = error.userMessage }
        }
    }

    func delete(_ thread: ThreadState) {
        Task {
            do {
                try await core.deleteAgentThread(threadID: thread.id)
                threads.removeAll { $0.id == thread.id }
                center.forget(threadID: thread.id)
                if selectedThreadID == thread.id {
                    selectedThreadID = nil
                    if let next = sortedThreads.first { await select(next.id) }
                }
            } catch {
                errorMessage = error.userMessage
            }
        }
    }
}
