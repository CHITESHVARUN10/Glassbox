import GlassboxCore
import SwiftUI

/// Sessions started in a terminal (or another app) for this folder, to continue in Glassbox.
struct ImportSessionsSheet: View {
    let model: AssistantModel
    @Environment(\.dismiss) private var dismiss

    @State private var sessions: [ExternalSession]?
    @State private var loadError: String?
    @State private var filter: AgentProvider?
    @State private var query = ""
    @State private var importing: String?
    @State private var hovered: String?

    private var providers: [AgentProvider] {
        AgentProvider.allCases.filter { provider in sessions?.contains { $0.provider == provider } == true }
    }

    private var visible: [ExternalSession] {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        return (sessions ?? []).filter { session in
            (filter == nil || session.provider == filter)
                && (needle.isEmpty || session.title.lowercased().contains(needle))
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            header
            if sessions?.isEmpty == false {
                controls
            }
            content
                .frame(maxWidth: .infinity, minHeight: 260, maxHeight: .infinity)
            footer
        }
        .padding(20)
        .frame(width: 560, height: 520)
        .task { await load() }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Continue a Terminal Session")
                .font(.title3.weight(.semibold))
            Text("Conversations you had with an agent in this folder, outside Glassbox. Importing brings in the history, and your next message continues the same session.")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var controls: some View {
        HStack(spacing: 10) {
            Picker("Agent", selection: $filter) {
                Text("All").tag(AgentProvider?.none)
                ForEach(providers) { provider in
                    Text(provider.displayName).tag(Optional(provider))
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            Spacer(minLength: 0)
            TextField("Search", text: $query)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: 180)
        }
    }

    @ViewBuilder
    private var content: some View {
        if let loadError {
            ContentUnavailableView {
                Label("Couldn't list sessions", systemImage: "exclamationmark.triangle")
            } description: {
                Text(loadError)
            }
        } else if sessions == nil {
            VStack(spacing: 10) {
                ProgressView()
                    .controlSize(.small)
                Text("Asking Codex, Claude Code, Antigravity and OpenCode…")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if visible.isEmpty {
            ContentUnavailableView {
                Label(query.isEmpty ? "No sessions here yet" : "No matches", systemImage: "terminal")
            } description: {
                Text(LocalizedStringKey(query.isEmpty
                    ? "Sessions you start with `claude`, `codex`, `agy` or `opencode` in this folder show up here."
                    : "No session title contains “\(query)”."))
            }
        } else {
            ScrollView {
                LazyVStack(spacing: 6) {
                    ForEach(visible, id: \.sessionId) { session in
                        row(session)
                    }
                }
                .padding(2)
            }
            .scrollIndicators(.automatic)
        }
    }

    private func row(_ session: ExternalSession) -> some View {
        let isHovered = hovered == session.sessionId
        let isImporting = importing == session.sessionId
        return HStack(spacing: 12) {
            Image(systemName: session.provider.symbolName)
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(session.provider.tint)
                .frame(width: 32, height: 32)
                .background(session.provider.tint.opacity(0.12), in: .rect(cornerRadius: 9))
            VStack(alignment: .leading, spacing: 2) {
                Text(session.title)
                    .font(.callout.weight(.medium))
                    .lineLimit(1)
                    .truncationMode(.tail)
                Text("\(session.provider.displayName) · \(Self.age(session.updatedAt))")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            if isImporting {
                ProgressView()
                    .controlSize(.small)
            } else {
                Button("Continue") { start(session) }
                    .controlSize(.small)
                    .opacity(isHovered ? 1 : 0)
                    .disabled(importing != nil)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(.primary.opacity(isHovered ? 0.06 : 0.025), in: .rect(cornerRadius: 10))
        .contentShape(.rect)
        .onHover { inside in hovered = inside ? session.sessionId : (hovered == session.sessionId ? nil : hovered) }
        .onTapGesture(count: 2) { start(session) }
        .help("Double-click to continue this session in Glassbox")
    }

    private var footer: some View {
        HStack {
            Label("The session stays usable from the terminal too.", systemImage: "arrow.triangle.2.circlepath")
                .font(.caption)
                .foregroundStyle(.secondary)
            Spacer()
            Button("Cancel") { dismiss() }
                .keyboardShortcut(.cancelAction)
        }
    }

    private func load() async {
        do {
            sessions = try await model.externalSessions()
        } catch {
            loadError = error.userMessage
        }
    }

    private func start(_ session: ExternalSession) {
        guard importing == nil else { return }
        importing = session.sessionId
        Task {
            let imported = await model.importSession(session)
            importing = nil
            if imported { dismiss() }
        }
    }

    static func age(_ unixSeconds: Int64) -> String {
        guard unixSeconds > 0 else { return "unknown date" }
        let date = Date(timeIntervalSince1970: TimeInterval(unixSeconds))
        return date.formatted(.relative(presentation: .named))
    }
}
