//! Tree-sitter syntax highlighting.
//!
//! Produces flat, non-overlapping [`HighlightSpan`]s whose offsets are **UTF-16 code units**,
//! because that is what `NSString` / `NSTextStorage` use. Converting here means the Swift side
//! can apply attributes directly with `NSRange`.

mod configs;

use std::{cell::RefCell, sync::atomic::AtomicUsize};

use tree_sitter_highlight::{HighlightEvent, Highlighter};

use crate::{CoreError, Result, language::Language};

/// Semantic token categories. Themes map each one to a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    Keyword,
    Function,
    Type,
    String,
    Escape,
    Number,
    Constant,
    Comment,
    Variable,
    Parameter,
    Builtin,
    Property,
    Operator,
    Punctuation,
    Attribute,
    Tag,
    Label,
    Module,
    Embedded,
}

/// A highlighted range in UTF-16 code units, `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start: u32,
    pub end: u32,
    pub kind: HighlightKind,
}

/// Capture names we recognise, mapped to a [`HighlightKind`]. tree-sitter-highlight matches a
/// query capture such as `@keyword.function` to the most specific recognised name (`keyword`).
const HIGHLIGHT_NAMES: &[(&str, HighlightKind)] = &[
    ("attribute", HighlightKind::Attribute),
    ("decorator", HighlightKind::Attribute),
    ("boolean", HighlightKind::Constant),
    ("character", HighlightKind::String),
    ("comment", HighlightKind::Comment),
    ("conditional", HighlightKind::Keyword),
    ("constant", HighlightKind::Constant),
    ("constant.builtin", HighlightKind::Constant),
    ("constructor", HighlightKind::Type),
    ("embedded", HighlightKind::Embedded),
    ("escape", HighlightKind::Escape),
    ("exception", HighlightKind::Keyword),
    ("field", HighlightKind::Property),
    ("float", HighlightKind::Number),
    ("function", HighlightKind::Function),
    ("function.builtin", HighlightKind::Function),
    ("function.call", HighlightKind::Function),
    ("function.macro", HighlightKind::Function),
    ("function.method", HighlightKind::Function),
    ("include", HighlightKind::Keyword),
    ("keyword", HighlightKind::Keyword),
    ("label", HighlightKind::Label),
    ("method", HighlightKind::Function),
    ("module", HighlightKind::Module),
    ("namespace", HighlightKind::Module),
    ("number", HighlightKind::Number),
    ("operator", HighlightKind::Operator),
    ("parameter", HighlightKind::Parameter),
    ("property", HighlightKind::Property),
    ("punctuation", HighlightKind::Punctuation),
    ("repeat", HighlightKind::Keyword),
    ("string", HighlightKind::String),
    ("string.escape", HighlightKind::Escape),
    ("string.special", HighlightKind::Escape),
    ("tag", HighlightKind::Tag),
    ("type", HighlightKind::Type),
    ("type.builtin", HighlightKind::Type),
    ("variable", HighlightKind::Variable),
    ("variable.builtin", HighlightKind::Builtin),
    ("variable.member", HighlightKind::Property),
    ("variable.parameter", HighlightKind::Parameter),
];

/// Files larger than this are shown as plain text; highlighting them would hurt responsiveness.
pub const MAX_HIGHLIGHT_BYTES: usize = 2 * 1024 * 1024;

/// Highlight `source` as `language`.
///
/// Returns an empty list (plain text) for sources larger than [`MAX_HIGHLIGHT_BYTES`].
pub fn highlight(source: &str, language: Language) -> Result<Vec<HighlightSpan>> {
    highlight_with_cancellation(source, language, None)
}

/// Like [`highlight`], but can be aborted by setting `cancellation_flag` to a non-zero value.
pub fn highlight_with_cancellation(
    source: &str,
    language: Language,
    cancellation_flag: Option<&AtomicUsize>,
) -> Result<Vec<HighlightSpan>> {
    if source.len() > MAX_HIGHLIGHT_BYTES {
        return Ok(Vec::new());
    }
    let Some(config) = configs::config(language) else {
        return Ok(Vec::new());
    };

    // A highlighter owns a parser and query cursors; reuse one per thread instead of
    // allocating them on every keystroke.
    thread_local! {
        static HIGHLIGHTER: RefCell<Highlighter> = RefCell::new(Highlighter::new());
    }
    HIGHLIGHTER
        .with_borrow_mut(|highlighter| spans_from(highlighter, config, source, cancellation_flag))
}

fn spans_from(
    highlighter: &mut Highlighter,
    config: &'static tree_sitter_highlight::HighlightConfiguration,
    source: &str,
    cancellation_flag: Option<&AtomicUsize>,
) -> Result<Vec<HighlightSpan>> {
    let events = highlighter
        .highlight(config, source.as_bytes(), None, cancellation_flag, |name| {
            Language::from_injection_name(name).and_then(configs::config)
        })
        .map_err(|e| CoreError::Highlight(e.to_string()))?;

    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut stack: Vec<HighlightKind> = Vec::new();
    let mut cursor = Utf16Cursor::new(source);

    for event in events {
        match event.map_err(|e| CoreError::Highlight(e.to_string()))? {
            HighlightEvent::HighlightStart(h) => {
                let kind = HIGHLIGHT_NAMES
                    .get(h.0)
                    .map_or(HighlightKind::Variable, |(_, k)| *k);
                stack.push(kind);
            }
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(&kind) = stack.last() else { continue };
                let start16 = cursor.advance_to(start);
                let end16 = cursor.advance_to(end);
                if end16 <= start16 {
                    continue;
                }
                // Merge with the previous span when contiguous and same kind.
                if let Some(last) = spans.last_mut()
                    && last.kind == kind
                    && last.end == start16
                {
                    last.end = end16;
                } else {
                    spans.push(HighlightSpan {
                        start: start16,
                        end: end16,
                        kind,
                    });
                }
            }
        }
    }

    Ok(spans)
}

/// Converts monotonically increasing byte offsets into UTF-16 offsets in O(n) total.
struct Utf16Cursor<'a> {
    source: &'a str,
    byte: usize,
    utf16: u32,
}

impl<'a> Utf16Cursor<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            byte: 0,
            utf16: 0,
        }
    }

    fn advance_to(&mut self, target: usize) -> u32 {
        let target = target.min(self.source.len());
        if target < self.byte {
            // Not expected (events are in document order), but stay correct if it happens.
            self.byte = 0;
            self.utf16 = 0;
        }
        if target > self.byte {
            // `target` may land inside a multi-byte char for malformed ranges; clamp to boundary.
            let mut end = target;
            while !self.source.is_char_boundary(end) {
                end -= 1;
            }
            self.utf16 += self.source[self.byte..end]
                .chars()
                .map(|c| c.len_utf16() as u32)
                .sum::<u32>();
            self.byte = end;
        }
        self.utf16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds_of(source: &str, spans: &[HighlightSpan]) -> Vec<(String, HighlightKind)> {
        let utf16: Vec<u16> = source.encode_utf16().collect();
        spans
            .iter()
            .map(|s| {
                (
                    String::from_utf16(&utf16[s.start as usize..s.end as usize]).unwrap(),
                    s.kind,
                )
            })
            .collect()
    }

    #[test]
    fn every_language_configures_and_highlights() {
        let samples: &[(Language, &str)] = &[
            (
                Language::Swift,
                "import Foo\nfunc greet(name: String) -> Int { return 42 }",
            ),
            (
                Language::Rust,
                "fn main() { let x = \"hi\"; println!(\"{x}\"); }",
            ),
            (
                Language::TypeScript,
                "const x: number = 1;\nfunction f(a: string) { return a; }",
            ),
            (
                Language::Tsx,
                "const App = () => <div className=\"a\">{1}</div>;",
            ),
            (Language::JavaScript, "// c\nfunction f() { return 'a'; }"),
            (Language::Python, "def f(x):\n    return 'a'  # c\n"),
            (Language::Go, "package main\nfunc main() { x := 1 }"),
            (Language::Java, "class A { int f() { return 1; } }"),
            (
                Language::Kotlin,
                "package a.b\nfun main() { val x = \"s\"; println(x) }",
            ),
            (Language::Json, "{\"a\": [1, true, null]}"),
            (Language::Toml, "[package]\nname = \"x\"\n"),
            (Language::Yaml, "a: 1\nb: [x, y]\n"),
            (
                Language::Html,
                "<div class=\"a\"><script>let x = 1;</script></div>",
            ),
            (Language::Css, ".a { color: red; }"),
        ];
        for (language, source) in samples {
            assert!(
                configs::config(*language).is_some(),
                "{language:?} failed to configure"
            );
            let spans = highlight(source, *language).unwrap();
            assert!(!spans.is_empty(), "{language:?} produced no spans");
            for w in spans.windows(2) {
                assert!(w[0].end <= w[1].start, "{language:?} spans overlap");
            }
        }
    }

    #[test]
    fn rust_keywords_and_strings() {
        let src = "fn main() { let s = \"hi\"; }";
        let spans = highlight(src, Language::Rust).unwrap();
        let found = kinds_of(src, &spans);
        assert!(found.contains(&("fn".into(), HighlightKind::Keyword)));
        assert!(found.contains(&("let".into(), HighlightKind::Keyword)));
        assert!(
            found
                .iter()
                .any(|(t, k)| t.contains("hi") && *k == HighlightKind::String)
        );
        assert!(found.contains(&("main".into(), HighlightKind::Function)));
    }

    #[test]
    fn offsets_are_utf16() {
        // "é" is 2 bytes in UTF-8 but 1 code unit in UTF-16; "😀" is 4 bytes / 2 units.
        let src = "// é😀\nfn x() {}";
        let spans = highlight(src, Language::Rust).unwrap();
        let found = kinds_of(src, &spans);
        assert!(
            found.contains(&("fn".into(), HighlightKind::Keyword)),
            "{found:?}"
        );
        assert!(
            found.contains(&("// é😀".into(), HighlightKind::Comment)),
            "{found:?}"
        );
    }

    #[test]
    fn kotlin_query_highlights_declarations() {
        let src = "fun greet(name: String) { val x = 1 }";
        let found = kinds_of(src, &highlight(src, Language::Kotlin).unwrap());
        assert!(
            found.contains(&("fun".into(), HighlightKind::Keyword)),
            "{found:?}"
        );
        assert!(
            found.contains(&("greet".into(), HighlightKind::Function)),
            "{found:?}"
        );
        assert!(
            found.contains(&("String".into(), HighlightKind::Type)),
            "{found:?}"
        );
    }
}
