//! State machines: states and the transitions between them, laid out like a flow (left to right
//! unless the diagram says otherwise) with a start marker pointing at the initial state.

use std::collections::VecDeque;

use super::spec::{Direction, EdgeSpec, NodeSpec, Spec};
use super::{DiagramKind, DiagramLayout, DiagramStep, NodeShape, flow};

/// Id of the start marker's node.
pub(crate) const START_ID: &str = "__start";

/// The spec with state shapes, the start marker and its transition (the last edge) added.
pub(crate) fn prepare(spec: &Spec) -> Spec {
    let mut spec = spec.clone();
    for node in &mut spec.nodes {
        if node.final_state {
            node.shape = NodeShape::FinalState;
        } else if !node.shape_set && node.shape == NodeShape::Box {
            node.shape = NodeShape::State;
        }
    }
    let initial = spec.nodes.iter().position(|n| n.initial).unwrap_or(0);
    let start = spec.nodes.len();
    spec.nodes.push(NodeSpec {
        id: START_ID.into(),
        label: "Start".into(),
        detail: None,
        icon: None,
        color: None,
        shape: NodeShape::Initial,
        code: None,
        change: None,
        shape_set: true,
        header: None,
        start: None,
        end: None,
        duration: None,
        lane: None,
        initial: false,
        final_state: false,
    });
    spec.edges.push(EdgeSpec {
        from: start,
        to: initial,
        label: None,
        color: None,
        dashed: false,
        bidirectional: false,
        change: None,
        payload: None,
        effect: None,
    });
    spec
}

/// How far a layout is from a comfortable 3:2 shape (0 is perfect).
fn shape_cost(d: &DiagramLayout) -> f64 {
    let (mut w, mut h) = (0.0_f64, 0.0_f64);
    for n in &d.nodes {
        w = w.max(n.x + n.width);
        h = h.max(n.y + n.height);
    }
    ((w.max(1.0) / h.max(1.0)) / 1.5).ln().abs()
}

/// Lays out a spec from [`prepare`]. Suggests a tour as the default walkthrough: every
/// transition once, breadth first from the start.
pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    // Unless told otherwise, read left to right, but a long chain of states would make a thin
    // strip: then go down instead, whichever is closer to a comfortable shape.
    let mut diagram = if spec.direction_set {
        flow::layout(spec)
    } else {
        let mut across = spec.clone();
        across.direction = Direction::Right;
        let mut down = spec.clone();
        down.direction = Direction::Down;
        let (a, b) = (flow::layout(&across), flow::layout(&down));
        if shape_cost(&a) <= shape_cost(&b) * 1.15 {
            a
        } else {
            b
        }
    };
    diagram.kind = DiagramKind::State;
    let Some(start_edge) = spec.edges.last() else {
        return diagram;
    };
    let start = start_edge.from;
    diagram.initial = Some(spec.nodes[start_edge.to].id.clone());

    let mut order = Vec::new();
    let mut seen_node = vec![false; spec.nodes.len()];
    let mut seen_edge = vec![false; spec.edges.len()];
    let mut queue = VecDeque::from([start]);
    seen_node[start] = true;
    while let Some(v) = queue.pop_front() {
        for (i, e) in spec.edges.iter().enumerate() {
            if e.from != v || seen_edge[i] {
                continue;
            }
            seen_edge[i] = true;
            order.push(i);
            if !seen_node[e.to] {
                seen_node[e.to] = true;
                queue.push_back(e.to);
            }
        }
    }
    order.extend((0..spec.edges.len()).filter(|&i| !seen_edge[i]));

    let label = |i: usize| spec.nodes[i].label.clone();
    diagram.steps = order
        .into_iter()
        .take(40)
        .map(|i| {
            let e = &spec.edges[i];
            let (title, detail) = if e.from == start {
                (
                    format!("Start in {}", label(e.to)),
                    spec.nodes[e.to].detail.clone(),
                )
            } else if let Some(event) = &e.label {
                (
                    event.clone(),
                    Some(format!("{} → {}", label(e.from), label(e.to))),
                )
            } else {
                (format!("{} → {}", label(e.from), label(e.to)), None)
            };
            DiagramStep {
                title,
                detail,
                nodes: vec![spec.nodes[e.from].id.clone(), spec.nodes[e.to].id.clone()],
                edges: vec![diagram.edges[i].id.clone()],
                code: spec.nodes[e.to].code.clone(),
                payload: e.payload.clone(),
                result: None,
                effect: e.effect,
            }
        })
        .collect();
    diagram
}
