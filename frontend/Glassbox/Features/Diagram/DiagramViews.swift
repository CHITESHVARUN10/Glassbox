import GlassboxCore
import SwiftUI

/// Fence tags rendered as diagrams instead of code.
enum DiagramFence {
    static let tags: Set<String> = ["glassbox", "glassbox-diagram", "diagram"]

    static func isDiagram(_ language: String?) -> Bool {
        guard let language else { return false }
        return tags.contains(language.trimmingCharacters(in: .whitespaces).lowercased())
    }

    /// The body of the first diagram fence in a Markdown document.
    static func firstDiagram(in markdown: String) -> String? {
        var body: [Substring]?
        for line in markdown.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if body != nil {
                if trimmed.hasPrefix("```") { return body!.joined(separator: "\n") }
                body!.append(line)
            } else if trimmed.hasPrefix("```"), isDiagram(String(trimmed.dropFirst(3))) {
                body = []
            }
        }
        return nil
    }
}

/// Layouts by source text, so re-rendering a streaming answer doesn't redo the work, plus which
/// diagrams have already played their entrance animation.
enum DiagramCache {
    private static var outcomes: [String: DiagramOutcome] = [:]
    private static var order: [String] = []
    /// Hashes of sources whose entrance already played (bounded, like `outcomes`).
    private static var animated: Set<Int> = []
    private static var animatedOrder: [Int] = []

    static func outcome(for source: String) -> DiagramOutcome {
        if let cached = outcomes[source] { return cached }
        let outcome = layoutDiagram(source: source)
        if case .incomplete = outcome { return outcome }
        outcomes[source] = outcome
        order.append(source)
        if order.count > 80 {
            outcomes[order.removeFirst()] = nil
        }
        return outcome
    }

    /// True the first time it's asked about `source`.
    static func claimEntrance(for source: String) -> Bool {
        let key = source.hashValue
        guard animated.insert(key).inserted else { return false }
        animatedOrder.append(key)
        if animatedOrder.count > 400 {
            animated.remove(animatedOrder.removeFirst())
        }
        return true
    }
}

/// Where the editor's cursor is, so diagrams can light up the node for that code.
struct EditorFocus: Equatable {
    let path: String
    let line: Int
}

/// Opens a diagram in the workspace's canvas. Compares equal to itself so passing it down the
/// environment doesn't invalidate every view that reads it.
struct DiagramOpener: Equatable {
    let open: (DiagramLayout, String, DiagramOrigin?) -> Void

    static func == (lhs: DiagramOpener, rhs: DiagramOpener) -> Bool { true }
}

/// Puts a shell command into the run panel (from a code block in an answer).
struct CommandRunner: Equatable {
    let prepare: (String) -> Void

    static func == (lhs: CommandRunner, rhs: CommandRunner) -> Bool { true }
}

extension EnvironmentValues {
    /// Nil outside a workspace.
    @Entry var runCommand: CommandRunner?
    /// Nil outside a workspace.
    @Entry var openDiagram: DiagramOpener?
    /// The answer a diagram in the transcript belongs to.
    @Entry var diagramOrigin: DiagramOrigin?
    @Entry var editorFocus: EditorFocus?
}

extension DiagramLayout {
    func nodes(at focus: EditorFocus?, current: (CodeAnchor) -> CodeAnchor = { $0 }) -> Set<String> {
        guard let focus else { return [] }
        return Set(nodes.filter { $0.code.map(current)?.contains(path: focus.path, line: focus.line) == true }.map(\.id))
    }

    /// Every code reference: boxes, steps and scenario steps.
    var allAnchors: [CodeAnchor] {
        nodes.compactMap(\.code) + steps.compactMap(\.code) + scenarios.flatMap { $0.steps.compactMap(\.code) }
    }
}

// MARK: - Inline (chat)

/// A ```glassbox fenced block in an answer.
struct DiagramBlock: View {
    let source: String

    var body: some View {
        switch DiagramCache.outcome(for: source) {
        case .ready(let layout):
            DiagramCard(layout: layout, source: source)
        case .incomplete:
            DiagramPlaceholder()
        case .invalid(let message):
            DiagramProblem(message: message, source: source)
        }
    }
}

/// An inline diagram: header with controls, the canvas scaled to fit, the current step, caption.
struct DiagramCard: View {
    let layout: DiagramLayout
    let source: String

    @Environment(ThemeStore.self) private var themeStore
    @Environment(\.openURL) private var openURL
    @Environment(\.openDiagram) private var openDiagram
    @Environment(\.diagramOrigin) private var origin
    @Environment(\.editorFocus) private var editorFocus
    @State private var player = DiagramPlayer()
    @State private var width: CGFloat = 0
    @State private var animatesEntrance = true

    private let maxHeight: CGFloat = 340

    var body: some View {
        let available = max(width - 24, 120)
        let scale = min(1, available / layout.width, maxHeight / layout.height)
        VStack(alignment: .leading, spacing: 10) {
            DiagramHeader(layout: layout, source: source, player: player, onExpand: openDiagram.map { opener in { opener.open(layout, source, origin) } })
            if layout.scenarios.count > 1 {
                ScenarioPicker(layout: layout, player: player)
            }
            DiagramCanvas(
                layout: layout,
                player: player,
                focusedNodes: layout.nodes(at: editorFocus),
                animatesEntrance: animatesEntrance,
                onSelectNode: select
            )
            .scaleEffect(scale, anchor: .topLeading)
            .frame(width: layout.width * scale, height: layout.height * scale, alignment: .topLeading)
            .frame(maxWidth: .infinity)
            if layout.kind == .state, layout.initial != nil {
                StateMachineBar(layout: layout, player: player)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .background(.primary.opacity(0.04), in: .rect(cornerRadius: 9))
            }
            if player.quiz != nil {
                if let step = player.current {
                    StepCaption(step: step, index: player.index ?? 0, count: player.steps.count)
                }
                QuizPrompt(player: player)
            } else if let step = player.current {
                StepCaption(step: step, index: player.index ?? 0, count: player.steps.count)
            } else {
                if let caption = layout.caption {
                    Text(caption)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                InteractionHint(layout: layout)
            }
        }
        .padding(12)
        .background(DiagramSurface.color(for: themeStore.theme).opacity(0.75), in: .rect(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Color.primary.opacity(0.1)))
        .onGeometryChange(for: CGFloat.self, of: { $0.size.width }) { width = $0 }
        .onAppear {
            animatesEntrance = DiagramCache.claimEntrance(for: source) && themeStore.animatesDiagrams
            player.steps = layout.steps
        }
    }

    private func select(_ node: DiagramNode) {
        if handleInteraction(node, layout: layout, player: player) { return }
        if let code = node.code, !code.isHistorical {
            openURL(code.fileReference.url)
        }
        if let step = player.steps.firstIndex(where: { $0.nodes.contains(node.id) }) {
            player.go(to: step)
        }
    }
}

/// Title, kind icon, playback and actions.
struct DiagramHeader: View {
    let layout: DiagramLayout
    let source: String
    let player: DiagramPlayer
    var showsCode: Binding<Bool>?
    var onExpand: (() -> Void)?
    var onClose: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: layout.kind.symbolName)
                .font(.caption)
                .foregroundStyle(.tint)
            Text(layout.title ?? "Diagram")
                .font(.callout.weight(.semibold))
                .lineLimit(1)
            Spacer(minLength: 8)
            if player.steps.count > 1 {
                PlaybackControls(player: player)
            }
            Menu {
                if player.canQuiz {
                    Button("Quiz Me", systemImage: "graduationcap") { player.startQuiz() }
                }
                if layout.kind == .state, let initial = layout.initial {
                    Button("Step Through It", systemImage: "hand.tap") { player.startSimulation(at: initial) }
                }
                DiagramExportMenu(layout: layout, source: source)
                Divider()
                Button("Copy Diagram Source", systemImage: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(source, forType: .string)
                }
            } label: {
                Image(systemName: "ellipsis")
            }
            .menuStyle(.button)
            .buttonStyle(.borderless)
            .menuIndicator(.hidden)
            .fixedSize()
            .help("More")
            if let showsCode {
                Toggle(isOn: showsCode.animation(.snappy)) {
                    Label("Code", systemImage: "chevron.left.forwardslash.chevron.right")
                        .font(.caption.weight(.medium))
                }
                .toggleStyle(.button)
                .buttonStyle(.borderless)
                .help(showsCode.wrappedValue ? "Hide the editor and give the diagram the room" : "Show the editor under the diagram")
            }
            if let onExpand {
                Button(action: onExpand) {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                }
                .buttonStyle(.borderless)
                .help("Open large in the canvas")
            }
            if let onClose {
                Button(action: onClose) {
                    Image(systemName: "xmark")
                }
                .buttonStyle(.borderless)
                .keyboardShortcut(.cancelAction)
                .help("Close the canvas")
            }
        }
    }
}

struct PlaybackControls: View {
    let player: DiagramPlayer

    var body: some View {
        HStack(spacing: 2) {
            Button(action: player.previous) {
                Image(systemName: "backward.end.fill")
            }
            .disabled(!player.isActive || player.index == 0)
            .help("Previous step")
            Button(action: player.togglePlay) {
                Image(systemName: player.isPlaying ? "pause.fill" : "play.fill")
                    .frame(width: 14)
            }
            .help(player.isPlaying ? "Pause" : "Play the flow step by step")
            Button(action: player.next) {
                Image(systemName: "forward.end.fill")
            }
            .disabled(player.index == player.steps.count - 1)
            .help("Next step")
            if player.isActive {
                Button(action: player.stop) {
                    Image(systemName: "stop.fill")
                }
                .help("Stop")
            }
        }
        .buttonStyle(.borderless)
        .font(.caption)
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .background(.primary.opacity(0.06), in: .capsule)
    }
}

/// "2 / 5  Title — detail" under the canvas while a flow plays.
struct StepCaption: View {
    let step: DiagramStep
    let index: Int
    let count: Int

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text("\(index + 1)/\(count)")
                .font(.caption.monospacedDigit().weight(.semibold))
                .foregroundStyle(.tint)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(.tint.opacity(0.14), in: .capsule)
            VStack(alignment: .leading, spacing: 2) {
                Text(step.title)
                    .font(.callout.weight(.semibold))
                if let detail = step.detail {
                    Text(detail)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                if step.hasPacket {
                    PacketLine(step: step)
                }
                if let code = step.code {
                    Text(code.displayLabel)
                        .font(.caption.monospaced())
                        .foregroundStyle(.tint)
                }
            }
            .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .transition(.opacity)
        .id(index)
    }
}

/// While an answer is still streaming the diagram's JSON.
struct DiagramPlaceholder: View {
    @State private var pulse = false

    var body: some View {
        HStack(spacing: 10) {
            ProgressView().controlSize(.small)
            Text("Drawing diagram…")
                .font(.callout)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, minHeight: 120)
        .background(.primary.opacity(pulse ? 0.06 : 0.03), in: .rect(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Color.primary.opacity(0.08)))
        .onAppear {
            withAnimation(.easeInOut(duration: 1).repeatForever()) { pulse = true }
        }
    }
}

/// A diagram the agent wrote but that can't be drawn.
struct DiagramProblem: View {
    let message: String
    let source: String
    @State private var showsSource = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label("Couldn't draw this diagram", systemImage: "exclamationmark.triangle")
                .font(.callout.weight(.semibold))
                .foregroundStyle(.orange)
            Text(message)
                .font(.caption)
                .foregroundStyle(.secondary)
            DisclosureGroup("Source", isExpanded: $showsSource) {
                ScrollView(.horizontal) {
                    Text(source)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .padding(.vertical, 4)
                }
            }
            .font(.caption)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.orange.opacity(0.06), in: .rect(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.orange.opacity(0.25)))
    }
}

// MARK: - Canvas (workspace)

/// A diagram opened next to the code.
struct DiagramPresentation: Identifiable {
    let id = UUID()
    let layout: DiagramLayout
    let source: String
    var autoplay = false
    /// Development: start the canvas doing something (`--quiz`, `--simulate`, `--scenario N`).
    var interaction: DiagramStartInteraction?
    /// The answer that drew it, so its line references can follow later edits.
    var origin: DiagramOrigin?
}

/// Which answer a diagram came from: its thread and when it was written.
struct DiagramOrigin: Equatable, Hashable {
    let threadID: String
    /// Milliseconds since 1970 (`TranscriptItem.createdAt`).
    let createdAt: Int64
}

/// A diagram's code reference and where its lines are now.
struct TracedAnchor: Equatable {
    let anchor: CodeAnchor
    let original: CodeAnchor
    let drift: LineDrift

    var explanation: String {
        let was = original.fileReference.label
        switch drift {
        case .unchanged: return "Unchanged since the diagram was drawn"
        case .moved: return "Moved since the diagram was drawn (was \(was))"
        case .edited: return "Edited since the diagram was drawn (was \(was))"
        case .removed: return "Deleted since the diagram was drawn (was \(was))"
        }
    }
}

extension LineDrift {
    var symbolName: String {
        switch self {
        case .unchanged: "checkmark"
        case .moved: "arrow.up.arrow.down"
        case .edited: "pencil"
        case .removed: "trash"
        }
    }
}

enum DiagramStartInteraction {
    case quiz
    case simulate
    case scenario(Int)
}

/// The explain canvas: the diagram fills the main area with a walkthrough column beside it
/// (each step's explanation and its actual code). Playing a flow highlights each step's code in
/// the editor; moving the cursor in the editor lights up the node for that code.
struct DiagramPanel: View {
    let presentation: DiagramPresentation
    @Bindable var workspace: WorkspaceModel
    /// A compare diagram laid out again for the canvas's shape (side by side or stacked).
    @State private var fitted: (aspect: Double, layout: DiagramLayout)?
    private var layout: DiagramLayout { fitted?.layout ?? presentation.layout }

    @Environment(ThemeStore.self) private var themeStore
    @State private var player = DiagramPlayer()
    @State private var zoom: CGFloat = 1
    /// The zoom when a pinch began.
    @State private var pinchBase: CGFloat?
    @State private var selectedNode: String?

    var body: some View {
        VStack(spacing: 0) {
            DiagramHeader(
                layout: layout,
                source: presentation.source,
                player: player,
                // Next to an article the reader is already underneath.
                showsCode: workspace.showsReader ? nil : $workspace.diagramShowsCode,
                onClose: { workspace.diagram = nil }
            )
            .padding(.horizontal, 14)
            .padding(.vertical, 8)
            .overlay(alignment: .bottom) { Divider().opacity(0.5) }

            GeometryReader { proxy in
                let wide = proxy.size.width >= 760
                HStack(spacing: 0) {
                    canvas
                    if wide {
                        Divider().opacity(0.5)
                        DiagramWalkthrough(
                            layout: layout,
                            player: player,
                            workspace: workspace,
                            selectedNode: $selectedNode
                        )
                        .frame(width: min(380, max(280, proxy.size.width * 0.28)))
                    }
                }
                .overlay(alignment: .bottom) {
                    if !wide, !player.steps.isEmpty { compactSteps }
                }
            }
        }
        .background(DiagramSurface.color(for: themeStore.theme).opacity(0.6))
        .onAppear {
            player.steps = layout.steps
            player.onStep = { [workspace] step in
                guard let code = step.code, !code.isHistorical else { return }
                let reference = workspace.currentAnchor(code).fileReference
                Task { await workspace.reveal(path: reference.path, lines: reference.lines, selects: false) }
            }
        }
        .onDisappear { player.stop() }
        .task(id: TraceKey(diagram: presentation.id, disk: workspace.diskRevision)) {
            await workspace.traceDiagramAnchors()
        }
        .task {
            if presentation.autoplay {
                try? await Task.sleep(for: .seconds(1.2))
                player.play()
            }
            switch presentation.interaction {
            case .quiz: player.startQuiz()
            case .simulate:
                if let initial = layout.initial { player.startSimulation(at: initial) }
            case .scenario(let index): player.choose(scenario: index, in: layout)
            case nil: break
            }
        }
    }

    /// Room kept under the diagram for the state machine bar.
    private var reservedBottom: CGFloat {
        layout.kind == .state && layout.initial != nil ? 60 : 0
    }

    private var canvas: some View {
        GeometryReader { proxy in
            let fit = min(
                2.2,
                (proxy.size.width - 48) / layout.width,
                (proxy.size.height - 48 - reservedBottom) / layout.height
            )
            let scale = max(0.3, fit * zoom)
            ScrollView([.horizontal, .vertical]) {
                DiagramCanvas(
                    layout: layout,
                    player: player,
                    focusedNodes: layout.nodes(at: focus, current: workspace.currentAnchor).union(selectedNode.map { [$0] } ?? []),
                    issues: issueMarks,
                    onSelectNode: select
                )
                .scaleEffect(scale, anchor: .topLeading)
                .frame(width: layout.width * scale, height: layout.height * scale, alignment: .topLeading)
                .padding(24)
                .padding(.bottom, reservedBottom)
                .frame(minWidth: proxy.size.width, minHeight: proxy.size.height)
            }
            .scrollIndicators(.automatic)
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if !issueMarks.isEmpty { issueBanner }
        }
        .simultaneousGesture(
            MagnifyGesture()
                .onChanged { value in
                    let base = pinchBase ?? zoom
                    pinchBase = base
                    zoom = min(3, max(0.4, base * value.magnification))
                }
                .onEnded { _ in pinchBase = nil }
        )
        .onGeometryChange(for: Double.self) { proxy in
            // Quarter steps, so resizing doesn't re-lay out on every frame.
            let size = proxy.size
            guard size.height > 0 else { return 1.6 }
            return (Double(size.width / size.height) * 4).rounded() / 4
        } action: { aspect in
            fit(to: aspect)
        }
        .overlay(alignment: .bottomTrailing) { zoomControls.padding(12) }
        .overlay(alignment: .bottomLeading) {
            if layout.hasChanges {
                ChangeLegend().padding(12)
            } else if let notice = driftNotice {
                Label(notice.text, systemImage: notice.symbol)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .glassSurface(in: .capsule)
                    .padding(12)
                    .help("The diagram's line references were followed through edits made since it was drawn")
            }
        }

        .overlay(alignment: .bottom) {
            if layout.kind == .state, layout.initial != nil {
                StateMachineBar(layout: layout, player: player)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .frame(maxWidth: 620)
                    .glassSurface(in: .capsule)
                    .padding(.bottom, 12)
                    .padding(.leading, 16)
                    .padding(.trailing, 132)
            }
        }
    }

    private func fit(to aspect: Double) {
        guard presentation.layout.isCompare, aspect > 0, fitted?.aspect != aspect,
              case .ready(let layout) = layoutDiagramFitting(source: presentation.source, aspect: aspect)
        else { return }
        fitted = (aspect, layout)
    }

    private var focus: EditorFocus? {
        guard let document = workspace.activeDocument else { return nil }
        return EditorFocus(path: document.relativePath, line: document.cursor.line)
    }

    /// "Code changed since this was drawn": how many references were followed.
    private var driftNotice: (text: String, symbol: String)? {
        let drifted = workspace.tracedAnchors.values.filter { $0.drift != .unchanged }
        guard !drifted.isEmpty else { return nil }
        let removed = drifted.filter { $0.drift == .removed }.count
        if removed > 0 {
            return ("\(removed) referenced part\(removed == 1 ? " was" : "s were") deleted since this was drawn", "trash")
        }
        let count = drifted.count
        return ("Code changed since this was drawn · \(count) reference\(count == 1 ? "" : "s") followed", "arrow.up.arrow.down")
    }

    /// Boxes the last command run in the run panel points at.
    private var issueMarks: [String: DiagramIssueMark] {
        layout.issueMarks(for: workspace.run.issues)
    }

    /// "The last run failed here": names the command and jumps to the worst spot.
    private var issueBanner: some View {
        let marks = issueMarks.sorted { ($0.value.severity.rank, $0.key) < ($1.value.severity.rank, $1.key) }
        let worst = marks.first?.value
        return HStack(spacing: 8) {
            Image(systemName: worst?.severity.symbolName ?? "exclamationmark.triangle.fill")
                .foregroundStyle(worst?.severity.color ?? .orange)
            if let worst {
                Text("\(worst.severity == .error ? "Failed at" : "Flagged at") \(worst.issue.locationLabel)")
                    .font(.caption.weight(.semibold))
                    .fixedSize()
                if let message = worst.issue.message {
                    Text(message)
                        .font(.caption)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            Spacer(minLength: 8)
            Text("\(workspace.run.lastCommand ?? "last run") · \(marks.count) box\(marks.count == 1 ? "" : "es")")
                .font(.caption2.monospaced())
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Button("Show") {
                guard let first = marks.first else { return }
                selectedNode = first.key
                let reference = first.value.issue.lineReference
                Task { await workspace.reveal(path: reference.path, lines: reference.lines) }
            }
            .controlSize(.small)
            .help("Open the line that failed")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background((worst?.severity.color ?? .orange).opacity(0.1))
        .overlay(alignment: .bottom) { Divider().opacity(0.5) }
    }

    private func select(_ node: DiagramNode) {
        if handleInteraction(node, layout: layout, player: player) { return }
        selectedNode = node.id
        // A box the last run complained about opens the failing line rather than the box's code.
        if let mark = issueMarks[node.id] {
            let reference = mark.issue.lineReference
            Task { await workspace.reveal(path: reference.path, lines: reference.lines) }
            return
        }
        if let step = player.steps.firstIndex(where: { $0.nodes.contains(node.id) }) {
            player.go(to: step)
        }
        if let code = node.code, !code.isHistorical {
            let reference = workspace.currentAnchor(code).fileReference
            Task { await workspace.reveal(path: reference.path, lines: reference.lines, selects: false) }
        }
    }

    private var zoomControls: some View {
        HStack(spacing: 2) {
            Button { zoom = max(0.4, zoom / 1.2) } label: { Image(systemName: "minus.magnifyingglass") }
                .help("Zoom out")
            Button { zoom = 1 } label: { Text("Fit").font(.caption.weight(.medium)) }
                .help("Fit the diagram")
            Button { zoom = min(3, zoom * 1.2) } label: { Image(systemName: "plus.magnifyingglass") }
                .help("Zoom in")
        }
        .buttonStyle(.borderless)
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .glassSurface(in: .capsule)
    }

    /// Narrow windows: the current step floats over the bottom of the canvas.
    private var compactSteps: some View {
        Group {
            if player.quiz != nil {
                QuizPrompt(player: player)
            } else if let step = player.current {
                StepCaption(step: step, index: player.index ?? 0, count: player.steps.count)
            } else {
                Text("Press play to walk through the flow.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .frame(maxWidth: 560)
        .glassSurface(in: .rect(cornerRadius: 14))
        .padding(12)
        .padding(.trailing, 120)
    }
}

/// The text beside the diagram: what it shows, then every step. The current step expands with
/// its explanation and the code it's about.
private struct DiagramWalkthrough: View {
    let layout: DiagramLayout
    let player: DiagramPlayer
    let workspace: WorkspaceModel
    @Binding var selectedNode: String?

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let caption = layout.caption {
                        Text(caption)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    InteractionHint(layout: layout)
                    if layout.scenarios.count > 1 {
                        ScenarioPicker(layout: layout, player: player)
                        if let detail = layout.scenarios[player.scenario].detail {
                            Text(detail)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    if player.steps.isEmpty {
                        nodeList
                    } else {
                        HStack {
                            Text("Walkthrough")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .textCase(.uppercase)
                            Spacer()
                            if player.quiz == nil && player.canQuiz {
                                Button("Quiz Me", systemImage: "graduationcap", action: player.startQuiz)
                                    .buttonStyle(.borderless)
                                    .font(.caption.weight(.medium))
                                    .help("Guess which part acts at each step")
                            }
                            if player.index == nil {
                                Button("Play", systemImage: "play.fill", action: player.play)
                                    .buttonStyle(.borderless)
                                    .font(.caption.weight(.medium))
                            }
                        }
                        QuizPrompt(player: player)
                        // During a quiz the steps ahead stay hidden.
                        let visible = player.quiz == nil ? player.steps.count : (player.index ?? 0) + 1
                        ForEach(Array(player.steps.prefix(visible).enumerated()), id: \.offset) { index, step in
                            StepCard(
                                step: step,
                                index: index,
                                isCurrent: index == player.index,
                                workspace: workspace,
                                select: { player.go(to: index) }
                            )
                            .id(index)
                        }
                    }
                }
                .padding(16)
            }
            .onChange(of: player.index) { _, index in
                if let index { withAnimation(.snappy) { reader.scrollTo(index, anchor: .center) } }
            }
        }
    }

    /// Diagrams without a flow: each box, what it is, and a way to its code.
    private var nodeList: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Parts")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            ForEach(layout.nodes, id: \.id) { node in
                Button {
                    selectedNode = node.id
                    if let reference = node.code.map(workspace.currentAnchor)?.fileReference {
                        Task { await workspace.reveal(path: reference.path, lines: reference.lines, selects: false) }
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(node.label)
                            .font(.callout.weight(.semibold))
                        if let detail = node.detail {
                            Text(detail)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if let code = node.code {
                            AnchorLabel(anchor: code, workspace: workspace)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(10)
                    .background(
                        selectedNode == node.id ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(Color.primary.opacity(0.04)),
                        in: .rect(cornerRadius: 10)
                    )
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            }
        }
    }
}

private struct StepCard: View {
    let step: DiagramStep
    let index: Int
    let isCurrent: Bool
    let workspace: WorkspaceModel
    let select: () -> Void

    var body: some View {
        Button(action: select) {
            HStack(alignment: .top, spacing: 10) {
                Text("\(index + 1)")
                    .font(.caption.monospacedDigit().weight(.bold))
                    .foregroundStyle(isCurrent ? Color.white : Color.secondary)
                    .frame(width: 22, height: 22)
                    .background(isCurrent ? AnyShapeStyle(.tint) : AnyShapeStyle(Color.primary.opacity(0.08)), in: .circle)
                VStack(alignment: .leading, spacing: 6) {
                    Text(step.title)
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(isCurrent ? .primary : .secondary)
                    if let detail = step.detail, isCurrent || detail.count < 90 {
                        Text(detail)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    if step.hasPacket {
                        PacketLine(step: step)
                    }
                    if let code = step.code {
                        if isCurrent {
                            CodeSnippet(anchor: code, workspace: workspace)
                        } else {
                            AnchorLabel(anchor: code, workspace: workspace)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(10)
            .background(isCurrent ? AnyShapeStyle(.tint.opacity(0.12)) : AnyShapeStyle(Color.clear), in: .rect(cornerRadius: 12))
            .overlay {
                if isCurrent { RoundedRectangle(cornerRadius: 12).strokeBorder(.tint.opacity(0.35)) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .animation(.snappy, value: isCurrent)
    }
}

/// The lines a step points at, read from the project (or the open, possibly edited, tab).
private struct CodeSnippet: View {
    let anchor: CodeAnchor
    let workspace: WorkspaceModel
    @Environment(ThemeStore.self) private var themeStore
    @State private var lines: [(number: Int, text: String)] = []

    /// The lines as they are now (followed through edits since the diagram was drawn).
    private var current: CodeAnchor { workspace.currentAnchor(anchor) }

    var body: some View {
        let reference = current.fileReference
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                AnchorLabel(anchor: anchor, workspace: workspace)
                Spacer()
                if anchor.isHistorical {
                    Label("Earlier version", systemImage: "clock.arrow.circlepath")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .help("These lines are from commit \(anchor.revision ?? ""), not the current files")
                } else {
                    Button {
                        workspace.diagramShowsCode = true
                        Task { await workspace.reveal(path: reference.path, lines: reference.lines, selects: false) }
                    } label: {
                        Label("Open", systemImage: "arrow.up.forward.square")
                            .font(.caption)
                    }
                    .buttonStyle(.borderless)
                    .help("Show this code in the editor under the diagram")
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            if !lines.isEmpty {
                Divider().opacity(0.4)
                ScrollView(.horizontal) {
                    VStack(alignment: .leading, spacing: 1) {
                        ForEach(lines, id: \.number) { line in
                            HStack(spacing: 10) {
                                Text("\(line.number)")
                                    .foregroundStyle(.tertiary)
                                    .frame(minWidth: 24, alignment: .trailing)
                                Text(line.text.isEmpty ? " " : line.text)
                            }
                        }
                    }
                    .font(.system(size: 11, design: .monospaced))
                    .fixedSize()
                    .padding(8)
                }
                .scrollIndicators(.never)
            }
        }
        .background(Color(nsColor: themeStore.theme.editorBackground).opacity(0.9), in: .rect(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.primary.opacity(0.08)))
        .task(id: TraceKey(anchor: current, disk: workspace.diskRevision)) {
            lines = await workspace.snippet(path: reference.path, lines: reference.lines, revision: anchor.revision) ?? []
        }
    }
}

/// Reruns a task when the diagram, a reference or the files on disk change.
private struct TraceKey: Hashable {
    var diagram: UUID?
    var anchor: CodeAnchor?
    var disk: Int

    init(diagram: UUID? = nil, anchor: CodeAnchor? = nil, disk: Int) {
        self.diagram = diagram
        self.anchor = anchor
        self.disk = disk
    }
}

/// `cart.py:12–14`, followed to where the lines are now, with a mark when they moved.
private struct AnchorLabel: View {
    let anchor: CodeAnchor
    let workspace: WorkspaceModel

    var body: some View {
        let traced = workspace.drift(of: anchor)
        HStack(spacing: 4) {
            Text(workspace.currentAnchor(anchor).displayLabel)
                .font(.caption.monospaced())
                .foregroundStyle(.tint)
                .lineLimit(1)
                .truncationMode(.head)
            if let traced {
                Image(systemName: traced.drift.symbolName)
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(traced.drift == .removed ? Color.red : Color.secondary)
                    .help(traced.explanation)
            }
        }
    }
}

/// What a step carries: `[🔒 Encrypt]  GET /orders → TLS record`.
struct PacketLine: View {
    let step: DiagramStep
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        let isDark = themeStore.theme.isDark
        let color = step.effect?.colorName.flatMap { DiagramPalette.color($0, isDark: isDark) } ?? Color.accentColor
        HStack(spacing: 6) {
            if let effect = step.effect {
                Label(effect.title, systemImage: effect.symbolName)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(color)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(color.opacity(0.14), in: .capsule)
                    .lineLimit(1)
                    .fixedSize()
            }
            if let payload = step.payload {
                Text(payload)
                    .font(.caption.monospaced())
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            if let result = step.result {
                Image(systemName: "arrow.right")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.secondary)
                    .fixedSize()
                Text(result)
                    .font(.caption.monospaced())
                    .foregroundStyle(color)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Key for compare diagrams' change marks.
private struct ChangeLegend: View {
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        HStack(spacing: 12) {
            ForEach([DiagramChange.added, .changed, .removed], id: \.self) { change in
                HStack(spacing: 5) {
                    Circle()
                        .fill(DiagramPalette.color(change.colorName, isDark: themeStore.theme.isDark) ?? .secondary)
                        .frame(width: 7, height: 7)
                    Text(change.label)
                }
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .glassSurface(in: .capsule)
    }
}
