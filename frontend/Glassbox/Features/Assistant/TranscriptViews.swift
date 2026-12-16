import GlassboxCore
import SwiftUI

/// One entry in a conversation.
struct TranscriptItemView: View {
    let item: TranscriptItem

    var body: some View {
        switch item.content {
        case .userMessage(let text, let selection, let clip):
            UserMessageView(text: text, selection: selection, clip: clip)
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
        case .checkpoint(_, _, let files, let reverted):
            CheckpointCard(itemID: item.id, files: files, reverted: reverted)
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
    let clip: ReadingClip?

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            if let clip {
                ClipAttachmentView(clip: clip)
            }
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
    /// Allow now and add an "always allow" rule for matching commands in this project.
    var allowRule: ((String) -> Void)?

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
                if let rule = request.suggestedRule, let allowRule {
                    Menu("Always Allow") {
                        Button {
                            allowRule(rule)
                        } label: {
                            Text("Always allow `\(rule)` in this project")
                        }
                        Button("Allow for this session") { respond(.allowForSession) }
                    } primaryAction: {
                        allowRule(rule)
                    }
                    .fixedSize()
                    .help("Allow `\(rule)` from now on in this project (edit rules from the permissions menu)")
                } else {
                    Button("Always Allow") { respond(.allowForSession) }
                        .help("Allow this kind of action for the rest of this session")
                }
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

// MARK: - Activity

/// What the transcript shows: messages, edits and notices stand alone; each run of tool calls
/// and thinking between them folds into one activity row.
enum TranscriptRow: Identifiable {
    case item(TranscriptItem)
    case activity(id: String, items: [TranscriptItem])

    var id: String {
        switch self {
        case .item(let item): item.id
        case .activity(let id, _): "activity-\(id)"
        }
    }

    static func rows(for items: [TranscriptItem]) -> [TranscriptRow] {
        var rows: [TranscriptRow] = []
        var run: [TranscriptItem] = []
        func flush() {
            guard let first = run.first else { return }
            rows.append(.activity(id: first.id, items: run))
            run = []
        }
        for item in items {
            if item.isActivity {
                run.append(item)
            } else {
                flush()
                rows.append(.item(item))
            }
        }
        flush()
        return rows
    }
}

extension TranscriptItem {
    /// Exploration the user doesn't need to read step by step.
    var isActivity: Bool {
        switch content {
        case .reasoning: true
        case .toolCall(let tool, _, _, _): ![.edit, .delete, .move].contains(tool)
        default: false
        }
    }
}

/// A run of reads, searches, commands and thinking as one row: a live progress line while the
/// agent works, a one-line summary afterwards. Expands to show every step.
struct ActivityGroupView: View {
    let items: [TranscriptItem]
    let isLive: Bool
    @State private var isExpanded = false

    private struct Tally {
        var files = Set<String>()
        var searches = 0
        var commands = 0
        var others = 0
        var thoughts = 0
        var failed = 0

        var parts: [String] {
            var parts: [String] = []
            if !files.isEmpty { parts.append(files.count == 1 ? "1 file" : "\(files.count) files") }
            if searches > 0 { parts.append(searches == 1 ? "1 search" : "\(searches) searches") }
            if commands > 0 { parts.append(commands == 1 ? "1 command" : "\(commands) commands") }
            if others > 0 { parts.append(others == 1 ? "1 tool" : "\(others) tools") }
            return parts
        }
    }

    private var tally: Tally {
        var tally = Tally()
        for item in items {
            if item.status == .failed || item.status == .declined { tally.failed += 1 }
            switch item.content {
            case .reasoning:
                tally.thoughts += 1
            case .toolCall(let tool, let title, let detail, _):
                switch tool {
                case .read: tally.files.insert(detail ?? title)
                case .search: tally.searches += 1
                case .execute: tally.commands += 1
                case .think: tally.thoughts += 1
                default: tally.others += 1
                }
            default:
                break
            }
        }
        return tally
    }

    /// "Reading main.py", "Searching", "Thinking"… for the newest step.
    private var liveHeadline: (symbol: String, text: String) {
        guard let last = items.last else { return ("ellipsis", "Working") }
        switch last.content {
        case .reasoning:
            return ("brain", "Thinking")
        case .toolCall(let tool, let title, let detail, _):
            let target = detail.map { ($0 as NSString).lastPathComponent }
            switch tool {
            case .read: return (tool.symbolName, target.map { "Reading \($0)" } ?? "Reading files")
            case .search: return (tool.symbolName, "Searching the code")
            case .execute: return (tool.symbolName, "Running \(title)")
            case .fetch: return (tool.symbolName, "Fetching \(target ?? "a page")")
            case .think: return ("brain", "Thinking")
            default: return (tool.symbolName, title)
            }
        default:
            return ("ellipsis", "Working")
        }
    }

    var body: some View {
        let tally = tally
        let parts = tally.parts
        VStack(alignment: .leading, spacing: 8) {
            Button {
                withAnimation(.snappy) { isExpanded.toggle() }
            } label: {
                HStack(spacing: 9) {
                    let live = liveHeadline
                    Image(systemName: isLive ? live.symbol : "checkmark.circle")
                        .font(.callout)
                        .foregroundStyle(isLive ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                        .symbolEffect(.pulse, isActive: isLive)
                        .contentTransition(.symbolEffect(.replace))
                        .frame(width: 18)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(isLive ? live.text : doneHeadline(parts: parts, tally: tally))
                            .font(.callout.weight(.medium))
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .contentTransition(.opacity)
                        if isLive, !parts.isEmpty {
                            Text(parts.joined(separator: " · "))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                                .contentTransition(.numericText())
                        } else if !isLive, tally.failed > 0 {
                            Text("\(tally.failed) didn't go through")
                                .font(.caption)
                                .foregroundStyle(.orange)
                        }
                    }
                    Spacer(minLength: 4)
                    Image(systemName: "chevron.right")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.tertiary)
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .help(isExpanded ? "Hide steps" : "Show every step (\(items.count))")

            if isLive {
                ActivityProgressBar()
            }

            if isExpanded {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(items, id: \.id) { item in
                        TranscriptItemView(item: item)
                    }
                }
                .transition(.opacity)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(.primary.opacity(0.045), in: .rect(cornerRadius: 10))
        .animation(.snappy, value: isLive)
    }

    private func doneHeadline(parts: [String], tally: Tally) -> String {
        if parts.isEmpty { return tally.thoughts > 0 ? "Thought it through" : "Done" }
        return "Explored " + parts.joined(separator: ", ")
    }
}

/// Indeterminate progress: a soft highlight sliding along a hairline.
struct ActivityProgressBar: View {
    var body: some View {
        TimelineView(.animation) { context in
            let period = 1.6
            let phase = context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: period) / period
            GeometryReader { proxy in
                let width = proxy.size.width
                let band = max(width * 0.35, 40)
                ZStack(alignment: .leading) {
                    Capsule().fill(.primary.opacity(0.08))
                    Capsule()
                        .fill(.tint)
                        .frame(width: band)
                        .mask(LinearGradient(colors: [.clear, .black, .clear], startPoint: .leading, endPoint: .trailing))
                        .offset(x: (width + band) * phase - band)
                }
                .clipShape(.capsule)
            }
        }
        .frame(height: 3)
        .accessibilityLabel("Working")
    }
}

/// Bottom-of-transcript status while a turn runs and no activity row is showing progress.
struct WorkingIndicator: View {
    let text: String
    @State private var started = Date()

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Image(systemName: "sparkle")
                    .foregroundStyle(.tint)
                    .symbolEffect(.pulse)
                Text(text)
                    .font(.callout.weight(.medium))
                Spacer()
                TimelineView(.periodic(from: started, by: 1)) { context in
                    Text(Duration.seconds(context.date.timeIntervalSince(started).rounded()), format: .time(pattern: .minuteSecond))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
            ActivityProgressBar()
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(.primary.opacity(0.045), in: .rect(cornerRadius: 10))
    }
}

/// A reading clip sent with a message: its picture and where it came from.
private struct ClipAttachmentView: View {
    let clip: ReadingClip
    @Environment(\.openInReader) private var openInReader
    @State private var image: NSImage?

    var body: some View {
        VStack(alignment: .trailing, spacing: 4) {
            if let image, image.size.width > 0, image.size.height > 0 {
                let scale = min(260 / image.size.width, 160 / image.size.height, 1)
                Image(nsImage: image)
                    .resizable()
                    .frame(width: image.size.width * scale, height: image.size.height * scale)
                    .clipShape(.rect(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
            }
            Button {
                if let address = clip.sourceUrl { openInReader?(address) }
            } label: {
                Label {
                    Text(caption).lineLimit(1).truncationMode(.middle)
                } icon: {
                    Image(systemName: clip.wholeArticle ? "doc.text" : "scissors")
                }
                .font(.caption)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.tint)
            .disabled(clip.sourceUrl == nil || openInReader == nil)
            .help(clip.sourceUrl.map { "Open \($0) in the reader" } ?? "")
        }
        .task(id: clip.imagePath) {
            guard let path = clip.imagePath else { return }
            image = await Task.detached { NSImage(contentsOfFile: path) }.value
        }
    }

    private var caption: String {
        if clip.wholeArticle { return "Whole article · \(clip.sourceTitle)" }
        if let section = clip.section, !section.isEmpty { return "\(section) · \(clip.sourceTitle)" }
        return clip.sourceTitle
    }
}

extension EnvironmentValues {
    /// Opens a web address or PDF path in the workspace's reader.
    @Entry var openInReader: ((String) -> Void)?
}
