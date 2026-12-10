//! Lazily-built, process-wide tree-sitter highlight configurations (one per language).

use std::sync::OnceLock;

use tree_sitter_highlight::HighlightConfiguration;

use super::HIGHLIGHT_NAMES;
use crate::language::Language;

const KOTLIN_HIGHLIGHTS: &str = include_str!("../../queries/kotlin/highlights.scm");

static CONFIGS: [OnceLock<Option<HighlightConfiguration>>; Language::ALL.len()] =
    [const { OnceLock::new() }; Language::ALL.len()];

/// The highlight configuration for `language`, built on first use.
/// Returns `None` if the grammar's queries fail to compile (logged once).
pub(super) fn config(language: Language) -> Option<&'static HighlightConfiguration> {
    CONFIGS[language as usize]
        .get_or_init(|| match build(language) {
            Ok(config) => Some(config),
            Err(error) => {
                tracing::error!(?language, %error, "failed to build highlight configuration");
                None
            }
        })
        .as_ref()
}

fn build(language: Language) -> Result<HighlightConfiguration, String> {
    use Language::*;

    let (ts_language, name, highlights, injections, locals): (
        tree_sitter::Language,
        &str,
        String,
        &str,
        String,
    ) = match language {
        Swift => (
            tree_sitter_swift::LANGUAGE.into(),
            "swift",
            tree_sitter_swift::HIGHLIGHTS_QUERY.into(),
            tree_sitter_swift::INJECTIONS_QUERY,
            tree_sitter_swift::LOCALS_QUERY.into(),
        ),
        Rust => (
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY.into(),
            tree_sitter_rust::INJECTIONS_QUERY,
            String::new(),
        ),
        // The TypeScript queries extend the JavaScript ones; later patterns win, so JS goes first.
        TypeScript => (
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "typescript",
            [
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
            ]
            .join("\n"),
            tree_sitter_javascript::INJECTIONS_QUERY,
            [
                tree_sitter_javascript::LOCALS_QUERY,
                tree_sitter_typescript::LOCALS_QUERY,
            ]
            .join("\n"),
        ),
        Tsx => (
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            "tsx",
            [
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY,
            ]
            .join("\n"),
            tree_sitter_javascript::INJECTIONS_QUERY,
            [
                tree_sitter_javascript::LOCALS_QUERY,
                tree_sitter_typescript::LOCALS_QUERY,
            ]
            .join("\n"),
        ),
        JavaScript => (
            tree_sitter_javascript::LANGUAGE.into(),
            "javascript",
            [
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
            ]
            .join("\n"),
            tree_sitter_javascript::INJECTIONS_QUERY,
            tree_sitter_javascript::LOCALS_QUERY.into(),
        ),
        Python => (
            tree_sitter_python::LANGUAGE.into(),
            "python",
            tree_sitter_python::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Go => (
            tree_sitter_go::LANGUAGE.into(),
            "go",
            tree_sitter_go::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Java => (
            tree_sitter_java::LANGUAGE.into(),
            "java",
            tree_sitter_java::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Kotlin => (
            tree_sitter_kotlin_ng::LANGUAGE.into(),
            "kotlin",
            KOTLIN_HIGHLIGHTS.into(),
            "",
            String::new(),
        ),
        Json => (
            tree_sitter_json::LANGUAGE.into(),
            "json",
            tree_sitter_json::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Toml => (
            tree_sitter_toml_ng::LANGUAGE.into(),
            "toml",
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Yaml => (
            tree_sitter_yaml::LANGUAGE.into(),
            "yaml",
            tree_sitter_yaml::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
        Html => (
            tree_sitter_html::LANGUAGE.into(),
            "html",
            tree_sitter_html::HIGHLIGHTS_QUERY.into(),
            tree_sitter_html::INJECTIONS_QUERY,
            String::new(),
        ),
        Css => (
            tree_sitter_css::LANGUAGE.into(),
            "css",
            tree_sitter_css::HIGHLIGHTS_QUERY.into(),
            "",
            String::new(),
        ),
    };

    let mut config =
        HighlightConfiguration::new(ts_language, name, &highlights, injections, &locals)
            .map_err(|e| format!("{e:?}"))?;
    let names: Vec<&str> = HIGHLIGHT_NAMES.iter().map(|(n, _)| *n).collect();
    config.configure(&names);
    Ok(config)
}
