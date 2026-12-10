import Foundation
import GlassboxCore
import Testing
@testable import Glassbox

/// End-to-end checks of the Swift ⇄ Rust bridge.
@Suite struct CoreServiceTests {
    private func makeProject() throws -> URL {
        let root = FileManager.default.temporaryDirectory
            .appending(path: "glassbox-tests-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: root.appending(path: "src"), withIntermediateDirectories: true)
        try "fn main() {}\n".write(to: root.appending(path: "src/main.rs"), atomically: true, encoding: .utf8)
        try "target/\n".write(to: root.appending(path: ".gitignore"), atomically: true, encoding: .utf8)
        try FileManager.default.createDirectory(at: root.appending(path: "target"), withIntermediateDirectories: true)
        return root
    }

    @Test func openListReadWrite() async throws {
        let core = try CoreService.inMemory()
        let root = try makeProject()
        defer { try? FileManager.default.removeItem(at: root) }

        let project = try await core.openFolder(path: root.path(percentEncoded: false))
        #expect(project.isGitRepo == false)

        let entries = try await core.listDirectory(projectID: project.id, relativePath: "")
        #expect(entries.map(\.name) == ["src", ".gitignore"])

        let file = try await core.readFile(projectID: project.id, relativePath: "src/main.rs")
        #expect(file.language == .rust)

        try await core.writeFile(projectID: project.id, relativePath: "src/main.rs", text: "fn main() { 1 }\n")
        let reread = try await core.readFile(projectID: project.id, relativePath: "src/main.rs")
        #expect(reread.text == "fn main() { 1 }\n")

        #expect(try await core.recentProjects().count == 1)
    }

    @Test func rejectsPathTraversal() async throws {
        let core = try CoreService.inMemory()
        let root = try makeProject()
        defer { try? FileManager.default.removeItem(at: root) }
        let project = try await core.openFolder(path: root.path(percentEncoded: false))

        await #expect(throws: GlassboxError.self) {
            _ = try await core.readFile(projectID: project.id, relativePath: "../etc/passwd")
        }
    }

    @Test func highlightUsesUTF16Offsets() async throws {
        let source = "// é😀\nlet x = 1"
        let spans = try await CoreService.highlight(source, language: .typeScript)
        let ns = source as NSString
        let keyword = try #require(spans.first { $0.kind == .keyword })
        #expect(ns.substring(with: NSRange(location: Int(keyword.start), length: Int(keyword.end - keyword.start))) == "let")
    }

    @Test func lineIndexMapsOffsets() {
        let index = LineIndex("ab\ncd\n\nef")
        #expect(index.lineCount == 4)
        #expect(index.position(of: 0) == (1, 1))
        #expect(index.position(of: 4) == (2, 2))
        #expect(index.position(of: 6) == (3, 1))
        #expect(index.position(of: 8) == (4, 2))
    }

    @Test func repositoryFolderNames() {
        #expect(repositoryFolderName(url: "https://github.com/a/Glassbox.git") == "Glassbox")
        #expect(repositoryFolderName(url: "nope") == nil)
    }
}
