//! The diagram source format, parsed leniently.
//!
//! Agents write this by hand, so the parser accepts the variations they tend to produce:
//! comments and trailing commas, synonyms for field names (`source`/`target`, `description`),
//! nodes given as plain strings, edges given as `"a -> b: label"`, and edges that mention nodes
//! nobody declared (those nodes are created).

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::{
    ChangeMark, DiagramError, DiagramKind, DiagramLayout, DiagramStep, NodeShape, StepEffect,
};

const MAX_NODES: usize = 60;
const MAX_EDGES: usize = 120;
const MAX_STEPS: usize = 40;
const MAX_LABEL: usize = 80;
const MAX_DETAIL: usize = 180;
const MAX_PAYLOAD: usize = 48;
const MAX_SCENARIOS: usize = 6;

/// A `file:line` reference attached to a node or step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeAnchor {
    pub path: String,
    pub start_line: Option<u32>,
    pub end_line: Option<u32>,
    /// The commit the lines refer to (the "before" side of a compare diagram); `None` means
    /// the files as they are now.
    pub revision: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Down,
    Right,
}

#[derive(Debug, Clone)]
pub(crate) struct NodeSpec {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub shape: NodeShape,
    pub code: Option<CodeAnchor>,
    pub change: Option<ChangeMark>,
    /// Whether `shape` was written out (or implied by a role) rather than defaulted.
    pub shape_set: bool,
    /// Layers: the header this layer wraps around the data.
    pub header: Option<String>,
    /// Timelines: when the node starts and ends (or how long it lasts).
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub duration: Option<f64>,
    /// Timelines: the row it sits on.
    pub lane: Option<String>,
    /// State machines.
    pub initial: bool,
    pub final_state: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ScenarioSpec {
    pub name: String,
    pub detail: Option<String>,
    pub steps: Vec<StepSpec>,
}

#[derive(Debug, Clone)]
pub(crate) struct EdgeSpec {
    pub from: usize,
    pub to: usize,
    pub label: Option<String>,
    pub color: Option<String>,
    pub dashed: bool,
    pub bidirectional: bool,
    pub change: Option<ChangeMark>,
    pub payload: Option<String>,
    pub effect: Option<StepEffect>,
}

#[derive(Debug, Clone)]
pub(crate) struct GroupSpec {
    pub label: Option<String>,
    pub color: Option<String>,
    pub members: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct StepSpec {
    pub title: String,
    pub detail: Option<String>,
    pub nodes: Vec<String>,
    pub edges: Vec<String>,
    pub code: Option<CodeAnchor>,
    pub payload: Option<String>,
    pub result: Option<String>,
    pub effect: Option<StepEffect>,
}

#[derive(Debug, Clone)]
pub(crate) struct Spec {
    pub kind: DiagramKind,
    pub direction: Direction,
    /// Whether `direction` was written out.
    pub direction_set: bool,
    /// Timelines: the unit of `start`/`end` (e.g. "ms").
    pub unit: Option<String>,
    pub scenarios: Vec<ScenarioSpec>,
    pub title: Option<String>,
    pub caption: Option<String>,
    pub nodes: Vec<NodeSpec>,
    pub edges: Vec<EdgeSpec>,
    pub groups: Vec<GroupSpec>,
    pub steps: Vec<StepSpec>,
    /// The header node of a cards diagram.
    pub root: Option<usize>,
}

/// Parse the source into a JSON object, leniently.
pub(crate) fn parse_object(source: &str) -> Result<Map<String, Value>, DiagramError> {
    let relaxed = relax_json(strip_fence(source));
    if relaxed.trim().is_empty() {
        return Err(DiagramError::Incomplete);
    }
    let value: Value = serde_json::from_str(&relaxed).map_err(|e| {
        if e.is_eof() {
            DiagramError::Incomplete
        } else {
            DiagramError::Invalid(format!(
                "Invalid diagram JSON at line {}, column {}: {e}",
                e.line(),
                e.column()
            ))
        }
    })?;
    match value {
        Value::Object(object) => Ok(object),
        _ => Err(DiagramError::Invalid(
            "A diagram must be a JSON object with `nodes` and `edges`.".into(),
        )),
    }
}

/// Build a diagram spec from a parsed object.
pub(crate) fn build(object: &Map<String, Value>) -> Result<Spec, DiagramError> {
    Builder::default().build(object)
}

#[derive(Default)]
struct Builder {
    nodes: Vec<NodeSpec>,
    index: HashMap<String, usize>,
}

impl Builder {
    fn build(mut self, object: &Map<String, Value>) -> Result<Spec, DiagramError> {
        let declared_kind = text(object, &["layout", "type", "kind", "style"])
            .map(|k| k.to_lowercase())
            .unwrap_or_default();
        let declared_direction =
            text(object, &["direction", "dir", "orientation", "rankdir"]).map(|d| d.to_lowercase());
        let direction = match declared_direction.as_deref() {
            Some("right" | "lr" | "left-to-right" | "horizontal" | "row" | "rl") => {
                Direction::Right
            }
            _ => Direction::Down,
        };

        for value in array(
            object,
            &["nodes", "participants", "actors", "items", "cards"],
        ) {
            if self.nodes.len() >= MAX_NODES {
                break;
            }
            self.add_node(value);
        }

        let mut edges = Vec::new();
        for value in array(
            object,
            &["edges", "links", "connections", "arrows", "messages"],
        ) {
            if edges.len() >= MAX_EDGES {
                break;
            }
            if let Some(edge) = self.edge(value) {
                edges.push(edge);
            }
        }

        let mut groups: Vec<GroupSpec> = Vec::new();
        for value in array(object, &["groups", "clusters", "boundaries"]) {
            let Value::Object(group) = value else {
                continue;
            };
            let members: Vec<usize> = array(group, &["nodes", "members", "children", "items"])
                .iter()
                .filter_map(|m| scalar(m).and_then(|r| self.lookup(&r)))
                .collect();
            if !members.is_empty() {
                groups.push(GroupSpec {
                    label: text(group, &["label", "name", "title"]).map(|s| clip(&s, MAX_LABEL)),
                    color: color(group),
                    members,
                });
            }
        }
        // `"group": "Backend"` on nodes.
        for value in array(
            object,
            &["nodes", "participants", "actors", "items", "cards"],
        ) {
            let Value::Object(node) = value else { continue };
            let (Some(group_name), Some(id)) = (
                text(node, &["group", "cluster", "parent"]),
                node_id(node).and_then(|id| self.lookup(&id)),
            ) else {
                continue;
            };
            match groups
                .iter_mut()
                .find(|g| g.label.as_deref() == Some(group_name.as_str()))
            {
                Some(group) if !group.members.contains(&id) => group.members.push(id),
                Some(_) => {}
                None => groups.push(GroupSpec {
                    label: Some(clip(&group_name, MAX_LABEL)),
                    color: None,
                    members: vec![id],
                }),
            }
        }

        let steps: Vec<StepSpec> = array(object, &["steps", "flow", "sequence", "walkthrough"])
            .iter()
            .filter_map(step)
            .take(MAX_STEPS)
            .collect();
        let scenarios: Vec<ScenarioSpec> =
            array(object, &["scenarios", "paths", "cases", "what_if"])
                .iter()
                .filter_map(|value| {
                    let Value::Object(scenario) = value else {
                        return None;
                    };
                    let name = text(scenario, &["name", "title", "label"])?;
                    Some(ScenarioSpec {
                        name: clip(&name, 40),
                        detail: text(scenario, &["detail", "description", "note"])
                            .map(|s| clip(&s, MAX_DETAIL)),
                        steps: array(scenario, &["steps", "flow", "sequence"])
                            .iter()
                            .filter_map(step)
                            .take(MAX_STEPS)
                            .collect(),
                    })
                })
                .filter(|scenario| !scenario.steps.is_empty())
                .take(MAX_SCENARIOS)
                .collect();
        // `"initial": "idle"` names a state machine's first state.
        if let Some(initial) = text(
            object,
            &["initial", "initial_state", "start_state", "start"],
        )
        .and_then(|r| self.lookup(&r))
        {
            self.nodes[initial].initial = true;
        }

        if self.nodes.is_empty() {
            return Err(DiagramError::Invalid(
                "The diagram has no nodes. Add a `nodes` array.".into(),
            ));
        }

        let shallow_root = shallow_tree_root(self.nodes.len(), &edges);
        let declared_kind = declared_kind.replace(['_', ' '], "-");
        let timed = self
            .nodes
            .iter()
            .any(|n| n.start.is_some() || n.end.is_some() || n.duration.is_some());
        let kind = match declared_kind.as_str() {
            "sequence" | "sequence-diagram" | "sequencediagram" | "messages" => {
                DiagramKind::Sequence
            }
            "cards" | "topics" | "overview" | "grid" => DiagramKind::Cards,
            "state" | "states" | "state-machine" | "statemachine" | "fsm" | "state-diagram"
            | "lifecycle" => DiagramKind::State,
            "layers" | "layer" | "stack" | "layered" | "osi" | "onion" | "tiers" => {
                DiagramKind::Layers
            }
            "timeline" | "waterfall" | "gantt" | "schedule" | "trace" | "time" => {
                DiagramKind::Timeline
            }
            "radial" | "mindmap" | "mind-map" | "concept-map" | "concepts" | "map" => {
                DiagramKind::Radial
            }
            "tree" | "hierarchy" | "breakdown" if shallow_root.is_some() => DiagramKind::Cards,
            // Nodes with times on them only make sense on a timeline.
            "" if timed => DiagramKind::Timeline,
            _ => DiagramKind::Flow,
        };
        let root = (kind == DiagramKind::Cards).then(|| shallow_root.unwrap_or(0));

        Ok(Spec {
            kind,
            direction,
            direction_set: declared_direction.is_some(),
            unit: text(object, &["unit", "units", "time_unit"]).map(|u| clip(&u, 12)),
            scenarios,
            title: text(object, &["title", "name", "heading"]).map(|s| clip(&s, 120)),
            caption: text(object, &["caption", "subtitle", "description", "footnote"])
                .map(|s| clip(&s, 240)),
            nodes: self.nodes,
            edges,
            groups,
            steps,
            root,
        })
    }

    fn add_node(&mut self, value: &Value) -> Option<usize> {
        let (id, label, node) = match value {
            Value::Object(node) => {
                let label = text(node, &["label", "name", "title", "text"]);
                let id = node_id(node).or_else(|| label.as_deref().map(slug))?;
                (id.clone(), label.unwrap_or(id), Some(node))
            }
            other => {
                let label = scalar(other)?;
                (slug(&label), label, None)
            }
        };
        if id.is_empty() || self.index.contains_key(&id) {
            return None;
        }
        let role = node
            .and_then(|n| text(n, &["role", "kind", "type", "category"]))
            .and_then(|r| role_named(&r));
        let explicit_shape = node
            .and_then(|n| text(n, &["shape"]))
            .map(|s| shape_named(&s))
            .or(role.and_then(|r| r.shape));
        let shape = explicit_shape
            // A flowchart question ("Goal achieved?") is a decision unless styled otherwise.
            .unwrap_or(if label.ends_with('?') {
                NodeShape::Diamond
            } else {
                NodeShape::Box
            });
        let spec = NodeSpec {
            id: id.clone(),
            label: clip(&label, MAX_LABEL),
            detail: node
                .and_then(|n| {
                    text(
                        n,
                        &[
                            "detail",
                            "description",
                            "subtitle",
                            "sublabel",
                            "note",
                            "body",
                        ],
                    )
                })
                .map(|s| clip(&s, MAX_DETAIL)),
            icon: node
                .and_then(|n| text(n, &["icon", "symbol", "sf_symbol"]))
                .map(|s| s.to_lowercase())
                .or(role.map(|r| r.icon.to_owned())),
            color: node
                .and_then(color)
                .or(role.and_then(|r| r.color.map(str::to_owned))),
            shape,
            code: node.and_then(code),
            change: node.and_then(change),
            shape_set: explicit_shape.is_some(),
            header: node
                .and_then(|n| text(n, &["header", "protocol", "wraps", "adds"]))
                .map(|s| clip(&s, 24)),
            start: node.and_then(|n| number(n, &["start", "at", "from", "begin", "time", "t"])),
            end: node.and_then(|n| number(n, &["end", "until", "to", "finish", "stop"])),
            duration: node.and_then(|n| number(n, &["duration", "length", "took", "ms"])),
            lane: node
                .and_then(|n| text(n, &["lane", "row", "track", "thread", "actor"]))
                .map(|s| clip(&s, 40)),
            initial: node.is_some_and(|n| flag(n, &["initial", "start_state", "entry"])),
            final_state: node.is_some_and(|n| {
                flag(n, &["final", "terminal", "accepting", "end_state"])
                    || text(n, &["shape"]).is_some_and(|s| s.eq_ignore_ascii_case("final"))
            }),
        };
        let index = self.nodes.len();
        self.index.insert(id, index);
        self.nodes.push(spec);
        Some(index)
    }

    /// Resolve a node reference by id, then case-insensitive id or label, then slug.
    fn lookup(&self, reference: &str) -> Option<usize> {
        let reference = reference.trim();
        if let Some(&i) = self.index.get(reference) {
            return Some(i);
        }
        let lower = reference.to_lowercase();
        let slugged = slug(reference);
        self.nodes.iter().position(|n| {
            n.id.to_lowercase() == lower || n.label.to_lowercase() == lower || n.id == slugged
        })
    }

    fn resolve_or_create(&mut self, reference: &str) -> Option<usize> {
        if let Some(i) = self.lookup(reference) {
            return Some(i);
        }
        if self.nodes.len() >= MAX_NODES || reference.trim().is_empty() {
            return None;
        }
        self.add_node(&Value::String(reference.trim().to_owned()))
    }

    fn edge(&mut self, value: &Value) -> Option<EdgeSpec> {
        match value {
            Value::Object(edge) => {
                let from = text(edge, &["from", "source", "start", "src"])?;
                let to = text(edge, &["to", "target", "end", "dst", "dest"])?;
                let style = text(edge, &["style", "line"])
                    .unwrap_or_default()
                    .to_lowercase();
                let bidirectional = edge
                    .get("bidirectional")
                    .or_else(|| edge.get("both"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || style.contains("both");
                let dashed = style.contains("dash")
                    || style.contains("dot")
                    || edge.get("dashed").and_then(Value::as_bool).unwrap_or(false);
                Some(EdgeSpec {
                    from: self.resolve_or_create(&from)?,
                    to: self.resolve_or_create(&to)?,
                    label: text(edge, &["label", "text", "name", "message"])
                        .map(|s| clip(&s, MAX_LABEL)),
                    color: color(edge),
                    dashed,
                    bidirectional,
                    change: change(edge),
                    payload: payload(edge),
                    effect: effect(edge),
                })
            }
            Value::String(line) => {
                let parsed = parse_edge_line(line)?;
                Some(EdgeSpec {
                    from: self.resolve_or_create(&parsed.from)?,
                    to: self.resolve_or_create(&parsed.to)?,
                    label: parsed.label.map(|s| clip(&s, MAX_LABEL)),
                    color: None,
                    dashed: parsed.dashed,
                    bidirectional: parsed.bidirectional,
                    change: None,
                    payload: None,
                    effect: None,
                })
            }
            _ => None,
        }
    }
}

struct EdgeLine {
    from: String,
    to: String,
    label: Option<String>,
    dashed: bool,
    bidirectional: bool,
}

/// `"a -> b: label"`, `"a --> b"` (dashed), `"a <-> b"`, `"a → b"`.
fn parse_edge_line(line: &str) -> Option<EdgeLine> {
    const ARROWS: [(&str, bool, bool); 6] = [
        ("<->", false, true),
        ("-->", true, false),
        ("->", false, false),
        ("=>", false, false),
        ("→", false, false),
        ("↔", false, true),
    ];
    let (pos, arrow, dashed, bidirectional) = ARROWS
        .iter()
        .filter_map(|&(a, d, b)| line.find(a).map(|p| (p, a, d, b)))
        .min_by_key(|&(p, a, ..)| (p, usize::MAX - a.len()))?;
    let from = line[..pos].trim().to_owned();
    let rest = &line[pos + arrow.len()..];
    let (to, label) = match rest.split_once(':') {
        Some((to, label)) => (to.trim().to_owned(), Some(label.trim().to_owned())),
        None => (rest.trim().to_owned(), None),
    };
    (!from.is_empty() && !to.is_empty()).then_some(EdgeLine {
        from,
        to,
        label: label.filter(|l| !l.is_empty()),
        dashed,
        bidirectional,
    })
}

fn step(value: &Value) -> Option<StepSpec> {
    match value {
        Value::Object(step) => {
            let title = text(step, &["title", "label", "name", "text", "description"])?;
            let refs = |keys: &[&str]| -> Vec<String> {
                array(step, keys).iter().filter_map(scalar).collect()
            };
            let mut nodes = refs(&["nodes", "highlight", "focus", "active"]);
            if let Some(single) = text(step, &["node", "at"]) {
                nodes.push(single);
            }
            let mut edges = refs(&["edges", "links", "arrows"]);
            if let Some(single) = text(step, &["edge", "link"]) {
                edges.push(single);
            }
            if let (Some(from), Some(to)) = (text(step, &["from"]), text(step, &["to"])) {
                edges.push(format!("{from}->{to}"));
            }
            let detail = text(
                step,
                &["detail", "description", "body", "note", "explanation"],
            )
            .filter(|d| *d != title);
            Some(StepSpec {
                title: clip(&title, 120),
                detail: detail.map(|s| clip(&s, 400)),
                nodes,
                edges,
                code: code(step),
                payload: payload(step),
                result: text(
                    step,
                    &["result", "becomes", "output", "after", "transformed"],
                )
                .map(|s| clip(&s, MAX_PAYLOAD)),
                effect: effect(step),
            })
        }
        other => scalar(other).map(|title| StepSpec {
            title: clip(&title, 120),
            detail: None,
            nodes: vec![title],
            edges: Vec::new(),
            code: None,
            payload: None,
            result: None,
            effect: None,
        }),
    }
}

/// Steps with references resolved to layout ids. Without authored steps, one step per edge
/// (flow, sequence) or per card.
pub(crate) fn resolve_steps(spec: &Spec, layout: &DiagramLayout) -> Vec<DiagramStep> {
    resolve_steps_from(spec, &spec.steps, layout)
}

/// [`resolve_steps`] for a given list of steps (a scenario's).
pub(crate) fn resolve_steps_from(
    spec: &Spec,
    steps: &[StepSpec],
    layout: &DiagramLayout,
) -> Vec<DiagramStep> {
    let node_code = |i: usize| spec.nodes[i].code.clone();
    let label = |i: usize| spec.nodes[i].label.clone();
    if steps.is_empty() {
        return match spec.kind {
            DiagramKind::Cards => (0..spec.nodes.len())
                .filter(|&i| Some(i) != spec.root)
                .map(|i| DiagramStep {
                    title: label(i),
                    detail: spec.nodes[i].detail.clone(),
                    nodes: vec![spec.nodes[i].id.clone()],
                    edges: Vec::new(),
                    code: node_code(i),
                    payload: None,
                    result: None,
                    effect: None,
                })
                .collect(),
            _ if spec.edges.is_empty() => (0..spec.nodes.len())
                .map(|i| DiagramStep {
                    title: label(i),
                    detail: spec.nodes[i].detail.clone(),
                    nodes: vec![spec.nodes[i].id.clone()],
                    edges: Vec::new(),
                    code: node_code(i),
                    payload: None,
                    result: None,
                    effect: None,
                })
                .collect(),
            _ => spec
                .edges
                .iter()
                .enumerate()
                .take(MAX_STEPS)
                .map(|(i, e)| DiagramStep {
                    title: e
                        .label
                        .clone()
                        .unwrap_or_else(|| format!("{} → {}", label(e.from), label(e.to))),
                    detail: e
                        .label
                        .as_ref()
                        .map(|_| format!("{} → {}", label(e.from), label(e.to))),
                    nodes: vec![spec.nodes[e.from].id.clone(), spec.nodes[e.to].id.clone()],
                    edges: vec![layout.edges[i].id.clone()],
                    code: node_code(e.to).or_else(|| node_code(e.from)),
                    payload: e.payload.clone(),
                    result: None,
                    effect: e.effect,
                })
                .collect(),
        };
    }

    let find_node = |reference: &str| -> Option<usize> {
        let lower = reference.trim().to_lowercase();
        let slugged = slug(reference);
        spec.nodes.iter().position(|n| {
            n.id == reference.trim()
                || n.id.to_lowercase() == lower
                || n.label.to_lowercase() == lower
                || n.id == slugged
        })
    };
    let find_edge = |reference: &str| -> Option<usize> {
        let reference = reference.trim();
        if let Ok(i) = reference.trim_start_matches(['e', '#']).parse::<usize>() {
            return (i < spec.edges.len()).then_some(i);
        }
        if let Some(line) = parse_edge_line(reference) {
            let (from, to) = (find_node(&line.from)?, find_node(&line.to)?);
            return spec.edges.iter().position(|e| {
                (e.from == from && e.to == to) || (e.bidirectional && e.from == to && e.to == from)
            });
        }
        let lower = reference.to_lowercase();
        spec.edges
            .iter()
            .position(|e| e.label.as_ref().is_some_and(|l| l.to_lowercase() == lower))
    };

    steps
        .iter()
        .map(|step| {
            let mut nodes: Vec<usize> = step.nodes.iter().filter_map(|r| find_node(r)).collect();
            let edges: Vec<usize> = step.edges.iter().filter_map(|r| find_edge(r)).collect();
            for &e in &edges {
                for n in [spec.edges[e].from, spec.edges[e].to] {
                    if !nodes.contains(&n) {
                        nodes.push(n);
                    }
                }
            }
            let code = step
                .code
                .clone()
                .or_else(|| nodes.iter().rev().find_map(|&n| node_code(n)));
            // An edge's own payload / effect, when the step doesn't say.
            let from_edge =
                |f: &dyn Fn(&EdgeSpec) -> bool| edges.iter().find(|&&e| f(&spec.edges[e]));
            let payload = step.payload.clone().or_else(|| {
                from_edge(&|e| e.payload.is_some()).and_then(|&e| spec.edges[e].payload.clone())
            });
            let effect = step
                .effect
                .or_else(|| from_edge(&|e| e.effect.is_some()).and_then(|&e| spec.edges[e].effect));
            DiagramStep {
                title: step.title.clone(),
                detail: step.detail.clone(),
                nodes: nodes.iter().map(|&n| spec.nodes[n].id.clone()).collect(),
                edges: edges.iter().map(|&e| layout.edges[e].id.clone()).collect(),
                code,
                payload,
                result: step.result.clone(),
                effect,
            }
        })
        .collect()
}

/// If every edge leaves one node (and nothing else is connected), that node: a one-level
/// breakdown that reads best as cards.
fn shallow_tree_root(node_count: usize, edges: &[EdgeSpec]) -> Option<usize> {
    if edges.is_empty() {
        return (node_count > 1).then_some(0);
    }
    let root = edges[0].from;
    edges
        .iter()
        .all(|e| e.from == root && e.to != root)
        .then_some(root)
}

fn shape_named(name: &str) -> NodeShape {
    match name.trim().to_lowercase().as_str() {
        "pill" | "terminal" | "start" | "end" | "capsule" | "stadium" | "rounded" => {
            NodeShape::Pill
        }
        "diamond" | "decision" | "condition" | "choice" | "rhombus" | "question" | "if" => {
            NodeShape::Diamond
        }
        "circle" | "ellipse" | "oval" | "event" => NodeShape::Circle,
        "state" => NodeShape::State,
        "final" | "final-state" | "accept" => NodeShape::FinalState,
        "database" | "db" | "cylinder" | "store" | "storage" | "table" | "cache" => {
            NodeShape::Database
        }
        "card" => NodeShape::Card,
        _ => NodeShape::Box,
    }
}

/// Parse `path:10-20`, `path:10`, `path#L10-L20` or `path`.
pub fn parse_code_anchor(raw: &str) -> Option<CodeAnchor> {
    let raw = raw.trim().trim_matches('`').trim();
    let raw = raw.strip_prefix("./").unwrap_or(raw);
    if raw.is_empty() || raw.contains("://") {
        return None;
    }
    let lines = |spec: &str| -> Option<(u32, Option<u32>)> {
        let spec = spec.trim().trim_start_matches('L');
        let (a, b) = match spec.split_once('-') {
            Some((a, b)) => (a, Some(b.trim().trim_start_matches('L'))),
            None => (spec, None),
        };
        let start: u32 = a.trim().parse().ok()?;
        let end = match b {
            Some(b) => Some(b.parse::<u32>().ok()?),
            None => None,
        };
        Some((start, end))
    };
    let (path, range) = if let Some((path, spec)) = raw.split_once("#") {
        (path, lines(spec))
    } else if let Some((path, spec)) = raw.rsplit_once(':') {
        match lines(spec) {
            Some(range) => (path, Some(range)),
            None => (raw, None),
        }
    } else {
        (raw, None)
    };
    if path.is_empty() {
        return None;
    }
    let (start_line, end_line) = match range {
        Some((start, end)) => (Some(start), end.filter(|&e| e >= start)),
        None => (None, None),
    };
    Some(CodeAnchor {
        path: path.to_owned(),
        start_line,
        end_line,
        revision: None,
    })
}

fn code(object: &Map<String, Value>) -> Option<CodeAnchor> {
    let value = ["code", "ref", "source", "location", "file", "anchor"]
        .iter()
        .find_map(|k| object.get(*k))?;
    match value {
        Value::String(s) => parse_code_anchor(s),
        Value::Object(o) => {
            let path = text(o, &["path", "file"])?;
            let number = |keys: &[&str]| {
                keys.iter()
                    .find_map(|k| o.get(*k))
                    .and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()))
                    .and_then(|v| u32::try_from(v).ok())
            };
            let start_line = number(&["start", "line", "start_line", "from"]);
            let end_line = number(&["end", "end_line", "to"]);
            Some(CodeAnchor {
                path: path.trim_start_matches("./").to_owned(),
                start_line,
                end_line: end_line.filter(|&e| start_line.is_some_and(|s| e >= s)),
                revision: None,
            })
        }
        _ => None,
    }
}

fn change(object: &Map<String, Value>) -> Option<ChangeMark> {
    let value = text(object, &["change", "diff", "status", "changed"])?.to_lowercase();
    match value.trim() {
        "added" | "add" | "new" | "created" | "introduced" | "+" => Some(ChangeMark::Added),
        "removed" | "remove" | "deleted" | "delete" | "gone" | "dropped" | "-" => {
            Some(ChangeMark::Removed)
        }
        "changed" | "change" | "modified" | "updated" | "moved" | "renamed" | "~" | "true" => {
            Some(ChangeMark::Changed)
        }
        _ => None,
    }
}

fn payload(object: &Map<String, Value>) -> Option<String> {
    text(
        object,
        &["payload", "packet", "data", "carries", "message_data"],
    )
    .map(|s| clip(&s, MAX_PAYLOAD))
}

fn effect(object: &Map<String, Value>) -> Option<StepEffect> {
    text(
        object,
        &["effect", "transform", "action", "operation", "op"],
    )
    .and_then(|e| effect_named(&e))
}

pub(crate) fn effect_named(name: &str) -> Option<StepEffect> {
    let name = name.trim().to_lowercase().replace([' ', '-'], "_");
    Some(match name.as_str() {
        "encrypt" | "encryption" | "seal" | "cipher" | "tls" => StepEffect::Encrypt,
        "decrypt" | "decryption" | "unseal" | "open" => StepEffect::Decrypt,
        "hash" | "digest" | "checksum" => StepEffect::Hash,
        "sign" | "signature" => StepEffect::Sign,
        "verify" | "validate" | "check" | "authenticate" => StepEffect::Verify,
        "compress" | "gzip" | "zip" => StepEffect::Compress,
        "decompress" | "unzip" | "inflate" => StepEffect::Decompress,
        "encode" | "serialize" | "marshal" | "stringify" => StepEffect::Encode,
        "decode" | "deserialize" | "unmarshal" | "parse" => StepEffect::Decode,
        "fragment" | "split" | "chunk" | "segment" | "packetize" => StepEffect::Fragment,
        "reassemble" | "merge" | "join" | "combine" | "defragment" => StepEffect::Reassemble,
        "drop" | "dropped" | "lost" | "loss" | "timeout" | "reject" | "fail" | "error" => {
            StepEffect::Drop
        }
        "retry" | "retransmit" | "resend" | "backoff" => StepEffect::Retry,
        "query" | "select" | "read" | "lookup" | "fetch" | "get" => StepEffect::Query,
        "write" | "insert" | "update" | "commit" | "store" | "save" | "persist" => {
            StepEffect::Write
        }
        "cache_hit" | "hit" => StepEffect::CacheHit,
        "cache_miss" | "miss" => StepEffect::CacheMiss,
        "ack" | "acknowledge" | "response" | "reply" => StepEffect::Ack,
        "broadcast" | "fanout" | "fan_out" | "publish" | "multicast" => StepEffect::Broadcast,
        _ => return None,
    })
}

/// Domain presets for a node `role`: networking, crypto, data stores, compute.
#[derive(Clone, Copy)]
pub(crate) struct Role {
    pub icon: &'static str,
    pub shape: Option<NodeShape>,
    pub color: Option<&'static str>,
}

pub(crate) fn role_named(name: &str) -> Option<Role> {
    let name = name.trim().to_lowercase().replace([' ', '_'], "-");
    let role = |icon, shape, color| Some(Role { icon, shape, color });
    match name.as_str() {
        // People and clients.
        "user" | "person" | "actor" | "human" | "customer" => role("person", None, Some("gray")),
        "client" | "browser" | "frontend" | "web" | "web-client" | "ui" => {
            role("globe", None, Some("gray"))
        }
        "mobile" | "phone" | "ios" | "android" | "app" => role("iphone", None, Some("gray")),
        "desktop" | "cli" | "terminal" => role("desktopcomputer", None, Some("gray")),
        // Services.
        "server" | "backend" | "service" | "api" | "microservice" | "host" => {
            role("server.rack", None, Some("blue"))
        }
        "function" | "lambda" | "handler" | "endpoint" | "controller" => {
            role("function", None, Some("blue"))
        }
        "worker" | "job" | "cron" | "scheduler" | "consumer" => {
            role("gearshape.2", None, Some("green"))
        }
        "auth" | "identity" | "login" | "oauth" | "idp" | "authn" | "authz" => {
            role("person.badge.key", None, Some("blue"))
        }
        "llm" | "model" | "ai" | "agent" => role("brain", None, Some("pink")),
        // Networking.
        "gateway" | "api-gateway" | "proxy" | "reverse-proxy" | "ingress" | "edge" => {
            role("network", None, Some("teal"))
        }
        "load-balancer" | "lb" | "balancer" => role("arrow.triangle.branch", None, Some("teal")),
        "router" | "switch" | "network" | "internet" | "nic" | "link" => {
            role("point.3.connected.trianglepath.dotted", None, Some("teal"))
        }
        "firewall" | "waf" | "guard" => role("shield.lefthalf.filled", None, Some("red")),
        "dns" | "resolver" | "nameserver" => role("globe", None, Some("teal")),
        "cdn" => role("globe.americas", None, Some("teal")),
        "socket" | "port" | "tcp" | "udp" | "connection" => {
            role("cable.connector", None, Some("teal"))
        }
        // Crypto.
        "key" | "secret" | "vault" | "kms" | "keystore" | "private-key" | "public-key" => {
            role("key", None, Some("yellow"))
        }
        "cert" | "certificate" | "ca" | "pki" => role("checkmark.seal", None, Some("green")),
        "cipher" | "encryption" | "encrypt" | "crypto" | "aes" | "tls" => {
            role("lock", None, Some("purple"))
        }
        "hash" | "digest" | "hmac" => role("number", None, Some("purple")),
        "signature" | "signer" => role("signature", None, Some("purple")),
        "token" | "jwt" | "session" | "cookie" => role("ticket", None, Some("orange")),
        // Data.
        "database" | "db" | "sql" | "postgres" | "mysql" | "sqlite" | "table" => {
            role("cylinder", Some(NodeShape::Database), Some("purple"))
        }
        "cache" | "redis" | "memcached" => role("bolt", Some(NodeShape::Database), Some("orange")),
        "index" | "btree" | "b-tree" => role("list.number", None, Some("purple")),
        "queue" | "topic" | "stream" | "broker" | "kafka" | "bus" | "mq" => {
            role("tray.2", None, Some("yellow"))
        }
        "storage" | "bucket" | "blob" | "s3" | "disk" | "filesystem" => {
            role("externaldrive", Some(NodeShape::Database), Some("gray"))
        }
        "file" | "config" | "document" => role("doc.text", None, Some("gray")),
        "planner" | "optimizer" | "parser" | "compiler" | "executor" | "engine" => {
            role("cpu", None, Some("blue"))
        }
        "log" | "logger" | "metrics" | "monitoring" | "telemetry" => {
            role("chart.bar", None, Some("gray"))
        }
        "email" | "mail" | "notification" | "webhook" => role("envelope", None, Some("orange")),
        // Systems.
        "cpu" | "thread" | "process" | "core" => role("cpu", None, Some("blue")),
        "memory" | "ram" | "buffer" | "heap" | "stack" => role("memorychip", None, Some("green")),
        "lock" | "mutex" | "semaphore" => role("lock", None, Some("orange")),
        "decision" | "condition" | "branch" => role(
            "arrow.triangle.branch",
            Some(NodeShape::Diamond),
            Some("orange"),
        ),
        "start" | "end" | "entry" | "exit" => role("play", Some(NodeShape::Pill), None),
        _ => None,
    }
}

/// A number, or a string starting with one ("120ms", "1.5 s").
fn number(object: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| match object.get(*k)? {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => {
                let s = s.trim();
                let end = s
                    .char_indices()
                    .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && c == '-')))
                    .map_or(s.len(), |(i, _)| i);
                s[..end].parse().ok()
            }
            _ => None,
        })
        .filter(|v: &f64| v.is_finite())
}

fn flag(object: &Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .any(|k| object.get(*k).and_then(Value::as_bool).unwrap_or(false))
}

fn color(object: &Map<String, Value>) -> Option<String> {
    text(object, &["color", "colour", "tint", "accent"]).map(|c| c.to_lowercase())
}

fn node_id(node: &Map<String, Value>) -> Option<String> {
    node.get("id")
        .or_else(|| node.get("key"))
        .and_then(scalar)
        .filter(|s| !s.is_empty())
}

fn array<'a>(object: &'a Map<String, Value>, keys: &[&str]) -> &'a [Value] {
    keys.iter()
        .find_map(|k| object.get(*k).and_then(Value::as_array))
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn text(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| object.get(*k).and_then(scalar))
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

pub(crate) fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// Remove a surrounding Markdown fence, if the agent pasted one in.
fn strip_fence(source: &str) -> &str {
    let trimmed = source.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let body = rest.split_once('\n').map_or("", |(_, body)| body);
    body.trim_end().strip_suffix("```").unwrap_or(body)
}

/// Drop `//` and `/* */` comments and trailing commas, which agents sometimes write.
fn relax_json(source: &str) -> String {
    drop_trailing_commas(&strip_comments(source))
}

/// Calls `f` for each character with whether it is inside a string literal.
fn scan(source: &str, mut f: impl FnMut(usize, &[char], bool) -> usize) {
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        let was_in_string = in_string;
        if in_string {
            if c == '\\' {
                i += f(i, &chars, true).max(2);
                continue;
            }
            if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        }
        i += f(i, &chars, was_in_string).max(1);
    }
}

fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    scan(source, |i, chars, in_string| {
        let c = chars[i];
        if !in_string && c == '/' && chars.get(i + 1) == Some(&'/') {
            return chars[i..]
                .iter()
                .position(|&c| c == '\n')
                .unwrap_or(chars.len() - i);
        }
        if !in_string && c == '/' && chars.get(i + 1) == Some(&'*') {
            let end = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '/')
                .map_or(chars.len(), |j| j + 2);
            return end - i;
        }
        if in_string && c == '\\' {
            out.extend(chars[i..(i + 2).min(chars.len())].iter());
            return 2;
        }
        out.push(c);
        1
    });
    out
}

fn drop_trailing_commas(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    scan(source, |i, chars, in_string| {
        let c = chars[i];
        if in_string && c == '\\' {
            out.extend(chars[i..(i + 2).min(chars.len())].iter());
            return 2;
        }
        if !in_string && c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some('}' | ']')) {
                return 1;
            }
        }
        out.push(c);
        1
    });
    out
}
