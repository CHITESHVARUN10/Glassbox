import Foundation
import SwiftUI

/// A small Markdown renderer for agent replies: paragraphs, headings, lists, fenced code,
/// and inline styling. `path:LINE` references become links that open the file.
struct MarkdownText: View {
    let text: String

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(MarkdownBlock.parse(text).enumerated()), id: \.offset) { _, block in
                switch block {
                case .paragraph(let source):
                    Text(MarkdownBlock.attributed(source))
                        .fixedSize(horizontal: false, vertical: true)
                case .heading(let level, let source):
                    Text(MarkdownBlock.attributed(source))
                        .font(level <= 2 ? .headline : .subheadline.weight(.semibold))
                        .padding(.top, 4)
                case .code(let language, let code):
                    CodeBlockView(language: language, code: code)
                }
            }
        }
        .textSelection(.enabled)
    }
}

enum MarkdownBlock: Equatable {
    case paragraph(String)
    case heading(level: Int, String)
    case code(language: String?, String)

    static func parse(_ text: String) -> [MarkdownBlock] {
        var blocks: [MarkdownBlock] = []
        var paragraph: [String] = []
        var code: [String]?
        var codeLanguage: String?

        func flushParagraph() {
            if !paragraph.isEmpty {
                blocks.append(.paragraph(paragraph.joined(separator: "\n")))
                paragraph = []
            }
        }

        for rawLine in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = String(rawLine)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if let lines = code {
                    blocks.append(.code(language: codeLanguage, lines.joined(separator: "\n")))
                    code = nil
                } else {
                    flushParagraph()
                    let language = trimmed.dropFirst(3).trimmingCharacters(in: .whitespaces)
                    codeLanguage = language.isEmpty ? nil : language
                    code = []
                }
                continue
            }
            if code != nil {
                code?.append(line)
                continue
            }
            if trimmed.isEmpty {
                flushParagraph()
            } else if let heading = heading(trimmed) {
                flushParagraph()
                blocks.append(heading)
            } else {
                paragraph.append(listItem(line))
            }
        }
        // An unterminated fence (still streaming) renders as code.
        if let lines = code {
            blocks.append(.code(language: codeLanguage, lines.joined(separator: "\n")))
        }
        flushParagraph()
        return blocks
    }

    private static func heading(_ line: String) -> MarkdownBlock? {
        let hashes = line.prefix { $0 == "#" }.count
        guard (1...6).contains(hashes), line.dropFirst(hashes).first == " " else { return nil }
        return .heading(level: hashes, String(line.dropFirst(hashes + 1)))
    }

    /// `- item` / `* item` → `• item`, keeping indentation.
    private static func listItem(_ line: String) -> String {
        let indent = line.prefix { $0 == " " || $0 == "\t" }
        let rest = line.dropFirst(indent.count)
        if rest.hasPrefix("- ") || rest.hasPrefix("* ") || rest.hasPrefix("+ ") {
            return String(indent) + "•  " + String(rest.dropFirst(2))
        }
        return line
    }

    // MARK: Inline

    static func attributed(_ source: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            allowsExtendedAttributes: true,
            interpretedSyntax: .inlineOnlyPreservingWhitespace,
            failurePolicy: .returnPartiallyParsedIfPossible
        )
        var attributed = (try? AttributedString(markdown: source, options: options)) ?? AttributedString(source)
        linkFileReferences(in: &attributed)
        return attributed
    }

    /// Matches `src/app.rs:12`, `src/app.rs:12-40`, `/abs/path/file.swift:7`.
    nonisolated(unsafe) private static let referencePattern = try! NSRegularExpression(
        pattern: #"(?<![\w./-])(/?(?:[\w.@+-]+/)*[\w.@+-]*\.[A-Za-z0-9]+):(\d+)(?:[-–](\d+))?"#
    )

    private static func linkFileReferences(in attributed: inout AttributedString) {
        let plain = String(attributed.characters)
        let nsPlain = plain as NSString
        let matches = referencePattern.matches(in: plain, range: NSRange(location: 0, length: nsPlain.length))
        for match in matches.reversed() {
            guard let range = Range(match.range, in: attributed),
                  attributed[range].runs.allSatisfy({ $0.link == nil }) else { continue }
            let path = nsPlain.substring(with: match.range(at: 1))
            let start = Int(nsPlain.substring(with: match.range(at: 2))) ?? 1
            let end = match.range(at: 3).location == NSNotFound ? start : Int(nsPlain.substring(with: match.range(at: 3))) ?? start
            attributed[range].link = FileReference(path: path, lines: start...max(start, end)).url
        }
    }
}

/// A project file and optional line span, encoded as a `glassbox://open` URL for links.
struct FileReference: Equatable {
    let path: String
    let lines: ClosedRange<Int>?

    var url: URL {
        var components = URLComponents()
        components.scheme = "glassbox"
        components.host = "open"
        components.queryItems = [URLQueryItem(name: "path", value: path)]
        if let lines {
            components.queryItems?.append(URLQueryItem(name: "start", value: String(lines.lowerBound)))
            components.queryItems?.append(URLQueryItem(name: "end", value: String(lines.upperBound)))
        }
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
        var path = url.scheme == "file" ? url.path(percentEncoded: false) : (url.relativeString.removingPercentEncoding ?? url.relativeString)
        var lines: ClosedRange<Int>?
        if let hash = path.firstIndex(of: "#") {
            let fragment = path[path.index(after: hash)...]
            path = String(path[..<hash])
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

    init(path: String, lines: ClosedRange<Int>?) {
        self.path = path
        self.lines = lines
    }
}

/// A fenced code block with a language label and copy button.
struct CodeBlockView: View {
    let language: String?
    let code: String
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(language ?? "code")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                Spacer()
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(code, forType: .string)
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
                Text(code)
                    .font(.system(.callout, design: .monospaced))
                    .padding(10)
                    .fixedSize(horizontal: true, vertical: false)
            }
            .scrollIndicators(.automatic)
        }
        .background(.black.opacity(0.18), in: .rect(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.white.opacity(0.06)))
    }
}
