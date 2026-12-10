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
- Do not modify files unless the user explicitly asks you to change something.";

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

    #[test]
    fn titles_are_short() {
        assert_eq!(
            title_from_message("\n  Explain auth  \nmore"),
            "Explain auth"
        );
        assert_eq!(title_from_message(&"x".repeat(100)).chars().count(), 58);
    }
}
