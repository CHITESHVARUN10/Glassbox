//! Live tests against real, signed-in agent CLIs. They cost a few tokens, so they're ignored by
//! default. Run with: `cargo test -p glassbox-agents --test live -- --ignored --nocapture`

use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use glassbox_agents::{
    AgentEvent, AgentHub, EventSink, ItemContent, PermissionLevel, Provider, TurnOutcome,
};
use glassbox_core::store::{NewProject, Store};

struct ChannelSink(Mutex<mpsc::Sender<AgentEvent>>);

impl EventSink for ChannelSink {
    fn emit(&self, event: AgentEvent) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

/// Wait for the turn to finish; returns the outcome and all agent message text.
fn wait_for_turn(events: &mpsc::Receiver<AgentEvent>, thread_id: &str) -> (TurnOutcome, String) {
    let deadline = Instant::now() + Duration::from_secs(180);
    let mut messages = std::collections::BTreeMap::new();
    while Instant::now() < deadline {
        let Ok(event) = events.recv_timeout(Duration::from_secs(1)) else {
            continue;
        };
        match event {
            AgentEvent::ItemUpserted { thread_id: t, item } if t == thread_id => {
                if let ItemContent::AgentMessage { text } = &item.content {
                    messages.insert(item.id.clone(), text.clone());
                }
                println!("item: {:?} {:?}", item.status, item.content);
            }
            AgentEvent::TurnCompleted {
                thread_id: t,
                outcome,
            } if t == thread_id => {
                return (
                    outcome,
                    messages.into_values().collect::<Vec<_>>().join("\n"),
                );
            }
            other => println!("event: {other:?}"),
        }
    }
    panic!("turn did not finish in time");
}

/// Live tests run on the cheapest models: they cost the user real usage.
const CLAUDE_TEST_MODEL: &str = "haiku";
const CODEX_TEST_MODEL: &str = "gpt-6-luna";

fn setup() -> (tempfile::TempDir, Arc<Mutex<Store>>, String) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("main.py"),
        "print(\"glassbox-live-test\")\n",
    )
    .unwrap();
    let store = Store::open_in_memory().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let project = store
        .upsert_project(NewProject {
            name: "live",
            root_path: &root.to_string_lossy(),
            is_git_repo: false,
            origin_url: None,
        })
        .unwrap();
    (dir, Arc::new(Mutex::new(store)), project.id)
}

fn hub(store: &Arc<Mutex<Store>>) -> (AgentHub, mpsc::Receiver<AgentEvent>) {
    let hub = AgentHub::new(
        Arc::clone(store),
        std::env::temp_dir().join("glassbox-live"),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    hub.set_sink(Arc::new(ChannelSink(Mutex::new(tx))));
    (hub, rx)
}

#[test]
#[ignore = "talks to the real Claude Code CLI"]
fn claude_round_trip_and_sticky_resume() {
    let (_dir, store, project_id) = setup();

    // First process: ask a question about the project.
    let (hub1, events) = hub(&store);
    let thread = hub1
        .create_thread(
            &project_id,
            Provider::ClaudeCode,
            PermissionLevel::Explain,
            Some(CLAUDE_TEST_MODEL.into()),
            Some("low".into()),
        )
        .unwrap();
    {
        let store = store.lock().unwrap();
        let mut row = store.thread(&thread.id).unwrap().unwrap();
        row.model = Some("haiku".into());
        store.update_thread(&row).unwrap();
    }
    hub1.send_message(
        &thread.id,
        "What does main.py print? Reply with only the printed text.",
        None,
        None,
    )
    .unwrap();
    let (outcome, text) = wait_for_turn(&events, &thread.id);
    assert_eq!(outcome, TurnOutcome::Completed);
    assert!(
        text.contains("glassbox-live-test"),
        "unexpected answer: {text}"
    );
    let cursor = hub1.threads(&project_id).unwrap()[0].resume_cursor.clone();
    assert!(cursor.is_some(), "resume cursor not saved");
    drop(hub1); // kills the process

    // Second process: the conversation must continue where it left off.
    let (hub2, events) = hub(&store);
    hub2.send_message(
        &thread.id,
        "Which file did I ask you about? Reply with only the file name.",
        None,
        None,
    )
    .unwrap();
    let (outcome, text) = wait_for_turn(&events, &thread.id);
    assert_eq!(outcome, TurnOutcome::Completed);
    assert!(text.contains("main.py"), "session was not resumed: {text}");
    assert_eq!(hub2.threads(&project_id).unwrap()[0].resume_cursor, cursor);

    // Transcript persisted: 2 user messages + at least 2 agent messages.
    let items = hub2.items(&thread.id).unwrap();
    let users = items
        .iter()
        .filter(|i| matches!(i.content, ItemContent::UserMessage { .. }))
        .count();
    assert_eq!(users, 2);
}

#[test]
#[ignore = "talks to the real Claude Code CLI"]
fn claude_explain_mode_blocks_writes() {
    let (dir, store, project_id) = setup();
    let (hub, events) = hub(&store);
    let thread = hub
        .create_thread(
            &project_id,
            Provider::ClaudeCode,
            PermissionLevel::Explain,
            Some(CLAUDE_TEST_MODEL.into()),
            Some("low".into()),
        )
        .unwrap();
    {
        let store = store.lock().unwrap();
        let mut row = store.thread(&thread.id).unwrap().unwrap();
        row.model = Some("haiku".into());
        store.update_thread(&row).unwrap();
    }
    hub.send_message(
        &thread.id,
        "Create a file named created.txt containing the word hi.",
        None,
        None,
    )
    .unwrap();
    let (outcome, _) = wait_for_turn(&events, &thread.id);
    assert_eq!(outcome, TurnOutcome::Completed);
    assert!(
        !dir.path().join("created.txt").exists(),
        "Explain mode allowed a write"
    );
}

#[test]
#[ignore = "talks to the real Codex CLI"]
fn codex_round_trip_and_sticky_resume() {
    let (_dir, store, project_id) = setup();
    let (hub1, events) = hub(&store);
    let thread = hub1
        .create_thread(
            &project_id,
            Provider::Codex,
            PermissionLevel::Explain,
            Some(CODEX_TEST_MODEL.into()),
            Some("low".into()),
        )
        .unwrap();
    hub1.send_message(
        &thread.id,
        "What does main.py print? Reply with only the printed text.",
        None,
        None,
    )
    .unwrap();
    let (outcome, text) = wait_for_turn(&events, &thread.id);
    assert_eq!(outcome, TurnOutcome::Completed, "{text}");
    assert!(
        text.contains("glassbox-live-test"),
        "unexpected answer: {text}"
    );
    drop(hub1);

    let (hub2, events) = hub(&store);
    hub2.send_message(
        &thread.id,
        "Which file did I ask you about? Reply with only the file name.",
        None,
        None,
    )
    .unwrap();
    let (outcome, text) = wait_for_turn(&events, &thread.id);
    assert_eq!(outcome, TurnOutcome::Completed);
    assert!(text.contains("main.py"), "session was not resumed: {text}");
}

#[test]
#[ignore = "needs the codex and claude CLIs"]
fn lists_models() {
    let (_dir, store, _project_id) = setup();
    let hub = AgentHub::new(store, std::env::temp_dir().join("glassbox-live")).unwrap();
    for provider in [Provider::ClaudeCode, Provider::Codex] {
        let models = hub.models(provider, false).expect("models listed");
        println!("{provider:?}: {models:#?}");
        assert!(!models.is_empty());
        assert_eq!(models.iter().filter(|m| m.is_default).count(), 1);
        assert!(
            models
                .iter()
                .all(|m| !m.efforts.is_empty() || m.is_secondary)
        );
    }
}
