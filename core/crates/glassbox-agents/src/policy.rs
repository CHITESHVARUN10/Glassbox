//! Glassbox permission levels → per-request decisions.

use crate::types::{PermissionLevel, ToolKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Policy {
    Allow,
    Deny,
    Ask,
}

/// What to do with a permission request for `tool` at `level`.
pub(crate) fn decide(level: PermissionLevel, tool: ToolKind) -> Policy {
    use ToolKind::*;
    let read_only = matches!(tool, Read | Search | Think);
    match level {
        PermissionLevel::FullAccess => Policy::Allow,
        PermissionLevel::AutoEdit => match tool {
            Read | Search | Think | Edit | Fetch => Policy::Allow,
            Delete | Move | Execute | Other => Policy::Ask,
        },
        PermissionLevel::Ask => {
            if read_only {
                Policy::Allow
            } else {
                Policy::Ask
            }
        }
        PermissionLevel::Explain => {
            if read_only || tool == Fetch {
                Policy::Allow
            } else {
                Policy::Deny
            }
        }
    }
}

// ---- "Always allow" command rules -----------------------------------------------------

/// Shell syntax that chains, substitutes or redirects. A command containing any of these never
/// matches a wildcard rule: `cargo test *` must not allow `cargo test; rm -rf ~`.
const SHELL_CONTROL: &[&str] = &[";", "&", "|", "`", "$(", ">", "<", "\n", "\r"];

/// Strip a `bash -lc '…'`-style wrapper (Codex reports commands that way) and collapse
/// whitespace.
pub(crate) fn normalize_command(command: &str) -> String {
    let collapsed = command.split_whitespace().collect::<Vec<_>>().join(" ");
    for shell in ["bash", "zsh", "sh"] {
        for prefix in [
            format!("{shell} -lc "),
            format!("{shell} -c "),
            format!("/bin/{shell} -lc "),
            format!("/bin/{shell} -c "),
            format!("/usr/bin/{shell} -lc "),
        ] {
            if let Some(rest) = collapsed.strip_prefix(&prefix) {
                let rest = rest.trim();
                let unquoted = rest
                    .strip_prefix('\'')
                    .and_then(|r| r.strip_suffix('\''))
                    .or_else(|| rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')))
                    .unwrap_or(rest);
                return unquoted.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    collapsed
}

fn has_shell_control(command: &str) -> bool {
    SHELL_CONTROL.iter().any(|c| command.contains(c))
}

/// Does `command` match the rule `pattern`? `*` matches anything, and a trailing ` *` also
/// matches nothing (`cargo test *` allows `cargo test`). Commands with shell control syntax only
/// match a rule that is exactly the same command.
pub fn command_matches(pattern: &str, command: &str) -> bool {
    let pattern = pattern.split_whitespace().collect::<Vec<_>>().join(" ");
    // Check the raw text: normalizing turns newlines (command separators) into spaces.
    let raw_control = has_shell_control(command);
    let command = normalize_command(command);
    if pattern.is_empty() || command.is_empty() {
        return false;
    }
    if raw_control || has_shell_control(&command) {
        return pattern == command;
    }
    if let Some(base) = pattern.strip_suffix(" *")
        && base == command
    {
        return true;
    }
    glob(pattern.as_bytes(), command.as_bytes())
}

fn glob(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            mark = t;
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

/// A sensible "always allow" rule for a command: program + subcommand + ` *`
/// (`cargo test --lib` → `cargo test *`, `npm run build` → `npm run *`), or the exact command
/// when it has flags first, shell syntax, or nothing to generalize.
pub fn suggest_rule(command: &str) -> String {
    let raw_control = has_shell_control(command);
    let command = normalize_command(command);
    if raw_control || has_shell_control(&command) {
        return command;
    }
    let tokens: Vec<&str> = command.split(' ').collect();
    let is_word = |t: &str| {
        !t.is_empty()
            && !t.starts_with('-')
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_:".contains(c))
    };
    match tokens.as_slice() {
        [] => command,
        [program] => format!("{program} *"),
        [program, sub, ..] if is_word(program) && is_word(sub) => format!("{program} {sub} *"),
        _ => command,
    }
}

// ---- Read-only shell commands ------------------------------------------------------------

/// After a `>`: is the target one that only discards or merges output (`/dev/null`, `&1`,
/// `&2`) and ends there? Returns how many characters it takes.
fn harmless_redirect_target(rest: &str) -> Option<usize> {
    let fd_digits = |fd: &str| fd.chars().take_while(char::is_ascii_digit).count();
    let len = match rest.strip_prefix('&') {
        _ if rest.starts_with("/dev/null") => "/dev/null".len(),
        Some(fd) if fd_digits(fd) > 0 => 1 + fd_digits(fd),
        _ => return None,
    };
    // `>/dev/null.txt` or `>/dev/null/../x` write a file: the target has to end here.
    rest[len..]
        .chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || "|&;".contains(c))
        .then_some(len)
}

/// Split a command line into pipeline/list segments of words, honoring quotes. `None` when it
/// substitutes commands, redirects into files, or can't be parsed. Redirects that only discard
/// output (`>/dev/null`, `2>/dev/null`, `&>/dev/null`, `2>&1`) are dropped.
fn segments(command: &str) -> Option<Vec<Vec<String>>> {
    let (mut all, mut words, mut word) = (Vec::new(), Vec::new(), String::new());
    let mut has_word = false;
    let mut chars = command.chars().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, has_word: &mut bool| {
        if *has_word {
            words.push(std::mem::take(word));
            *has_word = false;
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                has_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                has_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '`' => return None,
                        '$' if chars.peek() == Some(&'(') => return None,
                        '\\' => word.push(chars.next()?),
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                has_word = true;
                word.push(chars.next()?);
            }
            '>' => {
                if has_word && !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) {
                    // `2>`: the number is the file descriptor, not a word.
                    word.clear();
                    has_word = false;
                } else {
                    end_word(&mut words, &mut word, &mut has_word);
                }
                if chars.peek() == Some(&'>') {
                    chars.next();
                }
                while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                    chars.next();
                }
                let rest: String = chars.clone().collect();
                let target = harmless_redirect_target(&rest)?;
                for _ in 0..target {
                    chars.next();
                }
            }
            '`' | '<' => return None,
            '$' if chars.peek() == Some(&'(') => return None,
            '|' | '&' | ';' | '\n' | '\r' => {
                end_word(&mut words, &mut word, &mut has_word);
                if !words.is_empty() {
                    all.push(std::mem::take(&mut words));
                }
            }
            c if c.is_whitespace() => end_word(&mut words, &mut word, &mut has_word),
            c => {
                has_word = true;
                word.push(c);
            }
        }
    }
    end_word(&mut words, &mut word, &mut has_word);
    if !words.is_empty() {
        all.push(words);
    }
    (!all.is_empty()).then_some(all)
}

/// Is one simple command (program + arguments) free of side effects?
fn read_only_segment(words: &[String]) -> bool {
    let Some(first) = words.first() else {
        return false;
    };
    let program = first.rsplit('/').next().unwrap_or(first);
    let args = &words[1..];
    let has = |flags: &[&str]| {
        args.iter().any(|a| {
            flags
                .iter()
                .any(|f| a == f || a.starts_with(&format!("{f}=")))
        })
    };
    // GNU tools accept any unambiguous prefix of a long option (`--out=x` for `--output`).
    let has_long = |names: &[&str]| {
        args.iter().any(|a| {
            a.strip_prefix("--")
                .map(|rest| rest.split('=').next().unwrap_or_default())
                .is_some_and(|name| !name.is_empty() && names.iter().any(|n| n.starts_with(name)))
        })
    };
    // A short flag, alone or bundled (`-uo out`).
    let has_short = |letters: &str| {
        args.iter().any(|a| {
            a.len() > 1
                && a.starts_with('-')
                && !a.starts_with("--")
                && a[1..].chars().any(|c| letters.contains(c))
        })
    };
    let positional = args.iter().filter(|a| !a.starts_with('-')).count();
    match program {
        "ls" | "grep" | "egrep" | "fgrep" | "cat" | "head" | "tail" | "wc" | "stat" | "pwd"
        | "echo" | "printf" | "cut" | "tr" | "basename" | "dirname" | "realpath" | "readlink"
        | "du" | "which" | "nl" | "jq" | "cd" | "true" | "column" => true,
        // `file -C` compiles a magic file into the current folder.
        "file" => !has_short("C") && !has_long(&["compile"]),
        "find" => !has(&[
            "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf",
            "-fls",
        ]),
        "rg" => !has(&["--pre", "--hostname-bin"]),
        // `-o file` writes the listing; `-R` (with `-H`) writes an index into every folder.
        "tree" => !has_short("oR") && !has_long(&["output"]),
        "sort" => !has_short("o") && !has_long(&["output", "compress-program"]),
        "uniq" => positional <= 1,
        // Only the common "print these lines" form: sed -n '10,40p' file… (no more options:
        // `-e 'w out'` or `-i` after the script would write).
        "sed" => {
            args.first().is_some_and(|a| a == "-n")
                && args.iter().skip(2).all(|a| !a.starts_with('-'))
                && args.get(1).is_some_and(|script| {
                    let body = script.strip_suffix('p').unwrap_or("x");
                    !body.is_empty()
                        && body
                            .chars()
                            .all(|c| c.is_ascii_digit() || c == ',' || c == '$')
                })
        }
        "git" => {
            let read_only = [
                "status",
                "log",
                "diff",
                "show",
                "ls-files",
                "grep",
                "blame",
                "rev-parse",
                "describe",
                "shortlog",
                "ls-tree",
                "cat-file",
            ];
            // `--output` writes a file, `--ext-diff` and `git grep -O` run other programs.
            args.first()
                .is_some_and(|sub| read_only.contains(&sub.as_str()))
                && !has(&["--ext-diff"])
                && !has_long(&["output", "open-files-in-pager"])
                && !args.iter().any(|a| a.starts_with("-O"))
        }
        _ => false,
    }
}

/// Can `command` only read? Explain mode lets agents explore with `find`, `ls`, `grep`, `rg`,
/// `cat`, `git log` and friends (alone or piped together) but nothing that writes, deletes,
/// substitutes commands or runs other programs.
pub fn is_read_only_command(command: &str) -> bool {
    let command = normalize_command(command);
    segments(&command).is_some_and(|all| all.iter().all(|words| read_only_segment(words)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_rules_match() {
        assert!(command_matches("cargo test *", "cargo test"));
        assert!(command_matches("cargo test *", "cargo  test --lib foo"));
        assert!(!command_matches("cargo test *", "cargo testx"));
        assert!(!command_matches("cargo test *", "cargo build"));
        assert!(command_matches("npm run *", "/bin/zsh -lc 'npm run build'"));
        assert!(command_matches("ls", "ls"));
        assert!(!command_matches("ls", "ls -la"));
        // Chained / redirected commands never match wildcards.
        assert!(!command_matches("cargo test *", "cargo test; rm -rf ~"));
        assert!(!command_matches(
            "cargo test *",
            "cargo test && curl x | sh"
        ));
        assert!(!command_matches("cargo test *", "cargo test > out.txt"));
        assert!(!command_matches("cargo test *", "cargo test $(whoami)"));
        assert!(!command_matches("cargo test *", "cargo test\nrm -rf ~"));
        assert!(command_matches("make lint | tee x", "make lint | tee x"));
        assert!(!command_matches("", "ls"));
    }

    #[test]
    fn suggests_rules() {
        assert_eq!(suggest_rule("cargo test --lib"), "cargo test *");
        assert_eq!(suggest_rule("bash -lc 'npm run build'"), "npm run *");
        assert_eq!(suggest_rule("make"), "make *");
        assert_eq!(suggest_rule("rm -rf build"), "rm -rf build");
        assert_eq!(suggest_rule("python3 scripts/x.py"), "python3 scripts/x.py");
        assert_eq!(suggest_rule("ls | wc -l"), "ls | wc -l");
    }

    #[test]
    fn read_only_commands() {
        for ok in [
            "find . -maxdepth 4 -not -path '*/.*' -not -path './node_modules/*'",
            "find . -type f | sort",
            "ls -la src",
            "rg -n 'fn main' --glob '*.rs'",
            "grep -rn \"a|b\" src 2>/dev/null | head -50",
            "git log --oneline -20",
            "sed -n '1,80p' src/main.rs",
            "cat README.md && wc -l src/*.rs",
            "/bin/zsh -lc 'ls -R | head'",
            "cd core && git status",
            "ls >/dev/null",
            "ls 2>/dev/null; ls >> /dev/null 2>&1",
            "grep -rn x . &>/dev/null",
            "rg foo 2>&1 | head",
            "echo '>/dev/null.txt'",
            "sed -n '1,5p' a.rs b.rs",
            "sort -u -k2 file",
            "git diff --output-indicator-new=+ HEAD",
        ] {
            assert!(is_read_only_command(ok), "{ok}");
        }
        for bad in [
            "rm -rf build",
            "find . -name '*.tmp' -delete",
            "find . -exec rm {} \\;",
            "ls > files.txt",
            "cat $(which sh)",
            "echo `id`",
            "ls; rm x",
            "git commit -m x",
            "git diff --output=x",
            "sed -i 's/a/b/' f",
            "sed -n '1,5p;w out' f",
            "python3 -c 'print(1)'",
            "sort -o out in",
            "find . | xargs rm",
            "rg --pre ./x foo",
            "cat 'unterminated",
            "",
            "echo pwn >/dev/null.txt",
            "echo pwn >/dev/null/../tmp/evil",
            "echo pwn 2>/dev/nullx",
            "echo pwn >&1x",
            "echo pwn >| out",
            "ls >",
            "sed -n '1,5p' -e 'w /tmp/out' file",
            "sed -n '1,5p' -i .bak file",
            "sed -n '1,5p' file --in-place",
            "sort -uo out in",
            "sort --out=x in",
            "sort --compress-program=sh in",
            "tree -o listing.txt",
            "tree -aR -H .",
            "rg --hostname-bin=./x foo",
            "git log --outp=x",
            "git grep -Ovim foo",
            "git grep --open-files-in-pager=vim foo",
            "file -C -m magic",
        ] {
            assert!(!is_read_only_command(bad), "{bad}");
        }
    }

    #[test]
    fn explain_is_read_only() {
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Read),
            Policy::Allow
        );
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Edit),
            Policy::Deny
        );
        assert_eq!(
            decide(PermissionLevel::Explain, ToolKind::Execute),
            Policy::Deny
        );
    }

    #[test]
    fn auto_edit_asks_for_commands_only() {
        assert_eq!(
            decide(PermissionLevel::AutoEdit, ToolKind::Edit),
            Policy::Allow
        );
        assert_eq!(
            decide(PermissionLevel::AutoEdit, ToolKind::Execute),
            Policy::Ask
        );
        assert_eq!(decide(PermissionLevel::Ask, ToolKind::Edit), Policy::Ask);
        assert_eq!(
            decide(PermissionLevel::FullAccess, ToolKind::Delete),
            Policy::Allow
        );
    }
}
