//! Layered ("Sugiyama-lite") layout for flow diagrams, with orthogonal edge routing.
//!
//! 1. Break cycles with a DFS (back edges are remembered, not dropped).
//! 2. Assign ranks by longest path; sources move down next to their first successor.
//! 3. Order each rank by barycenter sweeps to reduce crossings.
//! 4. Place nodes so edges run straight where possible, without overlaps.
//! 5. Route edges: forward edges drop straight or with one jog; back edges and blocked long
//!    edges run in side lanes around the graph, which draws loops the way people sketch them.
//!
//! Layout runs in an abstract top-to-bottom space and is transposed for left-to-right diagrams.

use super::spec::{Direction, NodeSpec, Spec};
use super::text::{DETAIL_CHAR, DETAIL_LINE, LABEL_CHAR, LABEL_LINE, block, edge_label_size};
use super::{
    DiagramKind, DiagramLayout, EdgeLayout, GroupLayout, LabelAlign, NodeLayout, NodeShape, Point,
};

const RANK_GAP: f64 = 56.0;
const NODE_GAP: f64 = 40.0;
const LANE_OFFSET: f64 = 28.0;
const LANE_SPACING: f64 = 18.0;
const GROUP_PAD: f64 = 14.0;
const GROUP_LABEL: f64 = 20.0;

/// Natural (real-space) size of a node.
pub(crate) fn node_size(node: &NodeSpec) -> (f64, f64) {
    if node.shape == NodeShape::Diamond {
        let (w, lines) = block(&node.label, LABEL_CHAR, 150.0);
        let text_h = lines as f64 * LABEL_LINE;
        return ((w * 1.9 + 40.0).max(150.0), (text_h * 2.0 + 34.0).max(84.0));
    }
    let max_text = 220.0;
    let (label_w, label_lines) = block(&node.label, LABEL_CHAR, max_text);
    let (detail_w, detail_lines) = node
        .detail
        .as_deref()
        .map_or((0.0, 0), |d| block(d, DETAIL_CHAR, max_text));
    let text_w = label_w.max(detail_w);
    let mut h = 26.0 + label_lines as f64 * LABEL_LINE;
    if detail_lines > 0 {
        h += 4.0 + detail_lines as f64 * DETAIL_LINE;
    }
    if node.icon.is_some() {
        h += 30.0;
    }
    let w = (text_w + 36.0).clamp(112.0, 268.0);
    let h = h.max(46.0);
    match node.shape {
        NodeShape::Pill => (w + 18.0, h.max(42.0)),
        NodeShape::Circle => {
            let d = ((text_w + 14.0) / 0.74).max(h + 22.0).max(88.0);
            (d, d)
        }
        NodeShape::Database => (w, h + 16.0),
        _ => (w, h),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn sign(self) -> f64 {
        match self {
            Side::Left => -1.0,
            Side::Right => 1.0,
        }
    }
}

struct Lane {
    side: Side,
    x: f64,
    lo: usize,
    hi: usize,
    /// How far the lane's label reaches outward.
    extent: f64,
}

/// A node in abstract space: `x` is the cross axis, `y` the rank axis.
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn cx(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(&self) -> f64 {
        self.y + self.h / 2.0
    }
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
}

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    let n = spec.nodes.len();
    let transposed = spec.direction == Direction::Right;
    let real_sizes: Vec<(f64, f64)> = spec.nodes.iter().map(node_size).collect();
    let sizes: Vec<(f64, f64)> = real_sizes
        .iter()
        .map(|&(w, h)| if transposed { (h, w) } else { (w, h) })
        .collect();

    // 1. Cycle breaking.
    let mut out: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (i, e) in spec.edges.iter().enumerate() {
        if e.from != e.to {
            out[e.from].push((i, e.to));
        }
    }
    let mut reversed = vec![false; spec.edges.len()];
    let mut state = vec![0u8; n];
    for v in 0..n {
        if state[v] == 0 {
            dfs(v, &out, &mut state, &mut reversed);
        }
    }
    let dag: Vec<(usize, usize)> = spec
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.from != e.to)
        .map(|(i, e)| {
            if reversed[i] {
                (e.to, e.from)
            } else {
                (e.from, e.to)
            }
        })
        .collect();

    // 2. Ranks by longest path, then pull sources down next to their successors.
    let mut rank = vec![0usize; n];
    let mut indegree = vec![0usize; n];
    for &(_, b) in &dag {
        indegree[b] += 1;
    }
    let mut queue: Vec<usize> = (0..n).filter(|&v| indegree[v] == 0).collect();
    let mut head = 0;
    while head < queue.len() {
        let v = queue[head];
        head += 1;
        for &(a, b) in &dag {
            if a == v {
                rank[b] = rank[b].max(rank[v] + 1);
                indegree[b] -= 1;
                if indegree[b] == 0 {
                    queue.push(b);
                }
            }
        }
    }
    for v in 0..n {
        let has_preds = dag.iter().any(|&(_, b)| b == v);
        let first_succ = dag
            .iter()
            .filter(|&&(a, _)| a == v)
            .map(|&(_, b)| rank[b])
            .min();
        if let (false, Some(succ)) = (has_preds, first_succ) {
            rank[v] = succ.saturating_sub(1).max(rank[v]);
        }
    }
    let rank_count = rank.iter().max().map_or(0, |r| r + 1);
    let mut ranks: Vec<Vec<usize>> = vec![Vec::new(); rank_count];
    for v in 0..n {
        ranks[rank[v]].push(v);
    }

    // 3. Ordering by barycenter sweeps.
    let neighbors = |v: usize, r: usize| -> Vec<usize> {
        dag.iter()
            .filter_map(|&(a, b)| {
                if a == v && rank[b] == r {
                    Some(b)
                } else if b == v && rank[a] == r {
                    Some(a)
                } else {
                    None
                }
            })
            .collect()
    };
    let mut pos = vec![0.0f64; n];
    let index_positions = |ranks: &Vec<Vec<usize>>, pos: &mut Vec<f64>| {
        for rank in ranks {
            for (i, &v) in rank.iter().enumerate() {
                pos[v] = i as f64;
            }
        }
    };
    index_positions(&ranks, &mut pos);
    for _ in 0..4 {
        for (r, from_rank) in sweeps(rank_count) {
            let reference = |v: usize, adjacent: usize| -> f64 {
                let ns = neighbors(v, adjacent);
                if ns.is_empty() {
                    pos[v]
                } else {
                    ns.iter().map(|&u| pos[u]).sum::<f64>() / ns.len() as f64
                }
            };
            let mut keyed: Vec<(f64, f64, usize)> = ranks[r]
                .iter()
                .map(|&v| (reference(v, from_rank), pos[v], v))
                .collect();
            keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            ranks[r] = keyed.into_iter().map(|(_, _, v)| v).collect();
            index_positions(&ranks, &mut pos);
        }
    }

    // 4. Coordinates. Gaps between ranks grow to fit edge labels.
    let mut gaps = vec![RANK_GAP; rank_count.saturating_sub(1)];
    for e in &spec.edges {
        let (a, b) = (rank[e.from].min(rank[e.to]), rank[e.from].max(rank[e.to]));
        if let (Some(label), true) = (&e.label, b == a + 1) {
            let (w, h) = edge_label_size(label);
            let need = if transposed { w + 30.0 } else { h + 44.0 };
            gaps[a] = gaps[a].max(need);
        }
    }
    let band_h: Vec<f64> = ranks
        .iter()
        .map(|r| r.iter().map(|&v| sizes[v].1).fold(0.0, f64::max))
        .collect();
    let mut band_top = vec![0.0; rank_count];
    for r in 1..rank_count {
        band_top[r] = band_top[r - 1] + band_h[r - 1] + gaps[r - 1];
    }

    let mut cx = vec![0.0f64; n];
    for rank_nodes in &ranks {
        let total: f64 = rank_nodes.iter().map(|&v| sizes[v].0).sum::<f64>()
            + NODE_GAP * rank_nodes.len().saturating_sub(1) as f64;
        let mut x = -total / 2.0;
        for &v in rank_nodes {
            cx[v] = x + sizes[v].0 / 2.0;
            x += sizes[v].0 + NODE_GAP;
        }
    }
    for _ in 0..8 {
        for (r, reference_rank) in sweeps(rank_count) {
            let desired: Vec<f64> = ranks[r]
                .iter()
                .map(|&v| {
                    let mut ns = neighbors(v, reference_rank);
                    if ns.is_empty() {
                        // Fall back to the other side, so chains stay straight both ways.
                        let other = if reference_rank < r {
                            r + 1
                        } else {
                            r.wrapping_sub(1)
                        };
                        if other < rank_count {
                            ns = neighbors(v, other);
                        }
                    }
                    if ns.is_empty() {
                        cx[v]
                    } else {
                        ns.iter().map(|&u| cx[u]).sum::<f64>() / ns.len() as f64
                    }
                })
                .collect();
            let widths: Vec<f64> = ranks[r].iter().map(|&v| sizes[v].0).collect();
            for (&v, x) in ranks[r].iter().zip(place_row(&desired, &widths)) {
                cx[v] = x;
            }
        }
    }

    let mut rects: Vec<Rect> = (0..n)
        .map(|v| {
            let (w, h) = sizes[v];
            Rect {
                x: cx[v] - w / 2.0,
                y: band_top[rank[v]] + (band_h[rank[v]] - h) / 2.0,
                w,
                h,
            }
        })
        .collect();
    // Keep coordinates positive-ish for readability; normalize() shifts again anyway.
    let min_x = rects.iter().map(|r| r.x).fold(f64::INFINITY, f64::min);
    for r in &mut rects {
        r.x -= min_x;
    }

    // 5. Routing.
    let routed = route(spec, &rects, &rank, &ranks, &band_top, &band_h, &gaps);

    // Back to real space.
    let to_real = |p: Point| if transposed { Point::new(p.y, p.x) } else { p };
    let nodes: Vec<NodeLayout> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(v, node)| {
            let r = rects[v];
            let origin = to_real(Point::new(r.x, r.y));
            NodeLayout {
                id: node.id.clone(),
                label: node.label.clone(),
                detail: node.detail.clone(),
                icon: node.icon.clone(),
                color: node.color.clone(),
                shape: node.shape,
                code: node.code.clone(),
                x: origin.x,
                y: origin.y,
                width: real_sizes[v].0,
                height: real_sizes[v].1,
                rank: rank[v] as u32,
                change: None,
            }
        })
        .collect();

    let edges: Vec<EdgeLayout> = spec
        .edges
        .iter()
        .zip(routed)
        .enumerate()
        .map(|(i, (e, route))| {
            let points: Vec<Point> = route.points.into_iter().map(to_real).collect();
            let (label_at, label_align) = match &e.label {
                Some(_) => place_label(&points, route.lane),
                None => (None, LabelAlign::Center),
            };
            EdgeLayout {
                id: format!("e{i}"),
                from: spec.nodes[e.from].id.clone(),
                to: spec.nodes[e.to].id.clone(),
                label: e.label.clone(),
                color: e.color.clone(),
                dashed: e.dashed,
                points,
                label_at,
                label_align,
                arrow_start: e.bidirectional,
                arrow_end: true,
                rank: rank[e.from].max(rank[e.to]) as u32,
                change: None,
            }
        })
        .collect();

    let groups = spec
        .groups
        .iter()
        .map(|g| {
            let members = g.members.iter().map(|&m| &nodes[m]);
            let x0 = members.clone().map(|n| n.x).fold(f64::INFINITY, f64::min);
            let y0 = members.clone().map(|n| n.y).fold(f64::INFINITY, f64::min);
            let x1 = members
                .clone()
                .map(|n| n.right())
                .fold(f64::NEG_INFINITY, f64::max);
            let y1 = members
                .map(|n| n.bottom())
                .fold(f64::NEG_INFINITY, f64::max);
            let top = if g.label.is_some() { GROUP_LABEL } else { 0.0 };
            GroupLayout {
                label: g.label.clone(),
                color: g.color.clone(),
                x: x0 - GROUP_PAD,
                y: y0 - GROUP_PAD - top,
                width: x1 - x0 + 2.0 * GROUP_PAD,
                height: y1 - y0 + 2.0 * GROUP_PAD + top,
            }
        })
        .collect();

    DiagramLayout {
        kind: DiagramKind::Flow,
        title: spec.title.clone(),
        caption: spec.caption.clone(),
        width: 0.0,
        height: 0.0,
        nodes,
        edges,
        groups,
        guides: Vec::new(),
        steps: Vec::new(),
        has_authored_steps: false,
        is_compare: false,
    }
}

/// A down sweep (each rank against the one above) then an up sweep (against the one below), as
/// `(rank, reference rank)` pairs.
fn sweeps(rank_count: usize) -> Vec<(usize, usize)> {
    let down = (1..rank_count).map(|r| (r, r - 1));
    let up = (0..rank_count.saturating_sub(1)).rev().map(|r| (r, r + 1));
    down.chain(up).collect()
}

fn dfs(v: usize, out: &[Vec<(usize, usize)>], state: &mut [u8], reversed: &mut [bool]) {
    state[v] = 1;
    for &(edge, w) in &out[v] {
        match state[w] {
            0 => dfs(w, out, state, reversed),
            1 => reversed[edge] = true,
            _ => {}
        }
    }
    state[v] = 2;
}

/// Centers for a row of nodes as close to `desired` as possible, in order, without overlap.
fn place_row(desired: &[f64], widths: &[f64]) -> Vec<f64> {
    let count = desired.len();
    if count == 0 {
        return Vec::new();
    }
    let min_dist = |i: usize| (widths[i - 1] + widths[i]) / 2.0 + NODE_GAP;
    let mut left = desired.to_vec();
    for i in 1..count {
        left[i] = left[i].max(left[i - 1] + min_dist(i));
    }
    let mut right = desired.to_vec();
    for i in (0..count - 1).rev() {
        right[i] = right[i].min(right[i + 1] - min_dist(i + 1));
    }
    let mut placed: Vec<f64> = left
        .iter()
        .zip(&right)
        .map(|(a, b)| (a + b) / 2.0)
        .collect();
    for i in 1..count {
        placed[i] = placed[i].max(placed[i - 1] + min_dist(i));
    }
    placed
}

struct Route {
    points: Vec<Point>,
    /// For lane-routed edges, which side the lane is on (the label goes outside it).
    lane: Option<f64>,
}

#[allow(clippy::too_many_arguments)]
fn route(
    spec: &Spec,
    rects: &[Rect],
    rank: &[usize],
    ranks: &[Vec<usize>],
    band_top: &[f64],
    band_h: &[f64],
    gaps: &[f64],
) -> Vec<Route> {
    let n = rects.len();
    let gap_mid = |r: usize| band_top[r] + band_h[r] + gaps[r] / 2.0;

    // Which edges can drop straight down (adjacent ranks, or long edges with a clear path).
    let clear_below = |from: usize, x: f64, to_rank: usize| -> bool {
        ((rank[from] + 1)..to_rank).all(|r| {
            ranks[r]
                .iter()
                .all(|&v| x < rects[v].x - 10.0 || x > rects[v].right() + 10.0)
        })
    };

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        SelfLoop,
        SameRank,
        Down,
        Lane,
    }
    let mut kinds: Vec<Kind> = spec
        .edges
        .iter()
        .map(|e| {
            if e.from == e.to {
                Kind::SelfLoop
            } else if rank[e.to] == rank[e.from] {
                Kind::SameRank
            } else if rank[e.to] > rank[e.from] {
                Kind::Down
            } else {
                Kind::Lane
            }
        })
        .collect();

    // Bottom exits, sorted by target position; diamonds use their side vertices for extra exits.
    let mut exit_x: Vec<Option<f64>> = vec![None; spec.edges.len()];
    let mut diamond_side: Vec<Option<Side>> = vec![None; spec.edges.len()];
    for v in 0..n {
        let mut outs: Vec<usize> = (0..spec.edges.len())
            .filter(|&i| spec.edges[i].from == v && kinds[i] == Kind::Down)
            .collect();
        outs.sort_by(|&a, &b| {
            rects[spec.edges[a].to]
                .cx()
                .total_cmp(&rects[spec.edges[b].to].cx())
        });
        let r = rects[v];
        if spec.nodes[v].shape == NodeShape::Diamond && outs.len() > 1 {
            // The edge whose target is most nearly below exits the bottom vertex.
            let main = *outs
                .iter()
                .min_by(|&&a, &&b| {
                    (rects[spec.edges[a].to].cx() - r.cx())
                        .abs()
                        .total_cmp(&(rects[spec.edges[b].to].cx() - r.cx()).abs())
                })
                .unwrap();
            for &i in &outs {
                if i == main {
                    exit_x[i] = Some(r.cx());
                } else {
                    let side = if rects[spec.edges[i].to].cx() < r.cx() {
                        Side::Left
                    } else {
                        Side::Right
                    };
                    diamond_side[i] = Some(side);
                }
            }
            continue;
        }
        let m = outs.len();
        let spread = (r.w * 0.6 / m.max(1) as f64).min(26.0);
        for (k, &i) in outs.iter().enumerate() {
            let offset = if spec.nodes[v].shape == NodeShape::Diamond {
                0.0
            } else {
                (k as f64 - (m as f64 - 1.0) / 2.0) * spread
            };
            exit_x[i] = Some(r.cx() + offset);
        }
    }
    // Long edges whose straight drop would cross a node go around instead.
    for i in 0..spec.edges.len() {
        let e = &spec.edges[i];
        if kinds[i] == Kind::Down && rank[e.to] > rank[e.from] + 1 {
            let x = exit_x[i].unwrap_or(rects[e.from].cx());
            if diamond_side[i].is_some() || !clear_below(e.from, x, rank[e.to]) {
                kinds[i] = Kind::Lane;
                diamond_side[i] = None;
            }
        }
    }
    // Top entries.
    let mut entry_x: Vec<Option<f64>> = vec![None; spec.edges.len()];
    for v in 0..n {
        let mut ins: Vec<usize> = (0..spec.edges.len())
            .filter(|&i| spec.edges[i].to == v && kinds[i] == Kind::Down)
            .collect();
        ins.sort_by(|&a, &b| {
            let xa = exit_x[a].unwrap_or(rects[spec.edges[a].from].cx());
            let xb = exit_x[b].unwrap_or(rects[spec.edges[b].from].cx());
            xa.total_cmp(&xb)
        });
        let r = rects[v];
        let m = ins.len();
        if m == 1 {
            let i = ins[0];
            let sx = exit_x[i].unwrap_or(r.cx());
            let straight = diamond_side[i].is_none()
                && spec.nodes[v].shape != NodeShape::Diamond
                && sx >= r.x + 14.0
                && sx <= r.right() - 14.0;
            entry_x[i] = Some(if straight { sx } else { r.cx() });
            continue;
        }
        let spread = (r.w * 0.6 / m.max(1) as f64).min(26.0);
        for (k, &i) in ins.iter().enumerate() {
            let offset = if spec.nodes[v].shape == NodeShape::Diamond {
                0.0
            } else {
                (k as f64 - (m as f64 - 1.0) / 2.0) * spread
            };
            entry_x[i] = Some(r.cx() + offset);
        }
    }

    // Jogs sharing a gap are spread apart vertically.
    let mut jogs_in_gap = vec![0usize; gaps.len()];
    let mut lanes: Vec<Lane> = Vec::new();
    let mut side_uses: Vec<[usize; 2]> = vec![[0, 0]; n];
    let mut next_side = Side::Right;
    let side_offset = |k: usize| -> f64 {
        let step = k.div_ceil(2) as f64 * 12.0;
        if k % 2 == 1 { -step } else { step }
    };

    let mut routes = Vec::with_capacity(spec.edges.len());
    for (i, e) in spec.edges.iter().enumerate() {
        let (s, t) = (rects[e.from], rects[e.to]);
        let route = match kinds[i] {
            Kind::SelfLoop => {
                let x = s.right();
                Route {
                    points: vec![
                        Point::new(x, s.cy() - 9.0),
                        Point::new(x + 24.0, s.cy() - 9.0),
                        Point::new(x + 24.0, s.cy() + 9.0),
                        Point::new(x, s.cy() + 9.0),
                    ],
                    lane: Some(1.0),
                }
            }
            Kind::SameRank => {
                let (sx, tx) = if t.cx() > s.cx() {
                    (s.right(), t.x)
                } else {
                    (s.x, t.right())
                };
                Route {
                    points: vec![Point::new(sx, s.cy()), Point::new(tx, t.cy())],
                    lane: None,
                }
            }
            Kind::Down => {
                let target_top = t.y;
                let tx = entry_x[i].unwrap_or(t.cx());
                let last_gap = rank[e.to] - 1;
                if let Some(side) = diamond_side[i] {
                    let vx = if side == Side::Left { s.x } else { s.right() };
                    Route {
                        points: vec![
                            Point::new(vx, s.cy()),
                            Point::new(tx, s.cy()),
                            Point::new(tx, target_top),
                        ],
                        lane: None,
                    }
                } else {
                    let sx = exit_x[i].unwrap_or(s.cx());
                    let start = Point::new(sx, s.bottom());
                    let end = Point::new(tx, target_top);
                    if (sx - tx).abs() < 0.5 {
                        Route {
                            points: vec![start, end],
                            lane: None,
                        }
                    } else {
                        let k = jogs_in_gap[last_gap];
                        jogs_in_gap[last_gap] += 1;
                        let y = gap_mid(last_gap) + side_offset(k) * 0.6;
                        Route {
                            points: vec![start, Point::new(sx, y), Point::new(tx, y), end],
                            lane: None,
                        }
                    }
                }
            }
            Kind::Lane => {
                let side = diamond_side[i].unwrap_or(next_side);
                next_side = if side == Side::Right {
                    Side::Left
                } else {
                    Side::Right
                };
                let (lo, hi) = (rank[e.from].min(rank[e.to]), rank[e.from].max(rank[e.to]));
                let span_nodes = (lo..=hi).flat_map(|r| ranks[r].iter().copied());
                let base = match side {
                    Side::Right => span_nodes
                        .map(|v| rects[v].right())
                        .fold(f64::MIN, f64::max),
                    Side::Left => span_nodes.map(|v| rects[v].x).fold(f64::MAX, f64::min),
                };
                let mut x = base + side.sign() * LANE_OFFSET;
                for lane in lanes
                    .iter()
                    .filter(|l| l.side == side && l.lo <= hi && lo <= l.hi)
                {
                    let beyond = lane.x + side.sign() * (LANE_SPACING + lane.extent);
                    x = if side == Side::Right {
                        x.max(beyond)
                    } else {
                        x.min(beyond)
                    };
                }
                let extent = e.label.as_deref().map_or(0.0, |l| {
                    let (w, h) = edge_label_size(l);
                    if spec.direction == Direction::Right {
                        h + 6.0
                    } else {
                        w + 10.0
                    }
                });
                lanes.push(Lane {
                    side,
                    x,
                    lo,
                    hi,
                    extent,
                });
                let side_index = usize::from(side == Side::Right);
                let exit = {
                    let k = side_uses[e.from][side_index];
                    side_uses[e.from][side_index] += 1;
                    let edge_x = if side == Side::Right { s.right() } else { s.x };
                    let dy = if spec.nodes[e.from].shape == NodeShape::Diamond {
                        0.0
                    } else {
                        side_offset(k).clamp(-s.h / 2.0 + 8.0, s.h / 2.0 - 8.0)
                    };
                    Point::new(edge_x, s.cy() + dy)
                };
                let entry = {
                    let k = side_uses[e.to][side_index];
                    side_uses[e.to][side_index] += 1;
                    let edge_x = if side == Side::Right { t.right() } else { t.x };
                    let dy = side_offset(k).clamp(-t.h / 2.0 + 8.0, t.h / 2.0 - 8.0);
                    Point::new(edge_x, t.cy() + dy)
                };
                Route {
                    points: vec![exit, Point::new(x, exit.y), Point::new(x, entry.y), entry],
                    lane: Some(side.sign()),
                }
            }
        };
        routes.push(route);
    }
    routes
}

/// Where an edge label goes: beside the edge's main vertical run, or above its horizontal run.
/// Lane labels sit outside the lane.
fn place_label(points: &[Point], lane: Option<f64>) -> (Option<Point>, LabelAlign) {
    if points.len() < 2 {
        return (None, LabelAlign::Center);
    }
    let segment = if lane.is_some() && points.len() == 4 {
        1
    } else {
        (0..points.len() - 1)
            .max_by(|&a, &b| {
                seg_len(points[a], points[a + 1]).total_cmp(&seg_len(points[b], points[b + 1]))
            })
            .unwrap_or(0)
    };
    let (a, b) = (points[segment], points[segment + 1]);
    let mid = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let vertical = (a.x - b.x).abs() < (a.y - b.y).abs();
    if vertical {
        let sign = lane.unwrap_or(1.0);
        let align = if sign > 0.0 {
            LabelAlign::Leading
        } else {
            LabelAlign::Trailing
        };
        (Some(Point::new(mid.x + sign * 8.0, mid.y)), align)
    } else {
        let sign = lane.unwrap_or(-1.0);
        (
            Some(Point::new(mid.x, mid.y + sign * 11.0)),
            LabelAlign::Center,
        )
    }
}

fn seg_len(a: Point, b: Point) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}
