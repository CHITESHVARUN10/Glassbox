import Foundation
import GlassboxCore
import Observation

/// The run panel of one project: a command line, its streamed output, and recent commands.
@Observable
final class RunModel {
    enum Status: Equatable {
        case idle
        case running(since: Date)
        case finished(exitCode: Int32?, duration: TimeInterval)
    }

    let projectID: String
    private let core: CoreService
    private let center: AgentCenter

    /// The command being typed.
    var command = ""
    private(set) var output = ""
    /// Bumped on every output change (the text view watches it).
    private(set) var outputRevision = 0
    private(set) var status = Status.idle
    /// The command that produced `output`.
    private(set) var lastCommand: String?
    private(set) var history: [String]
    var errorMessage: String?
    /// Project code the output points at (errors, failing tests, stack frames). The canvas
    /// marks the diagram boxes they land in; the editor marks the lines.
    private(set) var issues: [OutputIssue] = []

    @ObservationIgnored private var runID: String?
    @ObservationIgnored private var issueScan: Task<Void, Never>?

    /// Output kept in memory; older text is dropped from the top.
    static let outputLimit = 300_000
    private static let historyLimit = 20

    init(projectID: String, core: CoreService, center: AgentCenter) {
        self.projectID = projectID
        self.core = core
        self.center = center
        history = UserDefaults.standard.stringArray(forKey: Self.historyKey(projectID)) ?? []
    }

    var isRunning: Bool {
        if case .running = status { return true }
        return false
    }

    /// Start `text` (or the typed command). A running command is stopped first.
    func run(_ text: String? = nil) async {
        let command = (text ?? self.command).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !command.isEmpty else { return }
        if isRunning { stop() }
        self.command = command
        output = ""
        outputRevision += 1
        issueScan?.cancel()
        issues = []
        lastCommand = command
        remember(command)
        status = .running(since: .now)
        do {
            let id = try await core.startRun(projectID: projectID, command: command)
            runID = id
            center.attachRun(id: id) { [weak self] signal in self?.handle(signal, run: id) }
        } catch {
            status = .idle
            errorMessage = error.userMessage
        }
    }

    func stop() {
        guard let runID, isRunning else { return }
        Task { await core.stopRun(runID: runID) }
    }

    func clear() {
        output = ""
        outputRevision += 1
        issueScan?.cancel()
        issues = []
        if !isRunning {
            status = .idle
            lastCommand = nil
        }
    }

    func forget(_ command: String) {
        history.removeAll { $0 == command }
        UserDefaults.standard.set(history, forKey: Self.historyKey(projectID))
    }

    /// A question about the latest output, for the assistant's composer.
    func question() -> String? {
        guard let lastCommand, !output.isEmpty else { return nil }
        let tail = output.count > 6_000 ? "…\n" + output.suffix(6_000) : output
        var result = ""
        if case .finished(let code, _) = status {
            result = code.map { " (exit code \($0))" } ?? " (stopped)"
        }
        return """
        I ran `\(lastCommand)` in the project\(result). What does this output tell us, and what should I do next?

        ```text
        \(tail.trimmingCharacters(in: .newlines))
        ```
        """
    }

    // MARK: Private

    private func handle(_ signal: RunSignal, run id: String) {
        guard id == runID else { return }
        switch signal {
        case .output(let text):
            append(text)
        case .finished(let exitCode, let durationMs):
            status = .finished(exitCode: exitCode, duration: TimeInterval(durationMs) / 1000)
            center.detachRun(id: id)
            runID = nil
            scanForIssues(after: .zero)
        }
    }

    private func append(_ raw: String) {
        let text = TerminalText.clean(raw)
        guard !text.isEmpty else { return }
        // A carriage return rewrites the current line (progress bars).
        var segments = text.components(separatedBy: "\n")
        if let first = segments.first, let lastCR = first.lastIndex(of: "\r") {
            if let lineStart = output.lastIndex(of: "\n") {
                output.removeSubrange(output.index(after: lineStart)...)
            } else {
                output = ""
            }
            segments[0] = String(first[first.index(after: lastCR)...])
        }
        for index in segments.indices.dropFirst() {
            if let lastCR = segments[index].lastIndex(of: "\r") {
                segments[index] = String(segments[index][segments[index].index(after: lastCR)...])
            }
        }
        output += segments.joined(separator: "\n")
        if output.utf16.count > Self.outputLimit {
            let excess = output.utf16.count - Self.outputLimit
            let cut = output.utf16.index(output.utf16.startIndex, offsetBy: excess)
            let lineEnd = output[cut...].firstIndex(of: "\n").map { output.index(after: $0) } ?? cut
            output = "[earlier output trimmed]\n" + output[lineEnd...]
        }
        outputRevision += 1
        scanForIssues(after: .milliseconds(400))
    }

    /// Find issues in the output once it settles (output can stream in thousands of chunks).
    private func scanForIssues(after delay: Duration) {
        issueScan?.cancel()
        let revision = outputRevision
        issueScan = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled, let self else { return }
            let found = (try? await core.outputIssues(projectID: projectID, output: output)) ?? []
            guard !Task.isCancelled, revision == outputRevision, found != issues else { return }
            issues = found
        }
    }

    private func remember(_ command: String) {
        history.removeAll { $0 == command }
        history.insert(command, at: 0)
        if history.count > Self.historyLimit { history.removeLast(history.count - Self.historyLimit) }
        UserDefaults.standard.set(history, forKey: Self.historyKey(projectID))
    }

    private static func historyKey(_ projectID: String) -> String {
        "run.history.\(projectID)"
    }
}

/// Terminal output → plain text.
enum TerminalText {
    // CSI sequences (colors, cursor moves), OSC sequences (titles, links), other escapes.
    nonisolated(unsafe) private static let escapes = try! NSRegularExpression(
        pattern: "\u{1B}\\[[0-?]*[ -/]*[@-~]|\u{1B}\\][^\u{07}\u{1B}]*(?:\u{07}|\u{1B}\\\\)|\u{1B}[@-Z\\\\-_]"
    )

    static func clean(_ text: String) -> String {
        let normalized = text.replacingOccurrences(of: "\r\n", with: "\n")
        let range = NSRange(normalized.startIndex..., in: normalized)
        let stripped = escapes.stringByReplacingMatches(in: normalized, range: range, withTemplate: "")
        // Drop other control characters except tab, newline and carriage return.
        return String(stripped.unicodeScalars.filter { scalar in
            scalar.value >= 0x20 || scalar == "\t" || scalar == "\n" || scalar == "\r"
        }.map(Character.init))
    }
}
