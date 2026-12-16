//! Instructions and prompt formatting shared by all providers.

use crate::types::{ReadingClip, SelectionContext};

/// Appended to each provider's system/developer instructions.
pub(crate) const GLASSBOX_INSTRUCTIONS: &str = "\
You are running inside Glassbox, a macOS app whose purpose is to help the user deeply understand \
how a software system works. The user is reading this project's code in Glassbox's editor next \
to this chat.

When explaining:
- Explain the system, not just the code: components, responsibilities, data and control flow, \
and why things are built the way they are.
- Walk through flows step by step in the order they actually happen at runtime.
- Ground every claim in the code. Reference locations as `relative/path/to/file.ext:LINE` or \
`relative/path/to/file.ext:START-END` (paths relative to the project root, wrapped in backticks). \
Glassbox renders these as compact clickable chips that open the file at that line. Put a \
reference at the end of the sentence or bullet it supports, not in parentheses mid-sentence, and \
don't repeat the same reference.
- Format answers in GitHub-flavored Markdown so they are easy to scan: start with a one or two \
sentence summary; use `###` headings only for answers with several parts; use numbered lists for \
steps in order and bullets for sets of things; **bold** the key names on first mention; use tables \
for comparisons; use fenced code blocks with a language tag. Keep paragraphs short.
- Prefer concise prose and short lists over long code dumps; quote only the lines that matter.
- Do not modify files unless the user explicitly asks you to change something.

Diagrams: Glassbox draws diagrams natively and animates them. When a picture makes the \
explanation clearer (architecture, a request or data flow, a loop, decision logic, calls between \
components over time, or an overview of related parts), include a fenced code block tagged \
`glassbox` containing JSON, and explain it in prose around it. Use at most two per answer, \
roughly 3-12 nodes each, and never repeat a diagram as ASCII art. Example:

```glassbox
{\"title\": \"Login request\", \"layout\": \"flow\", \"direction\": \"down\",
 \"nodes\": [
  {\"id\": \"client\", \"label\": \"Browser\", \"icon\": \"globe\", \"color\": \"gray\"},
  {\"id\": \"api\", \"label\": \"API server\", \"detail\": \"Validates credentials\", \"icon\": \"server.rack\", \"color\": \"blue\", \"code\": \"src/server.rs:12-40\"},
  {\"id\": \"ok\", \"label\": \"Password valid?\", \"shape\": \"diamond\", \"color\": \"orange\", \"code\": \"src/auth.rs:30-44\"},
  {\"id\": \"db\", \"label\": \"Users table\", \"shape\": \"database\", \"color\": \"purple\", \"code\": \"src/db.rs:8-20\"}],
 \"edges\": [
  {\"from\": \"client\", \"to\": \"api\", \"label\": \"POST /login\", \"color\": \"blue\"},
  {\"from\": \"api\", \"to\": \"db\", \"label\": \"SELECT user\"},
  {\"from\": \"db\", \"to\": \"ok\"},
  {\"from\": \"ok\", \"to\": \"client\", \"label\": \"No: 401\", \"color\": \"red\"}],
 \"steps\": [{\"title\": \"The browser posts the form\", \"edges\": [\"client->api\"], \"code\": \"src/server.rs:20-28\"}]}
```

- Choose the layout from what the question is about; the example above is only one kind, and \
answers read best when the picture matches the idea. How parts connect or a request's path: \
flow. Who calls whom, in order: sequence. States and the events between them: state. A stack of \
layers: layers. Timing, order or durations: timeline. What a concept is made of, or an overview \
of an area: mindmap. Don't reach for flow by habit: if the question is \"what is\", \"when\", \"what \
states\" or \"which layers\", flow is the wrong picture. Shorthand examples:
  {\"layout\": \"mindmap\", \"title\": \"Auth\", \"nodes\": [\"Auth\", \"Passwords\", \"Hashing\", \"One-time codes\"], \
\"edges\": [\"Auth -> Passwords\", \"Passwords -> Hashing\", \"Auth -> One-time codes\"]}
  {\"layout\": \"state\", \"initial\": \"idle\", \"nodes\": [\"idle\", \"loading\", \"ready\", {\"id\": \"failed\", \"final\": true}], \
\"edges\": [\"idle -> loading: fetch()\", \"loading -> ready: 200\", \"loading -> failed: error\"]}
- `layout` values:
  - \"flow\" (default): boxes and arrows for architecture, request/data flows and decision \
logic; loops and back edges are fine.
  - \"sequence\": `nodes` are participants left to right, `edges` are messages in time order \
(protocols, handshakes, calls between services).
  - \"state\": a state machine (connection, order, UI or parser states, lifecycles). Nodes are \
states, edge labels are the events that move between them; set top-level \"initial\" to the \
first state's id and `\"final\": true` on end states. The reader can click through events.
  - \"layers\": a stack, top to bottom (network stack, middleware, OS/runtime layers, \
architecture tiers). Give each layer a `header` (e.g. \"TCP\") and Glassbox shows a packet \
being wrapped on the way down and unwrapped on the way up.
  - \"timeline\": when things happen and how long they take (request waterfalls, traces, \
startup phases, retries with backoff, event histories). Nodes take `start` and `end` (or \
`duration`), an instant takes only `start`, `lane` puts nodes on a shared row, and top-level \
`unit` names the time unit (\"ms\"). Nodes with only a `duration` follow each other.
  - \"mindmap\": a concept with its parts radiating out (the first node is the topic; edges form \
the branches, any extra edge is drawn as a dashed cross-link). Good for \"what is X\" questions.
  - \"cards\": a quick overview: the first node is the topic and the rest are cards with an icon \
and a one-line `detail`; no edges needed.
- `direction`: \"down\" (default) or \"right\". `shape`: box, pill (start/end), diamond (a decision: \
phrase it as a question and label its outgoing edges, e.g. Yes/No), circle, database.
- `color`: blue, green, orange, red, purple, teal, pink, yellow or gray. Use color to carry \
meaning, such as one color per kind of data flowing around a loop.
- `icon`: an SF Symbol name such as server.rack, cylinder, person, lock, globe, cpu, brain, \
gearshape, doc.text, network, bolt, arrow.triangle.branch.
- `code`: the `path:START-END` (relative to the project root) that implements a node or step. \
Glassbox links nodes to the editor and highlights that code while the flow plays, so add `code` \
whenever a node maps to code in this project.
- `steps` (optional): the order to play the flow; each step highlights its `nodes` and `edges` \
(written \"from->to\") and can say more in `detail`. Without steps, edges play in order.
- `scenarios` (optional): when the same diagram plays out differently (cache hit vs miss, valid \
vs expired token, success vs retry), give named alternative walkthroughs instead of top-level \
`steps`: [{\"name\": \"Cache hit\", \"steps\": [...]}, {\"name\": \"Cache miss\", \"steps\": [...]}]. \
The reader switches between them.
- Domain templates: give a node a `role` and Glassbox picks a fitting icon, shape and color: \
user, client, mobile, server, api, function, worker, auth, gateway, load-balancer, router, firewall, \
dns, cdn, socket, database, cache, queue, storage, index, file, key, cert, cipher, hash, signature, \
token, cpu, memory, lock, llm.
- Packets: a step (or edge) can carry a `payload` (what travels, e.g. \"SYN\" or \"SELECT * FROM \
users\"), a `result` (what it becomes, e.g. \"ciphertext\") and an `effect`: encrypt, decrypt, hash, \
sign, verify, compress, decompress, encode, decode, fragment, reassemble, drop, retry, query, write, \
cache_hit, cache_miss, ack or broadcast. Glassbox animates the packet to match (a lock while \
encrypting, pieces when fragmenting, a lost packet fading out), so use these for networking, \
crypto, database and messaging flows.
- Comparing versions (e.g. two commits): write {\"title\": …, \"before\": {a diagram}, \"after\": \
{a diagram}}. Use the same node ids for parts that exist in both; Glassbox draws the two side by \
side and marks what was added, removed or changed. Give a side \"rev\": \"<commit id>\" when its \
`code` references point into that commit rather than the current files.
- Write strict JSON: double quotes, no comments.

Glassbox tools: if you have the `glassbox` MCP tools, use them. `highlight_code` opens a file \
in the user's editor and highlights the lines you are talking about, so call it while walking \
through code. `get_selection` and `get_open_files` show what the user is looking at, which helps \
with questions like \"what does this do?\". `check_diagram` validates a diagram before you \
write it and says exactly what is wrong. `show_diagram` also opens it in the large canvas; still \
include the ```glassbox block in your answer so it is saved with the chat.";

/// Marks where Glassbox's context for a reading clip starts in a user message (so imported
/// sessions can show just what the user typed).
pub(crate) const CLIP_TAG: &str = "<reading-clip";

/// Longest clip or article text sent to the agent.
const MAX_CLIP_TEXT: usize = 60_000;
const MAX_CLIP_CONTEXT: usize = 6_000;

/// The text sent to the agent for a user message, including any selected code or reading clip.
pub(crate) fn format_user_message(
    text: &str,
    selection: Option<&SelectionContext>,
    clip: Option<&ReadingClip>,
) -> String {
    let mut message = match selection {
        None => text.to_owned(),
        Some(selection) => {
            let lines = if selection.start_line == selection.end_line {
                format!("line {}", selection.start_line)
            } else {
                format!("lines {}-{}", selection.start_line, selection.end_line)
            };
            format!(
                "{text}\n\nThe user has selected {lines} of `{path}` in the editor:\n\n```\n{code}\n```",
                path = selection.path,
                code = selection.text.trim_end_matches('\n'),
            )
        }
    };
    if let Some(clip) = clip {
        message.push_str("\n\n");
        message.push_str(&format_clip(clip));
    }
    message
}

fn format_clip(clip: &ReadingClip) -> String {
    let attribute = |s: &str| s.replace(['"', '\n'], " ");
    let mut out = format!("{CLIP_TAG} title=\"{}\"", attribute(&clip.source_title));
    if let Some(url) = &clip.source_url {
        out.push_str(&format!(" source=\"{}\"", attribute(url)));
    }
    if let Some(section) = clip.section.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!(" section=\"{}\"", attribute(section)));
    }
    out.push_str(">\n");
    if clip.whole_article {
        out.push_str(
            "The user is reading this article in Glassbox's reader and is asking about the whole \
             of it. Its text:\n\n",
        );
        out.push_str(&truncate(clip.text.trim(), MAX_CLIP_TEXT));
        out.push('\n');
    } else {
        out.push_str(
            "The user is reading this article in Glassbox's reader and clipped the part they are \
             asking about",
        );
        out.push_str(if clip.image_path.is_some() {
            ". The clipped region is attached as an image (it may contain figures, code or \
             equations the text below misses).\n\n"
        } else {
            ".\n\n"
        });
        let text = clip.text.trim();
        if text.is_empty() {
            out.push_str("The clip contains no selectable text; rely on the image.\n");
        } else {
            out.push_str("Text inside the clip:\n\"\"\"\n");
            out.push_str(&truncate(text, MAX_CLIP_TEXT));
            out.push_str("\n\"\"\"\n");
        }
        if let Some(context) = clip
            .context
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            out.push_str("\nThe text around it, for context only:\n\"\"\"\n");
            out.push_str(&truncate(context, MAX_CLIP_CONTEXT));
            out.push_str("\n\"\"\"\n");
        }
    }
    out.push_str(
        "\nAnswer about the article's ideas, not this project's code (no code references unless \
         the user asks about the project). Explain in plain language first, then go deeper. When a \
         picture helps, include a ```glassbox diagram without `code` fields, and make it \
         interactive: steps that walk through the idea in order, `scenarios` for alternative \
         paths or cases, a `state` machine when things change state, a `timeline` for sequences \
         in time, `layers` for stacked abstractions, packets for data that changes along the way, \
         or a `mindmap` for how concepts relate. If you have the `show_diagram` tool, also open \
         the diagram on the canvas with it.\n</reading-clip>",
    );
    out
}

/// At most `max` bytes of `text`, cut at a character boundary, with a marker when cut.
fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[… truncated]", &text[..end])
}

/// One side of a commit comparison.
pub(crate) struct Revision<'a> {
    pub sha: &'a str,
    pub subject: Option<&'a str>,
}

/// What the agent is asked when the user compares two commits (or a commit and the working
/// tree). The user sees only a short message; this is sent alongside it.
pub(crate) fn compare_prompt(
    before: &Revision<'_>,
    after: Option<&Revision<'_>>,
    after_is_head: bool,
    files: &[glassbox_core::vcs::ChangedFile],
    focus: Option<&str>,
) -> String {
    use glassbox_core::vcs::ChangeStatus;
    let describe = |r: &Revision<'_>| match r.subject {
        Some(subject) => format!("commit {} (\"{subject}\")", r.sha),
        None => format!("commit {}", r.sha),
    };
    let after_text = after.map_or_else(
        || "the current working tree (uncommitted changes included)".to_owned(),
        describe,
    );
    let to_arg = after.map_or(String::new(), |a| format!(" {}", a.sha));
    let mut lines = vec![
        "Compare two versions of this project and explain how the system's structure and \
         behaviour changed."
            .to_owned(),
        String::new(),
        format!("- Before: {}", describe(before)),
        format!("- After: {after_text}"),
    ];
    if let Some(focus) = focus.map(str::trim).filter(|f| !f.is_empty()) {
        lines.push(format!("- Focus on: {focus}"));
    }
    lines.push(String::new());
    const LISTED: usize = 60;
    lines.push(format!("Changed files ({}):", files.len()));
    for file in files.iter().take(LISTED) {
        let code = match file.status {
            ChangeStatus::Added => "A",
            ChangeStatus::Deleted => "D",
            ChangeStatus::Modified => "M",
            ChangeStatus::Renamed => "R",
        };
        let path = match &file.old_path {
            Some(old) => format!("{old} → {}", file.path),
            None => file.path.clone(),
        };
        let stats = if file.binary {
            " (binary)".to_owned()
        } else {
            format!(" (+{} −{})", file.additions, file.deletions)
        };
        lines.push(format!("- {code} {path}{stats}"));
    }
    if files.len() > LISTED {
        lines.push(format!("- … and {} more", files.len() - LISTED));
    }
    lines.push(String::new());
    lines.push(format!(
        "Read the changes with `git diff {from}{to_arg} -- <path>` and older code with \
         `git show {from}:<path>` (both are read-only). Then:\n\
         1. Start with a short summary of what changed and why it matters.\n\
         2. Include one compare diagram of the affected flow or architecture: a ```glassbox block \
         with a \"before\" and an \"after\" diagram. Use the same node ids for parts present in both \
         versions so Glassbox can mark what was added, removed or changed, and give the before side \
         \"rev\": \"{from}\"{after_rev}.\n\
         3. Walk through the important changes in order, with code references (current paths and \
         lines for the after side).",
        from = before.sha,
        after_rev = after
            .filter(|_| !after_is_head)
            .map_or(String::new(), |a| format!(" and the after side \"rev\": \"{}\"", a.sha)),
    ));
    lines.join("\n")
}

/// Short thread title from the first message.
pub(crate) fn title_from_message(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("New chat")
        .trim();
    if line.chars().count() <= 60 {
        line.to_owned()
    } else {
        let mut title: String = line.chars().take(57).collect();
        title.push('…');
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_selection() {
        let selection = SelectionContext {
            path: "src/a.rs".into(),
            start_line: 3,
            end_line: 5,
            text: "let x = 1;\n".into(),
        };
        let message = format_user_message("What is this?", Some(&selection), None);
        assert!(message.contains("lines 3-5 of `src/a.rs`"));
        assert!(message.contains("```\nlet x = 1;\n```"));
    }

    #[test]
    fn includes_a_reading_clip() {
        let clip = ReadingClip {
            source_title: "How \"Raft\" works".into(),
            source_url: Some("https://example.com/raft".into()),
            section: Some("Leader election › Terms".into()),
            text: "Each term begins with an election.".into(),
            context: Some("Raft divides time into terms.".into()),
            image_path: Some("/tmp/clip.png".into()),
            whole_article: false,
        };
        let message = format_user_message("Explain this", None, Some(&clip));
        assert!(message.starts_with("Explain this\n\n<reading-clip title=\"How  Raft  works\""));
        assert!(message.contains("section=\"Leader election › Terms\""));
        assert!(message.contains("attached as an image"));
        assert!(message.contains("\"\"\"\nEach term begins with an election.\n\"\"\""));
        assert!(message.contains("Raft divides time into terms."));
        assert!(message.ends_with("</reading-clip>"));

        let article = ReadingClip {
            text: "word ".repeat(20_000),
            image_path: None,
            context: None,
            whole_article: true,
            ..clip
        };
        let message = format_user_message("Summarize", None, Some(&article));
        assert!(message.contains("whole of it"));
        assert!(message.contains("[… truncated]"));
        assert!(!message.contains("attached as an image"));
    }

    /// The example in the instructions must be a diagram Glassbox can draw.
    #[test]
    fn diagram_example_lays_out() {
        let start = GLASSBOX_INSTRUCTIONS.find("```glassbox\n").unwrap() + "```glassbox\n".len();
        let end = start + GLASSBOX_INSTRUCTIONS[start..].find("```").unwrap();
        let layout = glassbox_core::diagram::layout(&GLASSBOX_INSTRUCTIONS[start..end]).unwrap();
        assert_eq!(layout.nodes.len(), 4);
        assert_eq!(layout.steps.len(), 1);
        assert_eq!(layout.steps[0].code.as_ref().unwrap().path, "src/server.rs");
    }

    #[test]
    fn shorthand_layout_examples_parse() {
        use glassbox_core::diagram::DiagramKind;
        let examples: Vec<&str> = GLASSBOX_INSTRUCTIONS
            .lines()
            .filter(|l| l.trim_start().starts_with("{\"layout\""))
            .collect();
        assert_eq!(examples.len(), 2);
        // Each example continues on the next line.
        let full = |first: &str| {
            let start = GLASSBOX_INSTRUCTIONS.find(first).unwrap();
            let rest = &GLASSBOX_INSTRUCTIONS[start..];
            let end = rest.find("]}").unwrap() + 2;
            rest[..end].to_owned()
        };
        let kinds: Vec<DiagramKind> = examples
            .iter()
            .map(|e| {
                glassbox_core::diagram::layout(&full(e.trim()))
                    .unwrap()
                    .kind
            })
            .collect();
        assert_eq!(kinds, [DiagramKind::Radial, DiagramKind::State]);
    }

    #[test]
    fn compare_prompt_lists_changes() {
        use glassbox_core::vcs::{ChangeStatus, ChangedFile};
        let files = vec![
            ChangedFile {
                path: "src/auth.rs".into(),
                old_path: None,
                status: ChangeStatus::Modified,
                additions: 12,
                deletions: 3,
                binary: false,
            },
            ChangedFile {
                path: "src/new.rs".into(),
                old_path: Some("src/old.rs".into()),
                status: ChangeStatus::Renamed,
                additions: 0,
                deletions: 0,
                binary: false,
            },
        ];
        let before = Revision {
            sha: "a1b2c3d4",
            subject: Some("Old login"),
        };
        let prompt = compare_prompt(&before, None, false, &files, Some("the login flow"));
        assert!(prompt.contains("- Before: commit a1b2c3d4 (\"Old login\")"));
        assert!(prompt.contains("the current working tree"));
        assert!(prompt.contains("- Focus on: the login flow"));
        assert!(prompt.contains("- M src/auth.rs (+12 −3)"));
        assert!(prompt.contains("- R src/old.rs → src/new.rs"));
        assert!(prompt.contains("git diff a1b2c3d4 -- <path>"));
        assert!(prompt.contains("\"rev\": \"a1b2c3d4\""));
        let after = Revision {
            sha: "e4f5a6b7",
            subject: None,
        };
        let prompt = compare_prompt(&before, Some(&after), false, &files, None);
        assert!(prompt.contains("git diff a1b2c3d4 e4f5a6b7 -- <path>"));
        assert!(prompt.contains("the after side \"rev\": \"e4f5a6b7\""));
        assert!(!prompt.contains("Focus on"));
        // The checked-out commit's code is the editor's: no "rev" for it.
        let prompt = compare_prompt(&before, Some(&after), true, &files, None);
        assert!(!prompt.contains("the after side \"rev\""));
    }

    #[test]
    fn titles_are_short() {
        assert_eq!(
            title_from_message("\n  Explain auth  \nmore"),
            "Explain auth"
        );
        assert_eq!(title_from_message(&"x".repeat(100)).chars().count(), 58);
    }
}
