import SwiftUI

/// The AI assistant panel. Phase 1 shows the layout; agents (Codex, Claude Code, Antigravity)
/// arrive in Phase 2.
struct AssistantPanel: View {
    let model: WorkspaceModel
    @State private var draft = ""
    @State private var provider = Provider.codex

    enum Provider: String, CaseIterable, Identifiable {
        case codex = "Codex"
        case claudeCode = "Claude Code"
        case antigravity = "Antigravity"
        var id: String { rawValue }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.4)
            ScrollView {
                VStack(spacing: 16) {
                    ContentUnavailableView {
                        Label("Ask Glassbox", systemImage: "sparkles")
                    } description: {
                        Text("Ask how anything in this project works. Answers come with animated diagrams linked to the code.\n\nAgent connections arrive in the next phase.")
                    }
                    .padding(.top, 40)

                    VStack(alignment: .leading, spacing: 8) {
                        suggestion("Explain the architecture of this project")
                        suggestion("Walk me through what happens when the app starts")
                        suggestion("What does the selected code do?")
                    }
                    .padding(.horizontal, 16)
                }
            }
            composer
        }
    }

    private var header: some View {
        HStack {
            Picker("Agent", selection: $provider) {
                ForEach(Provider.allCases) { Text($0.rawValue).tag($0) }
            }
            .labelsHidden()
            .fixedSize()
            .disabled(true)
            Spacer()
            Label("Not connected", systemImage: "circle.dashed")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .padding(12)
    }

    private func suggestion(_ text: String) -> some View {
        Text(text)
            .font(.callout)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .glassEffect(.regular, in: .rect(cornerRadius: 12))
            .foregroundStyle(.secondary)
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let document = model.activeDocument, let lines = document.cursor.selectedLines {
                Label("\(document.name):\(lines.lowerBound)\(lines.count > 1 ? "–\(lines.upperBound)" : "")",
                      systemImage: "text.cursor")
                    .font(.caption.monospaced())
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(.tint.opacity(0.15), in: .capsule)
                    .foregroundStyle(.tint)
                    .help("Your selection will be sent as context")
            }
            HStack(alignment: .bottom, spacing: 8) {
                TextField("Ask about this project…", text: $draft, axis: .vertical)
                    .textFieldStyle(.plain)
                    .lineLimit(1...6)
                    .disabled(true)
                Button {} label: {
                    Image(systemName: "arrow.up")
                        .font(.system(size: 12, weight: .bold))
                        .frame(width: 22, height: 22)
                }
                .buttonStyle(.glassProminent)
                .buttonBorderShape(.circle)
                .disabled(true)
            }
            .padding(10)
            .glassEffect(.regular, in: .rect(cornerRadius: 16))
        }
        .padding(12)
    }
}
