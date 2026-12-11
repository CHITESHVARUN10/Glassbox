import AppKit
import SwiftUI

/// Bottom panel: run a command in the project and watch its output.
struct RunPanel: View {
    @Environment(ThemeStore.self) private var themeStore
    @Bindable var run: RunModel
    let workspace: WorkspaceModel
    @FocusState private var fieldFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.5)
            ZStack(alignment: .topLeading) {
                Color(nsColor: themeStore.theme.editorBackground)
                if run.output.isEmpty {
                    placeholder
                } else {
                    TerminalOutputView(
                        text: run.output,
                        revision: run.outputRevision,
                        font: themeStore.codeFont(size: max(10, themeStore.editorFontSize - 1)),
                        textColor: themeStore.theme.text
                    )
                }
            }
            if !run.issues.isEmpty {
                Divider().opacity(0.5)
                RunIssueStrip(issues: run.issues) { issue in
                    let reference = issue.lineReference
                    Task { await workspace.reveal(path: reference.path, lines: reference.lines) }
                }
                .background(.bar)
            }
            footer
        }
        .onAppear { fieldFocused = run.output.isEmpty }
        .alert("Couldn't run that", isPresented: Binding(
            get: { run.errorMessage != nil },
            set: { if !$0 { run.errorMessage = nil } }
        )) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(run.errorMessage ?? "")
        }
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image(systemName: "terminal")
                .foregroundStyle(.secondary)
            TextField("Command, e.g. cargo test", text: $run.command)
                .textFieldStyle(.plain)
                .font(.system(.callout, design: .monospaced))
                .focused($fieldFocused)
                .onSubmit { Task { await run.run() } }
            if !run.history.isEmpty {
                Menu {
                    ForEach(run.history, id: \.self) { command in
                        Button(command) { Task { await run.run(command) } }
                    }
                    Divider()
                    Menu("Forget") {
                        ForEach(run.history, id: \.self) { command in
                            Button(command) { run.forget(command) }
                        }
                    }
                } label: {
                    Image(systemName: "clock.arrow.circlepath")
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("Recent commands")
            }
            if run.isRunning {
                Button {
                    run.stop()
                } label: {
                    Label("Stop", systemImage: "stop.fill")
                }
                .tint(.red)
                .keyboardShortcut(".", modifiers: .command)
                .help("Stop (⌘.)")
            } else {
                Button {
                    Task { await run.run() }
                } label: {
                    Label("Run", systemImage: "play.fill")
                }
                .disabled(run.command.trimmingCharacters(in: .whitespaces).isEmpty)
                .help("Run in the project folder (Return)")
            }
            Button {
                withAnimation(.snappy) { workspace.showsRunPanel = false }
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(.borderless)
            .help("Close the run panel (⌃`)")
        }
        .controlSize(.small)
        .buttonStyle(.glass)
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.bar)
    }

    private var placeholder: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Run a command in \(workspace.project.name)")
                .font(.callout.weight(.medium))
            Text("Tests, scripts or the program itself: change some code, run it again, and ask the agent what changed. Output appears here.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(14)
        .frame(maxWidth: 520, alignment: .leading)
    }

    private var footer: some View {
        HStack(spacing: 10) {
            statusLabel
            Spacer()
            if run.question() != nil && !run.isRunning {
                Button {
                    guard let question = run.question() else { return }
                    workspace.assistant.draft = question
                    workspace.showsAssistant = true
                } label: {
                    Label("Ask the Agent", systemImage: "sparkles")
                }
                .help("Put this output in the chat box with a question")
            }
            Button("Clear") { run.clear() }
                .disabled(run.output.isEmpty)
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
        .font(.caption)
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .background(.bar)
    }

    @ViewBuilder
    private var statusLabel: some View {
        switch run.status {
        case .idle:
            Text("Runs in \((workspace.project.rootPath as NSString).abbreviatingWithTildeInPath)")
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.middle)
        case .running(let since):
            HStack(spacing: 6) {
                ProgressView().controlSize(.mini)
                TimelineView(.periodic(from: since, by: 1)) { context in
                    Text("Running · \(Self.format(context.date.timeIntervalSince(since)))")
                        .monospacedDigit()
                }
            }
            .foregroundStyle(.secondary)
        case .finished(let code, let duration):
            Label {
                Text(code.map { $0 == 0 ? "Finished" : "Exited with code \($0)" } ?? "Stopped")
                    + Text(" · \(Self.format(duration))").foregroundStyle(.secondary)
            } icon: {
                Image(systemName: code == 0 ? "checkmark.circle.fill" : "xmark.octagon.fill")
                    .foregroundStyle(code == 0 ? .green : (code == nil ? .orange : .red))
            }
            .monospacedDigit()
        }
    }

    static func format(_ seconds: TimeInterval) -> String {
        if seconds < 10 { return String(format: "%.1fs", seconds) }
        if seconds < 60 { return "\(Int(seconds))s" }
        return "\(Int(seconds) / 60)m \(Int(seconds) % 60)s"
    }
}

/// Read-only, selectable output that sticks to the bottom while new text arrives (unless the
/// user scrolled up).
struct TerminalOutputView: NSViewRepresentable {
    let text: String
    let revision: Int
    let font: NSFont
    let textColor: NSColor

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSTextView.scrollableTextView()
        scrollView.drawsBackground = false
        scrollView.autohidesScrollers = true
        guard let textView = scrollView.documentView as? NSTextView else { return scrollView }
        textView.isEditable = false
        textView.isSelectable = true
        textView.drawsBackground = false
        textView.isRichText = false
        textView.usesFindBar = true
        textView.textContainerInset = NSSize(width: 8, height: 8)
        context.coordinator.update(textView, text: text, revision: revision, font: font, color: textColor)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        context.coordinator.update(textView, text: text, revision: revision, font: font, color: textColor)
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator {
        private var revision = -1
        private var font: NSFont?
        private var color: NSColor?

        func update(_ textView: NSTextView, text: String, revision: Int, font: NSFont, color: NSColor) {
            let styleChanged = font != self.font || color != self.color
            guard revision != self.revision || styleChanged else { return }
            let atBottom = Self.isAtBottom(textView)
            self.revision = revision
            self.font = font
            self.color = color
            textView.textStorage?.setAttributedString(NSAttributedString(
                string: text,
                attributes: [.font: font, .foregroundColor: color]
            ))
            if atBottom {
                textView.scrollToEndOfDocument(nil)
            }
        }

        private static func isAtBottom(_ textView: NSTextView) -> Bool {
            guard let clip = textView.enclosingScrollView?.contentView else { return true }
            return clip.bounds.maxY >= textView.bounds.height - 24
        }
    }
}
