//! Find the code locations a command's output points at: compiler errors and warnings, test
//! failures, panics and stack traces. The run panel lists them and the explain canvas lights up
//! the diagram boxes whose code they land in.
//!
//! Recognised shapes (one parser, no per-tool configuration):
//! - `path:line[:col]: message` (clang, gcc, swiftc, Go, ESLint unix, pytest, many linters)
//! - rustc's `error[E0308]: message` followed by `--> path:line:col`
//! - Rust panics: `panicked at path:line:col:` (message on the next line) and the older
//!   `panicked at 'message', path:line:col`
//! - TypeScript's `path(line,col): error TS1234: message`
//! - Python tracebacks: `File "path", line N, in f` (message from the exception line after)
//! - JavaScript stacks: `at fn (path:line:col)` / `at path:line:col` (message from the
//!   `TypeError: …` line before)
//! - JVM stacks: `at pkg.Class.method(File.java:12)` (matched by file name)
//!
//! Only locations that are files inside the project are kept: frames in the standard library,
//! `node_modules` or site-packages don't resolve and drop out.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IssueSeverity {
    Error,
    Warning,
    /// A location without a clear error or warning (a stack frame, a note).
    Note,
}

/// A code location found in command output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputIssue {
    /// Project-relative, `/`-separated.
    pub path: String,
    /// 1-based.
    pub line: u32,
    pub column: Option<u32>,
    pub severity: IssueSeverity,
    /// What went wrong, when the output says (`mismatched types`, `AssertionError: …`).
    pub message: Option<String>,
    /// 0-based index of the output line it was found on.
    pub output_line: u32,
}

const MAX_ISSUES: usize = 200;
const MAX_MESSAGE_CHARS: usize = 240;
/// Files listed when a location needs matching by its tail (paths relative to a subfolder).
const MAX_INDEXED_FILES: usize = 40_000;

/// A location as written in the output, before it's matched to a project file.
#[derive(Debug, Clone)]
struct Found {
    path: String,
    line: u32,
    column: Option<u32>,
    severity: IssueSeverity,
    message: Option<String>,
    output_line: u32,
    /// Only a file name (JVM stack frames): match anywhere in the project.
    by_name: bool,
    /// A frame of a stack trace: which trace, and whether the failing frame is the trace's
    /// last (Python) or first (JavaScript, JVM).
    stack: Option<(usize, StackOrder)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackOrder {
    FailingLast,
    FailingFirst,
}

fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || "./\\_-@+~".contains(c)
}

/// Does `path` look like a source file: an extension that starts with a letter?
fn looks_like_file(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) => {
            !ext.is_empty()
                && ext.len() <= 12
                && ext.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                && (!stem.is_empty() || name.starts_with('.'))
        }
        None => false,
    }
}

fn digits(text: &str) -> (Option<u32>, usize) {
    let count = text.chars().take_while(char::is_ascii_digit).count();
    (text[..count].parse().ok(), count)
}

fn clip(message: &str) -> Option<String> {
    let message = message.trim().trim_start_matches(':').trim();
    if message.is_empty() {
        return None;
    }
    let mut clipped: String = message.chars().take(MAX_MESSAGE_CHARS).collect();
    if clipped.len() < message.len() {
        clipped.push('…');
    }
    Some(clipped)
}

/// `path:line[:col]` occurrences in a line: (start, end, path, line, column).
fn colon_locations(text: &str) -> Vec<(usize, usize, String, u32, Option<u32>)> {
    let mut found = Vec::new();
    for (colon, _) in text.match_indices(':') {
        let after = &text[colon + 1..];
        let (Some(line), count) = digits(after) else {
            continue;
        };
        if line == 0 {
            continue;
        }
        let start = text[..colon]
            .char_indices()
            .rev()
            .take_while(|(_, c)| is_path_char(*c))
            .last()
            .map_or(colon, |(i, _)| i);
        let path = text[start..colon].trim_start_matches(['(', '\'', '"']);
        if !looks_like_file(path) || path.contains("://") || text[..start].ends_with("://") {
            continue;
        }
        let mut end = colon + 1 + count;
        let column = text[end..].strip_prefix(':').and_then(|rest| {
            let (column, count) = digits(rest);
            column.inspect(|_| end += 1 + count)
        });
        found.push((start, end, path.to_owned(), line, column));
    }
    found
}

fn severity_of(text: &str) -> Option<IssueSeverity> {
    let lower = text.to_ascii_lowercase();
    let has_word = |word: &str| {
        lower.match_indices(word).any(|(i, _)| {
            let before = lower[..i].chars().next_back();
            let after = lower[i + word.len()..].chars().next();
            before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphabetic())
        })
    };
    if [
        "error",
        "panicked",
        "failed",
        "failure",
        "fail",
        "fatal",
        "exception",
        "assertionerror",
    ]
    .iter()
    .any(|w| has_word(w))
        || lower.contains("error[")
    {
        Some(IssueSeverity::Error)
    } else if has_word("warning") || has_word("warn") {
        Some(IssueSeverity::Warning)
    } else if has_word("note") || has_word("help") {
        Some(IssueSeverity::Note)
    } else {
        None
    }
}

/// An exception line ending a Python traceback or starting a JS stack: `TypeError: x is not a
/// function`, `AssertionError`, `ValueError: bad`.
fn exception_line(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let name_end = trimmed
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
        .unwrap_or(trimmed.len());
    let name = &trimmed[..name_end];
    let last = name.rsplit('.').next().unwrap_or(name);
    let is_exception = [
        "Error",
        "Exception",
        "Exit",
        "Interrupt",
        "Failure",
        "Panic",
    ]
    .iter()
    .any(|suffix| last.ends_with(suffix) && last.len() > suffix.len() || last == *suffix);
    let rest = &trimmed[name_end..];
    if is_exception && (rest.is_empty() || rest.starts_with(':')) {
        return Some(trimmed.to_owned());
    }
    // JVM: `Exception in thread "main" java.lang.IllegalStateException: empty cart`,
    // `Caused by: java.io.IOException: closed`.
    let mut offset = 0;
    for word in trimmed.split(' ') {
        if let Some(name) = word.strip_suffix(':')
            && offset > 0
        {
            let last = name.rsplit('.').next().unwrap_or(name);
            if name.contains('.') && (last.ends_with("Exception") || last.ends_with("Error")) {
                return Some(trimmed[offset..].to_owned());
            }
        }
        offset += word.len() + 1;
    }
    None
}

/// Parse the raw locations out of `output`.
fn scan(output: &str) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    // rustc / cargo: the header line before `-->`.
    let mut header: Option<(IssueSeverity, Option<String>)> = None;
    // A Rust panic location waiting for its message on the next line.
    let mut panic_waiting: Option<usize> = None;
    // Python traceback frames waiting for the exception line.
    let mut traceback: Vec<usize> = Vec::new();
    // The last `SomethingError: …` line, for JS / JVM stack frames below it.
    let mut stack_message: Option<String> = None;
    // Numbers stack traces; a new one starts at each traceback header or exception line.
    let mut stack_id = 0;

    for (index, raw) in output.lines().enumerate() {
        let text = raw.trim_end();
        let trimmed = text.trim_start();
        let output_line = index as u32;

        if let Some(i) = panic_waiting.take()
            && found[i].message.is_none()
        {
            found[i].message = clip(trimmed);
        }
        if trimmed.is_empty() {
            continue;
        }

        // Python: `File "app/x.py", line 12, in handler`.
        if let Some(rest) = trimmed.strip_prefix("File \"")
            && let Some((path, rest)) = rest.split_once('"')
            && let Some(rest) = rest.strip_prefix(", line ")
            && let (Some(line), _) = digits(rest)
        {
            if traceback.is_empty() {
                stack_id += 1;
            }
            traceback.push(found.len());
            found.push(Found {
                path: path.to_owned(),
                line,
                column: None,
                severity: IssueSeverity::Error,
                message: None,
                output_line,
                by_name: false,
                stack: Some((stack_id, StackOrder::FailingLast)),
            });
            continue;
        }
        if let Some(message) = exception_line(trimmed) {
            if !traceback.is_empty() && !text.starts_with(' ') {
                for i in traceback.drain(..) {
                    found[i].message = clip(&message);
                }
            }
            stack_message = Some(message);
            stack_id += 1;
            // Fall through: `AssertionError` lines may also carry a location.
        }

        // rustc: `error[E0308]: mismatched types`, `warning: unused variable`.
        if let Some(rest) = trimmed
            .strip_prefix("error")
            .map(|r| (IssueSeverity::Error, r))
            .or_else(|| {
                trimmed
                    .strip_prefix("warning")
                    .map(|r| (IssueSeverity::Warning, r))
            })
            .filter(|(_, r)| r.starts_with(':') || r.starts_with('['))
        {
            let message = rest.1.split_once(':').map(|(_, m)| m).and_then(clip);
            header = Some((rest.0, message));
            if colon_locations(trimmed).is_empty() {
                continue;
            }
        }
        if let Some(location) = trimmed
            .strip_prefix("--> ")
            .or_else(|| trimmed.strip_prefix("::: "))
        {
            if let Some((_, _, path, line, column)) = colon_locations(location).into_iter().next() {
                let (severity, message) = header.clone().unwrap_or((IssueSeverity::Note, None));
                found.push(Found {
                    path,
                    line,
                    column,
                    severity,
                    message,
                    output_line,
                    by_name: false,
                    stack: None,
                });
            }
            continue;
        }

        // TypeScript: `src/a.ts(12,5): error TS2322: …`.
        if let Some(open) = trimmed.find('(')
            && looks_like_file(&trimmed[..open])
            && !trimmed[..open].contains(' ')
        {
            let rest = &trimmed[open + 1..];
            let (line, count) = digits(rest);
            if let Some(line) = line
                && rest[count..].starts_with(',')
            {
                let (column, count2) = digits(&rest[count + 1..]);
                let after = &rest[count + 1 + count2..];
                if let Some(message) = after.strip_prefix("):") {
                    found.push(Found {
                        path: trimmed[..open].to_owned(),
                        line,
                        column,
                        severity: severity_of(message).unwrap_or(IssueSeverity::Error),
                        message: clip(message),
                        output_line,
                        by_name: false,
                        stack: None,
                    });
                    continue;
                }
            }
        }

        let is_frame = trimmed.starts_with("at ");
        let locations = colon_locations(trimmed);
        if locations.is_empty() {
            // JVM frame: `at com.app.Orders.load(Orders.java:42)`.
            if is_frame
                && let Some(open) = trimmed.rfind('(')
                && let Some((name, line)) =
                    trimmed[open + 1..].trim_end_matches(')').split_once(':')
                && looks_like_file(name)
                && let Ok(line) = line.parse()
            {
                found.push(Found {
                    path: name.to_owned(),
                    line,
                    column: None,
                    severity: IssueSeverity::Error,
                    message: stack_message.clone(),
                    output_line,
                    by_name: true,
                    stack: Some((stack_id, StackOrder::FailingFirst)),
                });
            }
            continue;
        }
        let is_panic = trimmed.contains("panicked at");
        for (_, end, path, line, column) in locations {
            let tail = &trimmed[end..];
            let (severity, message) = if is_panic {
                // `panicked at 'msg', src/x.rs:1:2` (old) or `panicked at src/x.rs:1:2:` (new).
                let old = trimmed
                    .split_once("panicked at '")
                    .and_then(|(_, rest)| rest.rsplit_once("', "))
                    .map(|(message, _)| message.to_owned());
                (IssueSeverity::Error, old.and_then(|m| clip(&m)))
            } else if is_frame {
                (IssueSeverity::Error, stack_message.clone())
            } else {
                let message = clip(tail);
                let severity = severity_of(tail)
                    .or_else(|| severity_of(trimmed))
                    .unwrap_or(IssueSeverity::Note);
                (severity, message)
            };
            if is_panic && message.is_none() {
                panic_waiting = Some(found.len());
            }
            found.push(Found {
                path,
                line,
                column,
                severity,
                message,
                output_line,
                by_name: false,
                stack: is_frame.then_some((stack_id, StackOrder::FailingFirst)),
            });
        }
    }
    found
}

/// Maps paths as written in output to project files.
struct Resolver<'a> {
    root: &'a Path,
    real_root: Option<PathBuf>,
    /// All project files, built only when some path needs a tail match.
    files: Option<Vec<String>>,
    cache: HashMap<(String, bool), Option<String>>,
}

impl<'a> Resolver<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            real_root: root.canonicalize().ok(),
            files: None,
            cache: HashMap::new(),
        }
    }

    fn resolve(&mut self, written: &str, by_name: bool) -> Option<String> {
        let key = (written.to_owned(), by_name);
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let result = self.lookup(written, by_name);
        self.cache.insert(key, result.clone());
        result
    }

    fn lookup(&mut self, written: &str, by_name: bool) -> Option<String> {
        let written = written.replace('\\', "/");
        let path = Path::new(&written);
        let relative: String = if path.is_absolute() {
            let roots = [Some(self.root.to_path_buf()), self.real_root.clone()];
            let inside = roots
                .iter()
                .flatten()
                .find_map(|root| path.strip_prefix(root).ok())?;
            inside.to_string_lossy().into_owned()
        } else {
            written.trim_start_matches("./").to_owned()
        };
        if relative.is_empty() || relative.split('/').any(|part| part == "..") {
            return None;
        }
        if !by_name && crate::fs::resolve(self.root, &relative).is_ok_and(|p| p.is_file()) {
            return Some(relative);
        }
        // Relative to a subfolder (a workspace member, the folder a test runner ran in), or
        // only a file name: find the project file it ends with.
        let suffix = format!("/{relative}");
        let files = self.files.get_or_insert_with(|| list_files(self.root));
        files
            .iter()
            .filter(|f| f.ends_with(&suffix) || **f == relative)
            .min_by_key(|f| f.len())
            .cloned()
    }
}

fn list_files(root: &Path) -> Vec<String> {
    ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| e.file_name() != ".git")
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|e| {
            e.path()
                .strip_prefix(root)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        })
        .take(MAX_INDEXED_FILES)
        .collect()
}

/// The project-file locations in `output`, in the order they appear (each `path:line` once).
pub fn find_issues(output: &str, root: &Path) -> Vec<OutputIssue> {
    let mut resolver = Resolver::new(root);
    let mut issues: Vec<OutputIssue> = Vec::new();
    let mut seen: HashMap<(String, u32), usize> = HashMap::new();
    let mut resolved: Vec<(Found, String)> = scan(output)
        .into_iter()
        .filter_map(|found| {
            let path = resolver.resolve(&found.path, found.by_name)?;
            Some((found, path))
        })
        .collect();
    // In a stack trace only the frame that failed (the deepest one in the project) is the
    // error; the frames that called it are on the way there.
    let mut failing: HashMap<usize, usize> = HashMap::new();
    for (index, (found, _)) in resolved.iter().enumerate() {
        if let Some((stack, order)) = found.stack {
            match order {
                StackOrder::FailingLast => {
                    failing.insert(stack, index);
                }
                StackOrder::FailingFirst => {
                    failing.entry(stack).or_insert(index);
                }
            }
        }
    }
    for (index, (found, _)) in resolved.iter_mut().enumerate() {
        if let Some((stack, _)) = found.stack
            && failing.get(&stack) != Some(&index)
        {
            found.severity = IssueSeverity::Note;
        }
    }
    for (found, path) in resolved {
        match seen.get(&(path.clone(), found.line)) {
            Some(&i) => {
                // The same line again (a summary, a second frame): keep the strongest.
                let issue = &mut issues[i];
                if found.severity < issue.severity {
                    issue.severity = found.severity;
                }
                if issue.message.is_none() {
                    issue.message = found.message;
                }
            }
            None => {
                if issues.len() >= MAX_ISSUES {
                    break;
                }
                seen.insert((path.clone(), found.line), issues.len());
                issues.push(OutputIssue {
                    path,
                    line: found.line,
                    column: found.column,
                    severity: found.severity,
                    message: found.message,
                    output_line: found.output_line,
                });
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "core/src/main.rs",
            "core/src/lib.rs",
            "web/src/app.ts",
            "web/src/cart.test.js",
            "app/views.py",
            "tests/test_views.py",
            "cmd/server/main.go",
            "Sources/App/Store.swift",
            "src/main/java/com/shop/Orders.java",
        ] {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x\n").unwrap();
        }
        dir
    }

    fn find(output: &str) -> Vec<(String, u32, IssueSeverity, Option<String>)> {
        let dir = project();
        find_issues(output, dir.path())
            .into_iter()
            .map(|i| (i.path, i.line, i.severity, i.message))
            .collect()
    }

    #[test]
    fn rustc_errors_warnings_and_panics() {
        let output = "\
   Compiling app v0.1.0
error[E0308]: mismatched types
  --> src/main.rs:12:5
   |
12 |     let x: u32 = \"a\";
warning: unused variable: `y`
 --> src/lib.rs:3:9
thread 'main' panicked at src/lib.rs:40:13:
index out of bounds: the len is 3 but the index is 7
thread 'old' panicked at 'boom', src/main.rs:7:1
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
   --> /rustc/abc/library/core/src/panicking.rs:72:14
";
        let issues = find(output);
        use IssueSeverity::*;
        assert_eq!(
            issues,
            vec![
                (
                    "core/src/main.rs".into(),
                    12,
                    Error,
                    Some("mismatched types".into())
                ),
                (
                    "core/src/lib.rs".into(),
                    3,
                    Warning,
                    Some("unused variable: `y`".into())
                ),
                (
                    "core/src/lib.rs".into(),
                    40,
                    Error,
                    Some("index out of bounds: the len is 3 but the index is 7".into())
                ),
                ("core/src/main.rs".into(), 7, Error, Some("boom".into())),
            ]
        );
    }

    #[test]
    fn typescript_eslint_go_swift_and_pytest() {
        let dir = project();
        let root = dir.path().to_string_lossy().into_owned();
        let output = format!(
            "\
web/src/app.ts(4,10): error TS2322: Type 'string' is not assignable to type 'number'.
/{root_trimmed}/web/src/app.ts:9:3: warning  Unexpected console statement  no-console
./cmd/server/main.go:21:2: undefined: handler
{root}/Sources/App/Store.swift:30:15: error: cannot find 'cart' in scope
tests/test_views.py:18: AssertionError
FAILED tests/test_views.py::test_total - assert 3 == 4
see https://example.com/docs/a.ts:12 for more
version 1.2:3 is fine
",
            root_trimmed = root.trim_start_matches('/'),
        );
        let issues = find_issues(&output, dir.path());
        let summary: Vec<_> = issues
            .iter()
            .map(|i| (i.path.as_str(), i.line, i.severity))
            .collect();
        use IssueSeverity::*;
        assert_eq!(
            summary,
            vec![
                ("web/src/app.ts", 4, Error),
                ("web/src/app.ts", 9, Warning),
                ("cmd/server/main.go", 21, Note),
                ("Sources/App/Store.swift", 30, Error),
                ("tests/test_views.py", 18, Error),
            ]
        );
        assert_eq!(issues[0].column, Some(10));
        assert_eq!(
            issues[3].message.as_deref(),
            Some("error: cannot find 'cart' in scope")
        );
    }

    #[test]
    fn python_tracebacks_take_the_exception_message() {
        let dir = project();
        let output = format!(
            "\
Traceback (most recent call last):
  File \"tests/test_views.py\", line 3, in test_total
    total()
  File \"{}/app/views.py\", line 8, in total
    return sum(items) / count
  File \"/usr/lib/python3.12/statistics.py\", line 300, in mean
ZeroDivisionError: division by zero
",
            dir.path().display()
        );
        let issues = find_issues(&output, dir.path());
        assert_eq!(issues.len(), 2);
        // The deepest project frame failed; the test only called it.
        assert_eq!(issues[1].path, "app/views.py");
        assert_eq!(issues[1].line, 8);
        assert_eq!(issues[1].severity, IssueSeverity::Error);
        assert_eq!(issues[0].path, "tests/test_views.py");
        assert_eq!(issues[0].severity, IssueSeverity::Note);
        assert_eq!(
            issues[1].message.as_deref(),
            Some("ZeroDivisionError: division by zero")
        );
    }

    #[test]
    fn javascript_and_jvm_stacks() {
        let output = "\
TypeError: Cannot read properties of undefined (reading 'price')
    at total (web/src/app.ts:14:22)
    at Object.<anonymous> (/somewhere/else/node_modules/jest/x.js:1:1)
    at node:internal/main/run_main_module:28:49
Exception in thread \"main\" java.lang.IllegalStateException: empty cart
\tat com.shop.Orders.load(Orders.java:42)
\tat java.base/java.lang.Thread.run(Thread.java:1583)
";
        let issues = find(output);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert_eq!(issues[0].2, IssueSeverity::Error);
        assert_eq!(issues[1].2, IssueSeverity::Error, "a separate trace");
        assert_eq!(issues[0].0, "web/src/app.ts");
        assert_eq!(issues[0].1, 14);
        assert!(issues[0].3.as_deref().unwrap().starts_with("TypeError"));
        assert_eq!(issues[1].0, "src/main/java/com/shop/Orders.java");
        assert_eq!(issues[1].1, 42);
    }

    #[test]
    fn nothing_from_plain_output() {
        assert!(
            find("All 12 tests passed in 0.3s\nServer listening on http://localhost:3000\n")
                .is_empty()
        );
        assert!(find("error: could not find `Cargo.toml`\n").is_empty());
        assert!(find("../outside.rs:3: error\n/etc/passwd:1: x\n").is_empty());
    }
}
