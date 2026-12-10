import GlassboxCore
import SwiftUI

/// A turn's checkpoint opened for review above the editor.
struct ChangeReview: Identifiable, Equatable {
    let id = UUID()
    let threadID: String
    let itemID: String
    var selectedPath: String?
}

/// Review and revert actions for checkpoint cards in the transcript (set by the assistant panel,
/// which knows the thread).
struct CheckpointActions {
    let review: (_ itemID: String, _ path: String?) -> Void
    let revert: (_ itemID: String, _ paths: [String]?) -> Void
}

extension EnvironmentValues {
    @Entry var checkpointActions: CheckpointActions?
}

/// Transcript card: the files a turn changed, with review and one-click revert.
struct CheckpointCard: View {
    @Environment(\.checkpointActions) private var actions
    let itemID: String
    let files: [CheckpointFile]
    let reverted: [String]
    @State private var confirmingRevert = false

    private var pending: [CheckpointFile] {
        files.filter { !reverted.contains($0.path) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: pending.isEmpty ? "arrow.uturn.backward.circle.fill" : "checkmark.seal.fill")
                    .foregroundStyle(pending.isEmpty ? Color.secondary : Color.green)
                Text(title)
                    .font(.callout.weight(.medium))
                Spacer(minLength: 4)
                let added = files.reduce(0) { $0 + Int($1.additions) }
                let removed = files.reduce(0) { $0 + Int($1.deletions) }
                Text("+\(added)").foregroundStyle(.green)
                Text("−\(removed)").foregroundStyle(.red)
            }
            .font(.caption.monospacedDigit())

            VStack(alignment: .leading, spacing: 3) {
                ForEach(files.prefix(8), id: \.path) { file in
                    Button {
                        actions?.review(itemID, file.path)
                    } label: {
                        CheckpointFileRow(file: file, isReverted: reverted.contains(file.path))
                    }
                    .buttonStyle(.plain)
                    .help("Review the changes to \(file.path)")
                }
                if files.count > 8 {
                    Text("and \(files.count - 8) more")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            HStack(spacing: 8) {
                Button {
                    actions?.review(itemID, nil)
                } label: {
                    Label("Review", systemImage: "doc.text.magnifyingglass")
                }
                Spacer()
                if !pending.isEmpty {
                    Button(role: .destructive) {
                        confirmingRevert = true
                    } label: {
                        Label("Revert", systemImage: "arrow.uturn.backward")
                    }
                    .help("Put these files back the way they were before this turn")
                }
            }
            .controlSize(.small)
            .buttonStyle(.glass)
        }
        .padding(10)
        .background(.primary.opacity(0.05), in: .rect(cornerRadius: 10))
        .confirmationDialog(
            pending.count == 1 ? "Revert 1 file?" : "Revert \(pending.count) files?",
            isPresented: $confirmingRevert
        ) {
            Button("Revert", role: .destructive) { actions?.revert(itemID, nil) }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("They go back to how they were before this turn. Files the agent created are deleted. Later edits to these files are lost.")
        }
    }

    private var title: String {
        if pending.isEmpty { return "Changes reverted" }
        return files.count == 1 ? "Changed 1 file" : "Changed \(files.count) files"
    }
}

private struct CheckpointFileRow: View {
    let file: CheckpointFile
    let isReverted: Bool

    var body: some View {
        HStack(spacing: 6) {
            Text(file.kind.label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(isReverted ? .secondary : file.kind.tint)
                .frame(width: 52, alignment: .leading)
            Text(file.path)
                .font(.caption.monospaced())
                .lineLimit(1)
                .truncationMode(.head)
                .strikethrough(isReverted)
                .foregroundStyle(isReverted ? .secondary : .primary)
            Spacer(minLength: 4)
            if isReverted {
                Text("Reverted").font(.caption2).foregroundStyle(.secondary)
            } else if file.binary {
                Text("binary").font(.caption2).foregroundStyle(.secondary)
            } else {
                Text("+\(file.additions)").foregroundStyle(.green)
                Text("−\(file.deletions)").foregroundStyle(.red)
            }
        }
        .font(.caption.monospacedDigit())
        .contentShape(.rect)
    }
}

/// The review panel above the editor: changed files on the left, the selected file's diff on
/// the right, with per-file and whole-turn revert.
struct ChangesPanel: View {
    let review: ChangeReview
    let workspace: WorkspaceModel
    @State private var diff = ""
    @State private var isLoading = false
    @State private var loadError: String?
    @State private var confirmingRevertAll = false

    /// Live checkpoint contents (reverted paths update as you revert).
    private var checkpoint: (files: [CheckpointFile], reverted: [String])? {
        guard let thread = workspace.assistant.threads.first(where: { $0.id == review.threadID }),
              let item = thread.items.first(where: { $0.id == review.itemID }),
              case .checkpoint(_, _, let files, let reverted) = item.content else { return nil }
        return (files, reverted)
    }

    private var selectedPath: String? {
        review.selectedPath ?? checkpoint?.files.first?.path
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.5)
            if let checkpoint {
                HSplitView {
                    fileList(checkpoint)
                        .frame(minWidth: 180, idealWidth: 240, maxWidth: 360)
                    diffPane(checkpoint)
                        .frame(minWidth: 280)
                }
            } else {
                ContentUnavailableView("Checkpoint Unavailable", systemImage: "clock.badge.questionmark")
            }
        }
        .task(id: "\(review.itemID)|\(selectedPath ?? "")|\(checkpoint?.reverted.count ?? 0)") {
            await loadDiff()
        }
        .confirmationDialog("Revert every file from this turn?", isPresented: $confirmingRevertAll) {
            Button("Revert All", role: .destructive) {
                Task { await workspace.revert(threadID: review.threadID, itemID: review.itemID, paths: nil) }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Files go back to how they were before this turn; files the agent created are deleted.")
        }
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image(systemName: "clock.arrow.trianglehead.counterclockwise.rotate.90")
                .foregroundStyle(.secondary)
            Text("Changes from this turn")
                .font(.callout.weight(.semibold))
            if let checkpoint {
                Text("\(checkpoint.files.count) files")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if let checkpoint, checkpoint.files.contains(where: { !checkpoint.reverted.contains($0.path) }) {
                Button(role: .destructive) {
                    confirmingRevertAll = true
                } label: {
                    Label("Revert All", systemImage: "arrow.uturn.backward")
                }
            }
            Button {
                withAnimation(.snappy) { workspace.changes = nil }
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(.borderless)
            .help("Close")
        }
        .controlSize(.small)
        .buttonStyle(.glass)
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(.bar)
    }

    private func fileList(_ checkpoint: (files: [CheckpointFile], reverted: [String])) -> some View {
        List(selection: Binding(
            get: { selectedPath },
            set: { path in workspace.changes?.selectedPath = path }
        )) {
            ForEach(checkpoint.files, id: \.path) { file in
                CheckpointFileRow(file: file, isReverted: checkpoint.reverted.contains(file.path))
                    .tag(file.path)
            }
        }
        .listStyle(.sidebar)
        .scrollContentBackground(.hidden)
    }

    @ViewBuilder
    private func diffPane(_ checkpoint: (files: [CheckpointFile], reverted: [String])) -> some View {
        VStack(spacing: 0) {
            if let path = selectedPath, let file = checkpoint.files.first(where: { $0.path == path }) {
                HStack(spacing: 8) {
                    Text(path)
                        .font(.caption.monospaced())
                        .lineLimit(1)
                        .truncationMode(.head)
                    Spacer()
                    if file.kind != .delete, !checkpoint.reverted.contains(path) || file.kind != .add {
                        Button("Open") {
                            Task { await workspace.openFile(at: path) }
                        }
                    }
                    if !checkpoint.reverted.contains(path) {
                        Button("Revert File", role: .destructive) {
                            Task { await workspace.revert(threadID: review.threadID, itemID: review.itemID, paths: [path]) }
                        }
                        .help(file.kind == .add ? "Delete this new file" : "Restore this file from before the turn")
                    }
                }
                .controlSize(.small)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                Divider().opacity(0.4)
            }
            ZStack {
                if let loadError {
                    Text(loadError).font(.caption).foregroundStyle(.secondary).padding()
                } else if isLoading && diff.isEmpty {
                    ProgressView()
                } else if diff.isEmpty {
                    Text("No textual changes.").font(.caption).foregroundStyle(.secondary)
                } else {
                    UnifiedDiffView(diff: diff)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func loadDiff() async {
        guard let path = selectedPath else { diff = ""; return }
        isLoading = true
        defer { isLoading = false }
        do {
            diff = try await workspace.checkpointDiff(threadID: review.threadID, itemID: review.itemID, path: path)
            loadError = nil
        } catch {
            loadError = error.userMessage
        }
    }
}

/// A unified diff with line numbers and colored additions / removals.
struct UnifiedDiffView: View {
    @Environment(ThemeStore.self) private var themeStore
    let diff: String

    private struct Line: Identifiable {
        let id: Int
        let text: String
        let old: Int?
        let new: Int?
        let kind: Character
    }

    private var lines: [Line] {
        var result: [Line] = []
        var oldLine = 0
        var newLine = 0
        var inHunk = false
        let rawLines = diff.split(separator: "\n", omittingEmptySubsequences: false)
        for (index, raw) in rawLines.enumerated() {
            let text = String(raw)
            if text.isEmpty && index == rawLines.count - 1 { break }
            if text.hasPrefix("@@") {
                // @@ -a,b +c,d @@
                let numbers = text.split(separator: " ")
                oldLine = Int(numbers.dropFirst().first?.dropFirst().split(separator: ",").first ?? "") ?? 0
                newLine = Int(numbers.dropFirst(2).first?.dropFirst().split(separator: ",").first ?? "") ?? 0
                inHunk = true
                result.append(Line(id: index, text: text, old: nil, new: nil, kind: "@"))
            } else if !inHunk {
                continue // file headers
            } else if text.hasPrefix("+") {
                result.append(Line(id: index, text: String(text.dropFirst()), old: nil, new: newLine, kind: "+"))
                newLine += 1
            } else if text.hasPrefix("-") {
                result.append(Line(id: index, text: String(text.dropFirst()), old: oldLine, new: nil, kind: "-"))
                oldLine += 1
            } else if text.hasPrefix("\\") {
                result.append(Line(id: index, text: text, old: nil, new: nil, kind: "\\"))
            } else {
                result.append(Line(id: index, text: String(text.dropFirst()), old: oldLine, new: newLine, kind: " "))
                oldLine += 1
                newLine += 1
            }
        }
        return result
    }

    var body: some View {
        let font = Font(themeStore.codeFont(size: max(10, themeStore.editorFontSize - 1)))
        ScrollView([.vertical, .horizontal]) {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(lines) { line in
                    HStack(spacing: 0) {
                        Text(line.old.map(String.init) ?? "")
                            .frame(width: 40, alignment: .trailing)
                        Text(line.new.map(String.init) ?? "")
                            .frame(width: 40, alignment: .trailing)
                        Text(line.kind == "@" || line.kind == "\\" ? "" : String(line.kind))
                            .frame(width: 18)
                        Text(line.text.isEmpty ? " " : line.text)
                            .foregroundStyle(color(line.kind))
                            .fixedSize()
                    }
                    .foregroundStyle(.secondary)
                    .padding(.vertical, line.kind == "@" ? 3 : 0)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(background(line.kind))
                }
            }
            .font(font)
            .padding(.vertical, 6)
            .textSelection(.enabled)
        }
        .background(Color(nsColor: themeStore.theme.editorBackground))
    }

    private func color(_ kind: Character) -> Color {
        switch kind {
        case "@": .cyan
        case "+": .green
        case "-": .red
        case "\\": .secondary
        default: Color(nsColor: themeStore.theme.text)
        }
    }

    private func background(_ kind: Character) -> Color {
        switch kind {
        case "+": .green.opacity(0.1)
        case "-": .red.opacity(0.1)
        case "@": .cyan.opacity(0.06)
        default: .clear
        }
    }
}
