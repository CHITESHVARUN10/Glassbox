import GlassboxCore
import SwiftUI

/// The AI assistant: per-project chats with Codex, Claude Code or Antigravity.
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
                delete: { isConfirmingDelete = true }
            )
            Divider().opacity(0.4)
            if let thread = model.selectedThread, !thread.items.isEmpty || thread.isBusy {
                TranscriptView(thread: thread)
            } else {
                AssistantEmptyState(model: model, workspace: workspace)
            }
            if let thread = model.selectedThread, !thread.permissions.isEmpty {
                VStack(spacing: 8) {
                    ForEach(thread.permissions, id: \.id) { request in
                        PermissionCard(request: request) { model.respond(to: request, with: $0) }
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

// MARK: - Header

private struct AssistantHeader: View {
    let model: AssistantModel
    let rename: () -> Void
    let delete: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            threadMenu
            Spacer(minLength: 4)
            RateLimitChips(windows: model.center.rateLimits[model.activeProvider] ?? [])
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
            Section("New Chat") {
                ForEach(AgentProvider.allCases) { provider in
                    let status = model.center.status(of: provider)
                    Button {
                        model.startDraftThread(provider: provider)
                    } label: {
                        Label(provider.displayName, systemImage: provider.symbolName)
                        if let status, !status.ready {
                            Text(status.note ?? "Not available")
                        }
                    }
                    .disabled(status.map { !$0.ready } ?? false)
                }
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: model.activeProvider.symbolName)
                    .foregroundStyle(.tint)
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

/// 5-hour / weekly usage for the active provider.
private struct RateLimitChips: View {
    let windows: [RateLimitWindow]

    var body: some View {
        HStack(spacing: 4) {
            ForEach(windows, id: \.label) { window in
                let used = min(max(window.usedPercent, 0), 100)
                HStack(spacing: 4) {
                    Text(shortLabel(window.label))
                        .foregroundStyle(.secondary)
                    Text("\(Int(used.rounded()))%")
                        .monospacedDigit()
                        .foregroundStyle(color(for: used))
                }
                .font(.caption2.weight(.medium))
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
                .background(alignment: .leading) {
                    GeometryReader { proxy in
                        Capsule()
                            .fill(color(for: used).opacity(0.18))
                            .frame(width: proxy.size.width * used / 100)
                    }
                }
                .background(.primary.opacity(0.06), in: .capsule)
                .clipShape(.capsule)
                .help(help(for: window))
            }
        }
    }

    private func shortLabel(_ label: String) -> String {
        switch label {
        case "5-hour": "5h"
        case "Weekly": "Week"
        default: label
        }
    }

    private func color(for used: Double) -> Color {
        used >= 90 ? .red : used >= 70 ? .orange : .green
    }

    private func help(for window: RateLimitWindow) -> String {
        var text = "\(window.label) limit: \(Int(window.usedPercent.rounded()))% used"
        if let reset = window.resetDate {
            text += ", resets \(reset.formatted(.relative(presentation: .named)))"
        }
        return text
    }
}

// MARK: - Transcript

private struct TranscriptView: View {
    let thread: ThreadState

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                ForEach(thread.items, id: \.id) { item in
                    TranscriptItemView(item: item)
                }
                if thread.isBusy {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text(thread.activity == .starting ? "Starting \(thread.thread.provider.displayName)…" : "Working…")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 4)
                }
            }
            .padding(14)
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
        .id(thread.id)
    }
}

// MARK: - Empty state

private struct AssistantEmptyState: View {
    let model: AssistantModel
    let workspace: WorkspaceModel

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

                providerPicker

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
                        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 12))
                        .disabled(model.center.status(of: model.activeProvider)?.ready == false)
                    }
                }
            }
            .padding(.horizontal, 16)
        }
    }

    @ViewBuilder
    private var providerPicker: some View {
        if model.selectedThread == nil {
            HStack(spacing: 6) {
                ForEach(AgentProvider.allCases) { provider in
                    let selected = provider == model.activeProvider
                    let ready = model.center.status(of: provider)?.ready
                    Button {
                        model.startDraftThread(provider: provider)
                    } label: {
                        Label(provider.displayName, systemImage: provider.symbolName)
                            .font(.caption.weight(.medium))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .foregroundStyle(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            .background(selected ? AnyShapeStyle(.tint.opacity(0.18)) : AnyShapeStyle(.clear), in: .capsule)
                            .opacity(ready == false ? 0.5 : 1)
                            .contentShape(.capsule)
                    }
                    .buttonStyle(.plain)
                    .help(model.center.status(of: provider).map { status in
                        status.ready ? "\(provider.displayName) \(status.version ?? "")" : (status.note ?? "Not available")
                    } ?? "Checking…")
                }
            }
            if model.center.isDetectingProviders {
                ProgressView().controlSize(.small)
            }
        } else if let thread = model.selectedThread {
            Label("\(thread.thread.provider.displayName) · \(thread.thread.permissionLevel.title)", systemImage: thread.thread.provider.symbolName)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }
}

// MARK: - Composer

private struct Composer: View {
    @Bindable var model: AssistantModel
    let workspace: WorkspaceModel
    @FocusState private var isFocused: Bool

    private var thread: ThreadState? { model.selectedThread }
    private var isBusy: Bool { thread?.isBusy ?? false }
    private var providerReady: Bool { model.center.status(of: model.activeProvider)?.ready ?? true }
    private var canSend: Bool {
        !isBusy && providerReady && !model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            selectionChip
            HStack(alignment: .bottom, spacing: 8) {
                TextField(placeholder, text: $model.draft, axis: .vertical)
                    .textFieldStyle(.plain)
                    .lineLimit(1...8)
                    .focused($isFocused)
                    .onSubmit(send)
                if isBusy {
                    Button(action: model.stop) {
                        Image(systemName: "stop.fill")
                            .font(.system(size: 10, weight: .bold))
                            .frame(width: 22, height: 22)
                    }
                    .buttonStyle(.glassProminent)
                    .buttonBorderShape(.circle)
                    .keyboardShortcut(".", modifiers: [.command])
                    .help("Stop (⌘.)")
                } else {
                    Button(action: send) {
                        Image(systemName: "arrow.up")
                            .font(.system(size: 12, weight: .bold))
                            .frame(width: 22, height: 22)
                    }
                    .buttonStyle(.glassProminent)
                    .buttonBorderShape(.circle)
                    .disabled(!canSend)
                    .help("Send (Return)")
                }
            }
            .padding(10)
            .glassEffect(.regular, in: .rect(cornerRadius: 16))

            HStack(spacing: 10) {
                permissionMenu
                Spacer()
                if let thread {
                    ContextGauge(thread: thread, compact: model.compact)
                }
            }
            .font(.caption)
        }
        .padding(12)
    }

    private var placeholder: String {
        "Ask \(model.activeProvider.displayName) about this project…"
    }

    private func send() {
        guard canSend else { return }
        let selection = workspace.selectionContext()
        Task { await model.send(selection: selection) }
    }

    @ViewBuilder
    private var selectionChip: some View {
        if let document = workspace.activeDocument, let lines = document.cursor.selectedLines {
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
        } label: {
            Label(model.activeLevel.title, systemImage: model.activeLevel.symbolName)
                .foregroundStyle(model.activeLevel == .fullAccess ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .help("What the agent may do without asking: \(model.activeLevel.summary)")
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
