import AppKit
import GlassboxCore
import SwiftUI

/// A complete visual theme: window chrome, glass tints, and editor/syntax colors.
struct Theme: Identifiable, Hashable {
    let id: String
    let name: String
    let isDark: Bool

    // Chrome
    let backgroundTop: Color
    let backgroundBottom: Color
    let glowPrimary: Color
    let glowSecondary: Color
    let accent: Color

    // Editor
    let editorBackground: NSColor
    let text: NSColor
    let gutterText: NSColor
    let gutterActiveText: NSColor
    let currentLine: NSColor
    let selection: NSColor
    let caret: NSColor
    let syntax: [HighlightKind: NSColor]

    func color(for kind: HighlightKind) -> NSColor {
        syntax[kind] ?? text
    }

    static func == (lhs: Theme, rhs: Theme) -> Bool { lhs.id == rhs.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

private extension NSColor {
    convenience init(hex: UInt32, alpha: CGFloat = 1) {
        self.init(
            srgbRed: CGFloat((hex >> 16) & 0xFF) / 255,
            green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255,
            alpha: alpha
        )
    }
}

private extension Color {
    init(hex: UInt32, opacity: Double = 1) {
        self.init(nsColor: NSColor(hex: hex, alpha: opacity))
    }
}

extension Theme {
    static let all: [Theme] = [.midnight, .graphite, .aurora, .ember, .daylight]
    static let `default` = Theme.midnight

    static func with(id: String) -> Theme {
        all.first { $0.id == id } ?? .default
    }

    /// Default: deep indigo with violet/blue glow.
    static let midnight = Theme(
        id: "midnight", name: "Midnight", isDark: true,
        backgroundTop: Color(hex: 0x0E1022), backgroundBottom: Color(hex: 0x07070F),
        glowPrimary: Color(hex: 0x6D5BFF, opacity: 0.55), glowSecondary: Color(hex: 0x2F8CFF, opacity: 0.35),
        accent: Color(hex: 0x8B7CFF),
        editorBackground: NSColor(hex: 0x0B0C1A, alpha: 0.72),
        text: NSColor(hex: 0xD7DAF0), gutterText: NSColor(hex: 0x4A4F72), gutterActiveText: NSColor(hex: 0xA9AEDB),
        currentLine: NSColor(hex: 0xFFFFFF, alpha: 0.04), selection: NSColor(hex: 0x6D5BFF, alpha: 0.32),
        caret: NSColor(hex: 0xB3A9FF),
        syntax: [
            .keyword: NSColor(hex: 0xC792EA), .function: NSColor(hex: 0x82AAFF), .type: NSColor(hex: 0xFFCB6B),
            .string: NSColor(hex: 0xC3E88D), .escape: NSColor(hex: 0x89DDFF), .number: NSColor(hex: 0xF78C6C),
            .constant: NSColor(hex: 0xF78C6C), .comment: NSColor(hex: 0x5C6391), .variable: NSColor(hex: 0xD7DAF0),
            .parameter: NSColor(hex: 0xF2B8A0), .builtin: NSColor(hex: 0xFF7AA8), .property: NSColor(hex: 0x9CDCFE),
            .operator: NSColor(hex: 0x89DDFF), .punctuation: NSColor(hex: 0x8A90B8), .attribute: NSColor(hex: 0xFFCB6B),
            .tag: NSColor(hex: 0xFF7AA8), .label: NSColor(hex: 0xC792EA), .module: NSColor(hex: 0xFFCB6B),
            .embedded: NSColor(hex: 0xD7DAF0),
        ]
    )

    /// Neutral dark grey with a teal accent.
    static let graphite = Theme(
        id: "graphite", name: "Graphite", isDark: true,
        backgroundTop: Color(hex: 0x1A1B1E), backgroundBottom: Color(hex: 0x0D0E10),
        glowPrimary: Color(hex: 0x2DD4BF, opacity: 0.28), glowSecondary: Color(hex: 0x64748B, opacity: 0.30),
        accent: Color(hex: 0x2DD4BF),
        editorBackground: NSColor(hex: 0x141517, alpha: 0.78),
        text: NSColor(hex: 0xD4D4D8), gutterText: NSColor(hex: 0x52525B), gutterActiveText: NSColor(hex: 0xA1A1AA),
        currentLine: NSColor(hex: 0xFFFFFF, alpha: 0.035), selection: NSColor(hex: 0x2DD4BF, alpha: 0.25),
        caret: NSColor(hex: 0x5EEAD4),
        syntax: [
            .keyword: NSColor(hex: 0xF472B6), .function: NSColor(hex: 0x60A5FA), .type: NSColor(hex: 0x2DD4BF),
            .string: NSColor(hex: 0xA3E635), .escape: NSColor(hex: 0xFBBF24), .number: NSColor(hex: 0xFBBF24),
            .constant: NSColor(hex: 0xFBBF24), .comment: NSColor(hex: 0x6B7280), .variable: NSColor(hex: 0xD4D4D8),
            .parameter: NSColor(hex: 0xFDBA74), .builtin: NSColor(hex: 0xF472B6), .property: NSColor(hex: 0x93C5FD),
            .operator: NSColor(hex: 0xA1A1AA), .punctuation: NSColor(hex: 0x71717A), .attribute: NSColor(hex: 0xC4B5FD),
            .tag: NSColor(hex: 0x60A5FA), .label: NSColor(hex: 0xF472B6), .module: NSColor(hex: 0x2DD4BF),
            .embedded: NSColor(hex: 0xD4D4D8),
        ]
    )

    /// Dark with green/cyan aurora glow.
    static let aurora = Theme(
        id: "aurora", name: "Aurora", isDark: true,
        backgroundTop: Color(hex: 0x061A1F), backgroundBottom: Color(hex: 0x050B12),
        glowPrimary: Color(hex: 0x22C55E, opacity: 0.32), glowSecondary: Color(hex: 0x06B6D4, opacity: 0.38),
        accent: Color(hex: 0x34D399),
        editorBackground: NSColor(hex: 0x06121A, alpha: 0.74),
        text: NSColor(hex: 0xD1F5EC), gutterText: NSColor(hex: 0x2F5C5A), gutterActiveText: NSColor(hex: 0x8FD6C6),
        currentLine: NSColor(hex: 0xFFFFFF, alpha: 0.035), selection: NSColor(hex: 0x10B981, alpha: 0.28),
        caret: NSColor(hex: 0x6EE7B7),
        syntax: [
            .keyword: NSColor(hex: 0x5EEAD4), .function: NSColor(hex: 0x7DD3FC), .type: NSColor(hex: 0xFDE68A),
            .string: NSColor(hex: 0xBEF264), .escape: NSColor(hex: 0xF9A8D4), .number: NSColor(hex: 0xF9A8D4),
            .constant: NSColor(hex: 0xF9A8D4), .comment: NSColor(hex: 0x3F6F6A), .variable: NSColor(hex: 0xD1F5EC),
            .parameter: NSColor(hex: 0xFCD34D), .builtin: NSColor(hex: 0xC4B5FD), .property: NSColor(hex: 0xA5F3FC),
            .operator: NSColor(hex: 0x67E8F9), .punctuation: NSColor(hex: 0x5E8C88), .attribute: NSColor(hex: 0xFDE68A),
            .tag: NSColor(hex: 0x5EEAD4), .label: NSColor(hex: 0xC4B5FD), .module: NSColor(hex: 0xFDE68A),
            .embedded: NSColor(hex: 0xD1F5EC),
        ]
    )

    /// Warm dark with amber/rose glow.
    static let ember = Theme(
        id: "ember", name: "Ember", isDark: true,
        backgroundTop: Color(hex: 0x1C0F12), backgroundBottom: Color(hex: 0x0C0708),
        glowPrimary: Color(hex: 0xF97316, opacity: 0.30), glowSecondary: Color(hex: 0xE11D48, opacity: 0.30),
        accent: Color(hex: 0xFB923C),
        editorBackground: NSColor(hex: 0x150B0D, alpha: 0.76),
        text: NSColor(hex: 0xF3E2DA), gutterText: NSColor(hex: 0x5E3F3B), gutterActiveText: NSColor(hex: 0xD6A89A),
        currentLine: NSColor(hex: 0xFFFFFF, alpha: 0.035), selection: NSColor(hex: 0xF97316, alpha: 0.26),
        caret: NSColor(hex: 0xFDBA74),
        syntax: [
            .keyword: NSColor(hex: 0xFB7185), .function: NSColor(hex: 0xFDBA74), .type: NSColor(hex: 0xFDE047),
            .string: NSColor(hex: 0xBEF264), .escape: NSColor(hex: 0x67E8F9), .number: NSColor(hex: 0xC4B5FD),
            .constant: NSColor(hex: 0xC4B5FD), .comment: NSColor(hex: 0x7C5A55), .variable: NSColor(hex: 0xF3E2DA),
            .parameter: NSColor(hex: 0xFCA5A5), .builtin: NSColor(hex: 0xF472B6), .property: NSColor(hex: 0xFED7AA),
            .operator: NSColor(hex: 0xFDA4AF), .punctuation: NSColor(hex: 0x8F6A64), .attribute: NSColor(hex: 0xFDE047),
            .tag: NSColor(hex: 0xFB7185), .label: NSColor(hex: 0xC4B5FD), .module: NSColor(hex: 0xFDE047),
            .embedded: NSColor(hex: 0xF3E2DA),
        ]
    )

    /// The light theme.
    static let daylight = Theme(
        id: "daylight", name: "Daylight", isDark: false,
        backgroundTop: Color(hex: 0xF4F5FB), backgroundBottom: Color(hex: 0xE6E8F2),
        glowPrimary: Color(hex: 0x8B7CFF, opacity: 0.30), glowSecondary: Color(hex: 0x38BDF8, opacity: 0.25),
        accent: Color(hex: 0x5B4BDB),
        editorBackground: NSColor(hex: 0xFFFFFF, alpha: 0.78),
        text: NSColor(hex: 0x24263A), gutterText: NSColor(hex: 0xA3A7C2), gutterActiveText: NSColor(hex: 0x4B4F6B),
        currentLine: NSColor(hex: 0x5B4BDB, alpha: 0.05), selection: NSColor(hex: 0x5B4BDB, alpha: 0.20),
        caret: NSColor(hex: 0x5B4BDB),
        syntax: [
            .keyword: NSColor(hex: 0x8A2BB9), .function: NSColor(hex: 0x1D5FD1), .type: NSColor(hex: 0xA35A00),
            .string: NSColor(hex: 0x2F7A12), .escape: NSColor(hex: 0x0E7490), .number: NSColor(hex: 0xC2410C),
            .constant: NSColor(hex: 0xC2410C), .comment: NSColor(hex: 0x8C90A8), .variable: NSColor(hex: 0x24263A),
            .parameter: NSColor(hex: 0x9A3412), .builtin: NSColor(hex: 0xBE185D), .property: NSColor(hex: 0x0F5F8C),
            .operator: NSColor(hex: 0x0E7490), .punctuation: NSColor(hex: 0x6B6F86), .attribute: NSColor(hex: 0xA35A00),
            .tag: NSColor(hex: 0xBE185D), .label: NSColor(hex: 0x8A2BB9), .module: NSColor(hex: 0xA35A00),
            .embedded: NSColor(hex: 0x24263A),
        ]
    )
}
