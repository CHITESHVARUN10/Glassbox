import GlassboxCore
import SwiftUI

extension AgentProvider: @retroactive CaseIterable, @retroactive Identifiable {
    public static var allCases: [AgentProvider] { [.claudeCode, .codex, .antigravity, .openCode] }
    public var id: String { storageKey }

    /// Stable string for UserDefaults.
    var storageKey: String {
        switch self {
        case .codex: "codex"
        case .claudeCode: "claude_code"
        case .antigravity: "antigravity"
        case .openCode: "opencode"
        }
    }

    init?(storageKey: String) {
        guard let match = Self.allCases.first(where: { $0.storageKey == storageKey }) else { return nil }
        self = match
    }

    var displayName: String {
        switch self {
        case .codex: "Codex"
        case .claudeCode: "Claude Code"
        case .antigravity: "Antigravity"
        case .openCode: "OpenCode"
        }
    }

    var symbolName: String {
        switch self {
        case .codex: "circle.hexagongrid"
        case .claudeCode: "asterisk"
        case .antigravity: "sparkle"
        case .openCode: "chevron.left.forwardslash.chevron.right"
        }
    }
}

extension PermissionLevel: @retroactive CaseIterable, @retroactive Identifiable {
    public static var allCases: [PermissionLevel] { [.explain, .ask, .autoEdit, .fullAccess] }
    public var id: String { title }

    var title: String {
        switch self {
        case .explain: "Explain"
        case .ask: "Ask"
        case .autoEdit: "Auto-edit"
        case .fullAccess: "Full Access"
        }
    }

    var summary: String {
        switch self {
        case .explain: "Read-only. The agent can look around but can't change anything."
        case .ask: "Asks before every edit or command."
        case .autoEdit: "Edits files freely, asks before running commands."
        case .fullAccess: "Edits and runs commands without asking."
        }
    }

    var symbolName: String {
        switch self {
        case .explain: "eye"
        case .ask: "hand.raised"
        case .autoEdit: "pencil.line"
        case .fullAccess: "bolt"
        }
    }
}

extension ToolKind {
    var symbolName: String {
        switch self {
        case .read: "doc.text"
        case .search: "magnifyingglass"
        case .edit: "pencil"
        case .delete: "trash"
        case .move: "arrow.right.doc.on.clipboard"
        case .execute: "terminal"
        case .fetch: "globe"
        case .think: "brain"
        case .other: "wrench.and.screwdriver"
        }
    }
}

extension FileChangeKind {
    var label: String {
        switch self {
        case .add: "Added"
        case .delete: "Deleted"
        case .update: "Modified"
        }
    }

    var tint: Color {
        switch self {
        case .add: .green
        case .delete: .red
        case .update: .orange
        }
    }
}

extension RateLimitWindow {
    var resetDate: Date? {
        resetsAt.map { Date(timeIntervalSince1970: TimeInterval($0)) }
    }
}

extension AgentProvider {
    /// Accent for the provider's mark in pickers.
    var tint: Color {
        switch self {
        case .codex: .primary
        case .claudeCode: Color(red: 0.85, green: 0.47, blue: 0.34)
        case .antigravity: Color(red: 0.36, green: 0.55, blue: 0.98)
        case .openCode: Color(red: 0.42, green: 0.74, blue: 0.52)
        }
    }
}

extension ModelInfo: @retroactive Identifiable {
    /// Compact label for the composer: "GPT-6.2-Sol" → "6.2 Sol", "Opus 5.5" stays.
    var shortName: String {
        var name = displayName
        if name.hasPrefix("GPT-") {
            name = String(name.dropFirst(4)).replacingOccurrences(of: "-", with: " ")
        }
        return name
    }
}

enum ReasoningEffort {
    static func title(_ effort: String) -> String {
        switch effort {
        case "xhigh": "Extra High"
        case "max": "Max"
        case "ultra": "Ultra"
        case "minimal": "Minimal"
        case "none": "None"
        default: effort.prefix(1).uppercased() + effort.dropFirst()
        }
    }
}

extension SourceLanguage {
    /// Language for a Markdown code fence tag (`rust`, `ts`, `py`, …).
    init?(fenceTag: String?) {
        guard let tag = fenceTag?.lowercased().split(separator: " ").first.map(String.init) else { return nil }
        switch tag {
        case "swift": self = .swift
        case "rust", "rs": self = .rust
        case "ts", "typescript": self = .typeScript
        case "tsx": self = .tsx
        case "js", "javascript", "jsx", "mjs", "cjs": self = .javaScript
        case "py", "python", "python3": self = .python
        case "go", "golang": self = .go
        case "java": self = .java
        case "kotlin", "kt", "kts": self = .kotlin
        case "json", "jsonc": self = .json
        case "toml": self = .toml
        case "yaml", "yml": self = .yaml
        case "html", "xml", "svg": self = .html
        case "css", "scss": self = .css
        default: return nil
        }
    }
}

extension ProviderStatus {
    /// "codex-cli 0.175.0" / "2.1.337 (Claude Code)" → "0.175.0" / "2.1.337".
    var versionNumber: String? {
        version.map { raw in raw.firstMatch(of: /\d+(\.\d+)+/).map { String($0.output.0) } ?? raw }
    }
}
