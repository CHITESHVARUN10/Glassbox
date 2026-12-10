import Foundation
import GlassboxCore
import Testing
@testable import Glassbox

@MainActor struct AssistantTests {
    @Test func markdownSplitsParagraphsHeadingsAndCode() {
        let blocks = MarkdownBlock.parse("""
        # Title
        First line
        - item

        ```rust
        fn main() {}
        ```
        Tail
        """)
        #expect(blocks == [
            .heading(level: 1, "Title"),
            .paragraph("First line\n•  item"),
            .code(language: "rust", "fn main() {}"),
            .paragraph("Tail"),
        ])
    }

    @Test func unterminatedFenceStillRendersAsCode() {
        #expect(MarkdownBlock.parse("```\nlet x") == [.code(language: nil, "let x")])
    }

    @Test func fileReferencesBecomeLinks() throws {
        let text = MarkdownBlock.attributed("See src/app.rs:12-40 and `main.py:3`.")
        let links = text.runs.compactMap(\.link)
        #expect(links.count == 2)
        let first = try #require(FileReference(url: links[0]))
        #expect(first.path == "src/app.rs")
        #expect(first.lines == 12...40)
        let second = try #require(FileReference(url: links[1]))
        #expect(second == FileReference(path: "main.py", lines: 3...3))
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
            permissionLevel: .explain, model: nil, resumeCursor: nil, createdAt: 0, updatedAt: 0
        )
        let state = ThreadState(thread: thread)
        state.upsert(TranscriptItem(id: "a", content: .agentMessage(text: "Hel"), status: .inProgress, createdAt: 2))
        state.append(delta: "lo", to: "a")
        // Loading history keeps the live item that arrived first.
        state.replaceItems([TranscriptItem(id: "u", content: .userMessage(text: "Hi", selection: nil), status: .completed, createdAt: 1)])
        #expect(state.items.map(\.id) == ["u", "a"])
        #expect(state.items[1].content == .agentMessage(text: "Hello"))
        state.append(delta: "!", to: "a")
        #expect(state.items[1].content == .agentMessage(text: "Hello!"))
    }
}
