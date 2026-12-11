//! Timelines: spans and instants on a shared time axis.
//!
//! - A request waterfall or trace: nodes with `start`/`end` (or `duration`), one row each.
//! - Lanes: nodes that share a `lane` share a row (threads, services, actors).
//! - A lifecycle: nodes with only a `duration` (or nothing) follow each other on one row.
//!
//! Nodes without a start begin where the previous one ended. A node with a start but no end or
//! duration is an instant (an event marker).

use super::spec::Spec;
use super::text::{DETAIL_CHAR, LABEL_CHAR};
use super::{
    DiagramKind, DiagramLayout, DiagramStep, EdgeLayout, GuideLayout, LabelAlign, LabelStyle,
    NodeLayout, NodeShape, Point, TextLabel, TimeAxis,
};

const ROW: f64 = 42.0;
const BAR: f64 = 28.0;
const AXIS: f64 = 26.0;
const EVENT: f64 = 16.0;
const GUTTER_GAP: f64 = 14.0;

pub(crate) fn layout(spec: &Spec) -> DiagramLayout {
    // Times.
    let mut cursor = 0.0_f64;
    let mut times = Vec::with_capacity(spec.nodes.len());
    for node in &spec.nodes {
        let explicit = node.start.is_some() || node.end.is_some() || node.duration.is_some();
        let start = node
            .start
            .or_else(|| node.end.zip(node.duration).map(|(end, d)| end - d))
            .unwrap_or(cursor);
        let end = match (node.end, node.duration) {
            (Some(end), _) => end.max(start),
            (None, Some(d)) => start + d.max(0.0),
            // A start alone is an instant; nothing at all is a phase of one unit.
            (None, None) if node.start.is_some() => start,
            (None, None) => start + if explicit { 0.0 } else { 1.0 },
        };
        cursor = cursor.max(end);
        times.push((start, end));
    }
    let t0 = times.iter().map(|t| t.0).fold(f64::INFINITY, f64::min);
    let mut t1 = times.iter().map(|t| t.1).fold(f64::NEG_INFINITY, f64::max);
    if t1 - t0 <= f64::EPSILON {
        t1 = t0 + 1.0;
    }

    // Rows: named lanes, else one row per node, except a pure sequence of phases (one row).
    let phases_only = spec
        .nodes
        .iter()
        .all(|n| n.start.is_none() && n.end.is_none() && n.lane.is_none());
    let mut lanes: Vec<Option<String>> = Vec::new();
    let row_of: Vec<usize> = spec
        .nodes
        .iter()
        .map(|node| {
            let lane = if phases_only {
                None
            } else {
                Some(node.lane.clone().unwrap_or_else(|| node.label.clone()))
            };
            match lanes.iter().position(|l| *l == lane) {
                Some(row) => row,
                None => {
                    lanes.push(lane);
                    lanes.len() - 1
                }
            }
        })
        .collect();
    let gutter = lanes
        .iter()
        .flatten()
        .map(|l| l.chars().count() as f64 * DETAIL_CHAR + 8.0)
        .fold(0.0, f64::max)
        .min(210.0);
    let plot_x0 = if gutter > 0.0 {
        gutter + GUTTER_GAP
    } else {
        0.0
    };
    let plot_w = (spec.nodes.len() as f64 * 96.0).clamp(480.0, 860.0);
    let scale = plot_w / (t1 - t0);
    let x_at = |t: f64| plot_x0 + (t - t0) * scale;

    let mut nodes = Vec::with_capacity(spec.nodes.len());
    let mut labels = Vec::new();
    let one_row_per_node = lanes.len() == spec.nodes.len() && !phases_only;
    for (i, node) in spec.nodes.iter().enumerate() {
        let (start, end) = times[i];
        let row_y = AXIS + row_of[i] as f64 * ROW;
        let mid = row_y + ROW / 2.0;
        let x = x_at(start);
        let w = (end - start) * scale;
        let mut layout = if w < 10.0 {
            NodeLayout::new(
                node,
                NodeShape::Event,
                (x - EVENT / 2.0, mid - EVENT / 2.0, EVENT, EVENT),
            )
        } else {
            NodeLayout::new(node, NodeShape::Span, (x, mid - BAR / 2.0, w, BAR))
        };
        layout.start = Some(start);
        layout.end = Some(end);
        layout.rank = i as u32;
        // When the row already names the node, the bar shows its duration instead (the app
        // draws that); otherwise text that doesn't fit goes beside the bar.
        let label_w = node.label.chars().count() as f64 * LABEL_CHAR + 18.0;
        if one_row_per_node {
            layout.compact = true;
        } else if layout.shape == NodeShape::Event || label_w > w {
            layout.compact = true;
            labels.push(TextLabel {
                text: node.label.clone(),
                at: Point::new(layout.x + layout.width + 6.0, mid),
                align: LabelAlign::Leading,
                style: LabelStyle::Note,
            });
        }
        nodes.push(layout);
    }

    let rows_bottom = AXIS + lanes.len() as f64 * ROW;
    for (row, lane) in lanes.iter().enumerate() {
        if let Some(lane) = lane {
            labels.push(TextLabel {
                text: lane.clone(),
                at: Point::new(gutter, AXIS + row as f64 * ROW + ROW / 2.0),
                align: LabelAlign::Trailing,
                style: LabelStyle::Lane,
            });
        }
    }

    // Axis: a line, ticks at round values, and faint gridlines.
    let unit = spec.unit.clone();
    let mut guides = vec![GuideLayout {
        points: vec![
            Point::new(plot_x0, AXIS - 4.0),
            Point::new(plot_x0 + plot_w, AXIS - 4.0),
        ],
        dashed: false,
    }];
    let step = nice_step((t1 - t0) / 6.0);
    let mut t = (t0 / step).ceil() * step;
    while t <= t1 + step * 1e-6 {
        let x = x_at(t);
        labels.push(TextLabel {
            text: format_time(t, step, unit.as_deref()),
            at: Point::new(x, AXIS - 15.0),
            align: LabelAlign::Center,
            style: LabelStyle::Tick,
        });
        guides.push(GuideLayout {
            points: vec![Point::new(x, AXIS - 4.0), Point::new(x, rows_bottom)],
            dashed: true,
        });
        t += step;
    }

    // Dependencies: from the end of one to the start of the next.
    let edges = spec
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (a, b) = (&nodes[e.from], &nodes[e.to]);
            let (ax, ay) = (a.x + a.width, a.y + a.height / 2.0);
            let (bx, by) = (b.x, b.y + b.height / 2.0);
            let bend = if bx - ax > 16.0 {
                (ax + bx) / 2.0
            } else {
                ax + 8.0
            };
            let points = if (ay - by).abs() < 0.5 {
                vec![Point::new(ax, ay), Point::new(bx, by)]
            } else {
                vec![
                    Point::new(ax, ay),
                    Point::new(bend, ay),
                    Point::new(bend, by),
                    Point::new(bx, by),
                ]
            };
            EdgeLayout {
                id: format!("e{i}"),
                from: a.id.clone(),
                to: b.id.clone(),
                label: e.label.clone(),
                color: e.color.clone(),
                dashed: e.dashed,
                label_at: e
                    .label
                    .as_ref()
                    .map(|_| Point::new(bend + 6.0, (ay + by) / 2.0)),
                points,
                label_align: LabelAlign::Leading,
                arrow_start: false,
                arrow_end: true,
                rank: e.from.max(e.to) as u32,
                change: None,
                curved: false,
            }
        })
        .collect();

    // Walk through in time order.
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|&a, &b| times[a].0.total_cmp(&times[b].0).then(a.cmp(&b)));
    let steps = order
        .into_iter()
        .take(40)
        .map(|i| {
            let node = &spec.nodes[i];
            let (start, end) = times[i];
            let when = if end > start {
                format!(
                    "{} – {}",
                    format_time(start, step / 10.0, unit.as_deref()),
                    format_time(end, step / 10.0, unit.as_deref())
                )
            } else {
                format!("At {}", format_time(start, step / 10.0, unit.as_deref()))
            };
            DiagramStep {
                title: node.label.clone(),
                detail: Some(match &node.detail {
                    Some(detail) => format!("{when}. {detail}"),
                    None => when,
                }),
                nodes: vec![node.id.clone()],
                edges: Vec::new(),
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
        guides,
        labels,
        steps,
        axis: Some(TimeAxis {
            x0: plot_x0,
            x1: plot_x0 + plot_w,
            t0,
            t1,
            top: AXIS - 4.0,
            bottom: rows_bottom,
            unit,
        }),
        ..DiagramLayout::empty(DiagramKind::Timeline, spec)
    }
}

/// 1, 2 or 5 × 10ⁿ, at least `raw`.
fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let magnitude = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|&s| s >= raw * 0.999)
        .unwrap_or(10.0 * magnitude)
}

/// `t` with as many decimals as `step` needs, plus the unit.
pub(crate) fn format_time(t: f64, step: f64, unit: Option<&str>) -> String {
    let decimals = if step >= 1.0 {
        0
    } else {
        (-step.log10().floor()) as usize
    }
    .min(4);
    let mut text = format!("{t:.decimals$}");
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    if text == "-0" {
        text = "0".into();
    }
    match unit {
        Some(unit) if !unit.is_empty() => format!("{text} {unit}"),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps_and_times() {
        assert_eq!(nice_step(17.0), 20.0);
        assert_eq!(nice_step(0.3), 0.5);
        assert_eq!(nice_step(100.0), 100.0);
        assert_eq!(format_time(120.0, 20.0, Some("ms")), "120 ms");
        assert_eq!(format_time(0.25, 0.05, None), "0.25");
        assert_eq!(format_time(1.5, 0.5, Some("s")), "1.5 s");
    }
}
