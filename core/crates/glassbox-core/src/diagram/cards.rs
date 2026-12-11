//! Topic overview: a header bar, a bracket connector and a grid of icon cards.

use super::spec::Spec;
use super::text::{
    DETAIL_CHAR, DETAIL_LINE, HEADER_CHAR, HEADER_LINE, LABEL_CHAR, LABEL_LINE, block,
};
use super::{DiagramKind, DiagramLayout, GuideLayout, NodeLayout, NodeShape, Point};

const GAP: f64 = 14.0;
const CARD_TEXT: f64 = 240.0;

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    let root = spec.root.unwrap_or(0);
    let children: Vec<usize> = (0..spec.nodes.len()).filter(|&i| i != root).collect();

    let header = &spec.nodes[root];
    let (header_w, header_lines) = block(&header.label, HEADER_CHAR, 560.0);
    let (header_detail_w, header_detail_lines) = header
        .detail
        .as_deref()
        .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, 560.0));
    let mut header_h = 36.0 + header_lines as f64 * HEADER_LINE;
    if header_detail_lines > 0 {
        header_h += 4.0 + header_detail_lines as f64 * DETAIL_LINE;
    }

    let columns = match children.len() {
        0 => 1,
        n @ 1..=3 => n,
        4 => 2,
        _ => 3,
    };
    let mut card_w: f64 = 180.0;
    let mut card_h: f64 = 0.0;
    for &i in &children {
        let node = &spec.nodes[i];
        let (label_w, label_lines) = block(&node.label, LABEL_CHAR, CARD_TEXT);
        let (detail_w, detail_lines) = node
            .detail
            .as_deref()
            .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, CARD_TEXT));
        let mut h = 40.0 + label_lines as f64 * LABEL_LINE;
        if detail_lines > 0 {
            h += 6.0 + detail_lines as f64 * DETAIL_LINE;
        }
        if node.icon.is_some() {
            h += 34.0;
        }
        card_w = card_w.max(label_w.max(detail_w) + 40.0);
        card_h = card_h.max(h);
    }
    let grid_w = |w: f64| columns as f64 * w + (columns as f64 - 1.0) * GAP;
    let total_w = grid_w(card_w)
        .max(header_w.max(header_detail_w) + 64.0)
        .max(360.0);
    card_w = (total_w - (columns as f64 - 1.0) * GAP) / columns as f64;

    let mut nodes = vec![NodeLayout {
        id: header.id.clone(),
        label: header.label.clone(),
        detail: header.detail.clone(),
        icon: header.icon.clone(),
        color: header.color.clone(),
        shape: NodeShape::Header,
        code: header.code.clone(),
        x: 0.0,
        y: 0.0,
        width: total_w,
        height: header_h,
        rank: 0,
        change: None,
    }];
    let mut guides = Vec::new();
    if children.is_empty() {
        return finish(spec, nodes, guides);
    }

    let bracket_y = header_h + 16.0;
    let cards_top = header_h + 32.0;
    let rows = children.len().div_ceil(columns);
    for (k, &i) in children.iter().enumerate() {
        let (row, col) = (k / columns, k % columns);
        let in_row = if row == rows - 1 {
            children.len() - row * columns
        } else {
            columns
        };
        let indent = (columns - in_row) as f64 * (card_w + GAP) / 2.0;
        let node = &spec.nodes[i];
        nodes.push(NodeLayout {
            id: node.id.clone(),
            label: node.label.clone(),
            detail: node.detail.clone(),
            icon: node.icon.clone(),
            color: node.color.clone(),
            shape: NodeShape::Card,
            code: node.code.clone(),
            x: indent + col as f64 * (card_w + GAP),
            y: cards_top + row as f64 * (card_h + GAP),
            width: card_w,
            height: card_h,
            rank: 1 + k as u32,
            change: None,
        });
    }

    // The bracket: a stem from the header, a bar, and a drop to each card of the first row.
    let centers: Vec<f64> = nodes[1..]
        .iter()
        .take(columns)
        .map(|n| n.x + n.width / 2.0)
        .collect();
    let mid = total_w / 2.0;
    guides.push(GuideLayout {
        points: vec![Point::new(mid, header_h), Point::new(mid, bracket_y)],
        dashed: false,
    });
    if centers.len() > 1 {
        guides.push(GuideLayout {
            points: vec![
                Point::new(centers[0], bracket_y),
                Point::new(*centers.last().unwrap(), bracket_y),
            ],
            dashed: false,
        });
    }
    for x in centers {
        guides.push(GuideLayout {
            points: vec![Point::new(x, bracket_y), Point::new(x, cards_top)],
            dashed: false,
        });
    }
    finish(spec, nodes, guides)
}

fn finish(spec: &Spec, nodes: Vec<NodeLayout>, guides: Vec<GuideLayout>) -> DiagramLayout {
    DiagramLayout {
        kind: DiagramKind::Cards,
        title: spec.title.clone(),
        caption: spec.caption.clone(),
        width: 0.0,
        height: 0.0,
        nodes,
        edges: Vec::new(),
        groups: Vec::new(),
        guides,
        steps: Vec::new(),
        has_authored_steps: false,
        is_compare: false,
    }
}
