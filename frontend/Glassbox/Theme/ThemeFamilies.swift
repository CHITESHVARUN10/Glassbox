import AppKit
import GlassboxCore
import SwiftUI

/// A named pair of themes, one for light mode and one for dark mode.
struct ThemeFamily: Identifiable, Hashable {
    let id: String
    let name: String
    let dark: Theme
    let light: Theme
    var isCustom = false

    func theme(isDark: Bool) -> Theme { isDark ? dark : light }

    static let builtIn: [ThemeFamily] = [
        ThemeFamily(id: "glassbox", name: "Glassbox", dark: .midnight, light: .daylight),
        ThemeFamily(id: "obsidian", name: "Obsidian", dark: .obsidian, light: .porcelain),
        ThemeFamily(id: "graphite", name: "Graphite", dark: .graphite, light: .paper),
        ThemeFamily(id: "ocean", name: "Ocean", dark: .abyss, light: .frost),
        ThemeFamily(id: "aurora", name: "Aurora", dark: .aurora, light: .mint),
        ThemeFamily(id: "grove", name: "Grove", dark: .grove, light: .sage),
        ThemeFamily(id: "ember", name: "Ember", dark: .ember, light: .clay),
        ThemeFamily(id: "iris", name: "Iris", dark: .irisNight, light: .lavender),
        ThemeFamily(id: "rose", name: "Rosé", dark: .roseNight, light: .blush),
    ]
}

// MARK: - Derived themes

extension Theme {
    /// A copy with new chrome (backdrop, glows, accent, editor surface); syntax colors are kept.
    func derived(
        id: String,
        name: String,
        background: (top: UInt32, bottom: UInt32),
        glows: (UInt32, Double, UInt32, Double),
        accent: UInt32,
        editor: UInt32,
        editorAlpha: CGFloat = 0.8,
        text: UInt32? = nil
    ) -> Theme {
        Theme(
            id: id, name: name, isDark: isDark,
            backgroundTop: Color(hex: background.top), backgroundBottom: Color(hex: background.bottom),
            glowPrimary: Color(hex: glows.0, opacity: glows.1), glowSecondary: Color(hex: glows.2, opacity: glows.3),
            accent: Color(hex: accent),
            editorBackground: NSColor(hex: editor, alpha: editorAlpha),
            text: text.map { NSColor(hex: $0) } ?? self.text,
            gutterText: gutterText, gutterActiveText: gutterActiveText,
            currentLine: isDark ? NSColor(hex: 0xFFFFFF, alpha: 0.035) : NSColor(hex: accent, alpha: 0.05),
            selection: NSColor(hex: accent, alpha: isDark ? 0.26 : 0.18),
            caret: NSColor(hex: accent),
            syntax: syntax
        )
    }

    /// Same theme with a different accent (custom themes).
    func withAccent(_ accent: NSColor, id: String, name: String) -> Theme {
        Theme(
            id: id, name: name, isDark: isDark,
            backgroundTop: backgroundTop, backgroundBottom: backgroundBottom,
            glowPrimary: Color(nsColor: accent.withAlphaComponent(isDark ? 0.3 : 0.26)),
            glowSecondary: glowSecondary,
            accent: Color(nsColor: accent),
            editorBackground: editorBackground,
            text: text, gutterText: gutterText, gutterActiveText: gutterActiveText,
            currentLine: currentLine, selection: accent.withAlphaComponent(isDark ? 0.26 : 0.18),
            caret: accent,
            syntax: syntax
        )
    }

    /// Contrast > 1 pushes text away from the background and makes surfaces more solid; < 1 softens.
    func adjusted(contrast: Double) -> Theme {
        guard abs(contrast - 1) > 0.005 else { return self }
        let up = contrast > 1
        let amount = abs(contrast - 1)
        let extreme: NSColor = isDark ? .white : .black
        let surface = editorBackground.withAlphaComponent(1)
        func ink(_ color: NSColor) -> NSColor {
            (up ? color.blended(withFraction: amount * 0.7, of: extreme)
                : color.blended(withFraction: amount * 0.7, of: surface)) ?? color
        }
        let backdropTarget: Color = isDark ? .black : .white
        return Theme(
            id: id, name: name, isDark: isDark,
            backgroundTop: up ? backgroundTop.mix(with: backdropTarget, by: amount * 0.6) : backgroundTop,
            backgroundBottom: up ? backgroundBottom.mix(with: backdropTarget, by: amount * 0.6) : backgroundBottom,
            glowPrimary: glowPrimary.opacity(up ? 1 - amount * 0.6 : 1 + amount * 0.6),
            glowSecondary: glowSecondary.opacity(up ? 1 - amount * 0.6 : 1 + amount * 0.6),
            accent: accent,
            editorBackground: editorBackground.withAlphaComponent(
                min(1, max(0.4, editorBackground.alphaComponent + (up ? amount * 0.4 : -amount * 0.3)))
            ),
            text: ink(text), gutterText: ink(gutterText), gutterActiveText: ink(gutterActiveText),
            currentLine: currentLine, selection: selection, caret: caret,
            syntax: syntax.mapValues(ink),
            contrast: contrast
        )
    }
}

extension Theme {
    static let porcelain = Theme.daylight.derived(
        id: "porcelain", name: "Porcelain",
        background: (0xF6F6F8, 0xE8E9EE), glows: (0xA7B0C8, 0.28, 0xCBD0DC, 0.3),
        accent: 0x4A5A7F, editor: 0xFFFFFF, editorAlpha: 0.82, text: 0x23262F
    )
    static let paper = Theme.daylight.derived(
        id: "paper", name: "Paper",
        background: (0xF3F6F5, 0xE3E9E7), glows: (0x2DD4BF, 0.22, 0x94A3B8, 0.24),
        accent: 0x0F8A7E, editor: 0xFDFEFE, editorAlpha: 0.82, text: 0x1F2A2A
    )
    static let abyss = Theme.midnight.derived(
        id: "abyss", name: "Abyss",
        background: (0x061424, 0x020A14), glows: (0x1E90FF, 0.30, 0x22D3EE, 0.22),
        accent: 0x4FB3FF, editor: 0x040E1A, text: 0xD3E4F5
    )
    static let mint = Theme.daylight.derived(
        id: "mint", name: "Mint",
        background: (0xEFF8F4, 0xDCEEE6), glows: (0x34D399, 0.28, 0x22D3EE, 0.22),
        accent: 0x0F8F66, editor: 0xFBFFFD, editorAlpha: 0.82, text: 0x1B2B25
    )
    static let grove = Theme.aurora.derived(
        id: "grove", name: "Grove",
        background: (0x0D1510, 0x050906), glows: (0x3FA66B, 0.30, 0xC9A227, 0.20),
        accent: 0x7BD88F, editor: 0x08100B, text: 0xDCEBDD
    )
    static let sage = Theme.daylight.derived(
        id: "sage", name: "Sage",
        background: (0xF3F5EC, 0xE3E8D9), glows: (0x7BAA6A, 0.26, 0xD4B85A, 0.22),
        accent: 0x3C7A4E, editor: 0xFDFEF9, editorAlpha: 0.82, text: 0x24301F
    )
    static let clay = Theme.daylight.derived(
        id: "clay", name: "Clay",
        background: (0xFBF3EE, 0xF0E1D6), glows: (0xF97316, 0.22, 0xE11D48, 0.16),
        accent: 0xC2410C, editor: 0xFFFCFA, editorAlpha: 0.82, text: 0x33231C
    )
    static let irisNight = Theme.midnight.derived(
        id: "iris", name: "Iris",
        background: (0x0F0A1E, 0x06040E), glows: (0x8B5CF6, 0.34, 0xEC4899, 0.18),
        accent: 0xA78BFA, editor: 0x0A0715, text: 0xE0DAF5
    )
    static let lavender = Theme.daylight.derived(
        id: "lavender", name: "Lavender",
        background: (0xF6F3FC, 0xE7E1F6), glows: (0xA78BFA, 0.30, 0xF0ABFC, 0.22),
        accent: 0x6D4BD8, editor: 0xFFFEFF, editorAlpha: 0.82, text: 0x2A2440
    )
    static let roseNight = Theme.midnight.derived(
        id: "rose-night", name: "Rosé Night",
        background: (0x1A0A12, 0x0A0408), glows: (0xDB2777, 0.32, 0x9D174D, 0.30),
        accent: 0xF472B6, editor: 0x12060C, text: 0xF3DDE7
    )
    static let blush = Theme.daylight.derived(
        id: "blush", name: "Blush",
        background: (0xFCF2F6, 0xF3E0E8), glows: (0xF472B6, 0.28, 0xFB7185, 0.20),
        accent: 0xC0266D, editor: 0xFFFDFE, editorAlpha: 0.82, text: 0x3A1E2B
    )
}

// MARK: - Custom themes

/// A theme the user made (or imported): a built-in family with their own accents. Saved as JSON.
struct CustomThemeSpec: Codable, Identifiable, Hashable {
    var id: String
    var name: String
    /// The built-in family it starts from.
    var base: String
    /// `#RRGGBB`.
    var darkAccent: String
    var lightAccent: String

    var family: ThemeFamily {
        let baseFamily = ThemeFamily.builtIn.first { $0.id == base } ?? ThemeFamily.builtIn[0]
        let familyID = "custom-\(id)"
        return ThemeFamily(
            id: familyID,
            name: name,
            dark: baseFamily.dark.withAccent(NSColor(hexString: darkAccent) ?? .systemBlue, id: familyID + "-dark", name: name),
            light: baseFamily.light.withAccent(NSColor(hexString: lightAccent) ?? .systemBlue, id: familyID + "-light", name: name),
            isCustom: true
        )
    }
}

extension NSColor {
    convenience init?(hexString: String) {
        let hex = hexString.trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        guard hex.count == 6, let value = UInt32(hex, radix: 16) else { return nil }
        self.init(hex: value)
    }

    var hexString: String {
        let c = usingColorSpace(.sRGB) ?? self
        return String(
            format: "#%02X%02X%02X",
            Int((c.redComponent * 255).rounded()), Int((c.greenComponent * 255).rounded()), Int((c.blueComponent * 255).rounded())
        )
    }
}
