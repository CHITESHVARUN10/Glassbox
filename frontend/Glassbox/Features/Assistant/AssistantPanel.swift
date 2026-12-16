import GlassboxCore
import SwiftUI

/// The AI assistant: per-project chats with Codex, Claude Code, Antigravity or OpenCode.
struct AssistantPanel: View {
    let workspace: WorkspaceModel
    @State private var renameText = ""
    @State private var isRenaming = false
    @State private var isConfirmingDelete = false

    private var model: AssistantModel { workspace.assistant }

    var body: some View {
        @Bindable var model = model
        VStack(spacing: 0) {
            AssistantHeader(
                model: model,
                rename: {
                    renameText = model.selectedThread?.thread.title ?? ""
                    isRenaming = true
                },
                delete: { isConfirmingDelete = true },
                importSession: { model.sheet = .importSession },
                compare: { model.sheet = .compare }
            )
            Divider().opacity(0.4)
            if let thread = model.selectedThread, !thread.items.isEmpty || thread.isBusy {
                TranscriptView(thread: thread)
                    .environment(\.checkpointActions, CheckpointActions(
                        review: { itemID, path in
                            withAnimation(.snappy) {
                                workspace.review(threadID: thread.id, itemID: itemID, path: path)
                            }
                        },
                        revert: { itemID, paths in
                            Task { await workspace.revert(threadID: thread.id, itemID: itemID, paths: paths) }
                        }
                    ))
            } else {
                AssistantEmptyState(
                    model: model,
                    workspace: workspace,
                    importSession: { model.sheet = .importSession },
                    compare: { model.sheet = .compare }
                )
            }
            if let thread = model.selectedThread, !thread.permissions.isEmpty {
                VStack(spacing: 8) {
                    ForEach(thread.permissions, id: \.id) { request in
                        PermissionCard(
                            request: request,
                            respond: { model.respond(to: request, with: $0) },
                            allowRule: { model.allowAlways(request, rule: $0) }
                        )
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 8)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            Composer(model: model, workspace: workspace)
        }
        .animation(.snappy, value: model.selectedThread?.permissions.count)
        .environment(\.openURL, OpenURLAction { url in
            guard let reference = FileReference(url: url) else { return .systemAction }
            Task { await workspace.reveal(path: reference.path, lines: reference.lines) }
            return .handled
        })
        .task { await model.load() }
        .onChange(of: model.completedTurns) {
            Task { await workspace.syncWithDisk() }
            openLatestDiagram()
        }
        .sheet(item: $model.sheet) { sheet in
            switch sheet {
            case .importSession: ImportSessionsSheet(model: model)
            case .compare: CompareCommitsSheet(model: model)
            }
        }
        .alert("Rename Chat", isPresented: $isRenaming) {
            TextField("Title", text: $renameText)
            Button("Rename") {
                if let thread = model.selectedThread { model.rename(thread, to: renameText) }
            }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog("Delete this chat?", isPresented: $isConfirmingDelete) {
            Button("Delete", role: .destructive) {
                if let thread = model.selectedThread { model.delete(thread) }
            }
        } message: {
            Text("The conversation is removed from Glassbox. The agent's own session history is kept.")
        }
        .alert(
            "Assistant",
            isPresented: Binding(get: { model.errorMessage != nil }, set: { if !$0 { model.errorMessage = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.errorMessage ?? "")
        }
    }
}

extension AssistantPanel {
    /// An answer that drew a diagram opens it large in the canvas, so it isn't stuck at
    /// sidebar size.
    fileprivate func openLatestDiagram() {
        guard let thread = model.selectedThread,
              let answer = thread.items.last(where: {
                  if case .agentMessage = $0.content { true } else { false }
              }),
              case .agentMessage(let text) = answer.content,
              let source = DiagramFence.firstDiagram(in: text),
              workspace.diagram?.source != source,
              case .ready(let layout) = DiagramCache.outcome(for: source)
        else { return }
        withAnimation(.snappy) {
            workspace.diagram = DiagramPresentation(
                layout: layout,
                source: source,
                autoplay: layout.hasAuthoredSteps && layout.steps.count > 1,
                origin: DiagramOrigin(threadID: thread.thread.id, createdAt: answer.createdAt)
            )
        }
    }
}

// MARK: - Header

private struct AssistantHeader: View {
    let model: AssistantModel
    let rename: () -> Void
    let delete: () -> Void
    let importSession: () -> Void
    let compare: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            threadMenu
            Spacer(minLength: 4)
            UsageButton(center: model.center, provider: model.activeProvider)
            Button {
                model.startDraftThread(provider: model.activeProvider)
            } label: {
                Image(systemName: "square.and.pencil")
            }
            .buttonStyle(.borderless)
            .help("New chat")
            moreMenu
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    private var threadMenu: some View {
        Menu {
            if !model.threads.isEmpty {
                Section("Chats") {
                    ForEach(model.sortedThreads) { state in
                        Button {
                            Task { await model.select(state.id) }
                        } label: {
                            Label(state.thread.title, systemImage: state.id == model.selectedThreadID ? "checkmark" : state.thread.provider.symbolName)
                        }
                    }
                }
            }
            Button {
                model.startDraftThread(provider: model.activeProvider)
            } label: {
                Label("New Chat", systemImage: "square.and.pencil")
            }
            Button(action: importSession) {
                Label("Continue a Terminal Session…", systemImage: "terminal")
            }
        } label: {
            HStack(spacing: 6) {
                Text(model.selectedThread?.thread.title ?? "New Chat")
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .font(.callout.weight(.medium))
        }
        .menuStyle(.borderlessButton)
        .fixedSize(horizontal: false, vertical: true)
        .help("Switch chats or start a new one")
    }

    private var moreMenu: some View {
        Menu {
            Button("Rename…", action: rename)
                .disabled(model.selectedThread == nil)
            Button("Compact Conversation") { model.compact() }
                .disabled(model.selectedThread?.isBusy != false)
            Divider()
            Button("Compare Versions…", action: compare)
            Button("Continue a Terminal Session…", action: importSession)
            Divider()
            Button("Check Agents Again") {
                Task { await model.center.detectProviders(force: true) }
            }
            Divider()
            Button("Delete Chat…", role: .destructive, action: delete)
                .disabled(model.selectedThread == nil)
        } label: {
            Image(systemName: "ellipsis")
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("More")
    }
}

// MARK: - Transcript

private struct TranscriptView: View {
    let thread: ThreadState

    var body: some View {
        ScrollView {
            let rows = TranscriptRow.rows(for: thread.items)
            LazyVStack(alignment: .leading, spacing: 14) {
                ForEach(rows) { row in
                    switch row {
                    case .item(let item):
                        TranscriptItemView(item: item)
                            .environment(\.diagramOrigin, DiagramOrigin(threadID: thread.thread.id, createdAt: item.createdAt))
                    case .activity(_, let items):
                        ActivityGroupView(items: items, isLive: thread.isBusy && row.id == rows.last?.id)
                    }
                }
                if thread.isBusy, !lastRowShowsProgress(rows) {
                    WorkingIndicator(text: thread.activity == .starting
                        ? "Starting \(thread.thread.provider.displayName)…"
                        : "Working")
                }
            }
            .padding(14)
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
        // Rebuilt when a turn ends: the activity row collapses and the canvas may open at the
        // same moment, and the lazy stack can lose track of its rows' heights (blank area).
        .id("\(thread.id)#\(thread.completedTurns)")
    }

    /// An activity row at the bottom already shows progress; so does an answer being written.
    private func lastRowShowsProgress(_ rows: [TranscriptRow]) -> Bool {
        switch rows.last {
        case .activity: true
        case .item(let item):
            if case .agentMessage = item.content, item.status == .inProgress { true } else { false }
        case nil: false
        }
    }
}

// MARK: - Empty state

private struct AssistantEmptyState: View {
    let model: AssistantModel
    let workspace: WorkspaceModel
    let importSession: () -> Void
    let compare: () -> Void

    private var suggestions: [String] {
        var list = [
            "Explain the architecture of this project",
            "Walk me through what happens when the app starts",
        ]
        if workspace.activeDocument?.cursor.selectedLines != nil {
            list.append("What does the selected code do?")
        } else if let document = workspace.activeDocument {
            list.append("Explain \(document.name)")
        }
        return list
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                ContentUnavailableView {
                    Label("Ask Glassbox", systemImage: "sparkles")
                } description: {
                    Text("Ask how anything in this project works. File references in answers open in the editor.")
                }
                .padding(.top, 28)


                if let status = model.center.status(of: model.activeProvider), !status.ready {
                    Label(status.note ?? "\(model.activeProvider.displayName) isn't available.", systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(.orange)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.orange.opacity(0.1), in: .rect(cornerRadius: 10))
                        .textSelection(.enabled)
                }

                VStack(alignment: .leading, spacing: 8) {
                    ForEach(suggestions, id: \.self) { text in
                        Button {
                            Task { await model.send(text: text, selection: workspace.selectionContext()) }
                        } label: {
                            Text(text)
                                .font(.callout)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 8)
                                .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .glassSurface(in: .rect(cornerRadius: 12), interactive: true)
                        .disabled(model.center.status(of: model.activeProvider)?.ready == false)
                    }
                }

                HStack(spacing: 8) {
                    shortcut("Compare versions", systemImage: "arrow.left.arrow.right", action: compare)
                    shortcut("Continue a terminal session", systemImage: "terminal", action: importSession)
                }
            }
            .padding(.horizontal, 16)
        }
    }
}

extension AssistantEmptyState {
    fileprivate func shortcut(_ title: String, systemImage: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(spacing: 6) {
                Image(systemName: systemImage)
                    .font(.system(size: 15, weight: .medium))
                    .foregroundStyle(.tint)
                Text(title)
                    .font(.caption)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, minHeight: 58)
            .padding(.horizontal, 8)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .glassSurface(in: .rect(cornerRadius: 12), interactive: true)
    }
}

// MARK: - Composer

private struct Composer: View {
    @Bindable var model: AssistantModel
    let workspace: WorkspaceModel
    @FocusState private var isFocused: Bool
    @State private var showsCommandRules = false

    private var thread: ThreadState? { model.selectedThread }
    private var isBusy: Bool { thread?.isBusy ?? false }
    private var providerReady: Bool { model.center.status(of: model.activeProvider)?.ready ?? true }
    private var canSend: Bool {
        !isBusy && providerReady && !model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            selectionChip
            VStack(alignment: .leading, spacing: 10) {
                TextField(placeholder, text: $model.draft, axis: .vertical)
                    .textFieldStyle(.plain)
                    .font(.body)
                    .lineLimit(2...10)
                    .focused($isFocused)
                    .onSubmit(send)
                HStack(spacing: 6) {
                    permissionMenu
                    Spacer(minLength: 4)
                    if let thread {
                        ContextGauge(thread: thread, compact: model.compact)
                    }
                    ModelPicker(model: model)
                    sendButton
                }
                .font(.callout)
            }
            .padding(.horizontal, 12)
            .padding(.top, 12)
            .padding(.bottom, 8)
            .glassSurface(in: .rect(cornerRadius: 18))
            .onTapGesture { isFocused = true }
        }
        .padding(12)
    }

    @ViewBuilder
    private var sendButton: some View {
        if isBusy {
            Button(action: model.stop) {
                Image(systemName: "stop.fill")
                    .font(.system(size: 10, weight: .bold))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .keyboardShortcut(".", modifiers: [.command])
            .help("Stop (⌘.)")
        } else {
            Button(action: send) {
                Image(systemName: "arrow.up")
                    .font(.system(size: 12, weight: .bold))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.glassProminent)
            .buttonBorderShape(.circle)
            .disabled(!canSend)
            .help("Send (Return)")
        }
    }

    private var placeholder: String {
        if workspace.pendingClip != nil { return "Ask about this clip…" }
        return workspace.showsReader ? "Ask about what you're reading…" : "Ask about this project…"
    }

    private func send() {
        guard canSend else { return }
        let selection = workspace.showsReader ? nil : workspace.selectionContext()
        let clip = workspace.pendingClip
        Task {
            if await model.send(selection: selection, clip: clip), let clip, workspace.pendingClip?.id == clip.id {
                workspace.pendingClip = nil
            }
        }
    }

    @ViewBuilder
    private var selectionChip: some View {
        if let clip = workspace.pendingClip {
            HStack(spacing: 6) {
                if let image = clip.image {
                    Image(nsImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fill)
                        .frame(width: 22, height: 16)
                        .clipShape(.rect(cornerRadius: 3))
                } else {
                    Image(systemName: "doc.text")
                }
                Text(clip.label).lineLimit(1).truncationMode(.tail)
                Button {
                    workspace.pendingClip = nil
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 8, weight: .bold))
                }
                .buttonStyle(.plain)
                .help("Don't send the clip")
            }
            .font(.caption)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(.tint.opacity(0.15), in: .capsule)
            .foregroundStyle(.tint)
            .help("Your clip from the reader is sent with the next message")
        } else if !workspace.showsReader, let document = workspace.activeDocument, let lines = document.cursor.selectedLines {
            let label = lines.count > 1 ? "\(document.name):\(lines.lowerBound)–\(lines.upperBound)" : "\(document.name):\(lines.lowerBound)"
            HStack(spacing: 6) {
                Image(systemName: "text.cursor")
                Text(label).lineLimit(1).truncationMode(.head)
                Button {
                    model.includeSelection.toggle()
                } label: {
                    Image(systemName: model.includeSelection ? "xmark" : "plus")
                        .font(.system(size: 8, weight: .bold))
                }
                .buttonStyle(.plain)
                .help(model.includeSelection ? "Don't send the selection" : "Send the selection")
            }
            .font(.caption.monospaced())
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(.tint.opacity(model.includeSelection ? 0.15 : 0.05), in: .capsule)
            .foregroundStyle(model.includeSelection ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .strikethrough(!model.includeSelection)
            .help(model.includeSelection ? "Your selection is sent as context" : "Selection not included")
        }
    }

    private var permissionMenu: some View {
        Menu {
            Picker("Permissions", selection: Binding(get: { model.activeLevel }, set: { model.setPermissionLevel($0) })) {
                ForEach(PermissionLevel.allCases) { level in
                    Label {
                        Text(level.title)
                        Text(level.summary)
                    } icon: {
                        Image(systemName: level.symbolName)
                    }
                    .tag(level)
                }
            }
            .pickerStyle(.inline)
            Divider()
            Button {
                showsCommandRules = true
            } label: {
                Label("Command Rules…", systemImage: "checklist")
            }
        } label: {
            HStack(spacing: 4) {
                Image(systemName: model.activeLevel.symbolName)
                Text(model.activeLevel.title)
                Image(systemName: "chevron.down")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.tertiary)
            }
            .foregroundStyle(model.activeLevel == .fullAccess ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .contentShape(.capsule)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("What the agent may do without asking: \(model.activeLevel.summary)")
        .sheet(isPresented: $showsCommandRules) {
            CommandRulesSheet(model: model)
        }
    }
}

/// Context-window usage ring, with a compact action.
private struct ContextGauge: View {
    let thread: ThreadState
    let compact: () -> Void
    @State private var isShowingDetails = false

    var body: some View {
        if let used = thread.contextUsed {
            let window = thread.contextWindow ?? 0
            let fraction = window > 0 ? min(Double(used) / Double(window), 1) : 0
            Button {
                isShowingDetails.toggle()
            } label: {
                HStack(spacing: 5) {
                    ZStack {
                        Circle().stroke(.primary.opacity(0.15), lineWidth: 2.5)
                        Circle()
                            .trim(from: 0, to: fraction)
                            .stroke(color(fraction), style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                    }
                    .frame(width: 13, height: 13)
                    Text(window > 0 ? "\(Int((fraction * 100).rounded()))%" : Self.tokens(used))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
            }
            .buttonStyle(.plain)
            .help("Context window usage")
            .popover(isPresented: $isShowingDetails, arrowEdge: .top) {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Context").font(.headline)
                    if window > 0 {
                        ProgressView(value: fraction).tint(color(fraction))
                        Text("\(Self.tokens(used)) of \(Self.tokens(window)) tokens")
                    } else {
                        Text("\(Self.tokens(used)) tokens used")
                    }
                    Text("Compacting summarizes the conversation so far to free up space.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    Button("Compact Now") {
                        isShowingDetails = false
                        compact()
                    }
                    .disabled(thread.isBusy)
                }
                .padding(14)
                .frame(width: 240)
            }
        }
    }

    private func color(_ fraction: Double) -> Color {
        fraction >= 0.85 ? .red : fraction >= 0.65 ? .orange : .accentColor
    }

    static func tokens(_ count: UInt64) -> String {
        count >= 1000 ? "\((Double(count) / 1000).formatted(.number.precision(.fractionLength(0...1))))k" : "\(count)"
    }
}
