import GlassboxCore
import SwiftUI

/// What clicking a node means while the reader is doing something with the diagram: a quiz
/// guess, or taking a transition of a state machine. Returns whether the click was used.
@MainActor
func handleInteraction(_ node: DiagramNode, layout: DiagramLayout, player: DiagramPlayer) -> Bool {
    if player.quiz != nil {
        player.guess(node.id)
        return true
    }
    if let state = player.simulatedState {
        if let edge = layout.transitions(from: state).first(where: { $0.to == node.id }) {
            player.take(edge)
        }
        return true
    }
    return false
}

/// Named alternative walkthroughs ("Cache hit", "Cache miss") as chips.
struct ScenarioPicker: View {
    let layout: DiagramLayout
    let player: DiagramPlayer

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                Label("What if", systemImage: "arrow.triangle.branch")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.trailing, 2)
                ForEach(Array(layout.scenarios.enumerated()), id: \.offset) { index, scenario in
                    let selected = player.scenario == index
                    Button {
                        player.choose(scenario: index, in: layout)
                    } label: {
                        HStack(spacing: 4) {
                            if selected && player.isPlaying {
                                Image(systemName: "play.fill").font(.system(size: 8))
                            }
                            Text(scenario.name)
                        }
                        .font(.caption.weight(selected ? .semibold : .medium))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .foregroundStyle(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                        .background(
                            selected ? AnyShapeStyle(.tint.opacity(0.16)) : AnyShapeStyle(Color.primary.opacity(0.06)),
                            in: .capsule
                        )
                        .overlay {
                            if selected { Capsule().strokeBorder(.tint.opacity(0.45)) }
                        }
                        .contentShape(.capsule)
                    }
                    .buttonStyle(.plain)
                    .help(scenario.detail ?? "Play the \(scenario.name) path")
                }
            }
        }
        .scrollIndicators(.never)
    }
}

/// Step through a state machine: the current state, its events as buttons, undo and reset.
struct StateMachineBar: View {
    let layout: DiagramLayout
    let player: DiagramPlayer

    var body: some View {
        HStack(spacing: 8) {
            if let state = player.simulatedState {
                let node = layout.node(state)
                Label(node?.label ?? state, systemImage: node?.shape == .finalState ? "flag.checkered" : "circle.inset.filled")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.tint)
                    .lineLimit(1)
                    .fixedSize()
                Divider().frame(height: 14)
                let transitions = layout.transitions(from: state)
                if transitions.isEmpty {
                    Text(node?.shape == .finalState ? "Final state" : "No way out of this state")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ScrollView(.horizontal) {
                        HStack(spacing: 5) {
                            ForEach(transitions, id: \.id) { edge in
                                Button {
                                    player.take(edge)
                                } label: {
                                    Text(eventTitle(edge))
                                        .font(.caption.weight(.medium))
                                        .lineLimit(1)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(.tint.opacity(0.14), in: .capsule)
                                        .overlay(Capsule().strokeBorder(.tint.opacity(0.4)))
                                        .contentShape(.capsule)
                                }
                                .buttonStyle(.plain)
                                .help("Go to \(layout.node(edge.to)?.label ?? edge.to)")
                            }
                        }
                    }
                    .scrollIndicators(.never)
                }
                Spacer(minLength: 4)
                Button(action: player.undoTransition) {
                    Image(systemName: "arrow.uturn.backward")
                }
                .disabled(player.trail.isEmpty)
                .help("Undo the last transition")
                Button {
                    if let initial = layout.initial { player.startSimulation(at: initial) }
                } label: {
                    Image(systemName: "arrow.counterclockwise")
                }
                .help("Back to the start")
                Button(action: player.stopSimulation) {
                    Image(systemName: "xmark")
                }
                .help("Stop stepping through")
            } else {
                Button {
                    if let initial = layout.initial { player.startSimulation(at: initial) }
                } label: {
                    Label("Step through it", systemImage: "hand.tap")
                        .font(.caption.weight(.semibold))
                }
                .help("Start in the initial state and fire events yourself")
                Text("Click events to move between states.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
            }
        }
        .buttonStyle(.borderless)
        .font(.caption)
    }

    private func eventTitle(_ edge: DiagramEdge) -> String {
        if let label = edge.label { return label }
        return "→ \(layout.node(edge.to)?.label ?? edge.to)"
    }
}

/// The quiz: which part acts next? Then the score.
struct QuizPrompt: View {
    let player: DiagramPlayer

    var body: some View {
        if let quiz = player.quiz {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: quiz.finished ? "checkmark.seal.fill" : "questionmark.bubble.fill")
                    .font(.title3)
                    .foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 6) {
                    if quiz.finished {
                        Text("You got \(quiz.firstTry) of \(quiz.asked) right on the first try.")
                            .font(.callout.weight(.semibold))
                        Text(verdict(quiz))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                        HStack {
                            Button("Try Again", action: player.startQuiz)
                            Button("Done", action: player.endQuiz)
                        }
                        .controlSize(.small)
                    } else {
                        Text("Step \((player.index ?? 0) + 2) of \(player.steps.count): what acts next?")
                            .font(.callout.weight(.semibold))
                        Text(quiz.showsHint ? "Hint: it's pulsing on the diagram." : "Click the part of the diagram you think comes next.")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                        HStack {
                            Button("Show Me", action: player.revealAnswer)
                            Button("End Quiz", action: player.endQuiz)
                        }
                        .controlSize(.small)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            .padding(10)
            .background(.tint.opacity(0.1), in: .rect(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.tint.opacity(0.3)))
        }
    }

    private func verdict(_ quiz: DiagramPlayer.Quiz) -> String {
        guard quiz.asked > 0 else { return "" }
        let ratio = Double(quiz.firstTry) / Double(quiz.asked)
        switch ratio {
        case 1: return "Perfect: you know this flow."
        case 0.6...: return "Nicely done. Replay the steps you missed to lock them in."
        default: return "Play the walkthrough once more, then try again."
        }
    }
}

/// One line telling the reader what they can do with this kind of diagram.
struct InteractionHint: View {
    let layout: DiagramLayout

    var body: some View {
        if let text {
            Label(text, systemImage: "hand.point.up.left")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
    }

    private var text: String? {
        switch layout.kind {
        case .timeline: "Hover the timeline to see what's running at any moment."
        case .radial where layout.nodes.contains(where: { $0.parent != nil && layout.childCount(of: $0.id) > 0 }):
            "Fold branches with −; hover a topic to see its links."
        case .layers where layout.nodes.contains(where: { $0.header != nil }):
            "Play it to watch the packet get wrapped layer by layer."
        default: nil
        }
    }
}
