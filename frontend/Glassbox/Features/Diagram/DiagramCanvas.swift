import GlassboxCore
import Observation
import SwiftUI

/// Plays a diagram's steps (which nodes and edges are lit, and when the current step started),
/// and holds what the reader is doing with it: the chosen scenario, a state machine being
/// stepped through, the time under the pointer on a timeline, folded branches and the quiz.
@Observable
final class DiagramPlayer {
    var steps: [DiagramStep] = [] {
        didSet { if let index, index >= steps.count { stop() } }
    }
    private(set) var index: Int?
    private(set) var isPlaying = false
    private(set) var stepStartedAt = Date.distantPast
    /// Called whenever a step becomes current (to highlight its code).
    @ObservationIgnored var onStep: ((DiagramStep) -> Void)?
    @ObservationIgnored private var timer: Task<Void, Never>?

    var current: DiagramStep? {
        index.flatMap { steps.indices.contains($0) ? steps[$0] : nil }
    }
    var isActive: Bool { current != nil }
    var activeNodes: Set<String> { Set(current?.nodes ?? []) }
    var activeEdges: Set<String> { Set(current?.edges ?? []) }

    func togglePlay() {
        isPlaying ? pause() : play()
    }

    func play() {
        guard !steps.isEmpty else { return }
        stopSimulation()
        quiz = nil
        if index == nil || index == steps.count - 1 {
            go(to: 0)
        }
        isPlaying = true
        scheduleNext()
    }

    func pause() {
        isPlaying = false
        timer?.cancel()
    }

    func stop() {
        pause()
        index = nil
    }

    func next() {
        go(to: min((index ?? -1) + 1, steps.count - 1))
    }

    func previous() {
        go(to: max((index ?? 1) - 1, 0))
    }

    func go(to newIndex: Int) {
        guard steps.indices.contains(newIndex) else { return }
        index = newIndex
        stepStartedAt = .now
        onStep?(steps[newIndex])
        if isPlaying { scheduleNext() }
    }

    private func scheduleNext() {
        timer?.cancel()
        guard let step = current else { return }
        // Longer explanations stay up longer.
        let reading = Double((step.detail ?? "").count + step.title.count) / 40
        let duration = 2.2 + min(reading, 4)
        timer = Task { [weak self] in
            try? await Task.sleep(for: .seconds(duration))
            guard !Task.isCancelled, let self, self.isPlaying else { return }
            if let index = self.index, index + 1 < self.steps.count {
                self.go(to: index + 1)
            } else {
                self.isPlaying = false
            }
        }
    }

    // MARK: Scenarios

    /// Which of the diagram's scenarios is loaded (0 when it has none).
    private(set) var scenario = 0

    /// Load a scenario's walkthrough and play it.
    func choose(scenario newScenario: Int, in layout: DiagramLayout) {
        guard layout.scenarios.indices.contains(newScenario) else { return }
        stop()
        scenario = newScenario
        steps = layout.scenarios[newScenario].steps
        play()
    }

    // MARK: State machines

    /// The state the reader is in while stepping through a state machine.
    private(set) var simulatedState: String?
    /// Transitions taken so far, for undo.
    private(set) var trail: [DiagramEdge] = []
    /// The transition being animated, and when it started.
    private(set) var transition: (edge: DiagramEdge, startedAt: Date)?
    var isSimulating: Bool { simulatedState != nil }

    func startSimulation(at initial: String) {
        stop()
        quiz = nil
        trail = []
        transition = nil
        simulatedState = initial
    }

    func take(_ edge: DiagramEdge) {
        guard simulatedState == edge.from else { return }
        trail.append(edge)
        let started = Date.now
        transition = (edge, started)
        simulatedState = edge.to
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(0.7))
            if self?.transition?.startedAt == started { self?.transition = nil }
        }
    }

    func undoTransition() {
        guard let last = trail.popLast() else { return }
        transition = nil
        simulatedState = last.from
    }

    func stopSimulation() {
        simulatedState = nil
        trail = []
        transition = nil
    }

    // MARK: Timelines

    /// The time under the pointer.
    var scrubTime: Double?

    // MARK: Mind maps

    /// Branches folded away.
    private(set) var collapsed: Set<String> = []

    func toggleCollapsed(_ id: String) {
        if collapsed.contains(id) { collapsed.remove(id) } else { collapsed.insert(id) }
    }

    // MARK: Quiz

    struct Quiz: Equatable {
        /// Steps guessed right on the first try, and steps asked.
        var firstTry = 0
        var asked = 0
        /// Wrong guesses for the current step.
        var misses = 0
        /// The last wrong guess, shown briefly.
        var wrongGuess: String?
        var finished = false
        /// After two misses the answer pulses.
        var showsHint: Bool { misses >= 2 }
    }

    private(set) var quiz: Quiz?
    var canQuiz: Bool { steps.count > 1 }

    /// Start at the first step; the reader then guesses which part acts in each next one.
    func startQuiz() {
        guard canQuiz else { return }
        pause()
        stopSimulation()
        quiz = Quiz()
        go(to: 0)
    }

    func endQuiz() {
        quiz = nil
        stop()
    }

    /// The parts the next step brings in (what counts as a right guess).
    var expectedGuess: Set<String> {
        guard let index, index + 1 < steps.count else { return [] }
        let next = Set(steps[index + 1].nodes)
        let fresh = next.subtracting(steps[index].nodes)
        return fresh.isEmpty ? next : fresh
    }

    /// Returns whether the guess was right (a right guess moves to the next step).
    @discardableResult
    func guess(_ node: String) -> Bool {
        guard var quiz, !quiz.finished, let index, index + 1 < steps.count else { return false }
        let expected = expectedGuess
        if expected.isEmpty || expected.contains(node) {
            reveal(firstTry: quiz.misses == 0, quiz: &quiz)
            self.quiz = quiz
            return true
        }
        quiz.misses += 1
        quiz.wrongGuess = node
        self.quiz = quiz
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(0.7))
            if self?.quiz?.wrongGuess == node { self?.quiz?.wrongGuess = nil }
        }
        return false
    }

    /// Give up on the current step: show it (it doesn't count as a first try).
    func revealAnswer() {
        guard var quiz, !quiz.finished else { return }
        reveal(firstTry: false, quiz: &quiz)
        self.quiz = quiz
    }

    private func reveal(firstTry: Bool, quiz: inout Quiz) {
        guard let index, index + 1 < steps.count else { return }
        quiz.asked += 1
        if firstTry { quiz.firstTry += 1 }
        quiz.misses = 0
        quiz.wrongGuess = nil
        go(to: index + 1)
        if index + 2 >= steps.count { quiz.finished = true }
    }
}

/// What stands out right now; everything else dims.
private struct Emphasis {
    /// Nodes with the strong highlight.
    var glowing: Set<String> = []
    /// Nodes kept at full strength.
    var nodes: Set<String> = []
    var edges: Set<String> = []
    /// How faint everything else gets.
    var dimming: Double = 0.28
}

/// Draws a laid-out diagram at its natural size, with an entrance animation, step playback and
/// the reader's interactions (hovering, scrubbing a timeline, stepping through a state machine,
/// folding branches, the quiz).
struct DiagramCanvas: View {
    let layout: DiagramLayout
    let player: DiagramPlayer
    /// Nodes whose code is under the editor's cursor.
    var focusedNodes: Set<String> = []
    var animatesEntrance = true
    /// Boxes whose code the last run complained about.
    var issues: [String: DiagramIssueMark] = [:]
    var onSelectNode: ((DiagramNode) -> Void)?

    @Environment(ThemeStore.self) private var themeStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var revealed = false
    @State private var hoveredNode: String?

    private var isDark: Bool { themeStore.theme.isDark }
    private var surface: Color { DiagramSurface.color(for: themeStore.theme) }

    var body: some View {
        let emphasis = currentEmphasis
        let hidden = layout.hiddenNodes(collapsed: player.collapsed)
        ZStack(alignment: .topLeading) {
            ForEach(Array(layout.groups.enumerated()), id: \.offset) { _, group in
                groupView(group, dimmed: emphasis != nil)
            }
            ForEach(Array(layout.guides.enumerated()), id: \.offset) { _, guide in
                EdgeShape(points: guide.points.map(\.cgPoint), cornerRadius: 0)
                    .stroke(
                        Color.primary.opacity(guide.dashed ? 0.16 : 0.35),
                        style: StrokeStyle(lineWidth: guide.dashed ? 1 : 1.4, dash: guide.dashed ? [4, 4] : [])
                    )
                    .opacity(revealed ? 1 : 0)
                    .animation(.easeOut(duration: 0.4).delay(0.1), value: revealed)
            }
            ForEach(Array(layout.labels.enumerated()), id: \.offset) { _, label in
                textLabel(label)
            }
            ForEach(layout.edges, id: \.id) { edge in
                edgeView(edge, emphasis: emphasis)
                    .opacity(hidden.contains(edge.to) || hidden.contains(edge.from) ? 0 : 1)
            }
            ForEach(layout.edges.filter { $0.label != nil }, id: \.id) { edge in
                edgeLabel(edge, emphasis: emphasis)
                    .opacity(hidden.contains(edge.to) || hidden.contains(edge.from) ? 0 : 1)
            }
            ForEach(layout.nodes, id: \.id) { node in
                nodeView(node, emphasis: emphasis)
                    .opacity(hidden.contains(node.id) ? 0 : 1)
                    .allowsHitTesting(!hidden.contains(node.id))
            }
            ForEach(layout.nodes.filter { issues[$0.id] != nil && !hidden.contains($0.id) }, id: \.id) { node in
                if let mark = issues[node.id] {
                    IssueMarkView(mark: mark, size: CGSize(width: node.width, height: node.height))
                        .position(x: node.x + node.width / 2, y: node.y + node.height / 2)
                        .allowsHitTesting(false)
                        .transition(.opacity)
                }
            }
            if let axis = layout.axis {
                playhead(axis)
                    .allowsHitTesting(false)
            }
            if player.isActive && !reduceMotion && themeStore.animatesDiagrams {
                packets
                    .allowsHitTesting(false)
            }
            if let transition = player.transition, !reduceMotion {
                TransitionToken(edge: transition.edge, startedAt: transition.startedAt, tint: themeStore.theme.accent)
                    .frame(width: layout.width, height: layout.height)
                    .allowsHitTesting(false)
            }
        }
        .frame(width: layout.width, height: layout.height, alignment: .topLeading)
        .contentShape(.rect)
        .onContinuousHover(coordinateSpace: .local) { phase in
            guard let axis = layout.axis else { return }
            switch phase {
            case .active(let point) where !player.isActive && point.x >= axis.x0 - 4 && point.x <= axis.x1 + 4:
                player.scrubTime = min(max(axis.time(at: point.x), axis.t0), axis.t1)
            default:
                if player.scrubTime != nil { player.scrubTime = nil }
            }
        }
        .animation(.easeInOut(duration: 0.3), value: player.index)
        .animation(.easeInOut(duration: 0.25), value: player.simulatedState)
        .animation(.snappy, value: player.collapsed)
        .animation(.easeOut(duration: 0.15), value: hoveredNode)
        .animation(.easeOut(duration: 0.3), value: issues)
        .onAppear {
            if animatesEntrance && !reduceMotion {
                withAnimation { revealed = true }
            } else {
                var transaction = Transaction()
                transaction.disablesAnimations = true
                withTransaction(transaction) { revealed = true }
            }
        }
    }

    private var currentEmphasis: Emphasis? {
        if player.isActive {
            let nodes = player.activeNodes
            return Emphasis(glowing: nodes, nodes: nodes, edges: player.activeEdges)
        }
        if let state = player.simulatedState {
            let out = layout.transitions(from: state)
            return Emphasis(
                glowing: [state],
                nodes: Set(out.map(\.to)).union([state]),
                edges: Set(out.map(\.id)),
                dimming: 0.4
            )
        }
        if let time = player.scrubTime {
            let nodes = layout.nodes(activeAt: time)
            return Emphasis(glowing: nodes, nodes: nodes, dimming: 0.35)
        }
        if let hovered = hoveredNode, layout.kind.highlightsNeighbors {
            let around = layout.neighborhood(of: hovered)
            guard around.edges.count > 0 else { return nil }
            return Emphasis(nodes: around.nodes, edges: around.edges, dimming: 0.4)
        }
        return nil
    }

    // MARK: Timing

    private var maxRank: Double {
        Double(max(layout.nodes.map(\.rank).max() ?? 0, layout.edges.map(\.rank).max() ?? 0))
    }

    private func delay(_ rank: UInt32) -> Double {
        let stagger = maxRank == 0 ? 0 : min(0.16, 1.1 / maxRank)
        return Double(rank) * stagger
    }

    // MARK: Elements

    private func tint(_ name: String?, fallback: Color) -> Color {
        DiagramPalette.color(name, isDark: isDark) ?? fallback
    }

    private func groupView(_ group: DiagramGroup, dimmed: Bool) -> some View {
        let color = tint(group.color, fallback: .secondary)
        return ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 16)
                .fill(color.opacity(0.05))
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(color.opacity(0.4), style: StrokeStyle(lineWidth: 1, dash: [5, 4]))
            if let label = group.label {
                Text(label)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(color)
                    .padding(.leading, 12)
                    .padding(.top, 6)
            }
        }
        .frame(width: group.width, height: group.height)
        .position(x: group.x + group.width / 2, y: group.y + group.height / 2)
        .opacity(revealed ? (dimmed ? 0.5 : 1) : 0)
        .animation(.easeOut(duration: 0.4), value: revealed)
    }

    private func textLabel(_ label: DiagramTextLabel) -> some View {
        let box: CGFloat = 240
        let alignment: Alignment = switch label.align {
        case .leading: .leading
        case .trailing: .trailing
        case .center: .center
        }
        let x: CGFloat = switch label.align {
        case .leading: label.at.x + box / 2
        case .trailing: label.at.x - box / 2
        case .center: label.at.x
        }
        return Text(label.text)
            .font(labelFont(label.style))
            .foregroundStyle(label.style == .lane ? AnyShapeStyle(.primary.opacity(0.85)) : AnyShapeStyle(.secondary))
            .lineLimit(1)
            .frame(width: box, alignment: alignment)
            .position(x: x, y: label.at.y)
            .opacity(revealed ? 1 : 0)
            .animation(.easeOut(duration: 0.35).delay(0.15), value: revealed)
    }

    private func labelFont(_ style: DiagramLabelStyle) -> Font {
        switch style {
        case .tick: .system(size: 10.5, weight: .medium).monospacedDigit()
        case .lane: .system(size: 12, weight: .semibold)
        case .note: .system(size: 11.5, weight: .medium)
        }
    }

    private func edgeView(_ edge: DiagramEdge, emphasis: Emphasis?) -> some View {
        let color = tint(edge.change?.colorName ?? edge.color, fallback: .primary.opacity(0.6))
        let isLit = emphasis?.edges.contains(edge.id) == true
        let style = StrokeStyle(
            lineWidth: isLit ? 2.6 : (edge.change == .added ? 2.2 : (edge.curved && !edge.dashed ? 2.4 : 1.8)),
            lineCap: .round,
            lineJoin: .round,
            dash: edge.dashed || edge.change == .removed ? [6, 5] : []
        )
        let headStyle = StrokeStyle(lineWidth: isLit ? 2.6 : 1.8, lineCap: .round, lineJoin: .round)
        let edgeDelay = delay(edge.rank) + 0.12
        let points = edge.cgPoints
        return ZStack(alignment: .topLeading) {
            edge.shape
                .trim(from: 0, to: revealed ? 1 : 0)
                .stroke(color, style: style)
                .animation(.easeInOut(duration: 0.55).delay(edgeDelay), value: revealed)
            Group {
                if edge.arrowEnd, let tip = points.last, points.count > 1 {
                    ArrowheadShape(tip: tip, from: edge.approachToEnd)
                        .stroke(color, style: headStyle)
                }
                if edge.arrowStart, let tip = points.first, points.count > 1 {
                    ArrowheadShape(tip: tip, from: edge.approachToStart)
                        .stroke(color, style: headStyle)
                }
            }
            .opacity(revealed ? 1 : 0)
            .animation(.easeOut(duration: 0.2).delay(edgeDelay + 0.45), value: revealed)
        }
        .shadow(color: isLit ? color.opacity(0.6) : .clear, radius: 6)
        .opacity((emphasis == nil || isLit ? 1 : emphasis!.dimming) * (edge.change == .removed ? 0.7 : 1))
    }

    @ViewBuilder
    private func edgeLabel(_ edge: DiagramEdge, emphasis: Emphasis?) -> some View {
        if let label = edge.label, let at = edge.labelAt {
            let isLit = emphasis?.edges.contains(edge.id) == true
            let alignment: Alignment = switch edge.labelAlign {
            case .leading: .leading
            case .trailing: .trailing
            case .center: .center
            }
            let box: CGFloat = 220
            let x: CGFloat = switch edge.labelAlign {
            case .leading: at.x + box / 2
            case .trailing: at.x - box / 2
            case .center: at.x
            }
            let simulating = player.isSimulating && isLit
            Text(label)
                .font(.system(size: 11.5, weight: isLit ? .semibold : .medium))
                .foregroundStyle(tint(edge.color, fallback: simulating ? themeStore.theme.accent : .secondary))
                .multilineTextAlignment(edge.labelAlign == .center ? .center : (edge.labelAlign == .leading ? .leading : .trailing))
                .padding(.horizontal, simulating ? 6 : 3)
                .padding(.vertical, simulating ? 2 : 0)
                .background(surface.opacity(0.88), in: .rect(cornerRadius: 4))
                .overlay {
                    if simulating {
                        RoundedRectangle(cornerRadius: 4).strokeBorder(themeStore.theme.accent.opacity(0.7))
                    }
                }
                .contentShape(.rect)
                .onTapGesture {
                    // Clicking an event takes that transition.
                    if simulating { player.take(edge) }
                }
                .pointerStyle(simulating ? .link : nil)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 196, alignment: alignment)
                .frame(width: box, alignment: alignment)
                .position(x: x, y: at.y)
                .opacity(revealed ? (emphasis == nil || isLit ? 1 : emphasis!.dimming) : 0)
                .animation(.easeOut(duration: 0.3).delay(delay(edge.rank) + 0.5), value: revealed)
        }
    }

    private func nodeView(_ node: DiagramNode, emphasis: Emphasis?) -> some View {
        let color = tint(node.color, fallback: themeStore.theme.accent)
        let isLit = emphasis?.glowing.contains(node.id) == true
        let isKept = emphasis == nil || emphasis!.nodes.contains(node.id)
        let quiz = player.quiz
        let isHint = quiz?.showsHint == true && player.expectedGuess.contains(node.id)
        let children = layout.kind == .radial ? layout.childCount(of: node.id) : 0
        return DiagramNodeView(
            node: node,
            tint: color,
            surface: surface,
            isDark: isDark,
            isLit: isLit,
            isFocused: focusedNodes.contains(node.id) || isHint,
            isHovered: hoveredNode == node.id,
            isWrong: quiz?.wrongGuess == node.id,
            packet: packet(for: node),
            durationText: durationText(node),
            childCount: children,
            isCollapsed: player.collapsed.contains(node.id),
            onToggleCollapse: children > 0 ? { player.toggleCollapsed(node.id) } : nil
        )
        .frame(width: node.width, height: node.height)
        .contentShape(.rect)
        .onHover { inside in hoveredNode = inside ? node.id : (hoveredNode == node.id ? nil : hoveredNode) }
        .onTapGesture { onSelectNode?(node) }
        .pointerStyle(node.code != nil || player.quiz != nil || player.isSimulating ? .link : nil)
        .help(help(for: node))
        .position(x: node.x + node.width / 2, y: node.y + node.height / 2)
        .opacity(revealed ? (isKept ? 1 : emphasis!.dimming) * (node.change == .removed && !isLit ? 0.72 : 1) : 0)
        .scaleEffect(revealed ? 1 : 0.9)
        .animation(.spring(duration: 0.5, bounce: 0.25).delay(delay(node.rank)), value: revealed)
    }

    private func help(for node: DiagramNode) -> String {
        var parts: [String] = []
        if let start = node.start, let end = node.end, let axis = layout.axis {
            parts.append(end > start ? "\(axis.format(start)) – \(axis.format(end)) (\(axis.format(end - start)))" : axis.format(start))
        }
        if node.compact || node.shape == .event {
            parts.insert(node.label, at: 0)
            if let detail = node.detail { parts.append(detail) }
        }
        if let code = node.code { parts.append("Open \(code.fileReference.label)") }
        return parts.joined(separator: "\n")
    }

    /// A span's duration, drawn inside it when its row already names it.
    private func durationText(_ node: DiagramNode) -> String? {
        guard node.shape == .span, node.compact, let axis = layout.axis,
              let start = node.start, let end = node.end else { return nil }
        return axis.format(end - start)
    }

    /// Layers: the packet, drawn in the band it has reached.
    private func packet(for node: DiagramNode) -> [PacketSegment]? {
        guard layout.kind == .layers, let index = player.index, let step = player.current,
              step.nodes.last(where: { layout.node($0)?.shape == .layer }) == node.id else { return nil }
        return layout.packetSegments(steps: player.steps, through: index)
    }

    /// The timeline's playhead: under the pointer, or at the current step while playing.
    @ViewBuilder
    private func playhead(_ axis: DiagramTimeAxis) -> some View {
        let stepTime = player.current?.nodes.compactMap { layout.node($0)?.start }.max()
        if let time = player.scrubTime ?? stepTime {
            let x = axis.x(at: time)
            let accent = themeStore.theme.accent
            ZStack(alignment: .topLeading) {
                Path { path in
                    path.move(to: CGPoint(x: x, y: axis.top))
                    path.addLine(to: CGPoint(x: x, y: axis.bottom))
                }
                .stroke(accent, style: StrokeStyle(lineWidth: 1.5, lineCap: .round))
                Text(axis.format(time))
                    .font(.system(size: 10.5, weight: .bold).monospacedDigit())
                    .foregroundStyle(.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(accent, in: .capsule)
                    .fixedSize()
                    .position(x: x, y: axis.top - 10)
            }
            .frame(width: layout.width, height: layout.height, alignment: .topLeading)
            .animation(player.scrubTime == nil ? .easeInOut(duration: 0.35) : nil, value: time)
        }
    }

    /// What travels during the current step: glowing dots along its edges, or, when the step
    /// carries a payload or an effect, labelled packets that encrypt, fragment, drop…
    @ViewBuilder
    private var packets: some View {
        let edges = layout.edges.filter { player.activeEdges.contains($0.id) }
        let started = player.stepStartedAt
        if layout.kind == .layers {
            // The packet lives in the band (see `packet(for:)`).
            EmptyView()
        } else if let step = player.current, step.hasPacket {
            TimelineView(.animation) { context in
                let elapsed = context.date.timeIntervalSince(started)
                ZStack(alignment: .topLeading) {
                    if edges.isEmpty, let node = layout.nodes.last(where: { player.activeNodes.contains($0.id) }) {
                        // A transform at one node: the packet hovers over it while it changes.
                        let t = min(elapsed.truncatingRemainder(dividingBy: 3.2) / 2.4, 1)
                        PacketChip(step: step, progress: t, tint: tint(node.color, fallback: themeStore.theme.accent), surface: surface, isDark: isDark)
                            .position(x: node.x + node.width / 2, y: node.y - 14)
                    }
                    ForEach(edges, id: \.id) { edge in
                        PacketFlight(
                            edge: edge,
                            step: step,
                            elapsed: elapsed,
                            tint: tint(edge.color, fallback: themeStore.theme.accent),
                            surface: surface,
                            isDark: isDark
                        )
                    }
                }
                .frame(width: layout.width, height: layout.height, alignment: .topLeading)
            }
        } else if !edges.isEmpty {
            TimelineView(.animation) { context in
                Canvas { gc, _ in
                    let elapsed = context.date.timeIntervalSince(started)
                    let t = min(elapsed.truncatingRemainder(dividingBy: 1.7) / 1.2, 1)
                    for edge in edges {
                        let color = tint(edge.color, fallback: themeStore.theme.accent)
                        let p = edge.point(at: t)
                        gc.fill(Path(ellipseIn: CGRect(x: p.x - 9, y: p.y - 9, width: 18, height: 18)), with: .color(color.opacity(0.22)))
                        gc.fill(Path(ellipseIn: CGRect(x: p.x - 4.5, y: p.y - 4.5, width: 9, height: 9)), with: .color(color))
                        gc.fill(Path(ellipseIn: CGRect(x: p.x - 2, y: p.y - 2, width: 4, height: 4)), with: .color(.white.opacity(0.85)))
                    }
                }
            }
            .frame(width: layout.width, height: layout.height)
        }
    }
}

/// A token sliding along the transition a state machine just took.
private struct TransitionToken: View {
    let edge: DiagramEdge
    let startedAt: Date
    let tint: Color

    var body: some View {
        TimelineView(.animation) { context in
            Canvas { gc, _ in
                let t = min(context.date.timeIntervalSince(startedAt) / 0.6, 1)
                let eased = t * t * (3 - 2 * t)
                let p = edge.point(at: eased)
                gc.fill(Path(ellipseIn: CGRect(x: p.x - 10, y: p.y - 10, width: 20, height: 20)), with: .color(tint.opacity(0.25 * (1 - t) + 0.1)))
                gc.fill(Path(ellipseIn: CGRect(x: p.x - 5, y: p.y - 5, width: 10, height: 10)), with: .color(tint))
            }
        }
    }
}

/// One edge's packets for a step with a payload or effect, at `elapsed` seconds into the step.
private struct PacketFlight: View {
    let edge: DiagramEdge
    let step: DiagramStep
    let elapsed: TimeInterval
    let tint: Color
    let surface: Color
    let isDark: Bool

    private static let period: TimeInterval = 2.9
    private static let travel: TimeInterval = 2.2

    var body: some View {
        let t = min(elapsed.truncatingRemainder(dividingBy: Self.period) / Self.travel, 1)
        ZStack(alignment: .topLeading) {
            switch step.effect {
            case .fragment:
                ForEach(0..<3, id: \.self) { k in
                    piece(k, at: t - Double(k) * 0.1, progress: t)
                }
            case .reassemble:
                if t < 0.82 {
                    ForEach(0..<3, id: \.self) { k in
                        piece(k, at: t - Double(k) * 0.1 * (1 - t / 0.82), progress: t)
                    }
                } else {
                    chip(at: t, progress: t)
                }
            case .drop:
                let stop = 0.6
                let fade = t < stop ? 1 : max(0, 1 - (t - stop) / 0.3)
                chip(at: min(t, stop), progress: t)
                    .opacity(fade)
                    .scaleEffect(t < stop ? 1 : 0.85 + 0.15 * fade)
                if t >= stop {
                    let p = edge.point(at: stop)
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 16, weight: .bold))
                        .foregroundStyle(DiagramPalette.color("red", isDark: isDark) ?? .red)
                        .position(x: p.x, y: p.y - 18)
                        .opacity(min(1, (t - stop) / 0.12))
                }
            case .retry:
                // Out, bounced back, then through.
                let f: Double = t < 0.4 ? t / 0.4 * 0.45
                    : t < 0.55 ? 0.45 - (t - 0.4) / 0.15 * 0.3
                    : 0.15 + (t - 0.55) / 0.45 * 0.85
                chip(at: f, progress: t)
            default:
                chip(at: t, progress: t)
            }
        }
    }

    private func chip(at fraction: Double, progress: Double) -> some View {
        let p = edge.point(at: fraction)
        return PacketChip(step: step, progress: progress, tint: tint, surface: surface, isDark: isDark)
            .position(x: p.x, y: p.y)
    }

    /// A fragment: a small square chip numbered k+1.
    private func piece(_ k: Int, at fraction: Double, progress: Double) -> some View {
        let p = edge.point(at: max(0, fraction))
        return Text("\(k + 1)")
            .font(.system(size: 9.5, weight: .bold, design: .rounded))
            .foregroundStyle(tint)
            .frame(width: 18, height: 18)
            .background(surface, in: .rect(cornerRadius: 5))
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(tint, lineWidth: 1.4))
            .shadow(color: tint.opacity(0.5), radius: 5)
            .position(x: p.x, y: p.y)
            .opacity(fraction < 0 ? 0 : 1)
    }
}

/// A labelled packet: the effect's icon and the payload, which becomes the result halfway
/// for transforms (encrypting turns it purple and locks it, for example).
struct PacketChip: View {
    let step: DiagramStep
    /// 0…1 through the step's animation.
    let progress: Double
    let tint: Color
    let surface: Color
    let isDark: Bool

    private var transformed: Bool {
        progress >= 0.5 && (step.result != nil || step.effect?.transforms == true)
    }

    private var color: Color {
        guard let effect = step.effect, let name = effect.colorName else { return tint }
        if effect.transforms && !transformed { return tint }
        return DiagramPalette.color(name, isDark: isDark) ?? tint
    }

    private var label: String? {
        transformed ? (step.result ?? step.payload) : step.payload
    }

    private var symbol: String? {
        guard let effect = step.effect else { return nil }
        // Before a transform the packet is still plain; it gains the effect's icon halfway.
        if effect.transforms && !transformed {
            return effect == .decrypt ? "lock.fill" : nil
        }
        return effect.symbolName
    }

    var body: some View {
        // A ring pulses where the transform happens.
        let pulse = max(0, 1 - abs(progress - 0.5) / 0.12)
        HStack(spacing: 4) {
            if let symbol {
                Image(systemName: symbol)
                    .font(.system(size: 9.5, weight: .bold))
                    .contentTransition(.symbolEffect(.replace))
            }
            if let label {
                Text(label)
                    .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .fixedSize()
            }
            if symbol == nil && label == nil {
                Circle().frame(width: 7, height: 7)
            }
        }
        .foregroundStyle(color)
        .padding(.horizontal, 7)
        .padding(.vertical, 3.5)
        .background(surface, in: .capsule)
        .background(color.opacity(0.18), in: .capsule)
        .overlay(Capsule().strokeBorder(color, lineWidth: 1.4))
        .overlay {
            if step.effect?.transforms == true, pulse > 0 {
                Capsule()
                    .strokeBorder(color.opacity(pulse * 0.8), lineWidth: 2)
                    .padding(-4 - 6 * (1 - pulse))
            }
        }
        .shadow(color: color.opacity(0.55), radius: 7)
        .animation(.easeInOut(duration: 0.25), value: transformed)
    }
}

/// The opaque color diagrams sit on (so lines never show through nodes and labels).
enum DiagramSurface {
    static func color(for theme: Theme) -> Color {
        let base = theme.editorBackground.usingColorSpace(.sRGB) ?? theme.editorBackground
        return Color(nsColor: base.withAlphaComponent(1))
    }
}

/// One node: shape, tint, icon, label and detail. Layers, timeline bars and mind map topics
/// have their own looks.
struct DiagramNodeView: View {
    let node: DiagramNode
    let tint: Color
    let surface: Color
    let isDark: Bool
    var isLit = false
    var isFocused = false
    var isHovered = false
    /// A wrong quiz guess: shakes and flashes red.
    var isWrong = false
    /// Layers: the packet, when it is in this band.
    var packet: [PacketSegment]?
    /// Timelines: drawn inside a bar whose row already names it.
    var durationText: String?
    /// Mind maps: branches under this node, and whether they're folded away.
    var childCount = 0
    var isCollapsed = false
    var onToggleCollapse: (() -> Void)?

    /// Text on a filled (tinted) background.
    private var onTint: Color { isDark ? Color.black.opacity(0.82) : .white }

    var body: some View {
        Group {
            switch node.shape {
            case .initial: initialMarker
            case .layer: layerBand
            case .span: spanBar
            case .event: eventMarker
            case .topic, .branch: filledNode
            default: standard
            }
        }
        .overlay {
            if isWrong {
                RoundedRectangle(cornerRadius: 12)
                    .stroke(Color.red, lineWidth: 2.4)
                    .padding(-4)
            }
        }
        .modifier(ShakeEffect(amount: isWrong ? 1 : 0))
        .animation(.linear(duration: 0.4), value: isWrong)
        .overlay(alignment: .bottomTrailing) {
            if let onToggleCollapse {
                Button(action: onToggleCollapse) {
                    Text(isCollapsed ? "+\(childCount)" : "−")
                        .font(.system(size: 10, weight: .bold, design: .rounded))
                        .foregroundStyle(tint)
                        .padding(.horizontal, 5)
                        .frame(minWidth: 18, minHeight: 18)
                        .background(surface, in: .capsule)
                        .overlay(Capsule().strokeBorder(tint.opacity(0.8), lineWidth: 1.2))
                }
                .buttonStyle(.plain)
                .help(isCollapsed ? "Show this branch" : "Fold this branch")
                .offset(x: 6, y: 6)
            }
        }
    }

    // MARK: Standard shapes

    private var shape: AnyShape {
        switch node.shape {
        case .box: AnyShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        case .card, .header: AnyShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        case .participant: AnyShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        case .pill: AnyShape(Capsule())
        case .circle: AnyShape(Circle())
        case .diamond: AnyShape(DiamondShape())
        case .database: AnyShape(CylinderShape())
        case .state, .finalState: AnyShape(RoundedRectangle(cornerRadius: min(22, node.height / 2), style: .continuous))
        default: AnyShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
    }

    private var standard: some View {
        let isHeader = node.shape == .header
        return ZStack {
            shape.fill(surface)
            shape.fill(tint.opacity(isHeader ? (isDark ? 0.18 : 0.12) : (isDark ? 0.11 : 0.07)))
            if !isHeader {
                shape.stroke(
                    tint.opacity(isHovered || isLit ? 1 : 0.85),
                    lineWidth: isLit ? 2.6 : (isHovered ? 2.2 : 1.6)
                )
            }
            if node.shape == .finalState {
                shape.stroke(tint.opacity(0.85), lineWidth: 1.4)
                    .padding(4)
            }
            if node.shape == .database {
                // The cylinder's top rim reads as a lid.
                Ellipse()
                    .stroke(tint.opacity(0.85), lineWidth: 1.6)
                    .frame(height: min(14, node.height * 0.22))
                    .frame(maxHeight: .infinity, alignment: .top)
            }
            if isFocused {
                shape.stroke(.tint, style: StrokeStyle(lineWidth: 2, dash: [4, 3]))
                    .padding(-5)
            }
            if let change = node.change, let color = DiagramPalette.color(change.colorName, isDark: isDark) {
                shape.stroke(color.opacity(0.9), style: StrokeStyle(lineWidth: 1.6, dash: change == .removed ? [5, 4] : []))
                    .padding(-4)
                ChangeBadge(change: change, color: color, surface: surface)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .offset(x: node.shape == .diamond ? node.width * 0.18 : -6, y: -10)
            }
            content
                .padding(.horizontal, horizontalInset)
                .padding(.vertical, node.shape == .diamond ? node.height * 0.16 : 8)
                .padding(.top, node.shape == .database ? 10 : 0)
            if node.code != nil, node.shape != .diamond, node.shape != .circle, !isHeader {
                Image(systemName: "chevron.left.forwardslash.chevron.right")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(tint.opacity(isHovered ? 0.95 : 0.55))
                    .padding(7)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                    .padding(.top, node.shape == .database ? 8 : 0)
            }
        }
        .shadow(color: tint.opacity(isLit ? 0.55 : 0), radius: isLit ? 14 : 0)
        .scaleEffect(isLit ? 1.03 : 1)
    }

    private var horizontalInset: CGFloat {
        switch node.shape {
        case .diamond: node.width * 0.2
        case .circle: node.width * 0.14
        case .pill, .state: 18
        case .finalState: 22
        default: 12
        }
    }

    private var content: some View {
        VStack(spacing: node.shape == .card ? 5 : 3) {
            if let symbol = DiagramSymbols.symbol(for: node.icon) {
                Image(systemName: symbol)
                    .font(.system(size: node.shape == .card ? 20 : 21, weight: .regular))
                    .foregroundStyle(tint)
                    .symbolRenderingMode(.hierarchical)
                    .frame(height: 26)
            }
            Text(node.label)
                .font(.system(size: node.shape == .header ? 15 : 13, weight: .semibold))
                .foregroundStyle(.primary)
                .strikethrough(node.change == .removed, color: .secondary)
            if let detail = node.detail {
                Text(detail)
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }
        }
        .multilineTextAlignment(.center)
        .lineLimit(nil)
        .minimumScaleFactor(0.7)
    }

    // MARK: State machines

    /// The start marker: a filled dot.
    private var initialMarker: some View {
        Circle()
            .fill(Color.primary.opacity(0.85))
            .overlay(Circle().stroke(surface, lineWidth: 2).padding(3))
            .shadow(color: .primary.opacity(isLit ? 0.4 : 0), radius: 6)
    }

    // MARK: Layers

    private var layerBand: some View {
        let band = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return ZStack {
            band.fill(surface)
            band.fill(LinearGradient(
                colors: [tint.opacity(isDark ? 0.24 : 0.15), tint.opacity(isDark ? 0.05 : 0.03)],
                startPoint: .leading,
                endPoint: .trailing
            ))
            band.stroke(tint.opacity(isLit || isHovered ? 1 : 0.5), lineWidth: isLit ? 2.4 : 1.2)
            if isFocused {
                band.stroke(.tint, style: StrokeStyle(lineWidth: 2, dash: [4, 3])).padding(-5)
            }
            HStack(spacing: 12) {
                RoundedRectangle(cornerRadius: 2.5)
                    .fill(tint)
                    .frame(width: 5)
                    .padding(.vertical, 10)
                if let symbol = DiagramSymbols.symbol(for: node.icon) {
                    Image(systemName: symbol)
                        .font(.system(size: 18))
                        .foregroundStyle(tint)
                        .symbolRenderingMode(.hierarchical)
                        .frame(width: 26)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(node.label)
                        .font(.system(size: 13.5, weight: .semibold))
                    if let detail = node.detail {
                        Text(detail)
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                }
                .lineLimit(2)
                .minimumScaleFactor(0.8)
                Spacer(minLength: 8)
                if let packet {
                    PacketStack(segments: packet, isDark: isDark, fallback: tint)
                        .transition(.opacity.combined(with: .scale(scale: 0.9)))
                } else if let header = node.header {
                    Text(header)
                        .font(.system(size: 10.5, weight: .bold, design: .monospaced))
                        .foregroundStyle(tint)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(tint.opacity(0.12), in: .rect(cornerRadius: 5))
                        .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(tint.opacity(0.5), style: StrokeStyle(lineWidth: 1, dash: [3, 2])))
                        .help("This layer adds a \(header) header")
                }
            }
            .padding(.leading, 6)
            .padding(.trailing, 12)
        }
        .shadow(color: tint.opacity(isLit ? 0.5 : 0), radius: isLit ? 12 : 0)
        .animation(.spring(duration: 0.35), value: packet)
    }

    // MARK: Timelines

    private var spanBar: some View {
        let bar = RoundedRectangle(cornerRadius: 7, style: .continuous)
        return ZStack(alignment: .leading) {
            bar.fill(tint.opacity(isDark ? 0.8 : 0.88))
            bar.fill(LinearGradient(colors: [.white.opacity(0.2), .clear], startPoint: .top, endPoint: .bottom))
            if isLit || isHovered || isFocused {
                bar.stroke(isFocused ? AnyShapeStyle(.tint) : AnyShapeStyle(Color.primary.opacity(0.8)), lineWidth: 1.6)
                    .padding(-2)
            }
            if !node.compact {
                Text(node.label)
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(onTint)
                    .lineLimit(1)
                    .padding(.horizontal, 8)
            } else if let durationText, node.width >= 54 {
                Text(durationText)
                    .font(.system(size: 10.5, weight: .semibold).monospacedDigit())
                    .foregroundStyle(onTint.opacity(0.9))
                    .lineLimit(1)
                    .padding(.horizontal, 7)
            }
        }
        .shadow(color: tint.opacity(isLit ? 0.6 : 0), radius: isLit ? 10 : 0)
        .scaleEffect(y: isLit ? 1.08 : 1)
    }

    private var eventMarker: some View {
        DiamondShape()
            .fill(tint)
            .overlay(DiamondShape().stroke(surface, lineWidth: 2))
            .overlay {
                if isLit || isFocused {
                    DiamondShape().stroke(tint, lineWidth: 1.5).padding(-5)
                }
            }
            .shadow(color: tint.opacity(isLit ? 0.7 : 0), radius: 8)
            .scaleEffect(isLit ? 1.2 : 1)
    }

    // MARK: Mind maps

    private var filledNode: some View {
        let isTopic = node.shape == .topic
        let outline: AnyShape = isTopic ? AnyShape(RoundedRectangle(cornerRadius: 28, style: .continuous)) : AnyShape(Capsule())
        return ZStack {
            outline.fill(LinearGradient(colors: [tint, tint.opacity(0.78)], startPoint: .topLeading, endPoint: .bottomTrailing))
            outline.stroke(Color.white.opacity(isLit || isHovered ? 0.9 : 0.22), lineWidth: isLit ? 2.4 : 1)
            if isFocused {
                outline.stroke(.tint, style: StrokeStyle(lineWidth: 2, dash: [4, 3])).padding(-5)
            }
            VStack(spacing: 2) {
                if let symbol = DiagramSymbols.symbol(for: node.icon) {
                    Image(systemName: symbol)
                        .font(.system(size: isTopic ? 22 : 13, weight: .semibold))
                        .frame(height: isTopic ? 28 : 18)
                }
                Text(node.label)
                    .font(.system(size: isTopic ? 16 : 13, weight: isTopic ? .bold : .semibold))
                if let detail = node.detail {
                    Text(detail)
                        .font(.system(size: 11))
                        .opacity(0.85)
                }
            }
            .foregroundStyle(onTint)
            .multilineTextAlignment(.center)
            .minimumScaleFactor(0.75)
            .padding(.horizontal, isTopic ? 20 : 16)
            .padding(.vertical, 6)
        }
        .shadow(color: tint.opacity(isLit ? 0.65 : 0.25), radius: isLit ? 14 : 6, y: 2)
        .scaleEffect(isLit ? 1.04 : 1)
    }
}

/// The headers around a packet in a layers diagram, outermost first, then the data.
private struct PacketStack: View {
    let segments: [PacketSegment]
    let isDark: Bool
    let fallback: Color

    var body: some View {
        HStack(spacing: 1.5) {
            ForEach(Array(segments.enumerated()), id: \.offset) { _, segment in
                let color = DiagramPalette.color(segment.color, isDark: isDark) ?? fallback
                Text(segment.text)
                    .font(.system(size: 10.5, weight: .bold, design: .monospaced))
                    .foregroundStyle(isDark ? Color.black.opacity(0.85) : .white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 4)
                    .background(color)
                    .transition(.move(edge: .leading).combined(with: .opacity))
            }
            Text("data")
                .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 7)
                .padding(.vertical, 4)
                .background(Color.primary.opacity(0.1))
        }
        .clipShape(.rect(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.primary.opacity(0.2)))
        .fixedSize()
        .help("The packet so far: each layer on the way down wraps it in its header")
    }
}

/// A short horizontal shake (a wrong quiz guess).
private struct ShakeEffect: GeometryEffect {
    var amount: CGFloat

    var animatableData: CGFloat {
        get { amount }
        set { amount = newValue }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        ProjectionTransform(CGAffineTransform(translationX: sin(amount * .pi * 6) * 5, y: 0))
    }
}

/// "New" / "Removed" / "Changed" tag on a node of a compare diagram.
private struct ChangeBadge: View {
    let change: DiagramChange
    let color: Color
    let surface: Color

    var body: some View {
        HStack(spacing: 3) {
            Image(systemName: change.symbolName)
                .font(.system(size: 7.5, weight: .heavy))
            Text(change.label.uppercased())
                .font(.system(size: 8.5, weight: .bold))
                .tracking(0.4)
        }
        .foregroundStyle(color)
        .padding(.horizontal, 6)
        .padding(.vertical, 2.5)
        .background(surface, in: .capsule)
        .background(color.opacity(0.2), in: .capsule)
        .overlay(Capsule().strokeBorder(color.opacity(0.9), lineWidth: 1))
        .fixedSize()
    }
}
