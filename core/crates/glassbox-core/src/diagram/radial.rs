//! Mind maps: a central topic with branches radiating around it, each subtree in its own wedge
//! and colour, drawn with soft curves. Links that aren't part of the tree (cross references) are
//! drawn dashed.

use std::collections::VecDeque;
use std::f64::consts::PI;

use super::spec::Spec;
use super::text::{
    DETAIL_CHAR, DETAIL_LINE, HEADER_CHAR, HEADER_LINE, LABEL_CHAR, LABEL_LINE, block,
};
use super::{
    DiagramKind, DiagramLayout, DiagramStep, EdgeLayout, LabelAlign, NodeLayout, NodeShape, Point,
};

const PALETTE: [&str; 8] = [
    "blue", "green", "orange", "purple", "teal", "pink", "yellow", "red",
];
const TEXT_MAX: f64 = 170.0;
const RING_GAP: f64 = 56.0;

/// A spanning tree under construction; `order` lists nodes as they're reached.
struct Tree {
    parent: Vec<Option<usize>>,
    depth: Vec<usize>,
    order: Vec<usize>,
    children: Vec<Vec<usize>>,
}

impl Tree {
    /// Breadth-first from `seeds` (already in the tree) along `adjacent`.
    fn grow(&mut self, adjacent: &[Vec<usize>], seeds: &[usize]) {
        let mut queue: VecDeque<usize> = seeds.iter().copied().collect();
        while let Some(v) = queue.pop_front() {
            for &w in &adjacent[v] {
                if self.depth[w] == usize::MAX {
                    self.depth[w] = self.depth[v] + 1;
                    self.parent[w] = Some(v);
                    self.children[v].push(w);
                    self.order.push(w);
                    queue.push_back(w);
                }
            }
        }
    }
}

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    let n = spec.nodes.len();
    let mut adjacent: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &spec.edges {
        if e.from != e.to {
            adjacent[e.from].push(e.to);
            adjacent[e.to].push(e.from);
        }
    }
    // The topic: the first node, unless it is unconnected and another node holds the edges.
    let root = if adjacent[0].is_empty() && !spec.edges.is_empty() {
        (0..n).max_by_key(|&v| adjacent[v].len()).unwrap_or(0)
    } else {
        0
    };

    // Breadth-first tree. Edges are followed in their direction first, so a cross-link
    // pointing back at a branch doesn't steal its children; then against it; anything still
    // unreachable hangs off the topic.
    let mut forward: Vec<Vec<usize>> = vec![Vec::new(); n];
    for e in &spec.edges {
        if e.from != e.to {
            forward[e.from].push(e.to);
        }
    }
    let mut tree = Tree {
        parent: vec![None; n],
        depth: vec![usize::MAX; n],
        order: Vec::with_capacity(n),
        children: vec![Vec::new(); n],
    };
    tree.depth[root] = 0;
    tree.order.push(root);
    let mut seeds = vec![root];
    loop {
        tree.grow(&forward, &seeds);
        let visited = tree.order.clone();
        tree.grow(&adjacent, &visited);
        let Some(v) = (0..n).find(|&v| tree.depth[v] == usize::MAX) else {
            break;
        };
        tree.depth[v] = 1;
        tree.parent[v] = Some(root);
        tree.children[root].push(v);
        tree.order.push(v);
        seeds = vec![v];
    }
    let Tree {
        parent,
        depth,
        order,
        children,
    } = tree;

    // Sizes.
    let sizes: Vec<(f64, f64)> = (0..n)
        .map(|v| {
            let node = &spec.nodes[v];
            if v == root {
                let (w, lines) = block(&node.label, HEADER_CHAR, 200.0);
                let (dw, dlines) = node
                    .detail
                    .as_deref()
                    .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, 200.0));
                let mut h = 34.0 + lines as f64 * HEADER_LINE + dlines as f64 * DETAIL_LINE;
                if node.icon.is_some() {
                    h += 28.0;
                }
                return ((w.max(dw) + 56.0).max(150.0), h.max(84.0));
            }
            let (w, lines) = block(&node.label, LABEL_CHAR, TEXT_MAX);
            let (dw, dlines) = node
                .detail
                .as_deref()
                .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, TEXT_MAX));
            let mut h = 16.0 + lines as f64 * LABEL_LINE;
            if dlines > 0 {
                h += 2.0 + dlines as f64 * DETAIL_LINE;
            }
            let icon = if node.icon.is_some() { 22.0 } else { 0.0 };
            ((w.max(dw) + 34.0 + icon).max(84.0), h.max(34.0))
        })
        .collect();

    // Wedges: each subtree gets a share of the circle by its number of leaves; the first
    // branch points right.
    let mut leaves = vec![1usize; n];
    for &v in order.iter().rev() {
        if !children[v].is_empty() {
            leaves[v] = children[v].iter().map(|&c| leaves[c]).sum();
        }
    }
    let mut angle = vec![0.0; n];
    let total = leaves[root].max(1) as f64;
    let first_span = children[root]
        .first()
        .map_or(0.0, |&c| 2.0 * PI * leaves[c] as f64 / total);
    let mut wedge = vec![(0.0, 0.0); n];
    wedge[root] = (-first_span / 2.0, 2.0 * PI - first_span / 2.0);
    for &v in &order {
        let (a0, a1) = wedge[v];
        if v != root {
            angle[v] = (a0 + a1) / 2.0;
        }
        let mut cursor = a0;
        for &c in &children[v] {
            let span = (a1 - a0) * leaves[c] as f64 / leaves[v].max(1) as f64;
            wedge[c] = (cursor, cursor + span);
            cursor += span;
        }
    }

    // Rings: far enough out for the sizes, then pushed out until nothing overlaps.
    let max_depth = depth.iter().copied().max().unwrap_or(0);
    let half = |v: usize| (sizes[v].0 / 2.0, sizes[v].1 / 2.0);
    let mut radius = vec![0.0; max_depth + 1];
    for d in 1..=max_depth {
        let ring: Vec<usize> = (0..n).filter(|&v| depth[v] == d).collect();
        let reach = |vs: &[usize]| vs.iter().map(|&v| half(v).0).fold(0.0, f64::max);
        let inner: Vec<usize> = (0..n).filter(|&v| depth[v] == d - 1).collect();
        let around: f64 = ring
            .iter()
            .map(|&v| sizes[v].0 * 0.45 + sizes[v].1 * 0.55 + 18.0)
            .sum();
        radius[d] = (radius[d - 1] + reach(&inner) + reach(&ring) * 0.7 + RING_GAP)
            .max(around / (2.0 * PI));
    }
    let place = |radius: &[f64]| -> Vec<(f64, f64)> {
        (0..n)
            .map(|v| {
                let r = radius[depth[v]];
                (r * angle[v].cos(), r * angle[v].sin())
            })
            .collect()
    };
    let mut centers = place(&radius);
    for _ in 0..14 {
        let overlap = (0..n)
            .flat_map(|a| (a + 1..n).map(move |b| (a, b)))
            .find(|&(a, b)| {
                let (ha, hb) = (half(a), half(b));
                (centers[a].0 - centers[b].0).abs() < ha.0 + hb.0 + 10.0
                    && (centers[a].1 - centers[b].1).abs() < ha.1 + hb.1 + 8.0
            });
        let Some((a, b)) = overlap else { break };
        let from = depth[a].min(depth[b]).max(1);
        for r in radius.iter_mut().skip(from) {
            *r *= 1.14;
        }
        centers = place(&radius);
    }

    // Colours: one per branch, inherited down it.
    let mut colors: Vec<Option<String>> = spec.nodes.iter().map(|n| n.color.clone()).collect();
    for (k, &c) in children[root].iter().enumerate() {
        if colors[c].is_none() {
            colors[c] = Some(PALETTE[k % PALETTE.len()].to_owned());
        }
    }
    for &v in &order {
        if let Some(p) = parent[v]
            && colors[v].is_none()
            && p != root
        {
            colors[v] = colors[p].clone();
        }
    }

    let nodes: Vec<NodeLayout> = (0..n)
        .map(|v| {
            let shape = match depth[v] {
                0 => NodeShape::Topic,
                1 => NodeShape::Branch,
                _ => NodeShape::Pill,
            };
            let (hw, hh) = half(v);
            let mut node = NodeLayout::new(
                &spec.nodes[v],
                shape,
                (centers[v].0 - hw, centers[v].1 - hh, sizes[v].0, sizes[v].1),
            );
            node.color = colors[v].clone();
            node.rank = depth[v] as u32;
            node.parent = parent[v].map(|p| spec.nodes[p].id.clone());
            node
        })
        .collect();

    let mut tree_edge: Vec<Option<usize>> = vec![None; n];
    let mut edges: Vec<EdgeLayout> = spec
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let is_tree = parent[e.to] == Some(e.from) || parent[e.from] == Some(e.to);
            if is_tree {
                let child = if parent[e.to] == Some(e.from) {
                    e.to
                } else {
                    e.from
                };
                tree_edge[child].get_or_insert(i);
            }
            let child = if parent[e.from] == Some(e.to) {
                e.from
            } else {
                e.to
            };
            let points = connect(&nodes[e.from], &nodes[e.to]);
            EdgeLayout {
                id: format!("e{i}"),
                from: spec.nodes[e.from].id.clone(),
                to: spec.nodes[e.to].id.clone(),
                label: e.label.clone(),
                color: e.color.clone().or_else(|| colors[child].clone()),
                dashed: e.dashed || !is_tree,
                label_at: e.label.as_ref().map(|_| midpoint(points[0], points[1])),
                points,
                label_align: LabelAlign::Center,
                arrow_start: e.bidirectional,
                arrow_end: !is_tree,
                rank: depth[e.from].max(depth[e.to]) as u32,
                change: None,
                curved: true,
            }
        })
        .collect();
    // Branches for nodes that had no edge to their parent.
    for &v in &order {
        if let (Some(p), None) = (parent[v], tree_edge[v]) {
            tree_edge[v] = Some(edges.len());
            edges.push(EdgeLayout {
                id: format!("t{v}"),
                from: spec.nodes[p].id.clone(),
                to: spec.nodes[v].id.clone(),
                label: None,
                color: colors[v].clone(),
                dashed: false,
                points: connect(&nodes[p], &nodes[v]),
                label_at: None,
                label_align: LabelAlign::Center,
                arrow_start: false,
                arrow_end: false,
                rank: depth[v] as u32,
                change: None,
                curved: true,
            });
        }
    }

    // Walk outwards, branch by branch.
    let mut walk = Vec::new();
    let mut stack: Vec<usize> = children[root].iter().rev().copied().collect();
    while let Some(v) = stack.pop() {
        walk.push(v);
        stack.extend(children[v].iter().rev());
    }
    let steps = walk
        .into_iter()
        .take(40)
        .map(|v| {
            let node = &spec.nodes[v];
            let mut lit = vec![node.id.clone()];
            if let Some(p) = parent[v] {
                lit.insert(0, spec.nodes[p].id.clone());
            }
            DiagramStep {
                title: node.label.clone(),
                detail: node.detail.clone(),
                nodes: lit,
                edges: tree_edge[v]
                    .map(|e| vec![edges[e].id.clone()])
                    .unwrap_or_default(),
                code: node.code.clone(),
                payload: None,
                result: None,
                effect: None,
            }
        })
        .collect();

    DiagramLayout {
        nodes,
        edges,
        steps,
        ..DiagramLayout::empty(DiagramKind::Radial, spec)
    }
}

/// From the edge of one node to the edge of the other, along the line between their centres.
fn connect(a: &NodeLayout, b: &NodeLayout) -> Vec<Point> {
    let ca = Point::new(a.x + a.width / 2.0, a.y + a.height / 2.0);
    let cb = Point::new(b.x + b.width / 2.0, b.y + b.height / 2.0);
    vec![boundary(a, ca, cb), boundary(b, cb, ca)]
}

fn boundary(node: &NodeLayout, center: Point, toward: Point) -> Point {
    let (dx, dy) = (toward.x - center.x, toward.y - center.y);
    if dx.abs() < 1e-9 && dy.abs() < 1e-9 {
        return center;
    }
    let tx = if dx.abs() > 1e-9 {
        node.width / 2.0 / dx.abs()
    } else {
        f64::INFINITY
    };
    let ty = if dy.abs() > 1e-9 {
        node.height / 2.0 / dy.abs()
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty);
    Point::new(center.x + dx * t, center.y + dy * t)
}

fn midpoint(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}
