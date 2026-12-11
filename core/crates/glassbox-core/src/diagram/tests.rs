use super::*;

fn node<'a>(d: &'a DiagramLayout, id: &str) -> &'a NodeLayout {
    d.nodes.iter().find(|n| n.id == id).expect(id)
}

fn edge<'a>(d: &'a DiagramLayout, from: &str, to: &str, label: &str) -> &'a EdgeLayout {
    d.edges
        .iter()
        .find(|e| e.from == from && e.to == to && e.label.as_deref() == Some(label))
        .expect(label)
}

/// Invariants every layout must hold: nodes don't overlap, everything is on the canvas, and edges
/// are orthogonal polylines.
fn assert_well_formed(d: &DiagramLayout) {
    for (i, a) in d.nodes.iter().enumerate() {
        assert!(a.x >= 0.0 && a.y >= 0.0, "{} off canvas", a.id);
        assert!(
            a.right() <= d.width && a.bottom() <= d.height,
            "{} off canvas",
            a.id
        );
        for b in &d.nodes[i + 1..] {
            let overlap =
                a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
            assert!(!overlap, "{} overlaps {}", a.id, b.id);
        }
    }
    for e in &d.edges {
        assert!(e.points.len() >= 2, "{} has no route", e.id);
        for p in &e.points {
            assert!(p.x >= 0.0 && p.y >= 0.0 && p.x <= d.width && p.y <= d.height);
        }
        for w in e.points.windows(2) {
            assert!(
                (w[0].x - w[1].x).abs() < 0.01 || (w[0].y - w[1].y).abs() < 0.01,
                "{} has a diagonal segment",
                e.id
            );
        }
    }
}

#[test]
fn agent_environment_loop() {
    let d = layout(
        r#"{
          "title": "Agent–environment loop",
          "nodes": [
            {"id": "agent", "label": "Agent", "icon": "robot", "color": "blue"},
            {"id": "env", "label": "Environment", "detail": "Responds to actions", "color": "green"}
          ],
          "edges": [
            {"from": "agent", "to": "env", "label": "Action Aₜ", "color": "blue"},
            {"from": "env", "to": "agent", "label": "State Sₜ₊₁", "color": "green"},
            {"from": "env", "to": "agent", "label": "Reward Rₜ₊₁", "color": "orange"}
          ]
        }"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Flow);
    assert_well_formed(&d);
    let (agent, env) = (node(&d, "agent"), node(&d, "env"));
    assert!(agent.bottom() < env.y, "agent sits above the environment");

    let action = edge(&d, "agent", "env", "Action Aₜ");
    assert_eq!(action.points.len(), 2, "the action drops straight down");

    // The two feedback edges loop around opposite sides.
    let state = edge(&d, "env", "agent", "State Sₜ₊₁");
    let reward = edge(&d, "env", "agent", "Reward Rₜ₊₁");
    let lane_x = |e: &EdgeLayout| e.points[1].x;
    let right = agent.right().max(env.right());
    let left = agent.x.min(env.x);
    assert!(lane_x(state) > right);
    assert!(lane_x(reward) < left);
    assert_eq!(state.label_align, LabelAlign::Leading);
    assert_eq!(reward.label_align, LabelAlign::Trailing);

    // Without authored steps, each edge is a step.
    assert!(!d.has_authored_steps);
    assert_eq!(d.steps.len(), 3);
    assert_eq!(d.steps[0].edges, ["e0"]);
}

#[test]
fn flowchart_with_decision() {
    let d = layout(
        r#"{
          "nodes": [
            "Identify initial state and goal",
            "Select best applicable action",
            "Apply action and generate new state",
            {"id": "goal", "label": "Goal achieved?", "color": "orange"},
            {"id": "done", "label": "Successful plan", "color": "green", "shape": "pill"}
          ],
          "edges": [
            "Identify initial state and goal -> Select best applicable action",
            "Select best applicable action -> Apply action and generate new state",
            "Apply action and generate new state -> goal",
            {"from": "goal", "to": "Select best applicable action", "label": "No", "color": "red"},
            {"from": "goal", "to": "done", "label": "Yes", "color": "green"}
          ]
        }"#,
    )
    .unwrap();
    assert_well_formed(&d);
    let goal = node(&d, "goal");
    assert_eq!(goal.shape, NodeShape::Diamond, "questions become decisions");
    assert_eq!(node(&d, "done").shape, NodeShape::Pill);

    let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids[0], "identify-initial-state-and-goal");
    // Ranks follow the flow top to bottom.
    let ys: Vec<f64> = d.nodes.iter().map(|n| n.y).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "{ys:?}");

    let no = edge(&d, "goal", "select-best-applicable-action", "No");
    assert!(
        no.points.len() == 4,
        "the loop back is routed around the side"
    );
    assert!(
        (no.points[0].x - goal.right()).abs() < 1.0,
        "leaves the diamond vertex"
    );
    let yes = edge(&d, "goal", "done", "Yes");
    assert_eq!(yes.points.len(), 2, "yes drops straight down");
}

#[test]
fn topic_cards() {
    let d = layout(
        r#"{
          "layout": "hierarchy",
          "nodes": [
            {"id": "root", "label": "Planning in Artificial Intelligence"},
            {"id": "kb", "label": "Knowledge-Based Agent Planning", "detail": "States, actions, goals, STRIPS, PDDL", "icon": "brain", "color": "blue"},
            {"id": "po", "label": "Partial Order Planning", "detail": "Flexible ordering of actions", "icon": "arrow.triangle.branch", "color": "green"},
            {"id": "hp", "label": "Hierarchical Planning", "detail": "Dividing complex tasks into subtasks", "icon": "hierarchy", "color": "purple"},
            {"id": "cp", "label": "Conditional Planning", "detail": "Different plans for different conditions", "icon": "branch", "color": "orange"}
          ],
          "edges": ["root -> kb", "root -> po", "root -> hp", "root -> cp"]
        }"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Cards);
    assert_well_formed(&d);
    assert_eq!(d.nodes[0].shape, NodeShape::Header);
    let cards = &d.nodes[1..];
    assert!(cards.iter().all(|c| c.shape == NodeShape::Card));
    // 2 × 2 grid.
    assert_eq!(cards[0].y, cards[1].y);
    assert!(cards[2].y > cards[0].y);
    assert_eq!(cards[0].x, cards[2].x);
    // Stem, bar and two drops.
    assert_eq!(d.guides.len(), 4);
    assert_eq!(d.steps.len(), 4);
    assert_eq!(d.steps[0].title, "Knowledge-Based Agent Planning");
}

#[test]
fn sequence_messages_run_down_in_order() {
    let d = layout(
        r#"{
          "type": "sequence",
          "participants": ["Browser", "API", {"id": "db", "label": "Postgres", "code": "src/db.rs:10-30"}],
          "messages": [
            {"from": "Browser", "to": "API", "label": "POST /login"},
            {"from": "API", "to": "db", "label": "SELECT user"},
            {"from": "API", "to": "API", "label": "verify password"},
            {"from": "API", "to": "Browser", "label": "200 + session cookie", "style": "dashed"}
          ]
        }"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Sequence);
    assert_well_formed(&d);
    let xs: Vec<f64> = d.nodes.iter().map(|n| n.x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]));
    let ys: Vec<f64> = d.edges.iter().map(|e| e.points[0].y).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "{ys:?}");
    assert_eq!(d.edges[2].points.len(), 4, "self message loops");
    assert!(d.edges[3].dashed);
    assert_eq!(d.guides.len(), 3);
    // The step for "SELECT user" points at the database code.
    assert_eq!(d.steps[1].code.as_ref().unwrap().path, "src/db.rs");
}

#[test]
fn left_to_right_flows_run_across() {
    let d = layout(
        r#"{"direction": "LR", "nodes": ["Client", "Gateway", "Service", "Database"],
            "edges": ["Client -> Gateway: HTTPS", "Gateway -> Service", "Service -> Database: SQL"]}"#,
    )
    .unwrap();
    assert_well_formed(&d);
    let xs: Vec<f64> = d.nodes.iter().map(|n| n.x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
    let https = edge(&d, "client", "gateway", "HTTPS");
    assert_eq!(
        https.label_align,
        LabelAlign::Center,
        "labels sit above horizontal edges"
    );
}

#[test]
fn branching_flows_and_groups_stay_tidy() {
    let d = layout(
        r#"{
          "nodes": [
            {"id": "req", "label": "Request"},
            {"id": "auth", "label": "Auth middleware", "group": "Server"},
            {"id": "cache", "label": "Cache", "shape": "database", "group": "Server"},
            {"id": "handler", "label": "Handler", "group": "Server"},
            {"id": "db", "label": "Postgres", "shape": "db"},
            {"id": "resp", "label": "Response", "shape": "pill"}
          ],
          "edges": [
            {"from": "req", "to": "auth"},
            {"from": "auth", "to": "cache", "label": "hit?"},
            {"from": "auth", "to": "handler", "label": "miss"},
            {"from": "handler", "to": "db"},
            {"from": "cache", "to": "resp"},
            {"from": "db", "to": "resp"},
            {"from": "req", "to": "resp", "label": "401", "style": "dashed"}
          ]
        }"#,
    )
    .unwrap();
    assert_well_formed(&d);
    assert_eq!(d.groups.len(), 1);
    let group = &d.groups[0];
    for id in ["auth", "cache", "handler"] {
        let n = node(&d, id);
        assert!(n.x >= group.x && n.right() <= group.x + group.width);
    }
    // The long dashed edge goes around instead of through the middle.
    let skip = edge(&d, "req", "resp", "401");
    assert!(skip.dashed);
    assert_eq!(node(&d, "db").shape, NodeShape::Database);
}

#[test]
fn lenient_input() {
    let d = layout(
        r#"
        // agents sometimes comment
        {
          "nodes": [{"label": "Parser"}, "Lexer",],
          "links": [
            {"source": "Lexer", "target": "Parser", "label": "tokens"},
            {"source": "Parser", "target": "AST builder"}, /* creates a node */
          ],
          "steps": [
            {"title": "Tokenize", "nodes": ["lexer"], "code": "src/lexer.rs#L4-L20"},
            {"title": "Parse", "edges": ["Lexer -> Parser"]},
            "AST builder"
          ],
        }"#,
    )
    .unwrap();
    let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["parser", "lexer", "ast-builder"]);
    assert!(d.has_authored_steps);
    assert_eq!(d.steps.len(), 3);
    let tokenize = d.steps[0].code.as_ref().unwrap();
    assert_eq!(
        (
            tokenize.path.as_str(),
            tokenize.start_line,
            tokenize.end_line
        ),
        ("src/lexer.rs", Some(4), Some(20))
    );
    assert_eq!(d.steps[1].edges, ["e0"]);
    assert_eq!(d.steps[1].nodes, ["lexer", "parser"]);
    assert_eq!(d.steps[2].nodes, ["ast-builder"]);
}

#[test]
fn comments_and_commas_inside_strings_are_kept() {
    let d = layout(r#"{"nodes": [{"id": "a", "label": "see https://x.dev, }", "detail": "say \"hi,\" // no"}]}"#)
        .unwrap();
    assert_eq!(d.nodes[0].label, "see https://x.dev, }");
    assert_eq!(d.nodes[0].detail.as_deref(), Some("say \"hi,\" // no"));
}

#[test]
fn code_anchors() {
    let anchor = |s| parse_code_anchor(s).map(|a| (a.path, a.start_line, a.end_line));
    assert_eq!(
        anchor("src/a.rs:10-20"),
        Some(("src/a.rs".into(), Some(10), Some(20)))
    );
    assert_eq!(
        anchor("`./src/a.rs:7`"),
        Some(("src/a.rs".into(), Some(7), None))
    );
    assert_eq!(anchor("src/a.rs"), Some(("src/a.rs".into(), None, None)));
    assert_eq!(
        anchor("src/a.rs:20-10"),
        Some(("src/a.rs".into(), Some(20), None))
    );
    assert_eq!(anchor("https://example.com"), None);
}

#[test]
fn errors() {
    assert_eq!(
        layout(r#"{"nodes": [{"id": "a", "label": "Agen"#),
        Err(DiagramError::Incomplete)
    );
    assert_eq!(layout("  "), Err(DiagramError::Incomplete));
    assert!(matches!(layout("[1, 2]"), Err(DiagramError::Invalid(_))));
    assert!(matches!(
        layout(r#"{"nodes": []}"#),
        Err(DiagramError::Invalid(_))
    ));
    assert!(matches!(
        layout(r#"{"nodes": [}"#),
        Err(DiagramError::Invalid(_))
    ));
}

#[test]
fn domain_roles_and_packet_effects() {
    let d = layout(
        r#"{"title": "TLS request", "nodes": [
            {"id": "c", "label": "Client", "role": "browser"},
            {"id": "lb", "label": "Load balancer", "role": "load balancer"},
            {"id": "db", "label": "Orders", "type": "database", "color": "green"},
            {"id": "k", "label": "Session key", "role": "key", "icon": "key.fill"}],
          "edges": [
            {"from": "c", "to": "lb", "label": "HTTPS", "payload": "GET /orders", "effect": "encrypt"},
            {"from": "lb", "to": "db", "effect": "SELECT", "change": "added"}],
          "steps": [
            {"title": "Encrypt", "edges": ["c->lb"], "result": "TLS record"},
            {"title": "Query", "edges": ["lb->db"], "payload": "SELECT * FROM orders", "effect": "cache miss"}]}"#,
    )
    .unwrap();
    let c = node(&d, "c");
    assert_eq!(
        (c.icon.as_deref(), c.color.as_deref()),
        (Some("globe"), Some("gray"))
    );
    assert_eq!(
        node(&d, "lb").icon.as_deref(),
        Some("arrow.triangle.branch")
    );
    // Role presets fill in; explicit fields win.
    let db = node(&d, "db");
    assert_eq!(db.shape, NodeShape::Database);
    assert_eq!(db.color.as_deref(), Some("green"));
    assert_eq!(node(&d, "k").icon.as_deref(), Some("key.fill"));

    // Steps take the edge's payload/effect unless they set their own.
    assert_eq!(d.steps[0].payload.as_deref(), Some("GET /orders"));
    assert_eq!(d.steps[0].effect, Some(StepEffect::Encrypt));
    assert_eq!(d.steps[0].result.as_deref(), Some("TLS record"));
    assert_eq!(d.steps[1].payload.as_deref(), Some("SELECT * FROM orders"));
    assert_eq!(d.steps[1].effect, Some(StepEffect::CacheMiss));
    assert_eq!(d.edges[1].change, Some(ChangeMark::Added));
    assert_eq!(d.edges[0].change, None);
}

/// Nodes inside the canvas and not overlapping (for layouts whose edges may be curved).
fn assert_nodes_fit(d: &DiagramLayout) {
    for (i, a) in d.nodes.iter().enumerate() {
        assert!(a.x >= 0.0 && a.y >= 0.0, "{} off canvas", a.id);
        assert!(
            a.right() <= d.width + 0.5 && a.bottom() <= d.height + 0.5,
            "{} off canvas",
            a.id
        );
        for b in &d.nodes[i + 1..] {
            let overlap =
                a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
            assert!(!overlap, "{} overlaps {}", a.id, b.id);
        }
    }
}

#[test]
fn state_machines_get_a_start_marker_and_a_tour() {
    let d = layout(
        r#"{"type": "state machine", "title": "Connection",
          "initial": "idle",
          "nodes": [{"id": "closed", "final": true}, {"id": "idle"}, {"id": "open"}, {"id": "retry", "label": "Retry?"}],
          "edges": ["idle -> open: connect", "open -> idle: drop", "open -> closed: close", "idle -> retry: fail"]}"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::State);
    assert_eq!(d.initial.as_deref(), Some("idle"));
    assert_eq!(node(&d, "idle").shape, NodeShape::State);
    assert_eq!(node(&d, "closed").shape, NodeShape::FinalState);
    assert_eq!(node(&d, "retry").shape, NodeShape::Diamond);
    let start = node(&d, state::START_ID);
    assert_eq!(start.shape, NodeShape::Initial);
    // The marker comes before the first state (across or down, whichever fits better).
    let idle = node(&d, "idle");
    assert!(start.x + start.width <= idle.x || start.y + start.height <= idle.y);
    assert_eq!(d.edges.last().unwrap().to, "idle");
    // The tour starts at the marker and takes every transition once.
    assert_eq!(d.steps[0].title, "Start in idle");
    assert_eq!(d.steps.len(), 5);
    assert_eq!(d.steps[1].title, "connect");
    assert!(!d.has_authored_steps);
    assert_well_formed(&d);
}

#[test]
fn layers_stack_with_headers() {
    let d = layout(
        r#"{"layout": "layers", "title": "Sending a request",
          "nodes": [
            {"id": "app", "label": "Application", "detail": "HTTP request", "header": "HTTP"},
            {"id": "tls", "label": "TLS", "header": "TLS"},
            {"id": "tcp", "label": "Transport", "header": "TCP"},
            {"id": "ip", "label": "Network", "header": "IP"}],
          "edges": [{"from": "app", "to": "ip", "label": "send()"}]}"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Layers);
    let (app, ip) = (node(&d, "app"), node(&d, "ip"));
    assert!(app.y < ip.y && app.width == ip.width && app.x == ip.x);
    assert_eq!(app.shape, NodeShape::Layer);
    assert_eq!(node(&d, "tcp").header.as_deref(), Some("TCP"));
    // The link runs down the right side.
    assert!(d.edges[0].points.iter().all(|p| p.x >= app.right()));
    assert_well_formed(&d);
}

#[test]
fn timelines_place_spans_on_an_axis() {
    let d = layout(
        r#"{"type": "waterfall", "unit": "ms",
          "nodes": [
            {"id": "dns", "label": "DNS lookup", "start": 0, "end": 20},
            {"id": "tcp", "label": "TCP handshake", "start": 20, "duration": 30},
            {"id": "ttfb", "label": "First byte", "at": "90ms"},
            {"id": "body", "label": "Download", "start": 90, "end": 140}],
          "edges": ["dns -> tcp"]}"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Timeline);
    let axis = d.axis.as_ref().unwrap();
    assert_eq!((axis.t0, axis.t1), (0.0, 140.0));
    assert_eq!(axis.unit.as_deref(), Some("ms"));
    let (dns, tcp) = (node(&d, "dns"), node(&d, "tcp"));
    assert_eq!(dns.shape, NodeShape::Span);
    assert_eq!((tcp.start, tcp.end), (Some(20.0), Some(50.0)));
    // Spans start where their time maps on the axis, each on its own row.
    let x_at = |t: f64| axis.x0 + (t - axis.t0) / (axis.t1 - axis.t0) * (axis.x1 - axis.x0);
    assert!((tcp.x - x_at(20.0)).abs() < 1.0);
    assert!(tcp.y > dns.y);
    assert_eq!(node(&d, "ttfb").shape, NodeShape::Event);
    assert!(
        d.labels
            .iter()
            .any(|l| l.style == LabelStyle::Tick && l.text == "0 ms")
    );
    assert!(
        d.labels
            .iter()
            .any(|l| l.style == LabelStyle::Lane && l.text == "DNS lookup")
    );
    // Played in time order.
    let order: Vec<&str> = d.steps.iter().map(|s| s.nodes[0].as_str()).collect();
    assert_eq!(order, ["dns", "tcp", "ttfb", "body"]);
    assert_nodes_fit(&d);
}

#[test]
fn timeline_phases_share_one_row_and_times_imply_a_timeline() {
    let d = layout(
        r#"{"nodes": [{"label": "Mount", "duration": 2}, {"label": "Update", "duration": 5}, {"label": "Unmount", "duration": 1}]}"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Timeline);
    let ys: Vec<f64> = d.nodes.iter().map(|n| n.y).collect();
    assert!(ys.iter().all(|&y| y == ys[0]));
    assert_eq!(d.nodes[2].start, Some(7.0));
    assert!(d.labels.iter().all(|l| l.style != LabelStyle::Lane));
    assert_nodes_fit(&d);
}

#[test]
fn mind_maps_radiate_with_colored_branches() {
    let d = layout(
        r#"{"type": "mindmap", "title": "Caching",
          "nodes": ["Caching", "Where", "Browser", "CDN", "Server", "Policies", "TTL", "LRU", "Invalidation"],
          "edges": ["Caching -> Where", "Where -> Browser", "Where -> CDN", "Where -> Server",
                    "Caching -> Policies", "Policies -> TTL", "Policies -> LRU", "LRU -> TTL: evicts"]}"#,
    )
    .unwrap();
    assert_eq!(d.kind, DiagramKind::Radial);
    let root = node(&d, "caching");
    assert_eq!(root.shape, NodeShape::Topic);
    assert_eq!(node(&d, "where").shape, NodeShape::Branch);
    assert_eq!(node(&d, "cdn").shape, NodeShape::Pill);
    assert_eq!(node(&d, "cdn").parent.as_deref(), Some("where"));
    // Each branch has its own colour, inherited by its children.
    assert_ne!(node(&d, "where").color, node(&d, "policies").color);
    assert_eq!(node(&d, "cdn").color, node(&d, "where").color);
    // The unconnected node still hangs off the topic.
    assert_eq!(node(&d, "invalidation").parent.as_deref(), Some("caching"));
    assert!(d.edges.iter().all(|e| e.curved));
    // The cross link is dashed with an arrow; branches aren't.
    assert!(edge(&d, "lru", "ttl", "evicts").dashed);
    assert!(!d.edges[0].dashed && !d.edges[0].arrow_end);
    assert_eq!(d.steps[0].title, "Where");
    assert_nodes_fit(&d);
}

#[test]
fn scenarios_offer_alternative_walkthroughs() {
    let d = layout(
        r#"{"nodes": ["App", "Cache", "DB"],
          "edges": ["App -> Cache: get", "Cache -> App: hit", "Cache -> DB: miss", "DB -> App: rows"],
          "scenarios": [
            {"name": "Cache hit", "steps": [{"title": "Ask the cache", "edges": ["App->Cache"]}, {"title": "Hit", "edges": ["Cache->App"]}]},
            {"name": "Cache miss", "detail": "Cold start", "steps": [{"title": "Ask", "edges": ["App->Cache"]}, {"title": "Miss", "edges": ["Cache->DB"]}, {"title": "Rows", "edges": ["DB->App"]}]},
            {"name": "Empty", "steps": []}]}"#,
    )
    .unwrap();
    assert_eq!(d.scenarios.len(), 2);
    assert_eq!(d.scenarios[1].name, "Cache miss");
    assert_eq!(d.scenarios[1].detail.as_deref(), Some("Cold start"));
    assert_eq!(d.scenarios[1].steps[1].edges, ["e2"]);
    // Without top-level steps, the first scenario plays by default.
    assert_eq!(d.steps, d.scenarios[0].steps);
    assert!(d.has_authored_steps);
}

#[test]
fn mind_map_cross_links_back_dont_steal_branches() {
    let layout = layout(
        r#"{"layout": "mindmap", "nodes": ["Auth", "Sessions", "OAuth", "Tokens"],
            "edges": ["Auth -> Sessions", "Auth -> OAuth", "OAuth -> Tokens", "Tokens -> Sessions"]}"#,
    )
    .unwrap();
    let parent = |id: &str| {
        layout
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .parent
            .clone()
    };
    assert_eq!(parent("tokens").as_deref(), Some("oauth"));
    assert_eq!(parent("sessions").as_deref(), Some("auth"));
}
