import GlassboxCore
import SwiftUI

/// One entry in a conversation.
struct TranscriptItemView: View {
    let item: TranscriptItem

    var body: some View {
        switch item.content {
        case .userMessage(let text, let selection):
            UserMessageView(text: text, selection: selection)
        case .agentMessage(let text):
            MarkdownText(text: text)
                .frame(maxWidth: .infinity, alignment: .leading)
        case .reasoning(let text):
            ReasoningView(text: text, isLive: item.status == .inProgress)
        case .toolCall(let tool, let title, let detail, let output):
            ToolCallView(tool: tool, title: title, detail: detail, output: output, status: item.status)
        case .fileChanges(let changes):
            FileChangesView(changes: changes, status: item.status)
        case .error(let message):
            Label {
                Text(message).textSelection(.enabled)
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill")
            }
            .font(.callout)
            .foregroundStyle(.red)
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.red.opacity(0.1), in: .rect(cornerRadius: 10))
        case .notice(let text):
            Text(text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 2)
        }
    }
}

private struct UserMessageView: View {
    let text: String
    let selection: SelectionContext?

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            if let selection {
                Link(destination: FileReference(
                    path: selection.path,
                    lines: Int(selection.startLine)...Int(selection.endLine)
                ).url) {
                    Label(selection.label, systemImage: "text.cursor")
                        .font(.caption.monospaced())
                        .lineLimit(1)
                        .truncationMode(.head)
                }
                .foregroundStyle(.tint)
                .help("Selected code sent with this message")
            }
            Text(text)
                .textSelection(.enabled)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(.tint.opacity(0.22), in: .rect(cornerRadius: 14))
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, 32)
    }
}

extension SelectionContext {
    var label: String {
        let name = (path as NSString).lastPathComponent
        return startLine == endLine ? "\(name):\(startLine)" : "\(name):\(startLine)–\(endLine)"
    }
}

private struct ReasoningView: View {
    let text: String
    let isLive: Bool
    @State private var isExpanded = false

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            Text(text.trimmingCharacters(in: .whitespacesAndNewlines))
                .font(.callout)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 4)
        } label: {
            Label(isLive ? "Thinking…" : "Thought", systemImage: "brain")
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                .symbolEffect(.pulse, isActive: isLive)
        }
    }
}

private struct ToolCallView: View {
    let tool: ToolKind
    let title: String
    let detail: String?
    let output: String?
    let status: ItemStatus
    @State private var isExpanded = false

    private var hasBody: Bool { detail?.isEmpty == false || output?.isEmpty == false }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                if hasBody { withAnimation(.snappy) { isExpanded.toggle() } }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: tool.symbolName)
                        .frame(width: 16)
                        .foregroundStyle(.secondary)
                    Text(title)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 4)
                    StatusBadge(status: status)
                    if hasBody {
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.tertiary)
                            .rotationEffect(.degrees(isExpanded ? 90 : 0))
                    }
                }
                .font(.callout)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)

            if isExpanded {
                if let detail, !detail.isEmpty {
                    MonospacedBox(text: detail)
                }
                if let output, !output.isEmpty {
                    MonospacedBox(text: output, maxHeight: 220)
                }
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.primary.opacity(0.05), in: .rect(cornerRadius: 10))
    }
}

private struct StatusBadge: View {
    let status: ItemStatus

    var body: some View {
        switch status {
        case .inProgress:
            ProgressView().controlSize(.mini)
        case .completed:
            Image(systemName: "checkmark").font(.caption2.weight(.bold)).foregroundStyle(.green)
        case .failed:
            Image(systemName: "xmark").font(.caption2.weight(.bold)).foregroundStyle(.red)
        case .declined:
            Text("Declined").font(.caption2).foregroundStyle(.orange)
        }
    }
}

private struct MonospacedBox: View {
    let text: String
    var maxHeight: CGFloat = 160

    var body: some View {
        ScrollView([.vertical, .horizontal]) {
            Text(text)
                .font(.system(.caption, design: .monospaced))
                .textSelection(.enabled)
                .fixedSize()
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(maxHeight: maxHeight)
        .fixedSize(horizontal: false, vertical: true)
        .background(.black.opacity(0.15), in: .rect(cornerRadius: 8))
    }
}

private struct FileChangesView: View {
    let changes: [FileChange]
    let status: ItemStatus

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Label(changes.count == 1 ? "Edited 1 file" : "Edited \(changes.count) files", systemImage: "pencil")
                    .font(.callout.weight(.medium))
                Spacer()
                StatusBadge(status: status)
            }
            ForEach(changes, id: \.self) { change in
                FileChangeRow(change: change)
            }
        }
        .padding(10)
        .background(.primary.opacity(0.05), in: .rect(cornerRadius: 10))
    }
}

private struct FileChangeRow: View {
    let change: FileChange
    @State private var isExpanded = false

    private var stats: (added: Int, removed: Int) {
        var added = 0
        var removed = 0
        for line in change.diff.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.hasPrefix("+"), !line.hasPrefix("+++") { added += 1 }
            if line.hasPrefix("-"), !line.hasPrefix("---") { removed += 1 }
        }
        return (added, removed)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(change.kind.label)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(change.kind.tint)
                    .frame(width: 52, alignment: .leading)
                Link(change.path, destination: FileReference(path: change.path, lines: nil).url)
                    .font(.caption.monospaced())
                    .lineLimit(1)
                    .truncationMode(.head)
                Spacer(minLength: 4)
                if !change.diff.isEmpty {
                    let stats = stats
                    Text("+\(stats.added)").foregroundStyle(.green)
                    Text("−\(stats.removed)").foregroundStyle(.red)
                    Button {
                        withAnimation(.snappy) { isExpanded.toggle() }
                    } label: {
                        Image(systemName: "chevron.right")
                            .rotationEffect(.degrees(isExpanded ? 90 : 0))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.tertiary)
                    .help(isExpanded ? "Hide diff" : "Show diff")
                }
            }
            .font(.caption.monospacedDigit())
            if isExpanded {
                DiffView(diff: change.diff)
            }
        }
    }
}

private struct DiffView: View {
    let diff: String

    var body: some View {
        ScrollView([.vertical, .horizontal]) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(diff.split(separator: "\n", omittingEmptySubsequences: false).enumerated()), id: \.offset) { _, line in
                    Text(line.isEmpty ? " " : String(line))
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(color(for: line))
                        .padding(.horizontal, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(background(for: line))
                }
            }
            .fixedSize()
            .padding(.vertical, 6)
        }
        .frame(maxHeight: 280)
        .fixedSize(horizontal: false, vertical: true)
        .background(.black.opacity(0.15), in: .rect(cornerRadius: 8))
        .textSelection(.enabled)
    }

    private func color(for line: Substring) -> Color {
        if line.hasPrefix("@@") { return .cyan }
        if line.hasPrefix("+++") || line.hasPrefix("---") { return .secondary }
        if line.hasPrefix("+") { return .green }
        if line.hasPrefix("-") { return .red }
        return .primary.opacity(0.8)
    }

    private func background(for line: Substring) -> Color {
        if line.hasPrefix("+"), !line.hasPrefix("+++") { return .green.opacity(0.08) }
        if line.hasPrefix("-"), !line.hasPrefix("---") { return .red.opacity(0.08) }
        return .clear
    }
}

/// An agent waiting for approval.
struct PermissionCard: View {
    let request: PermissionRequest
    let respond: (PermissionDecision) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: request.tool.symbolName)
                    .foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Allow this?")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)
                    Text(request.title)
                        .font(.callout.weight(.medium))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            if let detail = request.detail, !detail.isEmpty {
                MonospacedBox(text: detail, maxHeight: 140)
            }
            HStack(spacing: 8) {
                Button("Deny", role: .destructive) { respond(.deny) }
                    .keyboardShortcut(.escape, modifiers: [])
                Spacer()
                Button("Always Allow") { respond(.allowForSession) }
                    .help("Allow this kind of action for the rest of this session")
                Button("Allow") { respond(.allowOnce) }
                    .buttonStyle(.glassProminent)
                    .keyboardShortcut(.return, modifiers: [.command])
            }
            .controlSize(.small)
        }
        .padding(12)
        .glassEffect(.regular.tint(.orange.opacity(0.12)), in: .rect(cornerRadius: 14))
    }
}
