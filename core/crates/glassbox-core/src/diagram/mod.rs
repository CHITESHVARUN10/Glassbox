//! Diagrams: the scene format agents write, and its layout.
//!
//! An agent describes a diagram as JSON (usually in a ```` ```glassbox ```` fenced block in its
//! answer). [`layout`] parses it leniently, validates it and computes a complete, ready-to-draw
//! layout: node frames, orthogonal edge routes, label positions, groups and playback steps. The
//! Swift side only draws and animates what this module returns.
//!
//! Three layouts:
//! - **flow**: a layered graph (architecture, request flows, flowcharts with decision diamonds,
//!   feedback loops). Back edges are routed around the side, like a hand-drawn loop.
//! - **cards**: a topic overview, a header with a grid of icon cards below it.
//! - **sequence**: participants with lifelines and ordered messages between them.

mod cards;
mod flow;
mod sequence;
mod spec;
mod text;

pub use spec::{CodeAnchor, parse_code_anchor};

/// A point in diagram coordinates (points, origin top-left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub(crate) fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramKind {
    Flow,
    Cards,
    Sequence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    /// Rounded rectangle.
    Box,
    /// Capsule, for start/end terminals.
    Pill,
    /// Decision.
    Diamond,
    Circle,
    /// Cylinder, for databases and stores.
    Database,
    /// A topic card (icon on top, centred text).
    Card,
    /// The wide title bar of a cards diagram.
    Header,
    /// A participant of a sequence diagram.
    Participant,
}

/// How an edge label sits relative to its anchor point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelAlign {
    /// Text starts at the anchor (label to the right).
    Leading,
    /// Text ends at the anchor (label to the left).
    Trailing,
    /// Text is centred on the anchor.
    Center,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeLayout {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub shape: NodeShape,
    pub code: Option<CodeAnchor>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Layer (flow), column (sequence) or reading order (cards). Drives the entrance animation.
    pub rank: u32,
}

impl NodeLayout {
    pub(crate) fn right(&self) -> f64 {
        self.x + self.width
    }
    pub(crate) fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLayout {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub color: Option<String>,
    pub dashed: bool,
    /// Orthogonal polyline from source to target.
    pub points: Vec<Point>,
    pub label_at: Option<Point>,
    pub label_align: LabelAlign,
    pub arrow_start: bool,
    pub arrow_end: bool,
    /// Order in which the edge draws in (and plays when there are no explicit steps).
    pub rank: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupLayout {
    pub label: Option<String>,
    pub color: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A decorative line: sequence lifelines, the connector under a cards header.
#[derive(Debug, Clone, PartialEq)]
pub struct GuideLayout {
    pub points: Vec<Point>,
    pub dashed: bool,
}

/// One step of a played-back flow.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramStep {
    pub title: String,
    pub detail: Option<String>,
    pub nodes: Vec<String>,
    pub edges: Vec<String>,
    pub code: Option<CodeAnchor>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiagramLayout {
    pub kind: DiagramKind,
    pub title: Option<String>,
    pub caption: Option<String>,
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<NodeLayout>,
    pub edges: Vec<EdgeLayout>,
    pub groups: Vec<GroupLayout>,
    pub guides: Vec<GuideLayout>,
    pub steps: Vec<DiagramStep>,
    /// Whether `steps` were written by the agent (`false`: derived from the edges).
    pub has_authored_steps: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiagramError {
    /// The JSON stops early: usually an answer that is still streaming.
    #[error("the diagram is incomplete")]
    Incomplete,
    #[error("{0}")]
    Invalid(String),
}

/// Parse a diagram description and lay it out.
pub fn layout(source: &str) -> Result<DiagramLayout, DiagramError> {
    let spec = spec::parse(source)?;
    let mut diagram = match spec.kind {
        DiagramKind::Flow => flow::layout(&spec),
        DiagramKind::Cards => cards::layout(&spec),
        DiagramKind::Sequence => sequence::layout(&spec),
    };
    diagram.steps = spec::resolve_steps(&spec, &diagram);
    diagram.has_authored_steps = !spec.steps.is_empty();
    normalize(&mut diagram);
    Ok(diagram)
}

const MARGIN: f64 = 16.0;

/// Shift everything so the content starts at `MARGIN`, and size the canvas to fit it, including
/// edge labels.
fn normalize(diagram: &mut DiagramLayout) {
    let mut min = Point::new(f64::INFINITY, f64::INFINITY);
    let mut max = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut include = |x0: f64, y0: f64, x1: f64, y1: f64| {
        min.x = min.x.min(x0);
        min.y = min.y.min(y0);
        max.x = max.x.max(x1);
        max.y = max.y.max(y1);
    };
    for n in &diagram.nodes {
        include(n.x, n.y, n.right(), n.bottom());
    }
    for g in &diagram.groups {
        include(g.x, g.y, g.x + g.width, g.y + g.height);
    }
    for e in &diagram.edges {
        for p in &e.points {
            include(p.x, p.y, p.x, p.y);
        }
        if let (Some(label), Some(at)) = (&e.label, e.label_at) {
            let (w, h) = text::edge_label_size(label);
            let x0 = match e.label_align {
                LabelAlign::Leading => at.x,
                LabelAlign::Trailing => at.x - w,
                LabelAlign::Center => at.x - w / 2.0,
            };
            include(x0, at.y - h / 2.0, x0 + w, at.y + h / 2.0);
        }
    }
    for g in &diagram.guides {
        for p in &g.points {
            include(p.x, p.y, p.x, p.y);
        }
    }
    if !min.x.is_finite() {
        diagram.width = 2.0 * MARGIN;
        diagram.height = 2.0 * MARGIN;
        return;
    }
    let dx = MARGIN - min.x;
    let dy = MARGIN - min.y;
    let shift = |p: &mut Point| {
        p.x = round(p.x + dx);
        p.y = round(p.y + dy);
    };
    for n in &mut diagram.nodes {
        n.x = round(n.x + dx);
        n.y = round(n.y + dy);
    }
    for g in &mut diagram.groups {
        g.x = round(g.x + dx);
        g.y = round(g.y + dy);
    }
    for e in &mut diagram.edges {
        e.points.iter_mut().for_each(shift);
        if let Some(at) = e.label_at.as_mut() {
            shift(at);
        }
    }
    for g in &mut diagram.guides {
        g.points.iter_mut().for_each(shift);
    }
    diagram.width = round(max.x - min.x + 2.0 * MARGIN);
    diagram.height = round(max.y - min.y + 2.0 * MARGIN);
}

fn round(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

#[cfg(test)]
mod tests;
