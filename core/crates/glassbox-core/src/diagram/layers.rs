//! Layers: full-width bands stacked top to bottom (a network stack, middleware, the tiers of an
//! architecture). Links between layers run in lanes down the right-hand side. A layer can name
//! the `header` it wraps around the data, which the app shows building up as a packet moves
//! down the stack (and coming off again on the way up).

use super::spec::Spec;
use super::text::{DETAIL_CHAR, DETAIL_LINE, LABEL_CHAR, LABEL_LINE, block, edge_label_size};
use super::{DiagramKind, DiagramLayout, EdgeLayout, LabelAlign, NodeLayout, NodeShape, Point};

const GAP: f64 = 10.0;
const TEXT_MAX: f64 = 380.0;
const LANE_START: f64 = 26.0;
const LANE_SPACING: f64 = 16.0;

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    let has_headers = spec.nodes.iter().any(|n| n.header.is_some());
    let mut width: f64 = if has_headers { 560.0 } else { 440.0 };
    let mut heights = Vec::with_capacity(spec.nodes.len());
    for node in &spec.nodes {
        let (label_w, label_lines) = block(&node.label, LABEL_CHAR, TEXT_MAX);
        let (detail_w, detail_lines) = node
            .detail
            .as_deref()
            .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, TEXT_MAX));
        let mut h = 24.0 + label_lines as f64 * LABEL_LINE;
        if detail_lines > 0 {
            h += 3.0 + detail_lines as f64 * DETAIL_LINE;
        }
        heights.push(h.max(58.0));
        // Icon column, text, and room for the header chip (or the packet) on the right.
        let header_room = if has_headers { 190.0 } else { 24.0 };
        width = width.max(56.0 + label_w.max(detail_w) + header_room);
    }
    let width = width.min(780.0);

    let mut nodes = Vec::with_capacity(spec.nodes.len());
    let mut y = 0.0;
    for (i, node) in spec.nodes.iter().enumerate() {
        let mut band = NodeLayout::new(node, NodeShape::Layer, (0.0, y, width, heights[i]));
        band.rank = i as u32;
        band.header = node.header.clone();
        y += heights[i] + GAP;
        nodes.push(band);
    }

    // Links: one lane each down the right side, from the middle of one band to another.
    let mut edges = Vec::with_capacity(spec.edges.len());
    let mut lane_x = width + LANE_START;
    for (i, e) in spec.edges.iter().enumerate() {
        let (a, b) = (&nodes[e.from], &nodes[e.to]);
        let ya = a.y + a.height / 2.0 + if e.from == e.to { -10.0 } else { 0.0 };
        let yb = b.y + b.height / 2.0 + if e.from == e.to { 10.0 } else { 0.0 };
        let points = vec![
            Point::new(width, ya),
            Point::new(lane_x, ya),
            Point::new(lane_x, yb),
            Point::new(width, yb),
        ];
        let label_at = e
            .label
            .as_ref()
            .map(|_| Point::new(lane_x + 8.0, (ya + yb) / 2.0));
        let label_room = e
            .label
            .as_deref()
            .map_or(0.0, |l| edge_label_size(l).0 + 8.0);
        edges.push(EdgeLayout {
            id: format!("e{i}"),
            from: a.id.clone(),
            to: b.id.clone(),
            label: e.label.clone(),
            color: e.color.clone(),
            dashed: e.dashed,
            points,
            label_at,
            label_align: LabelAlign::Leading,
            arrow_start: e.bidirectional,
            arrow_end: true,
            rank: e.from.max(e.to) as u32,
            change: None,
            curved: false,
        });
        // Labelled lanes leave room for their text; plain ones pack tightly.
        lane_x += LANE_SPACING + if label_room > 0.0 { 6.0 } else { 0.0 };
    }

    DiagramLayout {
        nodes,
        edges,
        ..DiagramLayout::empty(DiagramKind::Layers, spec)
    }
}
