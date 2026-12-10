import Foundation
import Observation

/// User appearance preferences, persisted in `UserDefaults`.
@Observable
final class ThemeStore {
    private enum Keys {
        static let theme = "appearance.themeID"
        static let fontSize = "editor.fontSize"
        static let showsLineNumbers = "editor.showsLineNumbers"
    }

    @ObservationIgnored private let defaults: UserDefaults

    var themeID: String {
        didSet { defaults.set(themeID, forKey: Keys.theme) }
    }

    var editorFontSize: Double {
        didSet { defaults.set(editorFontSize, forKey: Keys.fontSize) }
    }

    var showsLineNumbers: Bool {
        didSet { defaults.set(showsLineNumbers, forKey: Keys.showsLineNumbers) }
    }

    var theme: Theme { Theme.with(id: themeID) }

    static let fontSizeRange: ClosedRange<Double> = 10...24

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        themeID = defaults.string(forKey: Keys.theme) ?? Theme.default.id
        let size = defaults.double(forKey: Keys.fontSize)
        editorFontSize = size == 0 ? 13 : size
        showsLineNumbers = defaults.object(forKey: Keys.showsLineNumbers) as? Bool ?? true
    }
}
