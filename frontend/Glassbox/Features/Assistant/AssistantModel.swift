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

    enum Sheet: String, Identifiable {
        case importSession, compare
        var id: String { rawValue }
    }

    /// The assistant's open sheet (continue a terminal session, compare versions).
    var sheet: Sheet?

    /// Permission level for the next new chat.
    var newThreadLevel: PermissionLevel = .explain
    /// Agent, model and effort for the next new chat (persisted).
    private(set) var nextChat: ModelChoice {
        didSet { nextChat.save(forKey: Self.choiceKey) }
    }

    private static let choiceKey = "assistant.nextChat"

    init(projectID: String, center: AgentCenter, core: CoreService) {
        self.projectID = projectID
        self.center = center
        self.core = core
        nextChat = ModelChoice.load(forKey: Self.choiceKey) ?? ModelChoice(provider: .claudeCode)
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

    /// Provider of the selected chat, or of the next new one.
    var activeProvider: AgentProvider {
        selectedThread?.thread.provider ?? nextChat.provider
    }

    /// Permission level of the selected chat, or of the next new one.
    var activeLevel: PermissionLevel {
        selectedThread?.thread.permissionLevel ?? newThreadLevel
    }

    /// The model in use (or that will be used): the chosen one, else what the CLI reports,
    /// else the CLI's default.
    var activeModel: ModelInfo? {
        if let thread = selectedThread {
            return center.model(thread.thread.model ?? thread.liveModel, of: thread.thread.provider)
        }
        return center.model(nextChat.model, of: nextChat.provider)
    }

    /// The raw model id, for display before the model list has loaded.
    var activeModelID: String? {
        if let thread = selectedThread { return thread.thread.model ?? thread.liveModel }
        return nextChat.model
    }

    var activeEffort: String? {
        if let thread = selectedThread {
            return thread.thread.effort ?? thread.liveEffort ?? activeModel?.defaultEffort
        }
        return nextChat.effort ?? activeModel?.defaultEffort
    }

    /// Start the next message in a fresh chat with this provider's default model.
    func startDraftThread(provider: AgentProvider) {
        selectedThreadID = nil
        if provider != nextChat.provider {
            nextChat = ModelChoice(provider: provider)
        }
    }

    /// The next message starts a new chat with exactly this agent / model / effort.
    func prepareNewChat(provider: AgentProvider, model: String?, effort: String?) {
        selectedThreadID = nil
        nextChat = ModelChoice(provider: provider, model: model, effort: effort)
    }

    /// Pick a model. Within the current chat's agent this switches the chat's model (the
    /// session resumes with it); another agent's model starts a new chat.
    func choose(model: ModelInfo, of provider: AgentProvider) {
        let keepEffort = activeEffort.flatMap { model.efforts.contains($0) ? $0 : nil }
        if let thread = selectedThread, thread.thread.provider == provider {
            update(thread, model: model.id, effort: thread.thread.effort.flatMap { model.efforts.contains($0) ? $0 : nil })
        } else {
            selectedThreadID = nil
            nextChat = ModelChoice(provider: provider, model: model.id, effort: keepEffort)
        }
    }

    func choose(effort: String?) {
        if let thread = selectedThread {
            update(thread, model: thread.thread.model, effort: effort)
        } else {
            nextChat.effort = effort
        }
    }

    private func update(_ thread: ThreadState, model: String?, effort: String?) {
        Task {
            do {
                try await core.setAgentModel(threadID: thread.id, model: model, effort: effort)
            } catch {
                errorMessage = error.userMessage
            }
        }
    }

    // MARK: Loading

    func load() async {
        isLoading = true
        defer { isLoading = false }
        async let detection: Void = center.loadModels()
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
            let choice = nextChat.provider == provider ? nextChat : ModelChoice(provider: provider)
            let record = try await core.createAgentThread(
                projectID: projectID, provider: provider, level: newThreadLevel,
                model: choice.model, effort: choice.effort
            )
            let state = center.state(for: record)
            state.hasLoadedItems = true
            threads.append(state)
            selectedThreadID = state.id
            return state
        } catch {
            errorMessage = error.userMessage
            return nil
        }
    }

    // MARK: Importing and comparing

    /// Sessions for this folder started outside Glassbox, newest first.
    func externalSessions() async throws -> [ExternalSession] {
        try await core.externalSessions(projectID: projectID)
    }

    /// Import a terminal session as a chat (history included) and select it.
    func importSession(_ session: ExternalSession) async -> Bool {
        do {
            let record = try await core.importSession(projectID: projectID, session: session, level: newThreadLevel)
            let state = center.state(for: record)
            threads.append(state)
            state.hasLoadedItems = false
            await select(state.id)
            return true
        } catch {
            errorMessage = error.userMessage
            return false
        }
    }

    func commits() async throws -> [GitCommit] {
        try await core.commits(projectID: projectID)
    }

    func changedFiles(from: String, to: String?) async throws -> [GitChangedFile] {
        try await core.changedFiles(projectID: projectID, from: from, to: to)
    }

    /// Ask the agent how the project changed between two commits (`to` nil: the working tree).
    /// Uses the selected chat, or starts one with the next-chat agent.
    func compare(from: String, to: String?, focus: String?) async -> Bool {
        var thread = selectedThread
        if thread == nil {
            thread = await newThread(provider: nextChat.provider)
        }
        guard let thread else { return false }
        guard !thread.isBusy else {
            errorMessage = "The agent is still working. Wait for it to finish or stop it first."
            return false
        }
        thread.activity = .starting
        do {
            try await core.compareCommits(threadID: thread.id, from: from, to: to, focus: focus)
            return true
        } catch {
            thread.activity = .idle
            errorMessage = error.userMessage
            return false
        }
    }

    // MARK: Turns

    @discardableResult
    func send(selection: SelectionContext?, clip: ReaderClip? = nil) async -> Bool {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return false }
        return await send(text: text, selection: selection, clip: clip)
    }

    /// Returns whether the message went out. `clip` is part of an article from the reader.
    @discardableResult
    func send(text: String, selection: SelectionContext?, clip: ReaderClip? = nil) async -> Bool {
        var thread = selectedThread
        if thread == nil {
            thread = await newThread(provider: nextChat.provider)
        }
        guard let thread, !thread.isBusy else { return false }
        let previousDraft = draft
        draft = ""
        thread.activity = .starting
        do {
            try await core.sendAgentMessage(
                threadID: thread.id,
                text: text,
                selection: includeSelection ? selection : nil,
                clip: clip?.readingClip
            )
            includeSelection = true
            return true
        } catch {
            thread.activity = .idle
            draft = previousDraft
            errorMessage = error.userMessage
            return false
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

    /// Allow this command and, from now on, every command matching `rule` in this project.
    func allowAlways(_ request: PermissionRequest, rule: String) {
        selectedThread?.removePermission(id: request.id)
        Task {
            do {
                try await core.addCommandRule(projectID: projectID, pattern: rule)
                await loadCommandRules()
            } catch {
                errorMessage = error.userMessage
            }
            await core.respondToPermission(requestID: request.id, decision: .allowOnce)
        }
    }

    // MARK: Command rules

    /// "Always allow" command patterns for this project.
    private(set) var commandRules: [String] = []

    func loadCommandRules() async {
        do { commandRules = try await core.commandRules(projectID: projectID) } catch { errorMessage = error.userMessage }
    }

    func addCommandRule(_ pattern: String) async {
        do {
            try await core.addCommandRule(projectID: projectID, pattern: pattern)
            await loadCommandRules()
        } catch {
            errorMessage = error.userMessage
        }
    }

    func removeCommandRule(_ pattern: String) async {
        do {
            try await core.removeCommandRule(projectID: projectID, pattern: pattern)
            await loadCommandRules()
        } catch {
            errorMessage = error.userMessage
        }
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

/// Agent + model + effort for a new chat. `nil` model / effort = the CLI's default.
struct ModelChoice: Equatable {
    var provider: AgentProvider
    var model: String?
    var effort: String?

    static func load(forKey key: String) -> ModelChoice? {
        guard let stored = UserDefaults.standard.dictionary(forKey: key) as? [String: String],
              let provider = stored["provider"].flatMap(AgentProvider.init(storageKey:)) else { return nil }
        return ModelChoice(provider: provider, model: stored["model"], effort: stored["effort"])
    }

    func save(forKey key: String) {
        var stored = ["provider": provider.storageKey]
        stored["model"] = model
        stored["effort"] = effort
        UserDefaults.standard.set(stored, forKey: key)
    }
}
