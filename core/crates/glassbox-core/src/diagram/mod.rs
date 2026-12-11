//! Diagrams: the scene format agents write, and its layout.
//!
//! An agent describes a diagram as JSON (usually in a ```` ```glassbox ```` fenced block in its
//! answer). [`layout`] parses it leniently, validates it and computes a complete, ready-to-draw
//! layout: node frames, orthogonal edge routes, label positions, groups and playback steps. The
//! Swift side only draws and animates what this module returns.
//!
//! A diagram can also compare two versions (`"before"` and `"after"` diagrams, e.g. two
//! commits): [`compare`] lays them out side by side and marks what was added, removed or
//! changed.
//!
//! Seven layouts:
//! - **flow**: a layered graph (architecture, request flows, flowcharts with decision diamonds,
//!   feedback loops). Back edges are routed around the side, like a hand-drawn loop.
//! - **cards**: a topic overview, a header with a grid of icon cards below it.
//! - **sequence**: participants with lifelines and ordered messages between them.
//! - **state**: a state machine: states, transitions labelled with events, a start marker and
//!   final states. The app can step through it interactively.
//! - **layers**: a stack of horizontal bands (network stack, middleware, architecture layers);
//!   a packet picks up each layer's header on the way down.
//! - **timeline**: spans and events on a time axis (request waterfalls, lifecycles, traces).
//! - **radial**: a mind map: a central topic with curved branches around it.
//!
//! Any layout can also offer **scenarios**: named alternative walkthroughs ("cache hit",
//! "cache miss") the reader switches between.

mod cards;
mod compare;
pub mod export;
mod flow;
mod layers;
mod radial;
mod sequence;
mod spec;
mod state;
mod text;
mod timeline;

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
    State,
    Layers,
    Timeline,
    Radial,
}

/// How a node or edge differs from the other version of a compare diagram (or what a
/// change-focused diagram says changed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeMark {
    Added,
    Removed,
    Changed,
}

/// What happens to the data travelling along a step: drives the packet animation (a lock for
/// encryption, splitting into fragments, a dropped packet…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepEffect {
    Encrypt,
    Decrypt,
    Hash,
    Sign,
    Verify,
    Compress,
    Decompress,
    Encode,
    Decode,
    Fragment,
    Reassemble,
    Drop,
    Retry,
    Query,
    Write,
    CacheHit,
    CacheMiss,
    Ack,
    Broadcast,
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
    /// A state of a state machine.
    State,
    /// A final state (drawn with a double border).
    FinalState,
    /// The state machine's start marker (a filled dot).
    Initial,
    /// A full-width band of a layers diagram.
    Layer,
    /// A bar on a timeline, from `start` to `end`.
    Span,
    /// An instant on a timeline.
    Event,
    /// The centre of a mind map.
    Topic,
    /// A branch of a mind map.
    Branch,
}

/// What a free-standing text label is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelStyle {
    /// A value on a time axis.
    Tick,
    /// The name of a timeline lane.
    Lane,
    /// A node's label drawn beside it (a span too short to hold its text).
    Note,
}

/// Text placed on the canvas on its own (axis ticks, lane names).
#[derive(Debug, Clone, PartialEq)]
pub struct TextLabel {
    pub text: String,
    pub at: Point,
    pub align: LabelAlign,
    pub style: LabelStyle,
}

/// A timeline's time axis: maps `t0…t1` to `x0…x1`, between `top` and `bottom`.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeAxis {
    pub x0: f64,
    pub x1: f64,
    pub t0: f64,
    pub t1: f64,
    pub top: f64,
    pub bottom: f64,
    /// e.g. "ms".
    pub unit: Option<String>,
}

/// A named alternative walkthrough of the same diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    pub name: String,
    pub detail: Option<String>,
    pub steps: Vec<DiagramStep>,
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
    pub change: Option<ChangeMark>,
    /// A layer's protocol header (wrapped around the packet as it passes down).
    pub header: Option<String>,
    /// When a timeline span or event starts and ends, in the axis' units.
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// The node this one branches from (mind maps), for folding branches.
    pub parent: Option<String>,
    /// The node draws no text of its own: its label is a separate [`TextLabel`].
    pub compact: bool,
}

impl NodeLayout {
    /// A node with the given frame and no layout-specific extras.
    pub(crate) fn new(
        spec: &spec::NodeSpec,
        shape: NodeShape,
        frame: (f64, f64, f64, f64),
    ) -> Self {
        Self {
            id: spec.id.clone(),
            label: spec.label.clone(),
            detail: spec.detail.clone(),
            icon: spec.icon.clone(),
            color: spec.color.clone(),
            shape,
            code: spec.code.clone(),
            x: frame.0,
            y: frame.1,
            width: frame.2,
            height: frame.3,
            rank: 0,
            change: None,
            header: None,
            start: None,
            end: None,
            parent: None,
            compact: false,
        }
    }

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
    pub change: Option<ChangeMark>,
    /// Draw as a smooth curve through the end points rather than a polyline (mind maps).
    pub curved: bool,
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
    /// What travels along the step's edges (e.g. `SYN`, `{user, password}`, `SELECT …`).
    pub payload: Option<String>,
    /// What the payload becomes on the way (e.g. `ciphertext`).
    pub result: Option<String>,
    pub effect: Option<StepEffect>,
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
    /// Two versions side by side (or stacked); see [`layout_fitting`].
    pub is_compare: bool,
    /// Free-standing text: axis ticks, lane names.
    pub labels: Vec<TextLabel>,
    /// A timeline's axis.
    pub axis: Option<TimeAxis>,
    /// A state machine's initial state.
    pub initial: Option<String>,
    /// Alternative walkthroughs; `steps` is the first one's when there are no top-level steps.
    pub scenarios: Vec<Scenario>,
}

impl DiagramLayout {
    /// An empty layout of `kind` titled from `spec`, to fill in.
    pub(crate) fn empty(kind: DiagramKind, spec: &spec::Spec) -> Self {
        Self {
            kind,
            title: spec.title.clone(),
            caption: spec.caption.clone(),
            width: 0.0,
            height: 0.0,
            nodes: Vec::new(),
            edges: Vec::new(),
            groups: Vec::new(),
            guides: Vec::new(),
            steps: Vec::new(),
            has_authored_steps: false,
            is_compare: false,
            labels: Vec::new(),
            axis: None,
            initial: None,
            scenarios: Vec::new(),
        }
    }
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
    layout_fitting(source, None)
}

/// Like [`layout`], for a viewport of the given width / height ratio: a compare diagram puts
/// its two versions side by side or one above the other, whichever shows them larger.
pub fn layout_fitting(source: &str, aspect: Option<f64>) -> Result<DiagramLayout, DiagramError> {
    let object = spec::parse_object(source)?;
    if let Some((before, after)) = compare::sides(&object) {
        return compare::layout(&object, before, after, aspect);
    }
    Ok(layout_spec(&spec::build(&object)?))
}

/// Lay out one parsed diagram.
pub(crate) fn layout_spec(spec: &spec::Spec) -> DiagramLayout {
    // A state machine gets its start marker as a real node and transition.
    let prepared;
    let spec = if spec.kind == DiagramKind::State {
        prepared = state::prepare(spec);
        &prepared
    } else {
        spec
    };
    let mut diagram = match spec.kind {
        DiagramKind::Flow => flow::layout(spec),
        DiagramKind::Cards => cards::layout(spec),
        DiagramKind::Sequence => sequence::layout(spec),
        DiagramKind::State => state::layout(spec),
        DiagramKind::Layers => layers::layout(spec),
        DiagramKind::Timeline => timeline::layout(spec),
        DiagramKind::Radial => radial::layout(spec),
    };
    for node in &mut diagram.nodes {
        node.change = spec
            .nodes
            .iter()
            .find(|n| n.id == node.id)
            .and_then(|n| n.change);
    }
    for (edge, spec_edge) in diagram.edges.iter_mut().zip(&spec.edges) {
        edge.change = spec_edge.change;
    }
    // Layouts may suggest their own default walkthrough (a tour of a state machine, a timeline
    // in time order); authored steps always win.
    let suggested = std::mem::take(&mut diagram.steps);
    diagram.scenarios = spec
        .scenarios
        .iter()
        .map(|scenario| Scenario {
            name: scenario.name.clone(),
            detail: scenario.detail.clone(),
            steps: spec::resolve_steps_from(spec, &scenario.steps, &diagram),
        })
        .filter(|scenario| !scenario.steps.is_empty())
        .collect();
    diagram.steps = if !spec.steps.is_empty() {
        spec::resolve_steps(spec, &diagram)
    } else if let Some(first) = diagram.scenarios.first() {
        first.steps.clone()
    } else if !suggested.is_empty() {
        suggested
    } else {
        spec::resolve_steps(spec, &diagram)
    };
    diagram.has_authored_steps = !spec.steps.is_empty() || !diagram.scenarios.is_empty();
    diagram.is_compare = false;
    normalize(&mut diagram);
    diagram
}

const MARGIN: f64 = 16.0;

/// Shift everything so the content starts at `MARGIN`, and size the canvas to fit it, including
/// edge labels.
pub(crate) fn normalize(diagram: &mut DiagramLayout) {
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
    for l in &diagram.labels {
        let (w, h) = text::edge_label_size(&l.text);
        let x0 = match l.align {
            LabelAlign::Leading => l.at.x,
            LabelAlign::Trailing => l.at.x - w,
            LabelAlign::Center => l.at.x - w / 2.0,
        };
        include(x0, l.at.y - h / 2.0, x0 + w, l.at.y + h / 2.0);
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
    for l in &mut diagram.labels {
        shift(&mut l.at);
    }
    if let Some(axis) = diagram.axis.as_mut() {
        axis.x0 = round(axis.x0 + dx);
        axis.x1 = round(axis.x1 + dx);
        axis.top = round(axis.top + dy);
        axis.bottom = round(axis.bottom + dy);
    }
    diagram.width = round(max.x - min.x + 2.0 * MARGIN);
    diagram.height = round(max.y - min.y + 2.0 * MARGIN);
}

fn round(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

#[cfg(test)]
mod tests;
