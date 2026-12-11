import Foundation
import GlassboxCore
import Observation

/// Receives events from Rust (on a background thread) and forwards them, in order, to an
/// `AsyncStream` consumed on the main actor.
nonisolated final class AgentEventBridge: AgentEventListener {
    private let continuation: AsyncStream<AgentEvent>.Continuation

    init(continuation: AsyncStream<AgentEvent>.Continuation) {
        self.continuation = continuation
    }

    func onEvent(event: AgentEvent) {
        continuation.yield(event)
    }
}

/// Live state of one conversation.
@Observable
final class ThreadState: Identifiable {
    private(set) var thread: AgentThread
    private(set) var items: [TranscriptItem] = []
    @ObservationIgnored private var indexByID: [String: Int] = [:]

    var activity: ThreadActivity = .idle
    private(set) var permissions: [PermissionRequest] = []
    private(set) var contextUsed: UInt64?
    private(set) var contextWindow: UInt64?
    /// Model / effort the running session reports (fills in when the thread uses defaults).
    private(set) var liveModel: String?
    private(set) var liveEffort: String?
    var hasLoadedItems = false
    /// Increments whenever a turn ends (used to resync the editor with disk).
    private(set) var completedTurns = 0

    var id: String { thread.id }
    var isBusy: Bool { activity != .idle }

    init(thread: AgentThread) {
        self.thread = thread
    }

    func update(_ thread: AgentThread) {
        self.thread = thread
    }

    func replaceItems(_ items: [TranscriptItem]) {
        // Keep anything that streamed in while we were loading from disk.
        var merged = items
        let loaded = Set(items.map(\.id))
        merged.append(contentsOf: self.items.filter { !loaded.contains($0.id) })
        self.items = merged
        rebuildIndex()
        hasLoadedItems = true
    }

    func upsert(_ item: TranscriptItem) {
        if let index = indexByID[item.id] {
            items[index] = item
        } else {
            indexByID[item.id] = items.count
            items.append(item)
        }
    }

    func append(delta: String, to itemID: String) {
        guard let index = indexByID[itemID] else { return }
        let item = items[index]
        let content: ItemContent
        switch item.content {
        case .agentMessage(let text): content = .agentMessage(text: text + delta)
        case .reasoning(let text): content = .reasoning(text: text + delta)
        default: return
        }
        items[index] = TranscriptItem(id: item.id, content: content, status: item.status, createdAt: item.createdAt)
    }

    func addPermission(_ request: PermissionRequest) {
        permissions.append(request)
    }

    func removePermission(id: String) {
        permissions.removeAll { $0.id == id }
    }

    func setContext(used: UInt64, window: UInt64?) {
        contextUsed = used
        if let window { contextWindow = window }
    }

    func turnCompleted() {
        completedTurns += 1
    }

    func setModelInUse(model: String?, effort: String?) {
        if let model { liveModel = model }
        if let effort { liveEffort = effort }
    }

    private func rebuildIndex() {
        indexByID = Dictionary(items.enumerated().map { ($1.id, $0) }, uniquingKeysWith: { first, _ in first })
    }
}

/// Something an agent asked the app to show in a project's workspace (Glassbox MCP tools).
enum WorkspaceSignal {
    case highlight(path: String, lines: ClosedRange<Int>, note: String?)
    case showDiagram(source: String, autoplay: Bool, threadID: String)
}

/// Progress of a command started in the run panel.
enum RunSignal {
    case output(String)
    case finished(exitCode: Int32?, durationMs: UInt64)
}

/// App-wide agent state: provider detection, usage limits, and every thread's live state.
@Observable
final class AgentCenter {
    private let core: CoreService

    private(set) var providers: [ProviderStatus] = []
    private(set) var isDetectingProviders = false
    @ObservationIgnored private var detection: Task<Void, Never>?
    private(set) var rateLimits: [AgentProvider: [RateLimitWindow]] = [:]
    /// Models each provider offers (loaded on demand).
    private(set) var models: [AgentProvider: [ModelInfo]] = [:]
    /// Why a provider's model list could not be loaded.
    private(set) var modelErrors: [AgentProvider: String] = [:]
    @ObservationIgnored private var loadingModels: Set<AgentProvider> = []
    @ObservationIgnored private var threads: [String: ThreadState] = [:]
    @ObservationIgnored private var workspaceSinks: [String: (WorkspaceSignal) -> Void] = [:]
    @ObservationIgnored private var runSinks: [String: (RunSignal) -> Void] = [:]
    /// Run events that arrived before their run panel attached (start returns after spawning).
    @ObservationIgnored private var pendingRunSignals: [String: [RunSignal]] = [:]
    /// Streamed text not shown yet, in arrival order. Tokens arrive far faster than the
    /// transcript can re-render (each render re-parses the Markdown), so they're batched.
    @ObservationIgnored private var pendingDeltas: [(thread: String, item: String, text: String)] = []
    @ObservationIgnored private var deltaFlush: Task<Void, Never>?

    init(core: CoreService) {
        self.core = core
        let (stream, continuation) = AsyncStream.makeStream(of: AgentEvent.self)
        core.setAgentListener(AgentEventBridge(continuation: continuation))
        Task { [weak self] in
            for await event in stream {
                self?.handle(event)
            }
        }
    }

    // MARK: Providers

    /// Detects the installed CLIs. Concurrent callers share one detection, and every caller
    /// returns only after its result is stored.
    func detectProviders(force: Bool = false) async {
        if let detection {
            await detection.value
            if !force { return }
        }
        guard force || providers.isEmpty else { return }
        let task = Task {
            isDetectingProviders = true
            providers = await core.agentProviders()
            isDetectingProviders = false
        }
        detection = task
        await task.value
        if detection == task { detection = nil }
    }

    func status(of provider: AgentProvider) -> ProviderStatus? {
        providers.first { $0.provider == provider }
    }

    // MARK: Models

    /// Loads the model lists of every ready provider (once).
    func loadModels(refresh: Bool = false) async {
        await detectProviders()
        await withTaskGroup(of: Void.self) { group in
            for status in providers where status.ready {
                group.addTask { await self.loadModels(for: status.provider, refresh: refresh) }
            }
        }
    }

    func loadModels(for provider: AgentProvider, refresh: Bool = false) async {
        guard refresh || models[provider] == nil, !loadingModels.contains(provider) else { return }
        loadingModels.insert(provider)
        defer { loadingModels.remove(provider) }
        do {
            models[provider] = try await core.agentModels(provider: provider, refresh: refresh)
            modelErrors[provider] = nil
        } catch {
            modelErrors[provider] = error.userMessage
        }
    }

    /// Finds a model by id or by the full name an alias resolves to.
    func model(_ id: String?, of provider: AgentProvider) -> ModelInfo? {
        let list = models[provider] ?? []
        guard let id else { return list.first(where: \.isDefault) }
        return list.first { $0.id == id } ?? list.first { $0.resolvedId == id }
    }

    // MARK: Threads

    /// The shared live state for a thread (created on first use).
    func state(for thread: AgentThread) -> ThreadState {
        if let state = threads[thread.id] {
            state.update(thread)
            return state
        }
        let state = ThreadState(thread: thread)
        threads[thread.id] = state
        return state
    }

    func forget(threadID: String) {
        threads[threadID] = nil
    }

    // MARK: Routing

    /// Receive what agents ask a project's workspace to show (one handler per project).
    func setWorkspaceHandler(projectID: String, _ handler: ((WorkspaceSignal) -> Void)?) {
        workspaceSinks[projectID] = handler
    }

    func attachRun(id: String, _ handler: @escaping (RunSignal) -> Void) {
        runSinks[id] = handler
        for signal in pendingRunSignals.removeValue(forKey: id) ?? [] {
            handler(signal)
        }
    }

    func detachRun(id: String) {
        runSinks[id] = nil
        pendingRunSignals[id] = nil
    }

    private func route(_ signal: RunSignal, run id: String) {
        if let sink = runSinks[id] {
            sink(signal)
        } else {
            if pendingRunSignals.count > 20 { pendingRunSignals.removeAll() }
            pendingRunSignals[id, default: []].append(signal)
        }
    }

    private func route(_ signal: WorkspaceSignal, thread id: String) {
        guard let projectID = threads[id]?.thread.projectId else { return }
        workspaceSinks[projectID]?(signal)
    }

    // MARK: Events

    private func queue(delta: String, item: String, thread: String) {
        if let last = pendingDeltas.indices.last,
           pendingDeltas[last].thread == thread, pendingDeltas[last].item == item {
            pendingDeltas[last].text += delta
        } else {
            pendingDeltas.append((thread, item, delta))
        }
        guard deltaFlush == nil else { return }
        deltaFlush = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(50))
            guard !Task.isCancelled else { return }
            self?.flushDeltas()
        }
    }

    private func flushDeltas() {
        deltaFlush?.cancel()
        deltaFlush = nil
        let pending = pendingDeltas
        pendingDeltas = []
        for delta in pending {
            threads[delta.thread]?.append(delta: delta.text, to: delta.item)
        }
    }

    private func handle(_ event: AgentEvent) {
        if case .itemDelta(let threadID, let itemID, let delta) = event {
            queue(delta: delta, item: itemID, thread: threadID)
            return
        }
        // Everything else lands after the text streamed before it.
        if !pendingDeltas.isEmpty { flushDeltas() }
        switch event {
        case .threadChanged(let thread):
            threads[thread.id]?.update(thread)
        case .activityChanged(let threadID, let activity):
            threads[threadID]?.activity = activity
        case .itemUpserted(let threadID, let item):
            threads[threadID]?.upsert(item)
        case .itemDelta:
            break
        case .permissionRequested(let request):
            threads[request.threadId]?.addPermission(request)
        case .permissionResolved(let threadID, let requestID):
            threads[threadID]?.removePermission(id: requestID)
        case .turnCompleted(let threadID, _):
            threads[threadID]?.turnCompleted()
        case .contextUsage(let threadID, let used, let window):
            threads[threadID]?.setContext(used: used, window: window)
        case .rateLimits(let provider, let windows):
            rateLimits[provider] = windows
        case .modelInUse(let threadID, let model, let effort):
            threads[threadID]?.setModelInUse(model: model, effort: effort)
        case .highlightCode(let threadID, let path, let start, let end, let note):
            let lines = Int(start)...Int(max(start, end))
            route(.highlight(path: path, lines: lines, note: note), thread: threadID)
        case .showDiagram(let threadID, let source, let autoplay):
            route(.showDiagram(source: source, autoplay: autoplay, threadID: threadID), thread: threadID)
        case .runOutput(let runID, let text):
            route(.output(text), run: runID)
        case .runFinished(let runID, let exitCode, let duration):
            route(.finished(exitCode: exitCode, durationMs: duration), run: runID)
        }
    }
}
