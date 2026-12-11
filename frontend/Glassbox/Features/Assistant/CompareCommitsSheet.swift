import GlassboxCore
import SwiftUI

/// Pick two commits (or a commit and the working tree) and have the agent explain how the
/// system changed, with a before/after diagram.
struct CompareCommitsSheet: View {
    let model: AssistantModel
    @Environment(\.dismiss) private var dismiss

    @State private var commits: [GitCommit]?
    @State private var loadError: String?
    @State private var before: String?
    /// `nil`: the working tree.
    @State private var after: String?
    @State private var files: [GitChangedFile]?
    @State private var filesError: String?
    @State private var focus = ""
    @State private var isSending = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Compare Versions")
                    .font(.title3.weight(.semibold))
                Text("See how the system changed between two commits. The agent reads the diff and draws the before and after side by side, marking what was added, removed or changed.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let loadError {
                ContentUnavailableView("Couldn't read the history", systemImage: "exclamationmark.triangle", description: Text(loadError))
            } else if let commits {
                if commits.isEmpty {
                    ContentUnavailableView(
                        "No history to compare",
                        systemImage: "clock.arrow.circlepath",
                        description: Text("This folder isn't a git repository, or it has no commits yet.")
                    )
                } else {
                    form(commits)
                }
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, minHeight: 200)
            }
            footer
        }
        .padding(20)
        .frame(width: 600)
        .task { await load() }
        .task(id: RangeKey(before: before, after: after)) { await loadFiles() }
    }

    // MARK: Form

    private func form(_ commits: [GitCommit]) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                preset("Last commit", systemImage: "arrow.uturn.backward", enabled: commits.count > 1) {
                    before = commits[1].sha
                    after = commits[0].sha
                }
                preset("Uncommitted changes", systemImage: "pencil.and.outline", enabled: true) {
                    before = commits[0].sha
                    after = nil
                }
                preset("Last 5 commits", systemImage: "clock.arrow.circlepath", enabled: commits.count > 5) {
                    before = commits[5].sha
                    after = commits[0].sha
                }
            }

            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 10) {
                GridRow {
                    Text("Before")
                        .foregroundStyle(.secondary)
                    Picker("Before", selection: $before) {
                        ForEach(commits, id: \.sha) { commit in
                            Text(Self.title(commit)).tag(Optional(commit.sha))
                        }
                    }
                    .labelsHidden()
                }
                GridRow {
                    Text("After")
                        .foregroundStyle(.secondary)
                    Picker("After", selection: $after) {
                        Text("Working tree (uncommitted changes)").tag(String?.none)
                        Divider()
                        ForEach(commits, id: \.sha) { commit in
                            Text(Self.title(commit)).tag(Optional(commit.sha))
                        }
                    }
                    .labelsHidden()
                }
                GridRow {
                    Text("Focus")
                        .foregroundStyle(.secondary)
                    TextField("Optional, e.g. the login flow or how caching works", text: $focus)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(send)
                }
            }

            changes
        }
    }

    private func preset(_ title: String, systemImage: String, enabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .font(.callout)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
        }
        .buttonStyle(.plain)
        .glassSurface(in: .capsule, interactive: true)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.45)
    }

    @ViewBuilder
    private var changes: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Changed files")
                    .font(.callout.weight(.semibold))
                Spacer()
                if let files, !files.isEmpty {
                    let added = files.reduce(0) { $0 + Int($1.additions) }
                    let removed = files.reduce(0) { $0 + Int($1.deletions) }
                    Text("\(files.count) \(files.count == 1 ? "file" : "files")")
                        .foregroundStyle(.secondary)
                    Text("+\(added)").foregroundStyle(.green)
                    Text("−\(removed)").foregroundStyle(.red)
                }
            }
            .font(.callout.monospacedDigit())

            Group {
                if let filesError {
                    Text(filesError)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let files {
                    if files.isEmpty {
                        Text(sameRange ? "Pick two different versions." : "Nothing changed between these versions.")
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    } else {
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: 3) {
                                ForEach(files, id: \.path) { file in
                                    fileRow(file)
                                }
                            }
                            .padding(8)
                        }
                    }
                } else {
                    ProgressView()
                        .controlSize(.small)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .font(.callout)
            .frame(height: 170)
            .background(.primary.opacity(0.035), in: .rect(cornerRadius: 10))
        }
    }

    private func fileRow(_ file: GitChangedFile) -> some View {
        HStack(spacing: 8) {
            Text(file.status.letter)
                .font(.caption.monospaced().weight(.bold))
                .foregroundStyle(file.status.tint)
                .frame(width: 16)
            Group {
                if let old = file.oldPath {
                    Text("\(old) → \(file.path)")
                } else {
                    Text(file.path)
                }
            }
            .lineLimit(1)
            .truncationMode(.middle)
            Spacer(minLength: 8)
            if file.binary {
                Text("binary").foregroundStyle(.secondary)
            } else {
                Text("+\(file.additions)").foregroundStyle(.green.opacity(0.9))
                Text("−\(file.deletions)").foregroundStyle(.red.opacity(0.9))
            }
        }
        .font(.callout.monospacedDigit())
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Image(systemName: model.activeProvider.symbolName)
                .foregroundStyle(model.activeProvider.tint)
            Text(model.selectedThread == nil
                ? "\(model.activeProvider.displayName) explains in a new chat"
                : "\(model.activeProvider.displayName) explains in this chat")
                .font(.caption)
                .foregroundStyle(.secondary)
            Spacer()
            Button("Cancel") { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button(action: send) {
                if isSending {
                    ProgressView().controlSize(.small)
                } else {
                    Text("Explain Changes")
                }
            }
            .keyboardShortcut(.defaultAction)
            .disabled(!canSend)
        }
    }

    // MARK: State

    private struct RangeKey: Equatable {
        var before: String?
        var after: String?
    }

    private var sameRange: Bool { before == after }

    private var canSend: Bool {
        before != nil && !sameRange && files?.isEmpty == false && !isSending
            && model.selectedThread?.isBusy != true
    }

    private func load() async {
        do {
            let list = try await model.commits()
            commits = list
            if list.count > 1 {
                before = list[1].sha
                after = list[0].sha
            } else if let only = list.first {
                before = only.sha
                after = nil
            }
        } catch {
            loadError = error.userMessage
        }
    }

    private func loadFiles() async {
        guard let before else { return }
        files = nil
        filesError = nil
        guard !sameRange else {
            files = []
            return
        }
        do {
            files = try await model.changedFiles(from: before, to: after)
        } catch {
            filesError = error.userMessage
        }
    }

    private func send() {
        guard canSend, let before else { return }
        isSending = true
        let focus = focus.trimmingCharacters(in: .whitespacesAndNewlines)
        Task {
            let sent = await model.compare(from: before, to: after, focus: focus.isEmpty ? nil : focus)
            isSending = false
            if sent { dismiss() }
        }
    }

    static func title(_ commit: GitCommit) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(commit.timestamp))
        let subject = commit.subject.count > 60 ? String(commit.subject.prefix(59)) + "…" : commit.subject
        return "\(commit.shortSha)  \(subject) · \(date.formatted(.relative(presentation: .named)))"
    }
}

extension GitChangeStatus {
    var letter: String {
        switch self {
        case .added: "A"
        case .deleted: "D"
        case .modified: "M"
        case .renamed: "R"
        }
    }

    var tint: Color {
        switch self {
        case .added: .green
        case .deleted: .red
        case .modified: .orange
        case .renamed: .blue
        }
    }
}
