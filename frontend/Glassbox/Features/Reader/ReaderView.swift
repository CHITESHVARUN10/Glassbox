import SwiftUI
import UniformTypeIdentifiers

/// Read a blog post, article or PDF and clip parts of it to ask about.
struct ReaderView: View {
    @Bindable var reader: ReaderModel
    let workspace: WorkspaceModel
    @State private var isPickingPDF = false
    @State private var isDropTargeted = false
    @FocusState private var addressFocused: Bool

    var body: some View {
        VStack(spacing: 0) {
            toolbar
            ZStack {
                ReaderHost(host: reader.host)
                    .opacity(reader.content == .empty ? 0 : 1)
                if reader.content == .empty {
                    ReaderStart(reader: reader, pickPDF: { isPickingPDF = true })
                }
            }
            .overlay(alignment: .top) { banner }
            .overlay(alignment: .bottom) {
                if let clip = workspace.pendingClip {
                    ClipCard(clip: clip, workspace: workspace)
                        .padding(14)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                        .id(clip.id)
                }
            }
            .overlay {
                if isDropTargeted {
                    RoundedRectangle(cornerRadius: 10)
                        .strokeBorder(.tint, style: StrokeStyle(lineWidth: 2, dash: [7, 5]))
                        .padding(6)
                        .allowsHitTesting(false)
                }
            }
            .dropDestination(for: URL.self) { urls, _ in
                guard let url = urls.first else { return false }
                reader.open(url: url)
                return true
            } isTargeted: { isDropTargeted = $0 }
        }
        .animation(.snappy(duration: 0.25), value: workspace.pendingClip?.id)
        .animation(.snappy(duration: 0.2), value: reader.isClipping)
        .fileImporter(isPresented: $isPickingPDF, allowedContentTypes: [.pdf, .html]) { result in
            if case .success(let url) = result { reader.open(url: url) }
        }
        .alert(
            "Couldn't load the page",
            isPresented: Binding(get: { reader.errorMessage != nil }, set: { if !$0 { reader.errorMessage = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(reader.errorMessage ?? "")
        }
        .onAppear { if reader.content == .empty { addressFocused = true } }
    }

    private var toolbar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 2) {
                Button(action: reader.goBack) { Image(systemName: "chevron.left") }
                    .disabled(!reader.canGoBack)
                    .help("Back")
                Button(action: reader.goForward) { Image(systemName: "chevron.right") }
                    .disabled(!reader.canGoForward)
                    .help("Forward")
                Button(action: reader.reload) {
                    Image(systemName: reader.isLoading ? "xmark" : "arrow.clockwise")
                }
                .disabled(reader.content == .empty)
                .help("Reload")
            }
            .buttonStyle(.borderless)

            HStack(spacing: 6) {
                Image(systemName: reader.content == .pdf ? "doc.richtext" : "globe")
                    .foregroundStyle(.secondary)
                    .font(.caption)
                TextField("Paste a link to an article, blog post or PDF", text: $reader.address)
                    .textFieldStyle(.plain)
                    .focused($addressFocused)
                    .onSubmit { reader.open(reader.address) }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(.quaternary.opacity(0.6), in: .capsule)
            .overlay(alignment: .bottom) {
                if reader.isLoading {
                    GeometryReader { proxy in
                        Capsule()
                            .fill(.tint)
                            .frame(width: max(8, proxy.size.width * reader.progress), height: 2)
                    }
                    .frame(height: 2)
                    .padding(.horizontal, 10)
                }
            }

            Button {
                reader.isClipping.toggle()
            } label: {
                Label("Clip", systemImage: "scissors")
            }
            .buttonStyle(.borderedProminent)
            .disabled(reader.content == .empty || reader.isCapturing)
            .keyboardShortcut("x", modifiers: [.command, .shift])
            .help("Drag over part of the page to ask about it (⇧⌘X)")

            Menu {
                Button("Ask About the Whole Article", systemImage: "doc.text.magnifyingglass") {
                    Task { await reader.clipWholeArticle() }
                }
                .disabled(reader.content == .empty)
                Button("Open PDF…", systemImage: "doc.badge.plus") { isPickingPDF = true }
                if let url = reader.currentURL, !url.isFileURL {
                    Button("Open in Browser", systemImage: "safari") { NSWorkspace.shared.open(url) }
                }
                Divider()
                Button("Close Article", systemImage: "xmark") { reader.close() }
                    .disabled(reader.content == .empty)
            } label: {
                Image(systemName: "ellipsis")
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()

            Button {
                withAnimation(.snappy) { workspace.showsReader = false }
            } label: {
                Image(systemName: "chevron.left.forwardslash.chevron.right")
            }
            .buttonStyle(.borderless)
            .help("Back to the code")
        }
        .controlSize(.small)
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.bar)
    }

    @ViewBuilder
    private var banner: some View {
        if reader.isClipping {
            Label("Drag over the part you want explained · Esc to cancel", systemImage: "scissors")
                .font(.callout.weight(.medium))
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .glassSurface(in: .capsule)
                .padding(.top, 10)
                .allowsHitTesting(false)
                .transition(.move(edge: .top).combined(with: .opacity))
        } else if reader.isCapturing {
            ProgressView()
                .controlSize(.small)
                .padding(10)
                .glassSurface(in: .circle)
                .padding(.top, 10)
        }
    }
}

/// The empty reader: an address field, Open PDF, and recent reading.
private struct ReaderStart: View {
    @Bindable var reader: ReaderModel
    let pickPDF: () -> Void
    @State private var link = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 8) {
                    Image(systemName: "text.book.closed")
                        .font(.system(size: 34, weight: .light))
                        .foregroundStyle(.tint)
                    Text("Read with Glassbox")
                        .font(.title.weight(.semibold))
                    Text("Open an engineering blog post, an article or a paper. Clip any part of it (⇧⌘X) and the assistant explains it, with an interactive diagram you can step through.")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack(spacing: 8) {
                    TextField("https://…", text: $link)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { reader.open(link) }
                    Button("Open") { reader.open(link) }
                        .buttonStyle(.borderedProminent)
                        .disabled(link.trimmingCharacters(in: .whitespaces).isEmpty)
                    Button("Open PDF…", systemImage: "doc.badge.plus", action: pickPDF)
                }
                .controlSize(.large)
                Text("You can also drop a PDF here.")
                    .font(.caption)
                    .foregroundStyle(.tertiary)

                if !reader.recents.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Recently Read")
                            .font(.headline)
                            .padding(.bottom, 4)
                        ForEach(reader.recents) { recent in
                            Button {
                                reader.open(recent.address)
                            } label: {
                                HStack(spacing: 10) {
                                    Image(systemName: recent.address.lowercased().hasSuffix(".pdf") ? "doc.richtext" : "globe")
                                        .foregroundStyle(.secondary)
                                        .frame(width: 18)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(recent.title).lineLimit(1)
                                        Text(recent.address)
                                            .font(.caption)
                                            .foregroundStyle(.tertiary)
                                            .lineLimit(1)
                                            .truncationMode(.middle)
                                    }
                                    Spacer(minLength: 0)
                                }
                                .padding(.vertical, 5)
                                .padding(.horizontal, 8)
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                Button("Remove from Recently Read", role: .destructive) { reader.forget(recent) }
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: 560, alignment: .leading)
            .padding(40)
            .frame(maxWidth: .infinity)
        }
    }
}

/// "What do you want to know?" for a fresh clip: quick actions or a question.
struct ClipCard: View {
    let clip: ReaderClip
    let workspace: WorkspaceModel
    @State private var question = ""
    @FocusState private var focused: Bool

    private struct Action: Identifiable {
        let title: String
        let symbol: String
        let prompt: String
        var id: String { title }
    }

    private var actions: [Action] {
        if clip.wholeArticle {
            return [
                Action(title: "Summarize", symbol: "text.append", prompt: "Summarize this article: the main idea first, then the key points, with a diagram of how they fit together."),
                Action(title: "Concept Map", symbol: "point.3.connected.trianglepath.dotted", prompt: "Draw a mind map of the concepts in this article and how they relate, then explain the most important connections."),
                Action(title: "Walk Me Through", symbol: "play.circle", prompt: "Walk me through this article step by step with an interactive diagram I can play."),
                Action(title: "Quiz Me", symbol: "graduationcap", prompt: "Draw a step-by-step diagram of this article's main process so I can quiz myself on it, then give me three questions to check my understanding."),
            ]
        }
        return [
            Action(title: "Explain", symbol: "text.bubble", prompt: "Explain this part in plain language."),
            Action(title: "Interactive Diagram", symbol: "point.3.connected.trianglepath.dotted", prompt: "Turn this into an interactive diagram I can step through, and explain each step."),
            Action(title: "Simplify", symbol: "wand.and.stars", prompt: "Explain this like I'm new to the topic, with an everyday analogy and a simple diagram."),
            Action(title: "Quiz Me", symbol: "graduationcap", prompt: "Draw a step-by-step diagram of this so I can quiz myself on it, then give me three questions to check my understanding."),
        ]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                preview
                VStack(alignment: .leading, spacing: 3) {
                    Text(clip.wholeArticle ? "The whole article" : "What do you want to know about this?")
                        .font(.headline)
                    Text(clip.label)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    if !clip.text.isEmpty {
                        Text(clip.text.replacingOccurrences(of: "\n", with: " "))
                            .font(.caption)
                            .foregroundStyle(.tertiary)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
                Button {
                    workspace.pendingClip = nil
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .bold))
                        .frame(width: 20, height: 20)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Discard this clip")
                .keyboardShortcut(.cancelAction)
            }
            HStack(spacing: 6) {
                ForEach(actions) { action in
                    Button {
                        ask(action.prompt)
                    } label: {
                        Label(action.title, systemImage: action.symbol)
                    }
                    .buttonStyle(.bordered)
                }
            }
            .controlSize(.small)
            .disabled(isBusy)
            HStack(spacing: 8) {
                TextField("Or ask anything about it…", text: $question)
                    .textFieldStyle(.plain)
                    .focused($focused)
                    .onSubmit { ask(question) }
                Button {
                    ask(question)
                } label: {
                    Image(systemName: "arrow.up")
                        .font(.system(size: 11, weight: .bold))
                        .frame(width: 20, height: 20)
                }
                .buttonStyle(.glassProminent)
                .buttonBorderShape(.circle)
                .disabled(isBusy || question.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(.quaternary.opacity(0.5), in: .capsule)
            if isBusy {
                Text("The assistant is still answering. Ask once it's done.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(14)
        .frame(maxWidth: 620)
        // Solid, so it reads the same over a white page or a dark one.
        .background(Color(nsColor: .windowBackgroundColor), in: .rect(cornerRadius: 18))
        .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(.separator))
        .shadow(color: .black.opacity(0.28), radius: 22, y: 8)
        .onAppear { focused = true }
    }

    private var isBusy: Bool { workspace.assistant.selectedThread?.isBusy ?? false }

    @ViewBuilder
    private var preview: some View {
        if let image = clip.image {
            Image(nsImage: image)
                .resizable()
                .aspectRatio(contentMode: .fit)
                .frame(maxWidth: 120, maxHeight: 72)
                .clipShape(.rect(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(.separator))
        } else {
            Image(systemName: "doc.text")
                .font(.system(size: 26, weight: .light))
                .foregroundStyle(.tint)
                .frame(width: 44, height: 44)
        }
    }

    private func ask(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, !isBusy else { return }
        Task { await workspace.ask(text, about: clip) }
    }
}

/// Puts the model-owned page view into SwiftUI. The page moves between containers when
/// SwiftUI rebuilds the reader, rather than being recreated.
private struct ReaderHost: NSViewRepresentable {
    let host: ReaderHostView

    /// Sizes its one subview to fill it.
    final class Container: NSView {
        override func layout() {
            super.layout()
            for view in subviews { view.frame = bounds }
        }
    }

    func makeNSView(context: Context) -> Container {
        let container = Container()
        attach(to: container)
        return container
    }

    func updateNSView(_ container: Container, context: Context) {
        if host.superview !== container { attach(to: container) }
    }

    static func dismantleNSView(_ container: Container, coordinator: ()) {
        for view in container.subviews { view.removeFromSuperview() }
    }

    private func attach(to container: Container) {
        host.removeFromSuperview()
        host.frame = container.bounds
        container.addSubview(host)
        container.needsLayout = true
    }
}
