//! Instructions and prompt formatting shared by all providers.

use crate::types::SelectionContext;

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

- `layout`: \"flow\" (default: boxes and arrows; loops and back edges are fine), \"sequence\" \
(`nodes` are participants left to right, `edges` are messages in time order) or \"cards\" (the \
first node is the topic and the rest are subtopic cards with an icon and a one-line `detail`; no \
edges needed).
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
- Write strict JSON: double quotes, no comments.

Glassbox tools: if you have the `glassbox` MCP tools, use them. `highlight_code` opens a file \
in the user's editor and highlights the lines you are talking about, so call it while walking \
through code. `get_selection` and `get_open_files` show what the user is looking at, which helps \
with questions like \"what does this do?\". `check_diagram` validates a diagram before you \
write it and says exactly what is wrong. `show_diagram` also opens it in the large canvas; still \
include the ```glassbox block in your answer so it is saved with the chat.";

/// The text sent to the agent for a user message, including any selected code.
pub(crate) fn format_user_message(text: &str, selection: Option<&SelectionContext>) -> String {
    match selection {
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
    }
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
        let message = format_user_message("What is this?", Some(&selection));
        assert!(message.contains("lines 3-5 of `src/a.rs`"));
        assert!(message.contains("```\nlet x = 1;\n```"));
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
    fn titles_are_short() {
        assert_eq!(
            title_from_message("\n  Explain auth  \nmore"),
            "Explain auth"
        );
        assert_eq!(title_from_message(&"x".repeat(100)).chars().count(), 58);
    }
}
