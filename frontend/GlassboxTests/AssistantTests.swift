import Foundation
import GlassboxCore
import Testing
@testable import Glassbox

@MainActor struct AssistantTests {
    @Test func referencesBecomeCompactChips() throws {
        let output = ChatMarkdown.linkingFileReferences(in: "decide() (`core/src/policy.rs:13`) and core/src/policy.rs:6-10.")
        let url = FileReference(path: "core/src/policy.rs", lines: 13...13).url.absoluteString
        #expect(output.hasPrefix("decide() [`policy.rs:13`](\(url)) and [`policy.rs:6–10`]("))
        #expect(!output.contains("(["))
    }

    @Test func referencesInsideFencesLinksAndUrlsAreLeftAlone() {
        let source = """
        ```rust
        let x = "a.rs:1";
        ```
        See [docs](docs/a.md:3), https://example.com/a.rs:12, version 1.2:3 and `not a ref`.
        """
        #expect(ChatMarkdown.linkingFileReferences(in: source) == source)
    }

    @Test func chipUrlsRoundTrip() throws {
        let reference = FileReference(path: "src/a (copy).rs", lines: 4...9)
        #expect(!reference.url.absoluteString.contains("("))
        #expect(FileReference(url: reference.url) == reference)
    }

    @Test func modelShortNamesAndEfforts() {
        let model = ModelInfo(
            id: "gpt-6.2-sol", displayName: "GPT-6.2-Sol", description: nil, efforts: ["low", "xhigh"],
            defaultEffort: nil, isDefault: true, isSecondary: false, resolvedId: nil
        )
        #expect(model.shortName == "6.2 Sol")
        #expect(ReasoningEffort.title("xhigh") == "Extra High")
        #expect(ReasoningEffort.title("high") == "High")
        #expect(SourceLanguage(fenceTag: "ts") == .typeScript)
        #expect(SourceLanguage(fenceTag: "brainfuck") == nil)
    }

    @Test func agentMarkdownLinksParse() throws {
        let hashURL = try #require(URL(string: "src/a.rs#L10-L20"))
        #expect(FileReference(url: hashURL) == FileReference(path: "src/a.rs", lines: 10...20))
        let colonURL = try #require(URL(string: "src/a.rs:7"))
        #expect(FileReference(url: colonURL) == FileReference(path: "src/a.rs", lines: 7...7))
        let webURL = try #require(URL(string: "https://example.com"))
        #expect(FileReference(url: webURL) == nil)
    }

    @Test func threadStateAppliesDeltasAndMergesLoadedItems() {
        let thread = AgentThread(
            id: "t", projectId: "p", provider: .claudeCode, title: "Chat",
            permissionLevel: .explain, model: nil, effort: nil, resumeCursor: nil, createdAt: 0, updatedAt: 0
        )
        let state = ThreadState(thread: thread)
        state.upsert(TranscriptItem(id: "a", content: .agentMessage(text: "Hel"), status: .inProgress, createdAt: 2))
        state.append(delta: "lo", to: "a")
        // Loading history keeps the live item that arrived first.
        state.replaceItems([TranscriptItem(id: "u", content: .userMessage(text: "Hi", selection: nil, clip: nil), status: .completed, createdAt: 1)])
        #expect(state.items.map(\.id) == ["u", "a"])
        #expect(state.items[1].content == .agentMessage(text: "Hello"))
        state.append(delta: "!", to: "a")
        #expect(state.items[1].content == .agentMessage(text: "Hello!"))
    }

    @Test func toolActivityFoldsIntoOneRow() {
        func tool(_ id: String, _ kind: ToolKind) -> TranscriptItem {
            TranscriptItem(id: id, content: .toolCall(tool: kind, title: id, detail: nil, output: nil), status: .completed, createdAt: 0)
        }
        let items = [
            TranscriptItem(id: "u", content: .userMessage(text: "Hi", selection: nil, clip: nil), status: .completed, createdAt: 0),
            TranscriptItem(id: "r", content: .reasoning(text: "hmm"), status: .completed, createdAt: 0),
            tool("read", .read),
            tool("find", .execute),
            tool("edit", .edit),
            tool("grep", .search),
            TranscriptItem(id: "a", content: .agentMessage(text: "Done"), status: .completed, createdAt: 0),
        ]
        let rows = TranscriptRow.rows(for: items)
        #expect(rows.map(\.id) == ["u", "activity-r", "edit", "activity-grep", "a"])
        if case .activity(_, let grouped) = rows[1] {
            #expect(grouped.map(\.id) == ["r", "read", "find"])
        } else {
            Issue.record("expected an activity row")
        }
    }

    @Test func terminalOutputLosesEscapeCodes() {
        #expect(TerminalText.clean("\u{1B}[32mok\u{1B}[0m done") == "ok done")
        #expect(TerminalText.clean("\u{1B}]0;title\u{07}plain") == "plain")
    }

    @Test func revealsSelectByDefault() {
        #expect(RevealRequest(lines: 1...2).selects)
        #expect(!RevealRequest(lines: 1...2, selects: false).selects)
    }
}
