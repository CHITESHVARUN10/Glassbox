import AppKit
import Foundation
import Observation

/// Light / dark behavior: follow macOS, or force one.
enum AppearanceMode: String, CaseIterable, Identifiable {
    case system, dark, light
    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "Auto"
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

/// User appearance preferences, persisted in `UserDefaults`.
///
/// There is one dark theme and one light theme; the appearance mode picks between them (Auto
/// follows the macOS setting).
@Observable
final class ThemeStore {
    private enum Keys {
        static let legacyTheme = "appearance.themeID"
        static let mode = "appearance.mode"
        static let darkTheme = "appearance.darkThemeID"
        static let lightTheme = "appearance.lightThemeID"
        static let fontSize = "editor.fontSize"
        static let showsLineNumbers = "editor.showsLineNumbers"
    }

    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var appearanceObserver: NSObjectProtocol?

    var mode: AppearanceMode {
        didSet { defaults.set(mode.rawValue, forKey: Keys.mode) }
    }

    var darkThemeID: String {
        didSet { defaults.set(darkThemeID, forKey: Keys.darkTheme) }
    }

    var lightThemeID: String {
        didSet { defaults.set(lightThemeID, forKey: Keys.lightTheme) }
    }

    var editorFontSize: Double {
        didSet { defaults.set(editorFontSize, forKey: Keys.fontSize) }
    }

    var showsLineNumbers: Bool {
        didSet { defaults.set(showsLineNumbers, forKey: Keys.showsLineNumbers) }
    }

    /// Whether macOS is in dark mode (for `.system`).
    private(set) var systemIsDark: Bool

    var darkTheme: Theme { Theme.dark.first { $0.id == darkThemeID } ?? .default }
    var lightTheme: Theme { Theme.light.first { $0.id == lightThemeID } ?? .defaultLight }

    var isDark: Bool {
        switch mode {
        case .system: systemIsDark
        case .dark: true
        case .light: false
        }
    }

    var theme: Theme { isDark ? darkTheme : lightTheme }

    static let fontSizeRange: ClosedRange<Double> = 10...24

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        systemIsDark = Self.readSystemIsDark()
        let legacy = defaults.string(forKey: Keys.legacyTheme).map(Theme.with(id:))
        mode = defaults.string(forKey: Keys.mode).flatMap(AppearanceMode.init(rawValue:))
            ?? (legacy.map { $0.isDark ? .dark : .light } ?? .dark)
        darkThemeID = defaults.string(forKey: Keys.darkTheme) ?? (legacy?.isDark == true ? legacy!.id : Theme.default.id)
        lightThemeID = defaults.string(forKey: Keys.lightTheme) ?? (legacy?.isDark == false ? legacy!.id : Theme.defaultLight.id)
        let size = defaults.double(forKey: Keys.fontSize)
        editorFontSize = size == 0 ? 13 : size
        showsLineNumbers = defaults.object(forKey: Keys.showsLineNumbers) as? Bool ?? true

        appearanceObserver = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name("AppleInterfaceThemeChangedNotification"), object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.systemIsDark = Self.readSystemIsDark() }
        }
    }

    /// Use `theme` for its family (dark or light), and show that family now.
    func select(_ theme: Theme) {
        if theme.isDark {
            darkThemeID = theme.id
        } else {
            lightThemeID = theme.id
        }
        if theme.isDark != isDark {
            mode = theme.isDark ? .dark : .light
        }
    }

    private static func readSystemIsDark() -> Bool {
        UserDefaults.standard.string(forKey: "AppleInterfaceStyle") == "Dark"
    }
}
