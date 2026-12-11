//! Compare diagrams: two versions of a system (e.g. before and after a commit) side by side.
//!
//! ```json
//! {"title": "Login flow: v1 → v2", "before": {"rev": "a1b2c3d", "nodes": […], "edges": […]},
//!  "after": {"rev": "e4f5a6b", "nodes": […], "edges": […]}}
//! ```
//!
//! Both sides are ordinary diagrams. Nodes are matched by id (then label); what exists only
//! after is marked added, only before removed, and a node whose label or detail differs is
//! marked changed (explicit `"change"` fields win). Without authored steps, the walkthrough is
//! one step per change.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::{
    ChangeMark, DiagramError, DiagramLayout, DiagramStep, GroupLayout, layout_spec, normalize,
    spec::{self, Spec},
};

pub(crate) const BEFORE: &str = "before:";
pub(crate) const AFTER: &str = "after:";

const PAD: f64 = 22.0;
const LABEL_SPACE: f64 = 26.0;
const GAP: f64 = 48.0;
const MAX_STEPS: usize = 40;

type Object = Map<String, Value>;

/// The two sides, if this is a compare diagram.
pub(crate) fn sides(object: &Object) -> Option<(&Object, &Object)> {
    let side = |keys: &[&str]| keys.iter().find_map(|k| object.get(*k)?.as_object());
    Some((
        side(&["before", "old", "base", "previous", "from"])?,
        side(&["after", "new", "head", "current", "to"])?,
    ))
}

pub(crate) fn layout(
    top: &Map<String, Value>,
    before_object: &Map<String, Value>,
    after_object: &Map<String, Value>,
    aspect: Option<f64>,
) -> Result<DiagramLayout, DiagramError> {
    let side_error = |name: &str, e: DiagramError| match e {
        DiagramError::Invalid(message) => DiagramError::Invalid(format!("`{name}`: {message}")),
        other => other,
    };
    let mut before = spec::build(before_object).map_err(|e| side_error("before", e))?;
    let mut after = spec::build(after_object).map_err(|e| side_error("after", e))?;
    let before_rev = revision(before_object);
    let after_rev = revision(after_object);
    set_revision(&mut before, before_rev.as_deref());
    set_revision(&mut after, after_rev.as_deref());
    let matches = mark_changes(&mut before, &mut after);

    let mut left = layout_spec(&before);
    let mut right = layout_spec(&after);
    let side_steps = right.steps.clone();
    prefix(&mut left, BEFORE);
    prefix(&mut right, AFTER);

    // Side by side or stacked: whichever draws larger in the viewport (a wide one by default).
    let frame_w = |d: &DiagramLayout| d.width + 2.0 * PAD;
    let frame_h = |d: &DiagramLayout| d.height + 2.0 * PAD + LABEL_SPACE;
    let side_by_side = (
        frame_w(&left) + GAP + frame_w(&right),
        frame_h(&left).max(frame_h(&right)),
    );
    let stacked = (
        frame_w(&left).max(frame_w(&right)),
        frame_h(&left) + GAP + frame_h(&right),
    );
    let aspect = aspect.filter(|a| a.is_finite() && *a > 0.05).unwrap_or(1.6);
    // Scale that fits a viewport of height 1 and width `aspect`.
    let fit = |(w, h): (f64, f64)| (aspect / w).min(1.0 / h);
    let horizontal = fit(side_by_side) >= fit(stacked);
    let (dx, dy) = if horizontal {
        (left.width + 2.0 * PAD + GAP, 0.0)
    } else {
        (0.0, left.height + 2.0 * PAD + LABEL_SPACE + GAP)
    };
    shift(&mut left, PAD, PAD + LABEL_SPACE);
    shift(&mut right, PAD + dx, PAD + LABEL_SPACE + dy);

    let frame = |d: &DiagramLayout, x: f64, y: f64, label: String, color: &str| GroupLayout {
        label: Some(label),
        color: Some(color.to_owned()),
        x,
        y,
        width: d.width + 2.0 * PAD,
        height: d.height + 2.0 * PAD + LABEL_SPACE,
    };
    let side_label = |name: &str, object: &Map<String, Value>, rev: Option<&str>| {
        let title = ["label", "title", "name"]
            .iter()
            .find_map(|k| object.get(*k)?.as_str())
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let rev = rev.map(|r| r.chars().take(7).collect::<String>());
        // "Before (MD5)" already says which side it is.
        let (name, title) = match title {
            Some(t) if t.to_lowercase().starts_with(&name.to_lowercase()) => (t, None),
            other => (name, other),
        };
        match (title, rev) {
            (Some(t), Some(r)) => format!("{name} · {t} · {r}"),
            (Some(t), None) => format!("{name} · {t}"),
            (None, Some(r)) => format!("{name} · {r}"),
            (None, None) => name.to_owned(),
        }
    };
    let groups = vec![
        frame(
            &left,
            0.0,
            0.0,
            side_label("Before", before_object, before_rev.as_deref()),
            "gray",
        ),
        frame(
            &right,
            dx,
            dy,
            side_label("After", after_object, after_rev.as_deref()),
            "blue",
        ),
    ];

    let authored = top
        .get("steps")
        .or_else(|| top.get("walkthrough"))
        .and_then(Value::as_array)
        .is_some_and(|s| !s.is_empty());
    let steps = if authored {
        authored_steps(top, &left, &right)
    } else {
        let changes = change_steps(&before, &after, &left, &right, &matches);
        if changes.is_empty() {
            side_steps
                .into_iter()
                .map(|s| prefix_step(s, AFTER))
                .collect()
        } else {
            changes
        }
    };

    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| top.get(*k)?.as_str())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    };
    let mut diagram = DiagramLayout {
        kind: after.kind,
        title: text(&["title", "name", "heading"]),
        caption: text(&["caption", "subtitle", "description", "summary"]),
        width: 0.0,
        height: 0.0,
        has_authored_steps: !steps.is_empty(),
        is_compare: true,
        nodes: left.nodes.into_iter().chain(right.nodes).collect(),
        edges: left.edges.into_iter().chain(right.edges).collect(),
        groups: groups
            .into_iter()
            .chain(left.groups)
            .chain(right.groups)
            .collect(),
        guides: left.guides.into_iter().chain(right.guides).collect(),
        steps,
        labels: left.labels.into_iter().chain(right.labels).collect(),
        axis: None,
        initial: None,
        scenarios: Vec::new(),
    };
    normalize(&mut diagram);
    Ok(diagram)
}

/// The side's commit, when it names one (hex only, so it can be passed to git safely).
fn revision(object: &Map<String, Value>) -> Option<String> {
    ["rev", "commit", "sha", "ref", "revision"]
        .iter()
        .find_map(|k| object.get(*k)?.as_str())
        .map(str::trim)
        .filter(|r| (4..=64).contains(&r.len()) && r.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_owned)
}

fn set_revision(spec: &mut Spec, rev: Option<&str>) {
    let Some(rev) = rev else { return };
    let anchors = spec
        .nodes
        .iter_mut()
        .filter_map(|n| n.code.as_mut())
        .chain(spec.steps.iter_mut().filter_map(|s| s.code.as_mut()));
    for anchor in anchors {
        anchor.revision = Some(rev.to_owned());
    }
}

/// Match nodes across the sides and mark what changed. Returns before index → after index.
fn mark_changes(before: &mut Spec, after: &mut Spec) -> HashMap<usize, usize> {
    let mut matches = HashMap::new();
    let mut taken = HashSet::new();
    for (i, node) in before.nodes.iter().enumerate() {
        let by_id = after.nodes.iter().position(|n| n.id == node.id);
        let found = by_id.or_else(|| {
            let label = node.label.to_lowercase();
            after
                .nodes
                .iter()
                .enumerate()
                .position(|(j, n)| !taken.contains(&j) && n.label.to_lowercase() == label)
        });
        if let Some(j) = found.filter(|j| !taken.contains(j)) {
            taken.insert(j);
            matches.insert(i, j);
        }
    }
    for (i, node) in before.nodes.iter_mut().enumerate() {
        if node.change.is_none() && !matches.contains_key(&i) {
            node.change = Some(ChangeMark::Removed);
        }
    }
    let matched_after: HashMap<usize, usize> = matches.iter().map(|(&b, &a)| (a, b)).collect();
    for (j, node) in after.nodes.iter_mut().enumerate() {
        if node.change.is_some() {
            continue;
        }
        node.change = match matched_after.get(&j) {
            None => Some(ChangeMark::Added),
            Some(&i) => {
                let old = &before.nodes[i];
                (old.label != node.label || old.detail != node.detail)
                    .then_some(ChangeMark::Changed)
            }
        };
    }
    // A node marked changed on one side reads as changed on both.
    for (&i, &j) in &matches {
        let changed = |c: Option<ChangeMark>| c == Some(ChangeMark::Changed);
        if changed(before.nodes[i].change) || changed(after.nodes[j].change) {
            before.nodes[i].change = Some(ChangeMark::Changed);
            after.nodes[j].change = Some(ChangeMark::Changed);
        }
    }

    // Edges by their (matched) endpoints.
    let before_keys: HashSet<(usize, usize)> = before
        .edges
        .iter()
        .filter_map(|e| Some((*matches.get(&e.from)?, *matches.get(&e.to)?)))
        .collect();
    let after_keys: HashSet<(usize, usize)> = after.edges.iter().map(|e| (e.from, e.to)).collect();
    for edge in &mut before.edges {
        let key = matches.get(&edge.from).zip(matches.get(&edge.to));
        if edge.change.is_none() && !key.is_some_and(|(&a, &b)| after_keys.contains(&(a, b))) {
            edge.change = Some(ChangeMark::Removed);
        }
    }
    for edge in &mut after.edges {
        if edge.change.is_none() && !before_keys.contains(&(edge.from, edge.to)) {
            edge.change = Some(ChangeMark::Added);
        }
    }
    matches
}

fn prefix(diagram: &mut DiagramLayout, prefix: &str) {
    for node in &mut diagram.nodes {
        node.id = format!("{prefix}{}", node.id);
        if let Some(parent) = node.parent.as_mut() {
            *parent = format!("{prefix}{parent}");
        }
    }
    for edge in &mut diagram.edges {
        edge.id = format!("{prefix}{}", edge.id);
        edge.from = format!("{prefix}{}", edge.from);
        edge.to = format!("{prefix}{}", edge.to);
    }
}

fn prefix_step(mut step: DiagramStep, prefix: &str) -> DiagramStep {
    step.nodes = step.nodes.iter().map(|n| format!("{prefix}{n}")).collect();
    step.edges = step.edges.iter().map(|e| format!("{prefix}{e}")).collect();
    step
}

fn shift(diagram: &mut DiagramLayout, dx: f64, dy: f64) {
    for n in &mut diagram.nodes {
        n.x += dx;
        n.y += dy;
    }
    for g in &mut diagram.groups {
        g.x += dx;
        g.y += dy;
    }
    for e in &mut diagram.edges {
        for p in &mut e.points {
            p.x += dx;
            p.y += dy;
        }
        if let Some(at) = e.label_at.as_mut() {
            at.x += dx;
            at.y += dy;
        }
    }
    for g in &mut diagram.guides {
        for p in &mut g.points {
            p.x += dx;
            p.y += dy;
        }
    }
    for l in &mut diagram.labels {
        l.at.x += dx;
        l.at.y += dy;
    }
}

/// One step per change: removed, then changed, then added nodes, then new and removed links
/// between nodes that exist on both sides.
fn change_steps(
    before: &Spec,
    after: &Spec,
    left: &DiagramLayout,
    right: &DiagramLayout,
    matches: &HashMap<usize, usize>,
) -> Vec<DiagramStep> {
    let mut steps = Vec::new();
    let step =
        |title: String, detail: Option<String>, nodes: Vec<String>, edges: Vec<String>, code| {
            DiagramStep {
                title,
                detail,
                nodes,
                edges,
                code,
                payload: None,
                result: None,
                effect: None,
            }
        };
    let both_detail = |old: &spec::NodeSpec, new: &spec::NodeSpec| match (&old.detail, &new.detail)
    {
        (Some(a), Some(b)) if a != b => Some(format!("Was: {a}\nNow: {b}")),
        (None, Some(b)) => Some(b.clone()),
        (Some(a), None) => Some(format!("Was: {a}")),
        _ if old.label != new.label => Some(format!("Renamed from “{}”.", old.label)),
        _ => None,
    };
    for (i, node) in before.nodes.iter().enumerate() {
        if node.change == Some(ChangeMark::Removed) {
            steps.push(step(
                format!("Removed: {}", node.label),
                node.detail.clone(),
                vec![format!("{BEFORE}{}", node.id)],
                Vec::new(),
                node.code.clone(),
            ));
        } else if let Some(&j) = matches.get(&i)
            && node.change == Some(ChangeMark::Changed)
        {
            let new = &after.nodes[j];
            steps.push(step(
                format!("Changed: {}", new.label),
                both_detail(node, new),
                vec![format!("{BEFORE}{}", node.id), format!("{AFTER}{}", new.id)],
                Vec::new(),
                new.code.clone().or_else(|| node.code.clone()),
            ));
        }
    }
    for node in &after.nodes {
        if node.change == Some(ChangeMark::Added) {
            steps.push(step(
                format!("Added: {}", node.label),
                node.detail.clone(),
                vec![format!("{AFTER}{}", node.id)],
                Vec::new(),
                node.code.clone(),
            ));
        }
    }
    let endpoint_added = |e: &spec::EdgeSpec| {
        after.nodes[e.from].change == Some(ChangeMark::Added)
            || after.nodes[e.to].change == Some(ChangeMark::Added)
    };
    for (k, edge) in after.edges.iter().enumerate() {
        if edge.change == Some(ChangeMark::Added) && !endpoint_added(edge) {
            let (from, to) = (&after.nodes[edge.from].label, &after.nodes[edge.to].label);
            steps.push(step(
                format!("New link: {from} → {to}"),
                edge.label.clone(),
                vec![right.edges[k].from.clone(), right.edges[k].to.clone()],
                vec![right.edges[k].id.clone()],
                None,
            ));
        }
    }
    let endpoint_removed = |e: &spec::EdgeSpec| {
        before.nodes[e.from].change == Some(ChangeMark::Removed)
            || before.nodes[e.to].change == Some(ChangeMark::Removed)
    };
    for (k, edge) in before.edges.iter().enumerate() {
        if edge.change == Some(ChangeMark::Removed) && !endpoint_removed(edge) {
            let (from, to) = (&before.nodes[edge.from].label, &before.nodes[edge.to].label);
            steps.push(step(
                format!("Removed link: {from} → {to}"),
                edge.label.clone(),
                vec![left.edges[k].from.clone(), left.edges[k].to.clone()],
                vec![left.edges[k].id.clone()],
                None,
            ));
        }
    }
    steps.truncate(MAX_STEPS);
    steps
}

/// Top-level steps: node references light the node on both sides (or the side named with a
/// `before:` / `after:` prefix); edge references (`a->b`) light matching edges on both sides.
fn authored_steps(
    top: &Map<String, Value>,
    left: &DiagramLayout,
    right: &DiagramLayout,
) -> Vec<DiagramStep> {
    let all_nodes = || left.nodes.iter().chain(&right.nodes);
    let find_nodes = |reference: &str| -> Vec<String> {
        let reference = reference.trim();
        if reference.starts_with(BEFORE) || reference.starts_with(AFTER) {
            return all_nodes()
                .filter(|n| n.id == reference)
                .map(|n| n.id.clone())
                .collect();
        }
        let lower = reference.to_lowercase();
        let slug = spec::slug(reference);
        all_nodes()
            .filter(|n| {
                let bare = n.id.trim_start_matches(BEFORE).trim_start_matches(AFTER);
                bare == reference
                    || bare.to_lowercase() == lower
                    || n.label.to_lowercase() == lower
                    || bare == slug
            })
            .map(|n| n.id.clone())
            .collect()
    };
    let find_edges = |reference: &str| -> Vec<String> {
        let Some((from, to)) = reference
            .split_once("->")
            .or_else(|| reference.split_once('→'))
        else {
            return Vec::new();
        };
        let (from, to) = (find_nodes(from), find_nodes(to));
        left.edges
            .iter()
            .chain(&right.edges)
            .filter(|e| from.contains(&e.from) && to.contains(&e.to))
            .map(|e| e.id.clone())
            .collect()
    };
    let steps = top
        .get("steps")
        .or_else(|| top.get("walkthrough"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    steps
        .iter()
        .take(MAX_STEPS)
        .filter_map(|value| {
            let object = value.as_object()?;
            let text = |keys: &[&str]| {
                keys.iter()
                    .find_map(|k| object.get(*k)?.as_str())
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            };
            let list = |keys: &[&str]| -> Vec<String> {
                keys.iter()
                    .find_map(|k| object.get(*k)?.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let title = text(&["title", "label", "name", "text"])?;
            let mut nodes: Vec<String> = list(&["nodes", "highlight", "focus"])
                .iter()
                .chain(text(&["node", "at"]).iter())
                .flat_map(|r| find_nodes(r))
                .collect();
            let edges: Vec<String> = list(&["edges", "links", "arrows"])
                .iter()
                .chain(text(&["edge", "link"]).iter())
                .flat_map(|r| find_edges(r))
                .collect();
            for edge in left.edges.iter().chain(&right.edges) {
                if edges.contains(&edge.id) {
                    for end in [&edge.from, &edge.to] {
                        if !nodes.contains(end) {
                            nodes.push(end.clone());
                        }
                    }
                }
            }
            let code = text(&["code", "ref", "location"])
                .and_then(|c| spec::parse_code_anchor(&c))
                .or_else(|| {
                    nodes.iter().rev().find_map(|id| {
                        all_nodes()
                            .find(|n| &n.id == id)
                            .and_then(|n| n.code.clone())
                    })
                });
            Some(DiagramStep {
                title,
                detail: text(&["detail", "description", "body", "note"]),
                nodes,
                edges,
                code,
                payload: text(&["payload", "packet", "data"]),
                result: text(&["result", "becomes"]),
                effect: text(&["effect", "transform", "action"])
                    .and_then(|e| spec::effect_named(&e)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;

    const SOURCE: &str = r#"{
      "title": "Login: v1 → v2",
      "before": {"rev": "a1b2c3d4", "label": "v1", "nodes": [
          {"id": "client", "label": "Browser"},
          {"id": "api", "label": "API", "detail": "Checks password", "code": "src/api.rs:10-20"},
          {"id": "db", "label": "Users", "shape": "database"},
          {"id": "md5", "label": "MD5 hash"}],
        "edges": ["client -> api: POST /login", "api -> md5", "api -> db"]},
      "after": {"nodes": [
          {"id": "client", "label": "Browser"},
          {"id": "api", "label": "API", "detail": "Checks password and 2FA"},
          {"id": "db", "label": "Users", "shape": "database"},
          {"id": "argon", "label": "Argon2 hash", "role": "hash"},
          {"id": "otp", "label": "OTP check"}],
        "edges": ["client -> api: POST /login", "api -> argon", "api -> db", "api -> otp", "client -> db"]}
    }"#;

    #[test]
    fn compares_two_versions() {
        let d = layout(SOURCE).unwrap();
        assert!(d.is_compare);
        assert_eq!(d.title.as_deref(), Some("Login: v1 → v2"));
        assert_eq!(d.nodes.len(), 9);
        let node = |id: &str| d.nodes.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node("before:md5").change, Some(ChangeMark::Removed));
        assert_eq!(node("after:argon").change, Some(ChangeMark::Added));
        assert_eq!(node("after:argon").icon.as_deref(), Some("number"));
        assert_eq!(node("before:api").change, Some(ChangeMark::Changed));
        assert_eq!(node("after:api").change, Some(ChangeMark::Changed));
        assert_eq!(node("after:client").change, None);
        // The before side's code refers to its commit.
        assert_eq!(
            node("before:api")
                .code
                .as_ref()
                .unwrap()
                .revision
                .as_deref(),
            Some("a1b2c3d4")
        );

        // Two framed sides, labelled.
        assert!(
            d.groups[0]
                .label
                .as_deref()
                .unwrap()
                .starts_with("Before · v1 · a1b2c3d")
        );
        assert_eq!(d.groups[1].label.as_deref(), Some("After"));
        let named =
            layout(&SOURCE.replace("\"label\": \"v1\"", "\"label\": \"Before (MD5)\"")).unwrap();
        assert_eq!(
            named.groups[0].label.as_deref(),
            Some("Before (MD5) · a1b2c3d")
        );
        let (l, r) = (&d.groups[0], &d.groups[1]);
        assert!(
            l.x + l.width <= r.x || l.y + l.height <= r.y,
            "sides overlap"
        );
        for n in &d.nodes {
            let g = if n.id.starts_with("before:") { l } else { r };
            assert!(
                n.x >= g.x && n.x + n.width <= g.x + g.width,
                "{} outside its side",
                n.id
            );
        }

        // Edge marks: the new client -> db link is added; api -> md5 removed.
        let edge = |from: &str, to: &str| {
            d.edges
                .iter()
                .find(|e| e.from == from && e.to == to)
                .unwrap()
        };
        assert_eq!(
            edge("after:client", "after:db").change,
            Some(ChangeMark::Added)
        );
        assert_eq!(
            edge("before:api", "before:md5").change,
            Some(ChangeMark::Removed)
        );
        assert_eq!(edge("after:client", "after:api").change, None);

        // One step per change, autoplayed.
        let titles: Vec<&str> = d.steps.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Changed: API",
                "Removed: MD5 hash",
                "Added: Argon2 hash",
                "Added: OTP check",
                "New link: Browser → Users"
            ]
        );
        assert!(d.has_authored_steps);
        assert_eq!(d.steps[0].nodes, ["before:api", "after:api"]);
        assert!(
            d.steps[0]
                .detail
                .as_deref()
                .unwrap()
                .contains("Now: Checks password and 2FA")
        );
    }

    #[test]
    fn authored_steps_light_both_sides() {
        let source = SOURCE.replacen(
            "\"title\": \"Login: v1 → v2\",",
            "\"title\": \"t\", \"steps\": [{\"title\": \"Login\", \"edges\": [\"client->api\"]}, {\"title\": \"New hash\", \"nodes\": [\"after:argon\"], \"effect\": \"hash\", \"payload\": \"password\"}],",
            1,
        );
        let d = layout(&source).unwrap();
        assert_eq!(d.steps.len(), 2);
        assert_eq!(d.steps[0].edges.len(), 2, "{:?}", d.steps[0]);
        assert!(d.steps[0].nodes.contains(&"before:client".to_owned()));
        assert!(d.steps[0].nodes.contains(&"after:api".to_owned()));
        assert_eq!(d.steps[1].nodes, ["after:argon"]);
        assert_eq!(d.steps[1].effect, Some(StepEffect::Hash));
        assert_eq!(d.steps[1].payload.as_deref(), Some("password"));
    }

    #[test]
    fn orientation_follows_viewport() {
        let wide = layout_fitting(SOURCE, Some(2.5)).unwrap();
        let tall = layout_fitting(SOURCE, Some(0.5)).unwrap();
        let (a, b) = (&wide.groups[0], &wide.groups[1]);
        assert!(a.x + a.width <= b.x, "wide viewport: side by side");
        let (a, b) = (&tall.groups[0], &tall.groups[1]);
        assert!(a.y + a.height <= b.y, "tall viewport: stacked");
        assert!(tall.height > tall.width);
    }

    #[test]
    fn bad_side_is_reported() {
        let err = layout(r#"{"before": {"nodes": []}, "after": {"nodes": ["a"]}}"#).unwrap_err();
        assert!(matches!(err, DiagramError::Invalid(m) if m.starts_with("`before`")));
    }
}
