import GlassboxCore
import SwiftUI

extension AgentProvider: @retroactive CaseIterable, @retroactive Identifiable {
    public static var allCases: [AgentProvider] { [.claudeCode, .codex, .antigravity] }
    public var id: String { storageKey }

    /// Stable string for UserDefaults.
    var storageKey: String {
        switch self {
        case .codex: "codex"
        case .claudeCode: "claude_code"
        case .antigravity: "antigravity"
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
        }
    }

    var symbolName: String {
        switch self {
        case .codex: "circle.hexagongrid"
        case .claudeCode: "asterisk"
        case .antigravity: "sparkle"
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
