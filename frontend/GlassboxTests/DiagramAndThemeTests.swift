import AppKit
import Foundation
import GlassboxCore
import Testing
@testable import Glassbox

@MainActor struct DiagramTests {
    private let markdown = """
    Intro.

    ```glassbox
    {"nodes": ["Client", {"id": "api", "label": "API", "code": "src/api.rs:10-20"}],
     "edges": ["Client -> api: request"]}
    ```

    ```swift
    let x = 1
    ```
    """

    @Test func findsTheFirstDiagramFence() throws {
        let source = try #require(DiagramFence.firstDiagram(in: markdown))
        #expect(source.contains("\"nodes\""))
        #expect(DiagramFence.isDiagram("glassbox"))
        #expect(DiagramFence.isDiagram(" Diagram "))
        #expect(!DiagramFence.isDiagram("json"))
        #expect(!DiagramFence.isDiagram(nil))
    }

    @Test func layoutOutcomes() throws {
        let source = try #require(DiagramFence.firstDiagram(in: markdown))
        guard case .ready(let layout) = DiagramCache.outcome(for: source) else {
            Issue.record("expected a layout")
            return
        }
        #expect(layout.nodes.map(\.id) == ["client", "api"])
        #expect(layout.steps.count == 1)
        guard case .incomplete = DiagramCache.outcome(for: #"{"nodes": ["A""#) else {
            Issue.record("a streaming diagram should be incomplete")
            return
        }
        guard case .invalid = DiagramCache.outcome(for: "nope") else {
            Issue.record("garbage should be invalid")
            return
        }
    }

    @Test func editorFocusLightsUpTheNodeForThatCode() throws {
        let source = try #require(DiagramFence.firstDiagram(in: markdown))
        guard case .ready(let layout) = DiagramCache.outcome(for: source) else { return }
        #expect(layout.nodes(at: EditorFocus(path: "src/api.rs", line: 15)) == ["api"])
        #expect(layout.nodes(at: EditorFocus(path: "src/api.rs", line: 30)).isEmpty)
        #expect(layout.nodes(at: EditorFocus(path: "other.rs", line: 15)).isEmpty)
        #expect(layout.nodes(at: nil).isEmpty)
    }

    @Test func playerStepsThroughAndReportsCode() {
        let steps = [
            DiagramStep(
                title: "One", detail: nil, nodes: ["a"], edges: ["e0"],
                code: CodeAnchor(path: "a.rs", startLine: 3, endLine: 5, revision: nil),
                payload: nil, result: nil, effect: nil
            ),
            DiagramStep(title: "Two", detail: nil, nodes: ["b"], edges: [], code: nil, payload: nil, result: nil, effect: nil),
        ]
        let player = DiagramPlayer()
        player.steps = steps
        var reported: [String] = []
        player.onStep = { reported.append($0.title) }
        #expect(!player.isActive)
        player.next()
        #expect(player.activeNodes == ["a"] && player.activeEdges == ["e0"])
        player.next()
        player.next() // stays on the last step
        #expect(player.index == 1)
        player.previous()
        #expect(player.current?.title == "One")
        player.stop()
        #expect(!player.isActive)
        #expect(reported == ["One", "Two", "Two", "One"])
        #expect(steps[0].code?.fileReference == FileReference(path: "a.rs", lines: 3...5))
    }

    @Test func compareDiagramsMarkChangesAndFitTheViewport() throws {
        let source = """
        {"before": {"rev": "e36e108", "nodes": [{"id": "a", "label": "Login"}, {"id": "md5", "label": "MD5 check",
                     "code": "auth.py:3-9"}], "edges": [{"from": "a", "to": "md5"}]},
         "after": {"nodes": [{"id": "a", "label": "Login"}, {"id": "argon", "label": "Argon2 verify", "role": "hash"}],
                   "edges": [{"from": "a", "to": "argon"}]}}
        """
        guard case .ready(let wide) = layoutDiagramFitting(source: source, aspect: 2.5),
              case .ready(let tall) = layoutDiagramFitting(source: source, aspect: 0.5) else {
            Issue.record("compare diagram didn't lay out")
            return
        }
        #expect(wide.isCompare && wide.hasChanges)
        #expect(wide.width / wide.height > tall.width / tall.height)
        #expect(!wide.steps.isEmpty)
        let removed = try #require(wide.nodes.first { $0.change == .removed })
        let anchor = try #require(removed.code)
        #expect(anchor.isHistorical)
        #expect(anchor.displayLabel == "auth.py:3–9 @ e36e108")
        #expect(!anchor.contains(path: "auth.py", line: 5))
        #expect(wide.nodes.contains { $0.change == .added })
    }

    @Test func packetEffects() throws {
        let source = """
        {"nodes": [{"id": "c", "role": "client"}, {"id": "s", "role": "server"}],
         "edges": [{"from": "c", "to": "s", "effect": "encrypt", "payload": "password"}],
         "steps": [{"edge": 0, "title": "Send", "result": "0x9f3a"}]}
        """
        guard case .ready(let layout) = layoutDiagram(source: source) else {
            Issue.record("packet diagram didn't lay out")
            return
        }
        let step = try #require(layout.steps.first)
        #expect(step.hasPacket)
        #expect(step.effect == .encrypt && step.effect?.transforms == true)
        #expect(step.payload == "password" && step.result == "0x9f3a")
        #expect(DiagramEffect.drop.transforms == false)
    }

    private func ready(_ source: String) throws -> DiagramLayout {
        guard case .ready(let layout) = layoutDiagram(source: source) else {
            throw CancellationError()
        }
        return layout
    }

    @Test func layersWrapThePacketOnTheWayDownAndUnwrapOnTheWayUp() throws {
        let layout = try ready("""
        {"layout": "layers", "nodes": [{"id": "app", "header": "HTTP"}, {"id": "tcp", "header": "TCP"}, {"id": "ip", "header": "IP"}],
         "steps": [{"title": "a", "nodes": ["app"]}, {"title": "b", "nodes": ["tcp"]}, {"title": "c", "nodes": ["ip"]},
                   {"title": "d", "nodes": ["tcp"]}, {"title": "e", "nodes": ["app"]}]}
        """)
        let headers = { (index: Int) in layout.packetSegments(steps: layout.steps, through: index).map(\.text) }
        #expect(headers(0) == ["HTTP"])
        #expect(headers(2) == ["IP", "TCP", "HTTP"])
        // Back up the stack: IP is still on (the walkthrough never returned to it), TCP comes off.
        #expect(headers(3) == ["IP", "HTTP"])
        #expect(headers(4) == ["IP"])
    }

    @Test func foldedBranchesHideEverythingUnderThem() throws {
        let layout = try ready("""
        {"layout": "mindmap", "nodes": ["Root", "A", "A1", "A2", "B"], "edges": ["Root -> A", "A -> A1", "A1 -> A2", "Root -> B"]}
        """)
        #expect(layout.childCount(of: "a") == 1)
        #expect(layout.hiddenNodes(collapsed: ["a"]) == ["a1", "a2"])
        #expect(layout.hiddenNodes(collapsed: []).isEmpty)
    }

    @Test func timelineAxisMapsTimes() throws {
        let layout = try ready("""
        {"layout": "timeline", "unit": "ms", "nodes": [{"id": "a", "start": 0, "end": 100}, {"id": "b", "start": 50, "end": 200}]}
        """)
        let axis = try #require(layout.axis)
        #expect(abs(axis.time(at: axis.x(at: 120)) - 120) < 0.001)
        #expect(axis.format(120) == "120 ms")
        #expect(layout.nodes(activeAt: 75) == ["a", "b"])
        #expect(layout.nodes(activeAt: 150) == ["b"])
    }

    @Test func stateMachinesStepThroughTransitions() throws {
        let layout = try ready("""
        {"layout": "state", "initial": "idle", "nodes": ["idle", "busy"], "edges": ["idle -> busy: start", "busy -> idle: done"]}
        """)
        let player = DiagramPlayer()
        player.startSimulation(at: try #require(layout.initial))
        #expect(player.simulatedState == "idle")
        let start = try #require(layout.transitions(from: "idle").first)
        #expect(start.label == "start")
        player.take(start)
        #expect(player.simulatedState == "busy")
        // A transition from another state is ignored.
        player.take(start)
        #expect(player.simulatedState == "busy")
        player.undoTransition()
        #expect(player.simulatedState == "idle" && player.trail.isEmpty)
        player.stopSimulation()
        #expect(!player.isSimulating)
    }

    @Test func quizCountsFirstTryGuesses() {
        let player = DiagramPlayer()
        player.steps = [
            DiagramStep(title: "1", detail: nil, nodes: ["a"], edges: [], code: nil, payload: nil, result: nil, effect: nil),
            DiagramStep(title: "2", detail: nil, nodes: ["a", "b"], edges: [], code: nil, payload: nil, result: nil, effect: nil),
            DiagramStep(title: "3", detail: nil, nodes: ["c"], edges: [], code: nil, payload: nil, result: nil, effect: nil),
        ]
        player.startQuiz()
        #expect(player.index == 0)
        // Step 2 brings in b (a was already there).
        #expect(player.expectedGuess == ["b"])
        #expect(!player.guess("a"))
        #expect(player.quiz?.misses == 1)
        #expect(player.guess("b"))
        #expect(player.index == 1)
        #expect(player.guess("c"))
        #expect(player.quiz == DiagramPlayer.Quiz(firstTry: 1, asked: 2, misses: 0, wrongGuess: nil, finished: true))
        player.endQuiz()
        #expect(player.quiz == nil && !player.isActive)
    }

    @Test func scenariosSwapTheWalkthrough() throws {
        let layout = try ready("""
        {"nodes": ["A", "B", "C"], "edges": ["A -> B", "B -> C", "A -> C"],
         "scenarios": [{"name": "Long", "steps": [{"title": "x", "edges": ["A->B"]}, {"title": "y", "edges": ["B->C"]}]},
                       {"name": "Short", "steps": [{"title": "z", "edges": ["A->C"]}]}]}
        """)
        #expect(layout.scenarios.map(\.name) == ["Long", "Short"])
        let player = DiagramPlayer()
        player.steps = layout.steps
        #expect(player.steps.count == 2)
        player.choose(scenario: 1, in: layout)
        #expect(player.scenario == 1 && player.steps.map(\.title) == ["z"] && player.isPlaying)
    }

    @Test func paletteAndSymbols() {
        #expect(DiagramPalette.color("blue", isDark: true) != nil)
        #expect(DiagramPalette.color("#FF8800", isDark: false) != nil)
        #expect(DiagramPalette.color("light green", isDark: true) != nil)
        #expect(DiagramPalette.color("chartreuse-ish", isDark: true) == nil)
        #expect(DiagramSymbols.symbol(for: "server.rack") == "server.rack")
        #expect(DiagramSymbols.symbol(for: "database") == "cylinder")
        #expect(DiagramSymbols.symbol(for: "not-a-symbol-at-all") == nil)
    }
}

@MainActor struct ThemeTests {
    private func store() -> ThemeStore {
        ThemeStore(defaults: UserDefaults(suiteName: "glassbox.tests.\(UUID().uuidString)")!)
    }

    @Test func familiesHaveALightAndADarkVariant() {
        let ids = ThemeFamily.builtIn.flatMap { [$0.dark.id, $0.light.id] }
        #expect(Set(ids).count == ids.count, "theme ids are unique")
        for family in ThemeFamily.builtIn {
            #expect(family.dark.isDark)
            #expect(!family.light.isDark)
        }
    }

    @Test func lightAndDarkChoicesAreIndependent() {
        let themes = store()
        themes.mode = .dark
        themes.select(Theme.frost)
        #expect(themes.lightThemeID == "frost")
        #expect(themes.mode == .light, "picking a light theme shows light mode")
        themes.select(ThemeFamily.builtIn.first { $0.id == "iris" }!)
        #expect(themes.darkThemeID == "iris" && themes.lightThemeID == "lavender")
        #expect(themes.currentFamily?.id == "iris")
        themes.mode = .system
        themes.select(Theme.grove)
        #expect(themes.mode == .system, "System keeps following the Mac")
    }

    @Test func customThemesRoundTripAndPersist() throws {
        let defaults = UserDefaults(suiteName: "glassbox.tests.\(UUID().uuidString)")!
        let themes = ThemeStore(defaults: defaults)
        let spec = CustomThemeSpec(id: "x", name: "Mine", base: "ocean", darkAccent: "#FF8800", lightAccent: "#0088FF")
        let family = themes.addCustomTheme(spec)
        #expect(family.isCustom)
        #expect(themes.darkThemeID == family.dark.id)
        #expect(NSColor(family.dark.accent).hexString == "#FF8800")

        let data = try JSONEncoder().encode(spec)
        #expect(try JSONDecoder().decode(CustomThemeSpec.self, from: data) == spec)

        let reloaded = ThemeStore(defaults: defaults)
        #expect(reloaded.customThemes == [spec])
        #expect(reloaded.darkTheme.id == family.dark.id)

        reloaded.deleteCustomTheme(id: "x")
        #expect(reloaded.customThemes.isEmpty)
        #expect(reloaded.darkThemeID == Theme.default.id)
    }

    @Test func contrastChangesTheRenderKey() {
        let themes = store()
        let base = themes.theme.renderKey
        themes.contrast = 1.3
        #expect(themes.theme.renderKey != base)
        #expect(themes.theme.id == Theme.default.id)
        themes.resetInterface()
        #expect(themes.theme.renderKey == base)
    }

    @Test func hexColors() {
        #expect(NSColor(hexString: "#2F6FDB")?.hexString == "#2F6FDB")
        #expect(NSColor(hexString: "nope") == nil)
    }
}
