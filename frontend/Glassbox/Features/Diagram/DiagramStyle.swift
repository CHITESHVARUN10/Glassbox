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

    /// The point `fraction` of the way along the route.
    func point(at fraction: Double) -> CGPoint {
        let pts = cgPoints
        guard pts.count > 1 else { return pts.first ?? .zero }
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
        }
    }
}

extension DiagramLayout {
    /// Whether any part is marked added, removed or changed (compare diagrams).
    var hasChanges: Bool {
        nodes.contains { $0.change != nil } || edges.contains { $0.change != nil }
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
