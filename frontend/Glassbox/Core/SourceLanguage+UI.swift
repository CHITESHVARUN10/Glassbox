import GlassboxCore
import SwiftUI

extension SourceLanguage {
    var displayName: String { languageDisplayName(language: self) }

    /// SF Symbol used for files of this language.
    var symbolName: String {
        switch self {
        case .swift: "swift"
        case .json: "curlybraces"
        case .toml, .yaml: "slider.horizontal.3"
        case .html: "globe"
        case .css: "paintbrush.pointed"
        default: "chevron.left.forwardslash.chevron.right"
        }
    }

    /// Brand-ish tint for file icons.
    var tint: Color {
        switch self {
        case .swift: Color(red: 0.98, green: 0.45, blue: 0.27)
        case .rust: Color(red: 0.87, green: 0.55, blue: 0.40)
        case .typeScript, .tsx: Color(red: 0.25, green: 0.55, blue: 0.95)
        case .javaScript: Color(red: 0.95, green: 0.82, blue: 0.25)
        case .python: Color(red: 0.30, green: 0.60, blue: 0.85)
        case .go: Color(red: 0.25, green: 0.75, blue: 0.85)
        case .java: Color(red: 0.90, green: 0.45, blue: 0.30)
        case .kotlin: Color(red: 0.62, green: 0.45, blue: 0.98)
        case .json, .toml, .yaml: Color(red: 0.70, green: 0.72, blue: 0.78)
        case .html: Color(red: 0.92, green: 0.40, blue: 0.25)
        case .css: Color(red: 0.35, green: 0.55, blue: 0.95)
        }
    }
}

/// Icon + tint for an arbitrary file name (covers files without a highlightable language).
enum FileIcon {
    static func symbol(forFileNamed name: String, language: SourceLanguage?) -> String {
        if let language { return language.symbolName }
        let ext = (name as NSString).pathExtension.lowercased()
        switch ext {
        case "md", "markdown", "txt", "rtf": return "doc.text"
        case "png", "jpg", "jpeg", "gif", "svg", "webp", "heic", "icns": return "photo"
        case "lock": return "lock"
        case "sh", "zsh", "bash", "fish": return "terminal"
        case "pdf": return "doc.richtext"
        default: return name.hasPrefix(".") ? "gearshape" : "doc"
        }
    }
}
