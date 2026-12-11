import GlassboxCore
import SwiftUI

extension IssueSeverity {
    /// Lower is more severe.
    var rank: Int {
        switch self {
        case .error: 0
        case .warning: 1
        case .note: 2
        }
    }

    var color: Color {
        switch self {
        case .error: .red
        case .warning: .orange
        case .note: .blue
        }
    }

    var nsColor: NSColor {
        switch self {
        case .error: .systemRed
        case .warning: .systemOrange
        case .note: .systemBlue
        }
    }

    var symbolName: String {
        switch self {
        case .error: "xmark.octagon.fill"
        case .warning: "exclamationmark.triangle.fill"
        case .note: "arrow.turn.down.right"
        }
    }
}

extension OutputIssue {
    var lineReference: FileReference {
        FileReference(path: path, lines: Int(line)...Int(line))
    }

    var locationLabel: String {
        "\((path as NSString).lastPathComponent):\(line)"
    }
}

/// What the last run said about one diagram box.
struct DiagramIssueMark: Equatable {
    var severity: IssueSeverity
    /// The most severe issue in the box's code (where clicking the box jumps).
    var issue: OutputIssue
    var count: Int
}

extension DiagramLayout {
    /// Boxes whose code the issues land in. A box anchored to lines matches issues inside them;
    /// a box anchored to a whole file matches any issue in it.
    func issueMarks(for issues: [OutputIssue]) -> [String: DiagramIssueMark] {
        guard !issues.isEmpty else { return [:] }
        var marks: [String: DiagramIssueMark] = [:]
        for node in nodes {
            guard let code = node.code, !code.isHistorical else { continue }
            let matching = issues.filter { code.contains(path: $0.path, line: Int($0.line)) }
            guard let worst = matching.min(by: { $0.severity.rank < $1.severity.rank }) else { continue }
            marks[node.id] = DiagramIssueMark(severity: worst.severity, issue: worst, count: matching.count)
        }
        return marks
    }
}

/// A ring and count badge over a box whose code the last run complained about.
struct IssueMarkView: View {
    let mark: DiagramIssueMark
    let size: CGSize
    @State private var pulse = false

    var body: some View {
        ZStack(alignment: .topTrailing) {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(mark.severity.color, lineWidth: 2.2)
                .opacity(pulse ? 0.95 : 0.45)
                .frame(width: size.width + 10, height: size.height + 10)
            HStack(spacing: 2) {
                Image(systemName: mark.severity.symbolName)
                if mark.count > 1 { Text("\(mark.count)") }
            }
            .font(.system(size: 10, weight: .bold))
            .foregroundStyle(.white)
            .padding(.horizontal, 5)
            .padding(.vertical, 2)
            .background(mark.severity.color, in: .capsule)
            .offset(x: 8, y: -8)
        }
        .onAppear {
            withAnimation(.easeInOut(duration: 0.9).repeatCount(4, autoreverses: true)) { pulse = true }
        }
    }
}

/// The issues the last run found, as chips that open the code.
struct RunIssueStrip: View {
    let issues: [OutputIssue]
    let open: (OutputIssue) -> Void

    /// Errors first, then warnings, then frames; otherwise in output order.
    private var ordered: [OutputIssue] {
        issues.enumerated()
            .sorted { ($0.element.severity.rank, $0.offset) < ($1.element.severity.rank, $1.offset) }
            .map(\.element)
    }

    private var summary: String {
        let errors = issues.filter { $0.severity == .error }.count
        let warnings = issues.filter { $0.severity == .warning }.count
        var parts: [String] = []
        if errors > 0 { parts.append("\(errors) error\(errors == 1 ? "" : "s")") }
        if warnings > 0 { parts.append("\(warnings) warning\(warnings == 1 ? "" : "s")") }
        if parts.isEmpty { parts.append("\(issues.count) location\(issues.count == 1 ? "" : "s")") }
        return parts.joined(separator: ", ")
    }

    var body: some View {
        HStack(spacing: 8) {
            Text(summary)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .fixedSize()
            ScrollView(.horizontal) {
                HStack(spacing: 6) {
                    ForEach(Array(ordered.prefix(40).enumerated()), id: \.offset) { _, issue in
                        Button { open(issue) } label: {
                            HStack(spacing: 4) {
                                Image(systemName: issue.severity.symbolName)
                                    .foregroundStyle(issue.severity.color)
                                Text(issue.locationLabel)
                                    .font(.caption.monospaced().weight(.medium))
                                if let message = issue.message {
                                    Text(message)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                        .frame(maxWidth: 260, alignment: .leading)
                                }
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(issue.severity.color.opacity(0.12), in: .capsule)
                        }
                        .buttonStyle(.plain)
                        .help("\(issue.path):\(issue.line)\(issue.message.map { "\n\($0)" } ?? "")")
                    }
                }
            }
            .scrollIndicators(.never)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
    }
}
