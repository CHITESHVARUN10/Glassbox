import Foundation
import GlassboxCore
import MarkdownUI
import SwiftUI

/// An agent reply rendered as GitHub-flavored Markdown (headings, lists, tables, quotes,
/// highlighted code). `path:LINE` references become compact chips that open the file.
struct MarkdownText: View {
    let text: String
    @Environment(ThemeStore.self) private var themeStore

    var body: some View {
        Markdown(ChatMarkdown.linkingFileReferences(in: text))
            .markdownTextStyle(\.text) {
                FontFamily(.system(themeStore.chatFont.design))
                FontSize(themeStore.chatFontSize)
            }
            .markdownTextStyle(\.link) {
                ForegroundColor(themeStore.theme.accent)
            }
            .markdownTextStyle(\.code) {
                if themeStore.codeFontName.isEmpty {
                    FontFamilyVariant(.monospaced)
                } else {
                    FontFamily(.custom(themeStore.codeFontName))
                }
                FontSize(.em(0.88))
                BackgroundColor(Color.primary.opacity(0.09))
            }
            .markdownTheme(.glassboxChat)
            .markdownCodeSyntaxHighlighter(GlassboxCodeHighlighter(theme: themeStore.theme))
            .textSelection(.enabled)
    }
}

enum ChatMarkdown {
    /// Matches `src/app.rs:12`, `src/app.rs:12-40`, `/abs/path/file.swift:7`. The extension must
    /// start with a letter so numbers like `1.2:3` don't match.
    nonisolated(unsafe) static let referencePattern = try! NSRegularExpression(
        pattern: #"(/?(?:[\w.@+-]+/)*[\w@+-][\w.@+-]*\.[A-Za-z][A-Za-z0-9]*):(\d+)(?:[-–](\d+))?"#
    )
    /// A bare reference in prose (not part of a word, path, URL or existing link).
    nonisolated(unsafe) private static let barePattern = try! NSRegularExpression(
        pattern: #"(?<![\w./:\[-])(?<!\]\()"# + referencePattern.pattern
    )
    /// `(chip)` → `chip`: the chip already reads as an aside.
    nonisolated(unsafe) private static let parenthesizedChip = try! NSRegularExpression(
        pattern: #"\(\s*(\[`[^`\]]+`\]\(glassbox://open[^)\s]*\))\s*\)"#
    )

    /// Rewrites file references outside fenced code into Markdown links with short labels.
    static func linkingFileReferences(in markdown: String) -> String {
        var lines: [String] = []
        var fence: String?
        for line in markdown.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if let open = fence {
                if trimmed.hasPrefix(open) { fence = nil }
                lines.append(String(line))
            } else if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                fence = String(trimmed.prefix(3))
                lines.append(String(line))
            } else {
                lines.append(linkLine(String(line)))
            }
        }
        return lines.joined(separator: "\n")
    }

    private static func linkLine(_ line: String) -> String {
        guard line.contains(":") else { return line }
        // Odd segments are inside `code spans`.
        let segments = line.components(separatedBy: "`")
        guard segments.count % 2 == 1 else { return line } // unbalanced backticks: leave alone
        var output = ""
        for (index, segment) in segments.enumerated() {
            if index % 2 == 1 {
                if let reference = wholeReference(segment) {
                    output += chip(reference)
                } else {
                    output += "`" + segment + "`"
                }
            } else {
                output += linkBareReferences(in: segment)
            }
        }
        let range = NSRange(output.startIndex..., in: output)
        return parenthesizedChip.stringByReplacingMatches(in: output, range: range, withTemplate: "$1")
    }

    private static func wholeReference(_ text: String) -> FileReference? {
        let range = NSRange(text.startIndex..., in: text)
        guard let match = referencePattern.firstMatch(in: text, options: .anchored, range: range),
              match.range.length == range.length else { return nil }
        return reference(from: match, in: text as NSString)
    }

    private static func linkBareReferences(in text: String) -> String {
        let ns = text as NSString
        let matches = barePattern.matches(in: text, range: NSRange(location: 0, length: ns.length))
        guard !matches.isEmpty else { return text }
        let result = NSMutableString(string: text)
        for match in matches.reversed() {
            result.replaceCharacters(in: match.range, with: chip(reference(from: match, in: ns)))
        }
        return result as String
    }

    private static func reference(from match: NSTextCheckingResult, in text: NSString) -> FileReference {
        let path = text.substring(with: match.range(at: 1))
        let start = Int(text.substring(with: match.range(at: 2))) ?? 1
        let endRange = match.range(at: 3)
        let end = endRange.location == NSNotFound ? start : (Int(text.substring(with: endRange)) ?? start)
        return FileReference(path: path, lines: start...max(start, end))
    }

    private static func chip(_ reference: FileReference) -> String {
        "[`\(reference.label)`](\(reference.url.absoluteString))"
    }
}

/// A project file and optional line span, encoded as a `glassbox://open` URL for links.
struct FileReference: Equatable {
    let path: String
    let lines: ClosedRange<Int>?

    init(path: String, lines: ClosedRange<Int>?) {
        self.path = path
        self.lines = lines
    }

    /// `policy.rs:13` / `policy.rs:6–10`.
    var label: String {
        let name = (path as NSString).lastPathComponent
        guard let lines else { return name }
        return lines.count == 1 ? "\(name):\(lines.lowerBound)" : "\(name):\(lines.lowerBound)–\(lines.upperBound)"
    }

    var url: URL {
        var components = URLComponents()
        components.scheme = "glassbox"
        components.host = "open"
        components.queryItems = [URLQueryItem(name: "path", value: path)]
        if let lines {
            components.queryItems?.append(URLQueryItem(name: "start", value: String(lines.lowerBound)))
            components.queryItems?.append(URLQueryItem(name: "end", value: String(lines.upperBound)))
        }
        // Parentheses would end a Markdown link early.
        components.percentEncodedQuery = components.percentEncodedQuery?
            .replacingOccurrences(of: "(", with: "%28")
            .replacingOccurrences(of: ")", with: "%29")
        return components.url!
    }

    /// Parses our own links, and agents' relative Markdown links like `src/a.rs#L10` or `src/a.rs:10`.
    init?(url: URL) {
        if url.scheme == "glassbox" {
            let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
            func value(_ name: String) -> String? { items.first { $0.name == name }?.value }
            guard let path = value("path") else { return nil }
            let start = value("start").flatMap(Int.init)
            let end = value("end").flatMap(Int.init) ?? start
            self.init(path: path, lines: start.map { $0...max($0, end ?? $0) })
            return
        }
        guard url.scheme == nil || url.scheme == "file" else { return nil }
        var path: String
        var fragment: String?
        if url.scheme == "file" {
            path = url.path(percentEncoded: false)
            fragment = url.fragment(percentEncoded: false)
        } else {
            path = url.relativeString.removingPercentEncoding ?? url.relativeString
            if let hash = path.firstIndex(of: "#") {
                fragment = String(path[path.index(after: hash)...])
                path = String(path[..<hash])
            }
        }
        var lines: ClosedRange<Int>?
        if let fragment {
            let numbers = fragment.split(whereSeparator: { !$0.isNumber }).compactMap { Int($0) }
            if let first = numbers.first { lines = first...max(first, numbers.dropFirst().first ?? first) }
        } else if let match = path.wholeMatch(of: /(.+?):(\d+)(?:-(\d+))?/) {
            path = String(match.1)
            let start = Int(match.2) ?? 1
            lines = start...max(start, match.3.flatMap { Int($0) } ?? start)
        }
        guard !path.isEmpty else { return nil }
        self.init(path: path, lines: lines)
    }
}

// MARK: - Code highlighting

/// Highlights fenced code with the same tree-sitter grammars and theme colors as the editor.
struct GlassboxCodeHighlighter: CodeSyntaxHighlighter {
    let theme: Theme

    func highlightCode(_ code: String, language: String?) -> Text {
        guard let language = SourceLanguage(fenceTag: language),
              let spans = try? GlassboxCore.highlight(source: code, language: language) else {
            return Text(code)
        }
        var attributed = AttributedString(code)
        attributed.foregroundColor = Color(nsColor: theme.text)
        let length = (code as NSString).length
        for span in spans {
            let start = Int(span.start)
            let end = min(Int(span.end), length)
            guard start < end, let range = Range(NSRange(location: start, length: end - start), in: attributed) else { continue }
            attributed[range].foregroundColor = Color(nsColor: theme.color(for: span.kind))
        }
        return Text(attributed)
    }
}

// MARK: - Themes

extension MarkdownUI.Theme {
    /// Compact GitHub-style theme for the chat panel.
    @MainActor static let glassboxChat = MarkdownUI.Theme()
        .text {
            FontSize(13.5)
        }
        .code {
            FontFamilyVariant(.monospaced)
            FontSize(.em(0.88))
            BackgroundColor(Color.primary.opacity(0.09))
        }
        .strong {
            FontWeight(.semibold)
        }
        .link {
            ForegroundColor(Color.accentColor)
        }
        .heading1 { configuration in
            configuration.label
                .markdownMargin(top: 14, bottom: 6)
                .markdownTextStyle { FontWeight(.semibold); FontSize(.em(1.3)) }
        }
        .heading2 { configuration in
            configuration.label
                .markdownMargin(top: 14, bottom: 6)
                .markdownTextStyle { FontWeight(.semibold); FontSize(.em(1.18)) }
        }
        .heading3 { configuration in
            configuration.label
                .markdownMargin(top: 12, bottom: 4)
                .markdownTextStyle { FontWeight(.semibold); FontSize(.em(1.06)) }
        }
        .heading4 { configuration in
            configuration.label
                .markdownMargin(top: 10, bottom: 4)
                .markdownTextStyle { FontWeight(.semibold) }
        }
        .paragraph { configuration in
            configuration.label
                .fixedSize(horizontal: false, vertical: true)
                .relativeLineSpacing(.em(0.22))
                .markdownMargin(top: 0, bottom: 10)
        }
        .listItem { configuration in
            configuration.label.markdownMargin(top: .em(0.3))
        }
        .blockquote { configuration in
            HStack(spacing: 0) {
                RoundedRectangle(cornerRadius: 2)
                    .fill(Color.accentColor.opacity(0.6))
                    .frame(width: 3)
                configuration.label
                    .markdownTextStyle { ForegroundColor(.secondary) }
                    .padding(.leading, 10)
            }
            .fixedSize(horizontal: false, vertical: true)
            .markdownMargin(top: 0, bottom: 10)
        }
        .codeBlock { configuration in
            Group {
                if DiagramFence.isDiagram(configuration.language) {
                    DiagramBlock(source: configuration.content)
                } else {
                    ChatCodeBlock(configuration: configuration)
                }
            }
            .markdownMargin(top: 2, bottom: 12)
        }
        .table { configuration in
            ScrollView(.horizontal) {
                configuration.label
                    .markdownTableBorderStyle(.init(color: Color.primary.opacity(0.15)))
                    .markdownTableBackgroundStyle(
                        .alternatingRows(Color.clear, Color.primary.opacity(0.04), header: Color.primary.opacity(0.07))
                    )
            }
            .markdownMargin(top: 0, bottom: 12)
        }
        .tableCell { configuration in
            configuration.label
                .markdownTextStyle {
                    if configuration.row == 0 { FontWeight(.semibold) }
                }
                .fixedSize(horizontal: false, vertical: true)
                .padding(.vertical, 5)
                .padding(.horizontal, 9)
        }
        .thematicBreak {
            Divider().markdownMargin(top: 8, bottom: 12)
        }

    /// GitHub's README look, on the editor background.
    @MainActor static let glassboxDocument = MarkdownUI.Theme.gitHub
        .text {
            ForegroundColor(Color.primary)
            FontSize(15)
        }
        .link {
            ForegroundColor(Color.accentColor)
        }
        .code {
            FontFamilyVariant(.monospaced)
            FontSize(.em(0.85))
            BackgroundColor(Color.primary.opacity(0.09))
        }
        .codeBlock { configuration in
            Group {
                if DiagramFence.isDiagram(configuration.language) {
                    DiagramBlock(source: configuration.content)
                } else {
                    ChatCodeBlock(configuration: configuration)
                }
            }
            .markdownMargin(top: 0, bottom: 16)
        }
}

/// Fenced code with a language label and copy button.
private struct ChatCodeBlock: View {
    let configuration: CodeBlockConfiguration
    @Environment(ThemeStore.self) private var themeStore
    @Environment(\.runCommand) private var runCommand
    @State private var copied = false

    private static let shellLanguages: Set<String> = ["sh", "bash", "zsh", "shell", "console", "shellsession", "terminal"]

    /// The command to run, for single-command shell blocks (`$ ` prompts stripped).
    private var command: String? {
        guard let language = configuration.language?.lowercased(), Self.shellLanguages.contains(language) else { return nil }
        let lines = configuration.content
            .split(separator: "\n")
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty && !$0.hasPrefix("#") }
            .map { $0.hasPrefix("$ ") ? String($0.dropFirst(2)) : $0 }
        guard !lines.isEmpty, lines.count <= 6 else { return nil }
        return lines.joined(separator: " && ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(configuration.language?.isEmpty == false ? configuration.language! : "code")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                Spacer()
                if let runCommand, let command {
                    Button {
                        runCommand.prepare(command)
                    } label: {
                        Image(systemName: "play")
                            .font(.caption)
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .help("Put this command in the run panel")
                }
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(configuration.content, forType: .string)
                    copied = true
                    Task {
                        try? await Task.sleep(for: .seconds(1.5))
                        copied = false
                    }
                } label: {
                    Image(systemName: copied ? "checkmark" : "doc.on.doc")
                        .font(.caption)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("Copy code")
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            Divider().opacity(0.5)
            ScrollView(.horizontal) {
                configuration.label
                    .relativeLineSpacing(.em(0.2))
                    .markdownTextStyle {
                        if themeStore.codeFontName.isEmpty {
                            FontFamilyVariant(.monospaced)
                        } else {
                            FontFamily(.custom(themeStore.codeFontName))
                        }
                        FontSize(.em(0.86))
                    }
                    .padding(10)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .background(Color.black.opacity(0.2), in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.primary.opacity(0.08)))
    }
}
