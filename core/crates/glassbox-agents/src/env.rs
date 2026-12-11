//! Finding the user's agent CLIs.
//!
//! Apps launched from Finder/Dock get a minimal `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`), but the
//! agents live in places like `/opt/homebrew/bin`, `~/.local/bin` or an nvm directory, and
//! node-based CLIs (`codex`) also need `node` on `PATH`. So we ask the user's login shell for its
//! `PATH` once, and run every agent with it.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::process::Command;

use crate::types::{Provider, ProviderStatus};

const MARKER_START: &str = "__GLASSBOX_PATH_START__";
const MARKER_END: &str = "__GLASSBOX_PATH_END__";

/// The environment agents run in.
#[derive(Debug, Clone)]
pub struct ShellEnvironment {
    /// `PATH` to give agent processes.
    pub path: String,
}

impl ShellEnvironment {
    /// Resolve the login shell's `PATH` (5 s timeout), merged with the current `PATH` and common
    /// install locations.
    pub async fn detect() -> Self {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let script = format!("printf '%s%s%s' '{MARKER_START}' \"$PATH\" '{MARKER_END}'");
        let login_path = tokio::time::timeout(
            Duration::from_secs(5),
            Command::new(&shell)
                // -i so rc files that set up nvm/asdf/volta run; -l for profile files.
                .args(["-ilc", &script])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|out| {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let start = stdout.find(MARKER_START)? + MARKER_START.len();
            let end = stdout[start..].find(MARKER_END)? + start;
            Some(stdout[start..end].to_owned())
        });
        if login_path.is_none() {
            tracing::warn!(%shell, "couldn't read PATH from the login shell; using fallbacks");
        }
        Self {
            path: merge_paths(login_path.as_deref()),
        }
    }

    /// Absolute path of `binary` on this environment's `PATH`.
    pub fn find(&self, binary: &str) -> Option<PathBuf> {
        std::env::split_paths(&self.path)
            .map(|dir| dir.join(binary))
            .find(|candidate| is_executable(candidate))
    }

    /// Detect a provider's CLI, its version, and whether it supports what Glassbox needs.
    pub async fn provider_status(&self, provider: Provider) -> ProviderStatus {
        let Some(path) = self.find(provider.binary()) else {
            return ProviderStatus {
                provider,
                installed: false,
                ready: false,
                path: None,
                version: None,
                note: Some(install_hint(provider).into()),
            };
        };
        let version = self
            .run(&path, &["--version"])
            .await
            .map(|out| out.lines().next().unwrap_or_default().trim().to_owned());
        let (ready, note) = match provider {
            Provider::Antigravity => {
                // `agy acp` arrived in Antigravity CLI 1.5.0; older versions list no such command.
                let help = self.run(&path, &["help"]).await.unwrap_or_default();
                if help.split_whitespace().any(|w| w == "acp") {
                    (true, None)
                } else {
                    (
                        false,
                        Some("This Antigravity CLI is too old for ACP. Run `agy update` (needs 1.5.0 or later).".into()),
                    )
                }
            }
            _ => (true, None),
        };
        ProviderStatus {
            provider,
            installed: true,
            ready,
            path: Some(path.to_string_lossy().into_owned()),
            version,
            note,
        }
    }

    async fn run(&self, program: &Path, args: &[&str]) -> Option<String> {
        let output = tokio::time::timeout(
            Duration::from_secs(15),
            Command::new(program)
                .args(args)
                .env("PATH", &self.path)
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .ok()?
        .ok()?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Some(text)
    }
}

fn install_hint(provider: Provider) -> &'static str {
    match provider {
        Provider::Codex => {
            "Install with `npm install -g @openai/codex`, then run `codex` once to sign in."
        }
        Provider::ClaudeCode => {
            "Install Claude Code from claude.com/code, then run `claude` once to sign in."
        }
        Provider::Antigravity => {
            "Install the Antigravity CLI (agy) from antigravity.google, then sign in."
        }
        Provider::OpenCode => {
            "Install OpenCode from opencode.ai (`brew install opencode`), then run `opencode auth login` if you use a paid provider."
        }
    }
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Login-shell PATH first, then the current PATH, then common install locations; deduplicated.
fn merge_paths(login_path: Option<&str>) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let fallbacks = [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        &format!("{home}/.local/bin"),
        &format!("{home}/.cargo/bin"),
        &format!("{home}/.bun/bin"),
        &format!("{home}/.volta/bin"),
        &format!("{home}/.npm-global/bin"),
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ]
    .map(|s| s.to_owned());
    let current = std::env::var("PATH").unwrap_or_default();

    let mut seen = std::collections::HashSet::new();
    login_path
        .into_iter()
        .flat_map(|p| p.split(':'))
        .chain(current.split(':'))
        .chain(fallbacks.iter().map(String::as_str))
        .filter(|dir| !dir.is_empty() && seen.insert(dir.to_string()))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_dedupes_and_keeps_order() {
        let merged = merge_paths(Some("/a:/b:/a"));
        assert!(merged.starts_with("/a:/b:"));
        assert_eq!(merged.matches("/a:").count(), 1);
        assert!(merged.contains("/opt/homebrew/bin"));
    }

    #[tokio::test]
    async fn detects_login_shell_path() {
        let env = ShellEnvironment::detect().await;
        assert!(env.path.contains("/usr/bin"));
        assert!(env.find("sh").is_some());
    }
}
