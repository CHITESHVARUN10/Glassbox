import AppKit
import GlassboxCore
import SwiftUI

// MARK: - Colors

/// The named colors agents use in diagrams, tuned for dark and light themes.
enum DiagramPalette {
    private static let named: [String: (dark: UInt32, light: UInt32)] = [
        "blue": (0x5B9BFF, 0x2563EB),
        "green": (0x3DD68C, 0x15803D),
        "orange": (0xFF9F43, 0xC2410C),
        "red": (0xFF6B6B, 0xDC2626),
        "purple": (0xB18CFF, 0x7C3AED),
        "violet": (0xB18CFF, 0x7C3AED),
        "teal": (0x2DD4BF, 0x0F766E),
        "cyan": (0x5CD6F0, 0x0E7490),
        "pink": (0xFF7AB8, 0xDB2777),
        "yellow": (0xFFD54A, 0xA16207),
        "amber": (0xFFC14D, 0xB45309),
        "gray": (0xA0A8BC, 0x5B6275),
        "grey": (0xA0A8BC, 0x5B6275),
        "white": (0xE8ECF5, 0x3A4152),
        "black": (0xA0A8BC, 0x1F2430),
    ]

    /// Stroke/text color for a color name or `#RRGGBB`; nil means "use the default".
    static func color(_ name: String?, isDark: Bool) -> Color? {
        guard let name = name?.trimmingCharacters(in: .whitespaces).lowercased(), !name.isEmpty else { return nil }
        if let pair = named[name] {
            return Color(hex: isDark ? pair.dark : pair.light)
        }
        let hex = name.hasPrefix("#") ? String(name.dropFirst()) : name
        if hex.count == 6, let value = UInt32(hex, radix: 16) {
            return Color(hex: value)
        }
        // "light blue", "dark green"…
        if let base = named.keys.first(where: { name.contains($0) }), let pair = named[base] {
            return Color(hex: isDark ? pair.dark : pair.light)
        }
        return nil
    }
}

extension Color {
    init(hex: UInt32, opacity: Double = 1) {
        self.init(
            .sRGB,
            red: Double((hex >> 16) & 0xFF) / 255,
            green: Double((hex >> 8) & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255,
            opacity: opacity
        )
    }
}

// MARK: - Icons

/// Maps the icon names agents write to SF Symbols that exist on this Mac.
enum DiagramSymbols {
    private static let aliases: [String: String] = [
        "robot": "cpu", "agent": "cpu", "ai": "brain", "model": "brain", "llm": "brain",
        "server": "server.rack", "backend": "server.rack", "api": "server.rack",
        "database": "cylinder", "db": "cylinder", "storage": "externaldrive", "disk": "externaldrive",
        "cache": "memorychip", "memory": "memorychip", "queue": "tray.full", "inbox": "tray",
        "user": "person", "users": "person.2", "client": "person", "person": "person",
        "browser": "globe", "web": "globe", "internet": "globe", "network": "network",
        "cloud": "cloud", "lock": "lock", "auth": "lock", "security": "lock.shield", "key": "key",
        "settings": "gearshape", "config": "gearshape", "gear": "gearshape",
        "file": "doc.text", "document": "doc.text", "docs": "doc.text", "folder": "folder",
        "code": "chevron.left.forwardslash.chevron.right", "terminal": "terminal", "cli": "terminal",
        "function": "function", "event": "bolt", "trigger": "bolt", "fast": "bolt",
        "branch": "arrow.triangle.branch", "fork": "arrow.triangle.branch", "merge": "arrow.triangle.merge",
        "hierarchy": "point.3.connected.trianglepath.dotted", "tree": "point.3.connected.trianglepath.dotted",
        "graph": "point.3.connected.trianglepath.dotted", "flow": "arrow.right.circle",
        "loop": "arrow.triangle.2.circlepath", "retry": "arrow.clockwise", "sync": "arrow.triangle.2.circlepath",
        "search": "magnifyingglass", "find": "magnifyingglass", "mail": "envelope", "email": "envelope",
        "notification": "bell", "phone": "iphone", "mobile": "iphone", "desktop": "desktopcomputer",
        "laptop": "laptopcomputer", "chart": "chart.bar", "metrics": "chart.xyaxis.line",
        "time": "clock", "timer": "timer", "schedule": "calendar", "check": "checkmark.circle",
        "success": "checkmark.circle", "error": "exclamationmark.triangle", "warning": "exclamationmark.triangle",
        "test": "checkmark.seal", "build": "hammer", "tool": "wrench.and.screwdriver", "tools": "wrench.and.screwdriver",
        "plugin": "puzzlepiece", "module": "shippingbox", "package": "shippingbox", "layers": "square.stack.3d.up",
        "idea": "lightbulb", "goal": "target", "target": "target", "plan": "list.bullet.clipboard",
        "list": "list.bullet", "book": "book", "learn": "graduationcap", "payment": "creditcard",
        "cart": "cart", "shop": "bag", "image": "photo", "video": "film", "audio": "waveform",
        "eye": "eye", "observe": "eye", "state": "square.stack", "reward": "star", "star": "star",
        "environment": "globe.americas", "world": "globe.americas", "input": "arrow.down.circle",
        "output": "arrow.up.circle", "start": "play.circle", "stop": "stop.circle", "end": "flag.checkered",
        "router": "arrow.triangle.branch", "gateway": "door.left.hand.open", "worker": "gearshape.2",
        "scheduler": "calendar.badge.clock", "log": "list.bullet.rectangle", "logs": "list.bullet.rectangle",
        "compiler": "hammer", "parser": "text.alignleft", "token": "textformat", "cpu": "cpu",
    ]

    nonisolated(unsafe) private static var cache: [String: String?] = [:]

    static func symbol(for name: String?) -> String? {
        guard let raw = name?.trimmingCharacters(in: .whitespaces).lowercased(), !raw.isEmpty else { return nil }
        if let cached = cache[raw] { return cached }
        let candidates = [raw, aliases[raw], raw.replacingOccurrences(of: "-", with: "."),
                          raw.split(separator: ".").first.flatMap { aliases[String($0)] }]
        let resolved = candidates.compactMap { $0 }.first { NSImage(systemSymbolName: $0, accessibilityDescription: nil) != nil }
        cache[raw] = resolved
        return resolved
    }
}

// MARK: - Shapes

nonisolated struct DiamondShape: Shape {
    func path(in rect: CGRect) -> Path {
        Path { p in
            p.move(to: CGPoint(x: rect.midX, y: rect.minY))
            p.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            p.addLine(to: CGPoint(x: rect.midX, y: rect.maxY))
            p.addLine(to: CGPoint(x: rect.minX, y: rect.midY))
            p.closeSubpath()
        }
    }
}

/// A database cylinder.
nonisolated struct CylinderShape: Shape {
    func path(in rect: CGRect) -> Path {
        let cap = min(14, rect.height * 0.22)
        return Path { p in
            p.addEllipse(in: CGRect(x: rect.minX, y: rect.minY, width: rect.width, height: cap))
            p.move(to: CGPoint(x: rect.minX, y: rect.minY + cap / 2))
            p.addLine(to: CGPoint(x: rect.minX, y: rect.maxY - cap / 2))
            // Bottom rim: half an ellipse, as one cubic.
            let rimY = rect.maxY - cap / 2
            p.addCurve(
                to: CGPoint(x: rect.maxX, y: rimY),
                control1: CGPoint(x: rect.minX, y: rimY + cap / 2 * 1.333),
                control2: CGPoint(x: rect.maxX, y: rimY + cap / 2 * 1.333)
            )
            p.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + cap / 2))
        }
    }
}

/// An orthogonal polyline with rounded corners.
nonisolated struct EdgeShape: Shape {
    let points: [CGPoint]
    var cornerRadius: CGFloat = 8

    func path(in rect: CGRect) -> Path {
        Path { p in
            guard let first = points.first else { return }
            p.move(to: first)
            guard points.count > 2 else {
                if points.count == 2 { p.addLine(to: points[1]) }
                return
            }
            for i in 1..<(points.count - 1) {
                let (a, b, c) = (points[i - 1], points[i], points[i + 1])
                let radius = min(cornerRadius, a.distance(to: b) / 2, b.distance(to: c) / 2)
                p.addArc(tangent1End: b, tangent2End: c, radius: radius)
            }
            p.addLine(to: points[points.count - 1])
        }
    }
}

/// A smooth S-curve between two points (mind map branches): leaves and arrives horizontally
/// when the points are side by side, vertically when they are stacked.
nonisolated struct CurveShape: Shape {
    let from: CGPoint
    let to: CGPoint

    func path(in rect: CGRect) -> Path {
        let (c1, c2) = CurveShape.controls(from: from, to: to)
        return Path { p in
            p.move(to: from)
            p.addCurve(to: to, control1: c1, control2: c2)
        }
    }

    static func controls(from: CGPoint, to: CGPoint) -> (CGPoint, CGPoint) {
        if abs(to.x - from.x) >= abs(to.y - from.y) {
            let midX = (from.x + to.x) / 2
            return (CGPoint(x: midX, y: from.y), CGPoint(x: midX, y: to.y))
        }
        let midY = (from.y + to.y) / 2
        return (CGPoint(x: from.x, y: midY), CGPoint(x: to.x, y: midY))
    }

    static func point(from: CGPoint, to: CGPoint, at t: Double) -> CGPoint {
        let (c1, c2) = controls(from: from, to: to)
        let u = 1 - t
        let a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t
        return CGPoint(
            x: a * from.x + b * c1.x + c * c2.x + d * to.x,
            y: a * from.y + b * c1.y + c * c2.y + d * to.y
        )
    }
}

/// An open chevron arrowhead pointing from `from` to `tip`.
nonisolated struct ArrowheadShape: Shape {
    let tip: CGPoint
    let from: CGPoint
    var size: CGFloat = 7

    func path(in rect: CGRect) -> Path {
        let angle = atan2(tip.y - from.y, tip.x - from.x)
        let spread = CGFloat.pi / 4.2
        return Path { p in
            p.move(to: CGPoint(x: tip.x - size * cos(angle - spread), y: tip.y - size * sin(angle - spread)))
            p.addLine(to: tip)
            p.addLine(to: CGPoint(x: tip.x - size * cos(angle + spread), y: tip.y - size * sin(angle + spread)))
        }
    }
}

extension CGPoint {
    nonisolated func distance(to other: CGPoint) -> CGFloat {
        hypot(other.x - x, other.y - y)
    }
}

extension DiagramPoint {
    var cgPoint: CGPoint { CGPoint(x: x, y: y) }
}

extension DiagramEdge {
    var cgPoints: [CGPoint] { points.map(\.cgPoint) }

    /// The route as a shape.
    var shape: AnyShape {
        let pts = cgPoints
        if curved, pts.count >= 2 {
            return AnyShape(CurveShape(from: pts[0], to: pts[pts.count - 1]))
        }
        return AnyShape(EdgeShape(points: pts))
    }

    /// Where the arrowheads point from (just before each end along the route).
    var approachToEnd: CGPoint {
        let pts = cgPoints
        return curved ? point(at: 0.9) : pts[max(pts.count - 2, 0)]
    }

    var approachToStart: CGPoint {
        let pts = cgPoints
        return curved ? point(at: 0.1) : pts[min(1, pts.count - 1)]
    }

    /// The point `fraction` of the way along the route.
    func point(at fraction: Double) -> CGPoint {
        let pts = cgPoints
        guard pts.count > 1 else { return pts.first ?? .zero }
        if curved {
            return CurveShape.point(from: pts[0], to: pts[pts.count - 1], at: min(max(fraction, 0), 1))
        }
        let lengths = zip(pts, pts.dropFirst()).map { $0.distance(to: $1) }
        var remaining = lengths.reduce(0, +) * min(max(fraction, 0), 1)
        for (i, length) in lengths.enumerated() {
            if remaining <= length, length > 0 {
                let t = remaining / length
                return CGPoint(x: pts[i].x + (pts[i + 1].x - pts[i].x) * t, y: pts[i].y + (pts[i + 1].y - pts[i].y) * t)
            }
            remaining -= length
        }
        return pts[pts.count - 1]
    }
}

extension CodeAnchor {
    var fileReference: FileReference {
        FileReference(path: path, lines: startLine.map { Int($0)...Int(max(endLine ?? $0, $0)) })
    }

    /// Points into an older commit (a compare diagram's "before" side), not the current files.
    var isHistorical: Bool { revision != nil }

    /// `src/a.rs:10-20 @ a1b2c3d` for historical anchors.
    var displayLabel: String {
        guard let revision else { return fileReference.label }
        return "\(fileReference.label) @ \(revision.prefix(7))"
    }

    /// Whether this anchor covers `line` of `path` (paths compared from the project root).
    /// Historical anchors never match: their line numbers are from another version.
    func contains(path other: String, line: Int) -> Bool {
        guard revision == nil else { return false }
        let mine = path.hasPrefix("./") ? String(path.dropFirst(2)) : path
        guard mine == other || other.hasSuffix("/" + mine) || mine.hasSuffix("/" + other) else { return false }
        guard let start = startLine else { return true }
        return (Int(start)...Int(max(endLine ?? start, start))).contains(line)
    }
}

extension DiagramKind {
    var symbolName: String {
        switch self {
        case .flow: "point.3.filled.connected.trianglepath.dotted"
        case .cards: "square.grid.2x2"
        case .sequence: "arrow.left.arrow.right"
        case .state: "circle.dotted.and.circle"
        case .layers: "square.stack.3d.up"
        case .timeline: "chart.bar.xaxis"
        case .radial: "circle.hexagongrid"
        }
    }

    /// Whether hovering a node highlights what it connects to.
    var highlightsNeighbors: Bool {
        switch self {
        case .flow, .state, .radial, .sequence: true
        case .cards, .layers, .timeline: false
        }
    }
}

extension DiagramTimeAxis {
    func x(at time: Double) -> Double {
        guard t1 > t0 else { return x0 }
        return x0 + (time - t0) / (t1 - t0) * (x1 - x0)
    }

    func time(at x: Double) -> Double {
        guard x1 > x0 else { return t0 }
        return t0 + (x - x0) / (x1 - x0) * (t1 - t0)
    }

    /// `120 ms`, with decimals only where the axis needs them.
    func format(_ time: Double) -> String {
        let range = t1 - t0
        let decimals = range >= 50 ? 0 : range >= 5 ? 1 : 2
        var text = String(format: "%.\(decimals)f", time)
        if text.contains(".") {
            while text.hasSuffix("0") { text.removeLast() }
            if text.hasSuffix(".") { text.removeLast() }
        }
        if let unit, !unit.isEmpty { text += " \(unit)" }
        return text
    }
}

/// One header around the packet travelling down a layers diagram.
struct PacketSegment: Equatable {
    let text: String
    let color: String?
}

extension DiagramLayout {
    /// Whether any part is marked added, removed or changed (compare diagrams).
    var hasChanges: Bool {
        nodes.contains { $0.change != nil } || edges.contains { $0.change != nil }
    }

    func node(_ id: String) -> DiagramNode? {
        nodes.first { $0.id == id }
    }

    /// A node, the edges touching it and the nodes at their other ends.
    func neighborhood(of id: String) -> (nodes: Set<String>, edges: Set<String>) {
        var nodeIDs: Set<String> = [id]
        var edgeIDs: Set<String> = []
        for edge in edges where edge.from == id || edge.to == id {
            edgeIDs.insert(edge.id)
            nodeIDs.insert(edge.from)
            nodeIDs.insert(edge.to)
        }
        return (nodeIDs, edgeIDs)
    }

    /// State machines: the transitions out of a state.
    func transitions(from state: String) -> [DiagramEdge] {
        edges.filter { $0.from == state }
    }

    /// Mind maps: how many nodes branch directly off `id`.
    func childCount(of id: String) -> Int {
        nodes.count { $0.parent == id }
    }

    /// Mind maps: every node under a folded branch.
    func hiddenNodes(collapsed: Set<String>) -> Set<String> {
        guard !collapsed.isEmpty else { return [] }
        var hidden: Set<String> = []
        var changed = true
        while changed {
            changed = false
            for node in nodes where !hidden.contains(node.id) {
                if let parent = node.parent, collapsed.contains(parent) || hidden.contains(parent) {
                    hidden.insert(node.id)
                    changed = true
                }
            }
        }
        return hidden
    }

    /// Timelines: the spans running (and events happening) at `time`.
    func nodes(activeAt time: Double) -> Set<String> {
        guard let axis else { return [] }
        let slack = (axis.t1 - axis.t0) / 120
        return Set(nodes.filter { node in
            guard let start = node.start, let end = node.end else { return false }
            return time >= start - slack && time <= end + slack
        }.map(\.id))
    }

    /// Layers: the headers around the packet after `steps[0...index]`. A layer wraps its header
    /// around the packet the first time the walkthrough reaches it and takes it off when it comes
    /// back (on the way up the stack).
    func packetSegments(steps: [DiagramStep], through index: Int) -> [PacketSegment] {
        guard index >= 0, index < steps.count else { return [] }
        var stack: [DiagramNode] = []
        var previous: Set<String> = []
        for step in steps[0...index] {
            for id in step.nodes where !previous.contains(id) {
                guard let layer = node(id), layer.header != nil else { continue }
                if let at = stack.firstIndex(where: { $0.id == id }) {
                    stack.remove(at: at)
                } else {
                    stack.append(layer)
                }
            }
            previous = Set(step.nodes)
        }
        // Outermost (last wrapped) first.
        return stack.reversed().compactMap { layer in
            layer.header.map { PacketSegment(text: $0, color: layer.color) }
        }
    }
}

extension DiagramChange {
    var label: String {
        switch self {
        case .added: "New"
        case .removed: "Removed"
        case .changed: "Changed"
        }
    }

    var colorName: String {
        switch self {
        case .added: "green"
        case .removed: "red"
        case .changed: "orange"
        }
    }

    var symbolName: String {
        switch self {
        case .added: "plus"
        case .removed: "minus"
        case .changed: "pencil"
        }
    }
}

extension DiagramEffect {
    var title: String {
        switch self {
        case .encrypt: "Encrypt"
        case .decrypt: "Decrypt"
        case .hash: "Hash"
        case .sign: "Sign"
        case .verify: "Verify"
        case .compress: "Compress"
        case .decompress: "Decompress"
        case .encode: "Encode"
        case .decode: "Decode"
        case .fragment: "Fragment"
        case .reassemble: "Reassemble"
        case .drop: "Dropped"
        case .retry: "Retry"
        case .query: "Query"
        case .write: "Write"
        case .cacheHit: "Cache hit"
        case .cacheMiss: "Cache miss"
        case .ack: "Acknowledge"
        case .broadcast: "Broadcast"
        }
    }

    var symbolName: String {
        switch self {
        case .encrypt: "lock.fill"
        case .decrypt: "lock.open.fill"
        case .hash: "number"
        case .sign: "signature"
        case .verify: "checkmark.seal.fill"
        case .compress: "arrow.down.right.and.arrow.up.left"
        case .decompress: "arrow.up.left.and.arrow.down.right"
        case .encode: "curlybraces"
        case .decode: "text.alignleft"
        case .fragment: "square.split.2x1"
        case .reassemble: "square.on.square"
        case .drop: "xmark"
        case .retry: "arrow.clockwise"
        case .query: "magnifyingglass"
        case .write: "square.and.arrow.down"
        case .cacheHit: "bolt.fill"
        case .cacheMiss: "bolt.slash"
        case .ack: "checkmark"
        case .broadcast: "dot.radiowaves.left.and.right"
        }
    }

    /// The packet's color while (or after) the effect applies; nil keeps the edge's color.
    var colorName: String? {
        switch self {
        case .encrypt, .decrypt, .hash, .sign: "purple"
        case .verify, .ack, .cacheHit: "green"
        case .drop: "red"
        case .retry, .cacheMiss: "orange"
        case .compress, .decompress, .encode, .decode: "teal"
        case .query, .write, .fragment, .reassemble, .broadcast: nil
        }
    }

    /// Whether the payload turns into something else on the way (label and color switch
    /// halfway).
    var transforms: Bool {
        switch self {
        case .encrypt, .decrypt, .hash, .sign, .compress, .decompress, .encode, .decode: true
        default: false
        }
    }
}

extension DiagramStep {
    var hasPacket: Bool { payload != nil || effect != nil }
}
