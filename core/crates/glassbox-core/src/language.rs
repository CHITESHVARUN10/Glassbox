//! Language detection by file name / extension.

use std::path::Path;

/// Languages Glassbox can syntax-highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Swift,
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    Kotlin,
    Json,
    Toml,
    Yaml,
    Html,
    Css,
}

impl Language {
    pub const ALL: [Language; 14] = [
        Language::Swift,
        Language::Rust,
        Language::TypeScript,
        Language::Tsx,
        Language::JavaScript,
        Language::Python,
        Language::Go,
        Language::Java,
        Language::Kotlin,
        Language::Json,
        Language::Toml,
        Language::Yaml,
        Language::Html,
        Language::Css,
    ];

    /// Detect the language of a file from its name. Returns `None` for plain text / unknown.
    pub fn from_path(path: impl AsRef<Path>) -> Option<Language> {
        let path = path.as_ref();
        let file_name = path.file_name()?.to_str()?.to_ascii_lowercase();

        // Well-known file names without (meaningful) extensions.
        match file_name.as_str() {
            "cargo.lock" | "pipfile" | "poetry.lock" => return Some(Language::Toml),
            ".babelrc" | ".eslintrc" | ".prettierrc" => return Some(Language::Json),
            "package.swift" => return Some(Language::Swift),
            _ => {}
        }

        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "swift" => Language::Swift,
            "rs" => Language::Rust,
            "ts" | "mts" | "cts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Language::JavaScript,
            "py" | "pyi" | "pyw" => Language::Python,
            "go" => Language::Go,
            "java" => Language::Java,
            "kt" | "kts" => Language::Kotlin,
            "json" | "jsonc" | "json5" => Language::Json,
            "toml" => Language::Toml,
            "yaml" | "yml" => Language::Yaml,
            "html" | "htm" | "xhtml" => Language::Html,
            "css" => Language::Css,
            _ => return None,
        })
    }

    /// Human-readable name for UI.
    pub fn display_name(self) -> &'static str {
        match self {
            Language::Swift => "Swift",
            Language::Rust => "Rust",
            Language::TypeScript => "TypeScript",
            Language::Tsx => "TSX",
            Language::JavaScript => "JavaScript",
            Language::Python => "Python",
            Language::Go => "Go",
            Language::Java => "Java",
            Language::Kotlin => "Kotlin",
            Language::Json => "JSON",
            Language::Toml => "TOML",
            Language::Yaml => "YAML",
            Language::Html => "HTML",
            Language::Css => "CSS",
        }
    }

    /// Resolve an injection language name (as used in `injections.scm`) to a language.
    pub fn from_injection_name(name: &str) -> Option<Language> {
        Some(match name.to_ascii_lowercase().as_str() {
            "swift" => Language::Swift,
            "rust" => Language::Rust,
            "typescript" | "ts" => Language::TypeScript,
            "tsx" => Language::Tsx,
            "javascript" | "js" | "jsx" => Language::JavaScript,
            "python" | "py" => Language::Python,
            "go" => Language::Go,
            "java" => Language::Java,
            "kotlin" => Language::Kotlin,
            "json" => Language::Json,
            "toml" => Language::Toml,
            "yaml" => Language::Yaml,
            "html" => Language::Html,
            "css" => Language::Css,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_extension() {
        assert_eq!(Language::from_path("src/main.rs"), Some(Language::Rust));
        assert_eq!(Language::from_path("App.TSX"), Some(Language::Tsx));
        assert_eq!(
            Language::from_path("a/b/view.jsx"),
            Some(Language::JavaScript)
        );
        assert_eq!(
            Language::from_path("build.gradle.kts"),
            Some(Language::Kotlin)
        );
        assert_eq!(Language::from_path("README.md"), None);
        assert_eq!(Language::from_path("Makefile"), None);
    }

    #[test]
    fn detects_special_file_names() {
        assert_eq!(Language::from_path("Cargo.lock"), Some(Language::Toml));
        assert_eq!(Language::from_path("Package.swift"), Some(Language::Swift));
    }
}
