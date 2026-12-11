import Foundation
import GlassboxCore
import Testing
@testable import Glassbox

@MainActor struct WorkspaceFeatureTests {
    private func layout(_ json: String) throws -> DiagramLayout {
        guard case .ready(let layout) = DiagramCache.outcome(for: json) else {
            throw CancellationError()
        }
        return layout
    }

    private func issue(_ path: String, _ line: UInt32, _ severity: IssueSeverity) -> OutputIssue {
        OutputIssue(path: path, line: line, column: nil, severity: severity, message: nil, outputLine: 0)
    }

    @Test func runIssuesMarkTheBoxesTheyLandIn() throws {
        let diagram = try layout("""
        {"title": "Checkout", "nodes": [
          {"id": "avg", "label": "average_price()", "code": "shop/cart.py:5-7"},
          {"id": "checkout", "label": "checkout()", "code": "shop/cart.py:10-12"},
          {"id": "main", "label": "main", "code": "main.py"},
          {"id": "other", "label": "unrelated", "code": "shop/tax.py:1-3"}
        ], "edges": ["main->checkout", "checkout->avg"]}
        """)
        let marks = diagram.issueMarks(for: [
            issue("shop/cart.py", 7, .error),
            issue("shop/cart.py", 12, .note),
            issue("shop/cart.py", 11, .warning),
            issue("main.py", 4, .note),
        ])
        #expect(marks["avg"]?.severity == .error)
        #expect(marks["checkout"]?.severity == .warning)
        #expect(marks["checkout"]?.count == 2)
        // A box anchored to a whole file catches any issue in it.
        #expect(marks["main"]?.severity == .note)
        #expect(marks["other"] == nil)
        #expect(diagram.issueMarks(for: []).isEmpty)
    }

    @Test func watcherMatchesBothSpellingsOfPrivateFolders() {
        let root = "/private/tmp/project"
        #expect(ProjectWatcher.relativePath("/private/tmp/project/src/a.rs", root: root) == "src/a.rs")
        #expect(ProjectWatcher.relativePath("/tmp/project/src/a.rs", root: root) == "src/a.rs")
        #expect(ProjectWatcher.relativePath("/private/tmp/project", root: root) == "")
        #expect(ProjectWatcher.relativePath("/private/tmp/project-other/a", root: root) == nil)
        #expect(ProjectWatcher.relativePath("/private/tmp/project/.git/index", root: root) == nil)
        #expect(ProjectWatcher.relativePath("/private/tmp/project/web/node_modules/x/y.js", root: root) == nil)
        // /tmp is a symlink; the watcher must keep the /private spelling FSEvents reports.
        #expect(ProjectWatcher.realPath("/tmp") == "/private/tmp")
    }

    @Test func exportFileNamesAreSafe() throws {
        let titled = try layout(#"{"title": "Auth: login/logout?", "nodes": ["A", "B"], "edges": ["A->B"]}"#)
        #expect(DiagramExporter.fileName(for: titled) == "Auth- login-logout-")
        let untitled = try layout(#"{"nodes": ["A"]}"#)
        #expect(DiagramExporter.fileName(for: untitled) == "Diagram")
        #expect(SVGRasterizer.svgSize(#"<svg xmlns="x" width="640" height="320.5">"#) == CGSize(width: 640, height: 320.5))
        #expect(SVGRasterizer.svgSize("<svg>") == CGSize(width: 800, height: 600))
    }

    @Test func diskChangesUnderUnsavedEditsBecomeAConflict() {
        let document = EditorDocument(file: TextFile(relativePath: "a.txt", text: "one", language: nil, size: 3))
        document.updateText("one, edited")
        // The disk still matches what was loaded: no conflict.
        document.noteDiskText("one")
        #expect(document.diskConflict == nil)

        document.noteDiskText("two")
        #expect(document.diskConflict == "two")
        document.keepEditsOverDiskVersion()
        #expect(document.diskConflict == nil)
        #expect(document.isDirty)
        #expect(document.text == "one, edited")

        document.noteDiskText("three")
        document.reloadDiskVersion()
        #expect(document.text == "three")
        #expect(!document.isDirty)
        #expect(document.diskConflict == nil)
    }
}
