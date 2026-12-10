import GlassboxCore
import Observation
import SwiftUI

/// Plays a diagram's steps: which nodes and edges are lit, and when the current step started.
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
}

/// Draws a laid-out diagram at its natural size, with an entrance animation and step playback.
struct DiagramCanvas: View {
    let layout: DiagramLayout
    let player: DiagramPlayer
    /// Nodes whose code is under the editor's cursor.
    var focusedNodes: Set<String> = []
    var animatesEntrance = true
    var onSelectNode: ((DiagramNode) -> Void)?

    @Environment(ThemeStore.self) private var themeStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var revealed = false
    @State private var hoveredNode: String?

    private var isDark: Bool { themeStore.theme.isDark }
    private var surface: Color { DiagramSurface.color(for: themeStore.theme) }

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(Array(layout.groups.enumerated()), id: \.offset) { _, group in
                groupView(group)
            }
            ForEach(Array(layout.guides.enumerated()), id: \.offset) { _, guide in
                EdgeShape(points: guide.points.map(\.cgPoint), cornerRadius: 0)
                    .stroke(
                        Color.primary.opacity(guide.dashed ? 0.22 : 0.35),
                        style: StrokeStyle(lineWidth: guide.dashed ? 1 : 1.4, dash: guide.dashed ? [4, 4] : [])
                    )
                    .opacity(revealed ? 1 : 0)
                    .animation(.easeOut(duration: 0.4).delay(0.1), value: revealed)
            }
            ForEach(layout.edges, id: \.id) { edge in
                edgeView(edge)
            }
            ForEach(layout.edges.filter { $0.label != nil }, id: \.id) { edge in
                edgeLabel(edge)
            }
            ForEach(layout.nodes, id: \.id) { node in
                nodeView(node)
            }
            if player.isActive && !reduceMotion && themeStore.animatesDiagrams {
                packets
                    .allowsHitTesting(false)
            }
        }
        .frame(width: layout.width, height: layout.height, alignment: .topLeading)
        .animation(.easeInOut(duration: 0.3), value: player.index)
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

    // MARK: Timing

    private var maxRank: Double {
        Double(max(layout.nodes.map(\.rank).max() ?? 0, layout.edges.map(\.rank).max() ?? 0))
    }

    private func delay(_ rank: UInt32) -> Double {
        let stagger = maxRank == 0 ? 0 : min(0.16, 1.1 / maxRank)
        return Double(rank) * stagger
    }

    private func dim(_ isLit: Bool) -> Double {
        player.isActive && !isLit ? 0.28 : 1
    }

    // MARK: Elements

    private func tint(_ name: String?, fallback: Color) -> Color {
        DiagramPalette.color(name, isDark: isDark) ?? fallback
    }

    private func groupView(_ group: DiagramGroup) -> some View {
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
        .opacity(revealed ? (player.isActive ? 0.5 : 1) : 0)
        .animation(.easeOut(duration: 0.4), value: revealed)
    }

    private func edgeView(_ edge: DiagramEdge) -> some View {
        let color = tint(edge.color, fallback: .primary.opacity(0.6))
        let isLit = player.activeEdges.contains(edge.id)
        let points = edge.cgPoints
        let style = StrokeStyle(
            lineWidth: isLit ? 2.6 : 1.8,
            lineCap: .round,
            lineJoin: .round,
            dash: edge.dashed ? [6, 5] : []
        )
        let headStyle = StrokeStyle(lineWidth: isLit ? 2.6 : 1.8, lineCap: .round, lineJoin: .round)
        let edgeDelay = delay(edge.rank) + 0.12
        return ZStack(alignment: .topLeading) {
            EdgeShape(points: points)
                .trim(from: 0, to: revealed ? 1 : 0)
                .stroke(color, style: style)
                .animation(.easeInOut(duration: 0.55).delay(edgeDelay), value: revealed)
            Group {
                if edge.arrowEnd, points.count > 1 {
                    ArrowheadShape(tip: points[points.count - 1], from: points[points.count - 2])
                        .stroke(color, style: headStyle)
                }
                if edge.arrowStart, points.count > 1 {
                    ArrowheadShape(tip: points[0], from: points[1])
                        .stroke(color, style: headStyle)
                }
            }
            .opacity(revealed ? 1 : 0)
            .animation(.easeOut(duration: 0.2).delay(edgeDelay + 0.45), value: revealed)
        }
        .shadow(color: isLit ? color.opacity(0.6) : .clear, radius: 6)
        .opacity(dim(isLit))
    }

    @ViewBuilder
    private func edgeLabel(_ edge: DiagramEdge) -> some View {
        if let label = edge.label, let at = edge.labelAt {
            let isLit = player.activeEdges.contains(edge.id)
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
            Text(label)
                .font(.system(size: 11.5, weight: isLit ? .semibold : .medium))
                .foregroundStyle(tint(edge.color, fallback: .secondary))
                .multilineTextAlignment(edge.labelAlign == .center ? .center : (edge.labelAlign == .leading ? .leading : .trailing))
                .padding(.horizontal, 3)
                .background(surface.opacity(0.88), in: .rect(cornerRadius: 4))
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 196, alignment: alignment)
                .frame(width: box, alignment: alignment)
                .position(x: x, y: at.y)
                .opacity(revealed ? dim(isLit) : 0)
                .animation(.easeOut(duration: 0.3).delay(delay(edge.rank) + 0.5), value: revealed)
        }
    }

    private func nodeView(_ node: DiagramNode) -> some View {
        let color = tint(node.color, fallback: themeStore.theme.accent)
        let isLit = player.activeNodes.contains(node.id)
        return DiagramNodeView(
            node: node,
            tint: color,
            surface: surface,
            isDark: isDark,
            isLit: isLit,
            isFocused: focusedNodes.contains(node.id),
            isHovered: hoveredNode == node.id
        )
        .frame(width: node.width, height: node.height)
        .contentShape(.rect)
        .onHover { inside in hoveredNode = inside ? node.id : (hoveredNode == node.id ? nil : hoveredNode) }
        .onTapGesture { onSelectNode?(node) }
        .pointerStyle(node.code != nil ? .link : nil)
        .help(node.code.map { "Open \($0.fileReference.label)" } ?? "")
        .position(x: node.x + node.width / 2, y: node.y + node.height / 2)
        .opacity(revealed ? dim(isLit) : 0)
        .scaleEffect(revealed ? 1 : 0.9)
        .animation(.spring(duration: 0.5, bounce: 0.25).delay(delay(node.rank)), value: revealed)
    }

    /// Glowing dots travelling along the current step's edges.
    private var packets: some View {
        let edges = layout.edges.filter { player.activeEdges.contains($0.id) }
        let started = player.stepStartedAt
        return TimelineView(.animation) { context in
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

/// The opaque color diagrams sit on (so lines never show through nodes and labels).
enum DiagramSurface {
    static func color(for theme: Theme) -> Color {
        let base = theme.editorBackground.usingColorSpace(.sRGB) ?? theme.editorBackground
        return Color(nsColor: base.withAlphaComponent(1))
    }
}

/// One node: shape, tint, icon, label and detail.
struct DiagramNodeView: View {
    let node: DiagramNode
    let tint: Color
    let surface: Color
    let isDark: Bool
    var isLit = false
    var isFocused = false
    var isHovered = false

    private var shape: AnyShape {
        switch node.shape {
        case .box: AnyShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        case .card, .header: AnyShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        case .participant: AnyShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        case .pill: AnyShape(Capsule())
        case .circle: AnyShape(Circle())
        case .diamond: AnyShape(DiamondShape())
        case .database: AnyShape(CylinderShape())
        }
    }

    var body: some View {
        let isHeader = node.shape == .header
        ZStack {
            shape.fill(surface)
            shape.fill(tint.opacity(isHeader ? (isDark ? 0.18 : 0.12) : (isDark ? 0.11 : 0.07)))
            if !isHeader {
                shape.stroke(
                    tint.opacity(isHovered || isLit ? 1 : 0.85),
                    lineWidth: isLit ? 2.6 : (isHovered ? 2.2 : 1.6)
                )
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
        case .pill: 18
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
}
