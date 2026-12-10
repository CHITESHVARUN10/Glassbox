import GlassboxCore
import SwiftUI

/// The project's "always allow" command rules: commands matching one run without asking.
struct CommandRulesSheet: View {
    let model: AssistantModel
    @Environment(\.dismiss) private var dismiss
    @State private var newRule = ""
    @State private var testCommand = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text("Command Rules")
                    .font(.title3.weight(.semibold))
                Text("Agents can run commands matching these rules in this project without asking. `*` matches anything, so `cargo test *` allows `cargo test` with any arguments. Commands that chain or redirect (`;`, `&&`, `|`, `>`) only match a rule written exactly the same. Explain mode still blocks every command.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            List {
                if model.commandRules.isEmpty {
                    Text("No rules yet. Choose Always Allow when an agent asks to run a command, or add one below.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                ForEach(model.commandRules, id: \.self) { rule in
                    HStack {
                        Image(systemName: "terminal")
                            .foregroundStyle(.secondary)
                        Text(rule)
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                        Spacer()
                        if !testCommand.isEmpty, commandMatchesRule(pattern: rule, command: testCommand) {
                            Text("matches")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.green)
                        }
                        Button(role: .destructive) {
                            Task { await model.removeCommandRule(rule) }
                        } label: {
                            Image(systemName: "minus.circle.fill")
                        }
                        .buttonStyle(.borderless)
                        .foregroundStyle(.red)
                        .help("Remove this rule")
                    }
                }
            }
            .frame(minHeight: 160)
            .listStyle(.bordered)

            HStack {
                TextField("New rule, e.g. npm run *", text: $newRule)
                    .font(.body.monospaced())
                    .onSubmit(add)
                Button("Add", action: add)
                    .disabled(newRule.trimmingCharacters(in: .whitespaces).isEmpty)
            }

            HStack {
                TextField("Try a command…", text: $testCommand)
                    .font(.callout.monospaced())
                if !testCommand.isEmpty {
                    let allowed = model.commandRules.contains { commandMatchesRule(pattern: $0, command: testCommand) }
                    Label(allowed ? "Runs without asking" : "Agent will ask",
                          systemImage: allowed ? "checkmark.circle.fill" : "questionmark.circle")
                        .font(.caption)
                        .foregroundStyle(allowed ? .green : .secondary)
                }
            }

            HStack {
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 520)
        .task { await model.loadCommandRules() }
    }

    private func add() {
        let rule = newRule.trimmingCharacters(in: .whitespaces)
        guard !rule.isEmpty else { return }
        newRule = ""
        Task { await model.addCommandRule(rule) }
    }
}
