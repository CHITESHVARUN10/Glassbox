//! Sequence diagrams: participants across the top, lifelines, and messages in order.

use super::spec::Spec;
use super::text::{DETAIL_CHAR, DETAIL_LINE, LABEL_CHAR, LABEL_LINE, block, edge_label_size};
use super::{
    DiagramKind, DiagramLayout, EdgeLayout, GuideLayout, LabelAlign, NodeLayout, NodeShape, Point,
};

const COLUMN_GAP: f64 = 36.0;
const SELF_LOOP: f64 = 34.0;

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    let n = spec.nodes.len();
    let sizes: Vec<(f64, f64)> = spec
        .nodes
        .iter()
        .map(|node| {
            let (label_w, label_lines) = block(&node.label, LABEL_CHAR, 170.0);
            let (detail_w, detail_lines) = node
                .detail
                .as_deref()
                .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, 170.0));
            let mut h = 24.0 + label_lines as f64 * LABEL_LINE;
            if detail_lines > 0 {
                h += 2.0 + detail_lines as f64 * DETAIL_LINE;
            }
            if node.icon.is_some() {
                h += 26.0;
            }
            ((label_w.max(detail_w) + 32.0).clamp(96.0, 210.0), h)
        })
        .collect();
    let head_h = sizes.iter().map(|s| s.1).fold(44.0, f64::max);

    // Column centers: room for the boxes, then for every message label between two columns.
    let mut center = vec![0.0; n];
    for i in 1..n {
        center[i] = center[i - 1] + (sizes[i - 1].0 + sizes[i].0) / 2.0 + COLUMN_GAP;
    }
    for _ in 0..2 {
        for e in &spec.edges {
            let label_w = e.label.as_deref().map_or(0.0, |l| edge_label_size(l).0);
            let (a, b) = (e.from.min(e.to), e.from.max(e.to));
            let need = if a == b {
                SELF_LOOP + label_w + 16.0
            } else {
                label_w + 40.0
            };
            let next = if a == b { a + 1 } else { b };
            if next < n && center[next] - center[a] < need {
                let deficit = need - (center[next] - center[a]);
                for c in center.iter_mut().skip(next) {
                    *c += deficit;
                }
            }
        }
    }

    let nodes: Vec<NodeLayout> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(i, node)| NodeLayout {
            id: node.id.clone(),
            label: node.label.clone(),
            detail: node.detail.clone(),
            icon: node.icon.clone(),
            color: node.color.clone(),
            shape: NodeShape::Participant,
            code: node.code.clone(),
            x: center[i] - sizes[i].0 / 2.0,
            y: head_h - sizes[i].1,
            width: sizes[i].0,
            height: sizes[i].1,
            rank: i as u32,
            change: None,
        })
        .collect();

    let mut y = head_h + 18.0;
    let mut edges = Vec::new();
    for (i, e) in spec.edges.iter().enumerate() {
        let label_h = e.label.as_deref().map_or(0.0, |l| edge_label_size(l).1);
        let (sx, tx) = (center[e.from], center[e.to]);
        let (points, label_at, label_align) = if e.from == e.to {
            let top = y + 8.0;
            let points = vec![
                Point::new(sx, top),
                Point::new(sx + SELF_LOOP, top),
                Point::new(sx + SELF_LOOP, top + 20.0),
                Point::new(sx, top + 20.0),
            ];
            y = top + 20.0 + 18.0;
            (
                points,
                Point::new(sx + SELF_LOOP + 8.0, top + 10.0),
                LabelAlign::Leading,
            )
        } else {
            let arrow_y = y + label_h + 8.0;
            y = arrow_y + 18.0;
            (
                vec![Point::new(sx, arrow_y), Point::new(tx, arrow_y)],
                Point::new((sx + tx) / 2.0, arrow_y - 4.0 - label_h / 2.0),
                LabelAlign::Center,
            )
        };
        edges.push(EdgeLayout {
            id: format!("e{i}"),
            from: spec.nodes[e.from].id.clone(),
            to: spec.nodes[e.to].id.clone(),
            label: e.label.clone(),
            color: e.color.clone(),
            dashed: e.dashed,
            points,
            label_at: e.label.as_ref().map(|_| label_at),
            label_align,
            arrow_start: e.bidirectional,
            arrow_end: true,
            rank: i as u32,
            change: None,
        });
    }
    let bottom = y + 8.0;
    let guides = center
        .iter()
        .map(|&x| GuideLayout {
            points: vec![Point::new(x, head_h), Point::new(x, bottom)],
            dashed: true,
        })
        .collect();

    DiagramLayout {
        kind: DiagramKind::Sequence,
        title: spec.title.clone(),
        caption: spec.caption.clone(),
        width: 0.0,
        height: 0.0,
        nodes,
        edges,
        groups: Vec::new(),
        guides,
        steps: Vec::new(),
        has_authored_steps: false,
        is_compare: false,
    }
}
