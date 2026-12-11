//! Diagram layout for Swift: mirrors of `glassbox_core::diagram`.

use glassbox_core::diagram as core;

#[derive(Debug, Clone, Copy, uniffi::Record)]
pub struct DiagramPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiagramKind {
    Flow,
    Cards,
    Sequence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiagramNodeShape {
    Box,
    Pill,
    Diamond,
    Circle,
    Database,
    Card,
    Header,
    Participant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiagramLabelAlign {
    Leading,
    Trailing,
    Center,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CodeAnchor {
    pub path: String,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
    /// The commit the lines refer to (a compare diagram's "before" side); `None`: as now.
    pub revision: Option<String>,
}

/// How a node or edge differs between the versions of a compare diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiagramChange {
    Added,
    Removed,
    Changed,
}

/// What happens to the data travelling along a step (drives the packet animation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiagramEffect {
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramNode {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub shape: DiagramNodeShape,
    pub code: Option<CodeAnchor>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rank: u32,
    pub change: Option<DiagramChange>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub color: Option<String>,
    pub dashed: bool,
    pub points: Vec<DiagramPoint>,
    pub label_at: Option<DiagramPoint>,
    pub label_align: DiagramLabelAlign,
    pub arrow_start: bool,
    pub arrow_end: bool,
    pub rank: u32,
    pub change: Option<DiagramChange>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramGroup {
    pub label: Option<String>,
    pub color: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramGuide {
    pub points: Vec<DiagramPoint>,
    pub dashed: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramStep {
    pub title: String,
    pub detail: Option<String>,
    pub nodes: Vec<String>,
    pub edges: Vec<String>,
    pub code: Option<CodeAnchor>,
    /// What travels along the step's edges.
    pub payload: Option<String>,
    /// What the payload becomes on the way.
    pub result: Option<String>,
    pub effect: Option<DiagramEffect>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiagramLayout {
    pub kind: DiagramKind,
    pub title: Option<String>,
    pub caption: Option<String>,
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
    pub groups: Vec<DiagramGroup>,
    pub guides: Vec<DiagramGuide>,
    pub steps: Vec<DiagramStep>,
    pub has_authored_steps: bool,
    /// A compare diagram (two versions); lay it out again with
    /// [`layout_diagram_fitting`] when the viewport's shape changes.
    pub is_compare: bool,
}

/// The result of laying out a diagram source.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum DiagramOutcome {
    Ready {
        layout: DiagramLayout,
    },
    /// The source stops early, usually because the answer is still streaming.
    Incomplete,
    Invalid {
        message: String,
    },
}

/// Parse and lay out a diagram written in Glassbox's scene format.
#[uniffi::export]
pub fn layout_diagram(source: String) -> DiagramOutcome {
    match core::layout(&source) {
        Ok(layout) => DiagramOutcome::Ready {
            layout: layout.into(),
        },
        Err(core::DiagramError::Incomplete) => DiagramOutcome::Incomplete,
        Err(core::DiagramError::Invalid(message)) => DiagramOutcome::Invalid { message },
    }
}

/// Like [`layout_diagram`], for a viewport `aspect` (width / height) wide: compare diagrams
/// pick side-by-side or stacked versions to fit it.
#[uniffi::export]
pub fn layout_diagram_fitting(source: String, aspect: f64) -> DiagramOutcome {
    match core::layout_fitting(&source, Some(aspect)) {
        Ok(layout) => DiagramOutcome::Ready {
            layout: layout.into(),
        },
        Err(core::DiagramError::Incomplete) => DiagramOutcome::Incomplete,
        Err(core::DiagramError::Invalid(message)) => DiagramOutcome::Invalid { message },
    }
}

/// Parse `path:10-20`, `path:10`, `path#L10-L20` or `path`.
#[uniffi::export]
pub fn parse_code_anchor(text: String) -> Option<CodeAnchor> {
    core::parse_code_anchor(&text).map(Into::into)
}

fn point(p: core::Point) -> DiagramPoint {
    DiagramPoint { x: p.x, y: p.y }
}

impl From<core::CodeAnchor> for CodeAnchor {
    fn from(a: core::CodeAnchor) -> Self {
        Self {
            path: a.path,
            start_line: a.start_line,
            end_line: a.end_line,
            revision: a.revision,
        }
    }
}

impl From<core::DiagramLayout> for DiagramLayout {
    fn from(d: core::DiagramLayout) -> Self {
        Self {
            kind: match d.kind {
                core::DiagramKind::Flow => DiagramKind::Flow,
                core::DiagramKind::Cards => DiagramKind::Cards,
                core::DiagramKind::Sequence => DiagramKind::Sequence,
            },
            title: d.title,
            caption: d.caption,
            width: d.width,
            height: d.height,
            nodes: d
                .nodes
                .into_iter()
                .map(|n| DiagramNode {
                    id: n.id,
                    label: n.label,
                    detail: n.detail,
                    icon: n.icon,
                    color: n.color,
                    shape: match n.shape {
                        core::NodeShape::Box => DiagramNodeShape::Box,
                        core::NodeShape::Pill => DiagramNodeShape::Pill,
                        core::NodeShape::Diamond => DiagramNodeShape::Diamond,
                        core::NodeShape::Circle => DiagramNodeShape::Circle,
                        core::NodeShape::Database => DiagramNodeShape::Database,
                        core::NodeShape::Card => DiagramNodeShape::Card,
                        core::NodeShape::Header => DiagramNodeShape::Header,
                        core::NodeShape::Participant => DiagramNodeShape::Participant,
                    },
                    code: n.code.map(Into::into),
                    x: n.x,
                    y: n.y,
                    width: n.width,
                    height: n.height,
                    rank: n.rank,
                    change: n.change.map(change),
                })
                .collect(),
            edges: d
                .edges
                .into_iter()
                .map(|e| DiagramEdge {
                    id: e.id,
                    from: e.from,
                    to: e.to,
                    label: e.label,
                    color: e.color,
                    dashed: e.dashed,
                    points: e.points.into_iter().map(point).collect(),
                    label_at: e.label_at.map(point),
                    label_align: match e.label_align {
                        core::LabelAlign::Leading => DiagramLabelAlign::Leading,
                        core::LabelAlign::Trailing => DiagramLabelAlign::Trailing,
                        core::LabelAlign::Center => DiagramLabelAlign::Center,
                    },
                    arrow_start: e.arrow_start,
                    arrow_end: e.arrow_end,
                    rank: e.rank,
                    change: e.change.map(change),
                })
                .collect(),
            groups: d
                .groups
                .into_iter()
                .map(|g| DiagramGroup {
                    label: g.label,
                    color: g.color,
                    x: g.x,
                    y: g.y,
                    width: g.width,
                    height: g.height,
                })
                .collect(),
            guides: d
                .guides
                .into_iter()
                .map(|g| DiagramGuide {
                    points: g.points.into_iter().map(point).collect(),
                    dashed: g.dashed,
                })
                .collect(),
            steps: d
                .steps
                .into_iter()
                .map(|s| DiagramStep {
                    title: s.title,
                    detail: s.detail,
                    nodes: s.nodes,
                    edges: s.edges,
                    code: s.code.map(Into::into),
                    payload: s.payload,
                    result: s.result,
                    effect: s.effect.map(effect),
                })
                .collect(),
            has_authored_steps: d.has_authored_steps,
            is_compare: d.is_compare,
        }
    }
}

fn change(c: core::ChangeMark) -> DiagramChange {
    match c {
        core::ChangeMark::Added => DiagramChange::Added,
        core::ChangeMark::Removed => DiagramChange::Removed,
        core::ChangeMark::Changed => DiagramChange::Changed,
    }
}

fn effect(e: core::StepEffect) -> DiagramEffect {
    use core::StepEffect as E;
    match e {
        E::Encrypt => DiagramEffect::Encrypt,
        E::Decrypt => DiagramEffect::Decrypt,
        E::Hash => DiagramEffect::Hash,
        E::Sign => DiagramEffect::Sign,
        E::Verify => DiagramEffect::Verify,
        E::Compress => DiagramEffect::Compress,
        E::Decompress => DiagramEffect::Decompress,
        E::Encode => DiagramEffect::Encode,
        E::Decode => DiagramEffect::Decode,
        E::Fragment => DiagramEffect::Fragment,
        E::Reassemble => DiagramEffect::Reassemble,
        E::Drop => DiagramEffect::Drop,
        E::Retry => DiagramEffect::Retry,
        E::Query => DiagramEffect::Query,
        E::Write => DiagramEffect::Write,
        E::CacheHit => DiagramEffect::CacheHit,
        E::CacheMiss => DiagramEffect::CacheMiss,
        E::Ack => DiagramEffect::Ack,
        E::Broadcast => DiagramEffect::Broadcast,
    }
}
