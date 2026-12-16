import GlassboxCore
import SwiftUI

/// An open project: file tree │ editor │ assistant.
struct WorkspaceView: View {
    @Environment(AppModel.self) private var appModel
    @Environment(ThemeStore.self) private var themeStore
    @Bindable var model: WorkspaceModel
    @State private var treeSelection: String?
    @State private var columnVisibility = NavigationSplitViewVisibility.all

    var body: some View {
        NavigationSplitView(columnVisibility: $columnVisibility) {
            FileTreeView(tree: model.fileTree, selection: $treeSelection)
                .navigationSplitViewColumnWidth(min: 200, ideal: 260, max: 420)
        } detail: {
            // A plain column rather than `.inspector`: the system inspector could slide back in
            // on its own (scroll/swipe gestures) after being closed.
            HStack(spacing: 0) {
                EditorArea(model: model)
                    .frame(maxWidth: .infinity)
                if model.showsAssistant {
                    AssistantColumn(workspace: model)
                        .transition(.move(edge: .trailing).combined(with: .opacity))
                }
            }
            .animation(.snappy(duration: 0.25), value: model.showsAssistant)
        }
        .navigationTitle(model.project.name)
        .navigationSubtitle((model.project.rootPath as NSString).abbreviatingWithTildeInPath)
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button {
                    appModel.requestCloseProject()
                } label: {
                    Label("Projects", systemImage: "square.grid.2x2")
                }
                .help("Back to projects (⇧⌘W)")
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    Task { await model.fileTree.refresh() }
                } label: {
                    Label("Refresh Files", systemImage: "arrow.clockwise")
                }
                .help("Refresh file tree")
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    withAnimation(.snappy) { model.showsReader.toggle() }
                } label: {
                    Label("Reader", systemImage: model.showsReader ? "text.book.closed.fill" : "text.book.closed")
                }
                .keyboardShortcut("r", modifiers: [.command, .shift])
                .help("Read an article or PDF and clip parts of it to ask about (⇧⌘R)")
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    withAnimation(.snappy) { model.showsRunPanel.toggle() }
                } label: {
                    Label("Run", systemImage: "terminal")
                }
                .keyboardShortcut("`", modifiers: .control)
                .help("Run a command in the project (⌃`)")
            }
            ToolbarItem(placement: .primaryAction) {
                ThemeToolbarButton()
            }
            ToolbarItem(placement: .primaryAction) {
                Button {
                    model.showsAssistant.toggle()
                } label: {
                    Label("Assistant", systemImage: "sparkles")
                }
                .help("Toggle assistant (⌥⌘0)")
            }
        }
        .environment(\.openURL, OpenURLAction { url in
            // Project file links (agent answers, Markdown previews) open in the editor.
            guard let reference = FileReference(url: url) else { return .systemAction }
            Task { await model.reveal(path: reference.path, lines: reference.lines) }
            return .handled
        })
        .environment(\.openDiagram, DiagramOpener { layout, source, origin in
            withAnimation(.snappy) { model.diagram = DiagramPresentation(layout: layout, source: source, origin: origin) }
        })
        .environment(\.openInReader) { address in
            withAnimation(.snappy) { model.openReader(address) }
        }
        .environment(\.runCommand, CommandRunner { command in
            model.run.command = command
            withAnimation(.snappy) { model.showsRunPanel = true }
        })
        .onChange(of: editorContextKey, initial: true) {
            model.publishEditorContext()
        }
        .environment(\.editorFocus, model.activeDocument.map {
            EditorFocus(path: $0.relativePath, line: $0.cursor.line)
        })
        .task { await model.fileTree.loadRoot() }
        .onChange(of: treeSelection) { _, newValue in
            guard let path = newValue, !isDirectory(path) else { return }
            Task { await model.openFile(at: path) }
        }
        .onChange(of: model.activeDocumentID) { _, newValue in
            if let newValue, treeSelection != newValue { treeSelection = newValue }
        }
        .confirmationDialog(
            "Save changes to \(model.documentPendingClose?.name ?? "this file")?",
            isPresented: Binding(
                get: { model.documentPendingClose != nil },
                set: { if !$0 { model.documentPendingClose = nil } }
            ),
            presenting: model.documentPendingClose
        ) { document in
            Button("Save") {
                Task { if await model.save(document) { model.close(document) } }
            }
            Button("Don't Save", role: .destructive) { model.close(document) }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text("Your changes will be lost if you don't save them.")
        }
        .alert(
            "Something went wrong",
            isPresented: Binding(
                get: { model.errorMessage != nil },
                set: { if !$0 { model.errorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.errorMessage ?? "")
        }
    }

    /// Changes whenever what the user is looking at changes.
    private var editorContextKey: String {
        let selection = model.activeDocument?.cursor.selection
        return [
            model.activeDocumentID ?? "",
            model.documents.map(\.id).joined(separator: "|"),
            "\(selection?.location ?? -1):\(selection?.length ?? 0)",
        ].joined(separator: "#")
    }

    private func isDirectory(_ path: String) -> Bool {
        var stack = model.fileTree.roots
        while let node = stack.popLast() {
            if node.id == path { return node.isDirectory }
            if path.hasPrefix(node.id + "/") { stack.append(contentsOf: node.children ?? []) }
        }
        return false
    }
}

/// The assistant beside the editor, resizable from its leading edge.
private struct AssistantColumn: View {
    let workspace: WorkspaceModel
    @AppStorage("assistant.width") private var width: Double = 380
    @State private var dragStart: Double?

    var body: some View {
        AssistantPanel(workspace: workspace)
            .frame(width: width)
            .background(.windowBackground)
            .overlay(alignment: .leading) {
                Rectangle()
                    .fill(.separator)
                    .frame(width: 1)
                    .overlay {
                        Color.clear
                            .frame(width: 8)
                            .contentShape(.rect)
                            .onHover { inside in
                                if inside { NSCursor.columnResize.push() } else { NSCursor.pop() }
                            }
                            .gesture(
                                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                                    .onChanged { value in
                                        let start = dragStart ?? width
                                        dragStart = start
                                        width = min(680, max(300, start - value.translation.width))
                                    }
                                    .onEnded { _ in dragStart = nil }
                            )
                    }
            }
    }
}

/// Tabs + editor + status bar.
private struct EditorArea: View {
    @Environment(ThemeStore.self) private var themeStore
    let model: WorkspaceModel

    var body: some View {
        if model.showsReader {
            // Reading: the article, with a diagram about it above (a SwiftUI split; AppKit's
            // split view mis-sizes panes that hold the web view).
            VStack(spacing: 0) {
                ReaderSplit(model: model)
                if model.showsRunPanel {
                    Divider()
                    RunPanel(run: model.run, workspace: model)
                        .frame(height: 220)
                }
            }
        } else if let diagram = model.diagram, !model.diagramShowsCode {
            // The diagram is the main thing: it takes the whole area.
            if model.showsRunPanel {
                VSplitView {
                    DiagramPanel(presentation: diagram, workspace: model)
                        .id(diagram.id)
                        .frame(minHeight: 260)
                    RunPanel(run: model.run, workspace: model)
                        .frame(minHeight: 120, idealHeight: 220)
                }
            } else {
                DiagramPanel(presentation: diagram, workspace: model)
                    .id(diagram.id)
            }
        } else if model.diagram != nil || model.changes != nil || model.showsRunPanel {
            VSplitView {
                if let diagram = model.diagram {
                    DiagramPanel(presentation: diagram, workspace: model)
                        .id(diagram.id)
                        .frame(minHeight: 300, idealHeight: 560)
                } else if let changes = model.changes {
                    ChangesPanel(review: changes, workspace: model)
                        .id(changes.itemID)
                        .frame(minHeight: 200, idealHeight: 380)
                }
                editor
                    .frame(minHeight: 140)
                if model.showsRunPanel {
                    RunPanel(run: model.run, workspace: model)
                        .frame(minHeight: 120, idealHeight: 240)
                }
            }
        } else {
            editor
        }
    }


    private var editor: some View {
        VStack(spacing: 0) {
            if !model.documents.isEmpty {
                HStack(spacing: 0) {
                    EditorTabBar(model: model)
                    if let document = model.activeDocument, document.isMarkdown, document.unavailableReason == nil {
                        MarkdownModeToggle(document: document)
                            .padding(.horizontal, 8)
                    }
                }
                .background(.bar)
            }
            if let document = model.activeDocument, document.diskConflict != nil {
                DiskConflictBar(document: document)
            }
            ZStack {
                Color(nsColor: themeStore.theme.editorBackground)
                if let document = model.activeDocument {
                    if let reason = document.unavailableReason {
                        ContentUnavailableView(
                            "Can't Display \(document.name)",
                            systemImage: "doc.questionmark",
                            description: Text(reason)
                        )
                    } else if document.isMarkdown && document.showsPreview {
                        MarkdownPreview(document: document, projectRoot: model.project.rootPath)
                    } else {
                        CodeEditorView(
                            document: document,
                            theme: themeStore.theme,
                            font: themeStore.codeFont(size: themeStore.editorFontSize),
                            showsLineNumbers: themeStore.showsLineNumbers,
                            wrapsLines: themeStore.wrapsLines,
                            revealRequest: document.revealRequest,
                            contentRevision: document.contentRevision,
                            issueLines: model.issueLines(for: document.relativePath)
                        )
                        .id(document.id)
                    }
                } else {
                    ContentUnavailableView(
                        "No File Open",
                        systemImage: "doc.text.magnifyingglass",
                        description: Text("Choose a file from the sidebar.")
                    )
                }
            }
            if let document = model.activeDocument, document.unavailableReason == nil {
                StatusBar(document: document)
            }
        }
        .overlay(alignment: .top) {
            if let note = model.codeNote {
                CodeNoteBanner(note: note) {
                    withAnimation(.snappy) { model.codeNote = nil }
                }
                .padding(.top, model.documents.isEmpty ? 10 : 44)
                .transition(.move(edge: .top).combined(with: .opacity))
                .id(note.id)
            }
        }
        .animation(.snappy, value: model.codeNote)
    }
}

/// The reader, with the open diagram (if any) above it and a draggable divider between.
private struct ReaderSplit: View {
    let model: WorkspaceModel
    @AppStorage("reader.diagramFraction") private var fraction = 0.5
    @State private var dragStart: Double?

    var body: some View {
        GeometryReader { proxy in
            let total = proxy.size.height
            VStack(spacing: 0) {
                if let diagram = model.diagram {
                    DiagramPanel(presentation: diagram, workspace: model)
                        .id(diagram.id)
                        .frame(height: max(220, min(total - 200, total * fraction)))
                        .transition(.move(edge: .top).combined(with: .opacity))
                    divider(total: total)
                }
                ReaderView(reader: model.reader, workspace: model)
                    .frame(maxHeight: .infinity)
            }
        }
        .animation(.snappy(duration: 0.25), value: model.diagram?.id)
    }

    private func divider(total: Double) -> some View {
        Rectangle()
            .fill(.separator)
            .frame(height: 1)
            .overlay {
                Color.clear
                    .frame(height: 9)
                    .contentShape(.rect)
                    .onHover { inside in
                        if inside { NSCursor.resizeUpDown.push() } else { NSCursor.pop() }
                    }
                    .gesture(
                        DragGesture(minimumDistance: 1, coordinateSpace: .global)
                            .onChanged { value in
                                let start = dragStart ?? fraction
                                dragStart = start
                                fraction = min(0.8, max(0.2, start + value.translation.height / max(total, 1)))
                            }
                            .onEnded { _ in dragStart = nil }
                    )
            }
            .zIndex(1)
    }
}

/// The open file changed on disk while it had unsaved edits.
private struct DiskConflictBar: View {
    let document: EditorDocument

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.arrow.triangle.2.circlepath")
                .foregroundStyle(.orange)
            Text("\(document.name) changed on disk while you had unsaved edits.")
                .font(.callout)
                .lineLimit(1)
            Spacer(minLength: 8)
            Button("Keep My Edits") { document.keepEditsOverDiskVersion() }
                .help("Saving will replace the version on disk")
            Button("Reload from Disk") { document.reloadDiskVersion() }
                .buttonStyle(.borderedProminent)
        }
        .controlSize(.small)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.orange.opacity(0.12))
    }
}

/// "The agent is pointing here": shown over the editor after `highlight_code`.
private struct CodeNoteBanner: View {
    let note: CodeNote
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "sparkles")
                .foregroundStyle(.tint)
            VStack(alignment: .leading, spacing: 1) {
                Text("\((note.path as NSString).lastPathComponent):\(note.lines.lowerBound)\(note.lines.count > 1 ? "–\(note.lines.upperBound)" : "")")
                    .font(.caption.monospaced().weight(.medium))
                if let text = note.text {
                    Text(text)
                        .font(.callout)
                        .lineLimit(3)
                }
            }
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.caption2.weight(.bold))
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .glassSurface(in: .capsule)
        .frame(maxWidth: 460)
        .task(id: note.id) {
            try? await Task.sleep(for: .seconds(note.text == nil ? 3 : 7))
            dismiss()
        }
    }
}

/// Open-file tabs.
private struct EditorTabBar: View {
    let model: WorkspaceModel

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 4) {
                ForEach(model.documents) { document in
                    EditorTab(
                        document: document,
                        isActive: document.id == model.activeDocumentID,
                        select: { model.activeDocumentID = document.id },
                        close: { model.requestClose(document) }
                    )
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
        }
        .scrollIndicators(.never)
    }
}

/// Code ⇄ Preview switch for Markdown files.
private struct MarkdownModeToggle: View {
    @Bindable var document: EditorDocument

    var body: some View {
        Picker("Mode", selection: $document.showsPreview) {
            Image(systemName: "chevron.left.forwardslash.chevron.right")
                .help("Markdown source")
                .tag(false)
            Image(systemName: "eye")
                .help("Preview")
                .tag(true)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .fixedSize()
        .help("Show the Markdown source or a GitHub-style preview (⇧⌘V)")
        .background {
            Button("") { document.showsPreview.toggle() }
                .keyboardShortcut("v", modifiers: [.command, .shift])
                .hidden()
        }
    }
}

private struct EditorTab: View {
    let document: EditorDocument
    let isActive: Bool
    let select: () -> Void
    let close: () -> Void
    @State private var isHovered = false

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: FileIcon.symbol(forFileNamed: document.name, language: document.language))
                .foregroundStyle(document.language?.tint ?? .secondary)
                .font(.caption)
            Text(document.name)
                .font(.callout)
                .lineLimit(1)
            ZStack {
                if document.isDirty && !isHovered {
                    Circle().fill(.primary.opacity(0.7)).frame(width: 7, height: 7)
                } else {
                    Button(action: close) {
                        Image(systemName: "xmark").font(.system(size: 9, weight: .bold))
                    }
                    .buttonStyle(.plain)
                    .opacity(isHovered || isActive ? 1 : 0)
                    .help("Close tab")
                }
            }
            .frame(width: 14, height: 14)
        }
        .padding(.leading, 10)
        .padding(.trailing, 6)
        .padding(.vertical, 5)
        .background {
            if isActive {
                Capsule().fill(.tint.opacity(0.18))
            } else if isHovered {
                Capsule().fill(.primary.opacity(0.06))
            }
        }
        .contentShape(.capsule)
        .onTapGesture(perform: select)
        .onHover { isHovered = $0 }
        .help(document.relativePath)
    }
}

/// Language, caret position and selection.
private struct StatusBar: View {
    let document: EditorDocument

    var body: some View {
        HStack(spacing: 14) {
            Text(document.relativePath)
                .lineLimit(1)
                .truncationMode(.head)
            Spacer()
            if let lines = document.cursor.selectedLines {
                Text(lines.count == 1 ? "\(document.cursor.selectedLength) selected" :
                    "Lines \(lines.lowerBound)–\(lines.upperBound) selected")
            }
            Text("Ln \(document.cursor.line), Col \(document.cursor.column)")
                .monospacedDigit()
            Text(document.language?.displayName ?? "Plain Text")
            Text("UTF-8")
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .background(.bar)
    }
}
