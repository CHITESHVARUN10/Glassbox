import AppKit
import Foundation
import Observation
import SwiftUI

/// Light / dark behavior: follow macOS, or force one.
enum AppearanceMode: String, CaseIterable, Identifiable {
    case system, light, dark
    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "System"
        case .dark: "Dark"
        case .light: "Light"
        }
    }

    var symbolName: String {
        switch self {
        case .system: "circle.lefthalf.filled"
        case .dark: "moon"
        case .light: "sun.max"
        }
    }
}

/// How the composer shows reasoning effort.
enum EffortDisplay: String, CaseIterable, Identifiable {
    case word, bars
    var id: String { rawValue }
    var title: String { self == .word ? "Word" : "Bars" }
}

/// Typeface for chat answers.
enum ChatFont: String, CaseIterable, Identifiable {
    case system, rounded, serif
    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "SF Pro"
        case .rounded: "SF Pro Rounded"
        case .serif: "New York"
        }
    }

    var design: Font.Design {
        switch self {
        case .system: .default
        case .rounded: .rounded
        case .serif: .serif
        }
    }
}

/// Appearance and typography preferences, persisted in `UserDefaults`.
///
/// Themes come in families (a light and a dark variant). The light and dark choices are
/// independent; the appearance mode picks which one shows (System follows macOS).
@Observable
final class ThemeStore {
    private enum Keys {
        static let legacyTheme = "appearance.themeID"
        static let mode = "appearance.mode"
        static let darkTheme = "appearance.darkThemeID"
        static let lightTheme = "appearance.lightThemeID"
        static let customThemes = "appearance.customThemes"
        static let contrast = "appearance.contrast"
        static let glassTint = "appearance.glassTint"
        static let effortDisplay = "appearance.effortDisplay"
        static let animatesDiagrams = "appearance.animatesDiagrams"
        static let chatFont = "typography.chatFont"
        static let chatFontSize = "typography.chatFontSize"
        static let codeFontName = "typography.codeFontName"
        static let fontSize = "editor.fontSize"
        static let showsLineNumbers = "editor.showsLineNumbers"
        static let wrapsLines = "editor.wrapsLines"
    }

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var appearanceObserver: NSObjectProtocol?

    var mode: AppearanceMode { didSet { defaults.set(mode.rawValue, forKey: Keys.mode) } }
    var darkThemeID: String { didSet { defaults.set(darkThemeID, forKey: Keys.darkTheme) } }
    var lightThemeID: String { didSet { defaults.set(lightThemeID, forKey: Keys.lightTheme) } }
    var customThemes: [CustomThemeSpec] {
        didSet { defaults.set(try? JSONEncoder().encode(customThemes), forKey: Keys.customThemes) }
    }

    /// 0.5–1.5; 1 is the theme as designed.
    var contrast: Double { didSet { defaults.set(contrast, forKey: Keys.contrast) } }
    /// 0–1: how much theme color tints Liquid Glass panels (higher is more solid).
    var glassTint: Double { didSet { defaults.set(glassTint, forKey: Keys.glassTint) } }
    var effortDisplay: EffortDisplay { didSet { defaults.set(effortDisplay.rawValue, forKey: Keys.effortDisplay) } }
    var animatesDiagrams: Bool { didSet { defaults.set(animatesDiagrams, forKey: Keys.animatesDiagrams) } }

    var chatFont: ChatFont { didSet { defaults.set(chatFont.rawValue, forKey: Keys.chatFont) } }
    var chatFontSize: Double { didSet { defaults.set(chatFontSize, forKey: Keys.chatFontSize) } }
    /// Font family for code; empty means SF Mono (the system monospaced font).
    var codeFontName: String { didSet { defaults.set(codeFontName, forKey: Keys.codeFontName) } }
    var editorFontSize: Double { didSet { defaults.set(editorFontSize, forKey: Keys.fontSize) } }
    var showsLineNumbers: Bool { didSet { defaults.set(showsLineNumbers, forKey: Keys.showsLineNumbers) } }
    var wrapsLines: Bool { didSet { defaults.set(wrapsLines, forKey: Keys.wrapsLines) } }

    /// Whether macOS is in dark mode (for `.system`).
    private(set) var systemIsDark: Bool

    static let fontSizeRange: ClosedRange<Double> = 10...24
    static let chatFontSizeRange: ClosedRange<Double> = 11...20
    static let contrastRange: ClosedRange<Double> = 0.5...1.5

    var families: [ThemeFamily] { ThemeFamily.builtIn + customThemes.map(\.family) }

    var darkTheme: Theme { families.lazy.map(\.dark).first { $0.id == darkThemeID } ?? .default }
    var lightTheme: Theme { families.lazy.map(\.light).first { $0.id == lightThemeID } ?? .defaultLight }

    var isDark: Bool {
        switch mode {
        case .system: systemIsDark
        case .dark: true
        case .light: false
        }
    }

    /// The theme in use, with contrast applied.
    var theme: Theme { (isDark ? darkTheme : lightTheme).adjusted(contrast: contrast) }

    /// The family whose variant is showing.
    var currentFamily: ThemeFamily? {
        let id = isDark ? darkThemeID : lightThemeID
        return families.first { $0.dark.id == id || $0.light.id == id }
    }

    /// The editor and code-block font at `size`.
    func codeFont(size: Double) -> NSFont {
        if !codeFontName.isEmpty,
           let font = NSFontManager.shared.font(withFamily: codeFontName, traits: [], weight: 5, size: size)
            ?? NSFont(name: codeFontName, size: size) {
            return font
        }
        return .monospacedSystemFont(ofSize: size, weight: .regular)
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        systemIsDark = Self.readSystemIsDark()
        let legacyID = defaults.string(forKey: Keys.legacyTheme)
        let legacyIsDark = legacyID.map { id in !["daylight", "frost"].contains(id) }
        mode = defaults.string(forKey: Keys.mode).flatMap(AppearanceMode.init(rawValue:))
            ?? (legacyIsDark.map { $0 ? .dark : .light } ?? .dark)
        darkThemeID = defaults.string(forKey: Keys.darkTheme)
            ?? (legacyIsDark == true ? legacyID! : Theme.default.id)
        lightThemeID = defaults.string(forKey: Keys.lightTheme)
            ?? (legacyIsDark == false ? legacyID! : Theme.defaultLight.id)
        customThemes = defaults.data(forKey: Keys.customThemes)
            .flatMap { try? JSONDecoder().decode([CustomThemeSpec].self, from: $0) } ?? []
        contrast = defaults.object(forKey: Keys.contrast) as? Double ?? 1
        glassTint = defaults.object(forKey: Keys.glassTint) as? Double ?? 0
        effortDisplay = defaults.string(forKey: Keys.effortDisplay).flatMap(EffortDisplay.init(rawValue:)) ?? .word
        animatesDiagrams = defaults.object(forKey: Keys.animatesDiagrams) as? Bool ?? true
        chatFont = defaults.string(forKey: Keys.chatFont).flatMap(ChatFont.init(rawValue:)) ?? .system
        chatFontSize = defaults.object(forKey: Keys.chatFontSize) as? Double ?? 13.5
        codeFontName = defaults.string(forKey: Keys.codeFontName) ?? ""
        let size = defaults.double(forKey: Keys.fontSize)
        editorFontSize = size == 0 ? 13 : size
        showsLineNumbers = defaults.object(forKey: Keys.showsLineNumbers) as? Bool ?? true
        wrapsLines = defaults.object(forKey: Keys.wrapsLines) as? Bool ?? false

        appearanceObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("AppleInterfaceThemeChangedNotification"), object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.systemIsDark = Self.readSystemIsDark() }
        }
    }

    /// Use `theme` for its appearance (dark or light), and show that appearance now unless the
    /// mode follows the system.
    func select(_ theme: Theme) {
        if theme.isDark {
            darkThemeID = theme.id
        } else {
            lightThemeID = theme.id
        }
        if mode != .system, theme.isDark != isDark {
            mode = theme.isDark ? .dark : .light
        }
    }

    /// Use both variants of a family.
    func select(_ family: ThemeFamily) {
        darkThemeID = family.dark.id
        lightThemeID = family.light.id
    }

    func isSelected(_ theme: Theme) -> Bool {
        theme.id == (theme.isDark ? darkThemeID : lightThemeID)
    }

    // MARK: Custom themes

    @discardableResult
    func addCustomTheme(_ spec: CustomThemeSpec) -> ThemeFamily {
        var spec = spec
        if customThemes.contains(where: { $0.id == spec.id }) { spec.id = UUID().uuidString }
        customThemes.append(spec)
        let family = spec.family
        select(family)
        return family
    }

    func deleteCustomTheme(id: String) {
        guard let spec = customThemes.first(where: { $0.id == id }) else { return }
        let family = spec.family
        customThemes.removeAll { $0.id == id }
        if darkThemeID == family.dark.id { darkThemeID = Theme.default.id }
        if lightThemeID == family.light.id { lightThemeID = Theme.defaultLight.id }
    }

    func resetInterface() {
        contrast = 1
        glassTint = 0
        effortDisplay = .word
        animatesDiagrams = true
    }

    private static func readSystemIsDark() -> Bool {
        UserDefaults.standard.string(forKey: "AppleInterfaceStyle") == "Dark"
    }
}

// MARK: - Glass

extension View {
    /// Liquid Glass that follows the "glass tint" setting.
    func glassSurface(in shape: some Shape, interactive: Bool = false) -> some View {
        modifier(GlassSurface(shape: shape, interactive: interactive))
    }
}

private struct GlassSurface<S: Shape>: ViewModifier {
    @Environment(ThemeStore.self) private var themeStore
    let shape: S
    let interactive: Bool

    func body(content: Content) -> some View {
        var glass = Glass.regular
        if themeStore.glassTint > 0.01 {
            glass = glass.tint(themeStore.theme.backgroundBottom.opacity(themeStore.glassTint * 0.92))
        }
        if interactive { glass = glass.interactive() }
        return content.glassEffect(glass, in: shape)
    }
}
