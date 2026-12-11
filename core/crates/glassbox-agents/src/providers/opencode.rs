//! OpenCode (`opencode acp`). The conversation itself goes through the generic ACP client
//! ([`super::acp`]); this module adds what's specific to OpenCode: its model list, and the
//! permission config that makes it ask Glassbox before edits and commands.
//!
//! OpenCode allows every tool by default. Glassbox passes an inline config
//! (`OPENCODE_CONFIG_CONTENT`, merged over the user's own config) so edits and shell commands
//! arrive as ACP `session/request_permission` calls, where the hub applies the thread's
//! permission level and the project's command rules.

use std::time::Duration;

use serde_json::json;
use tokio::process::Command;

use super::SessionConfig;
use crate::{
    AgentError, Result,
    types::{ModelInfo, PermissionLevel},
};

/// Environment for an `opencode acp` process at a permission level.
pub(crate) fn environment(level: PermissionLevel) -> Vec<(String, String)> {
    let (edit, bash) = match level {
        PermissionLevel::Explain | PermissionLevel::Ask => ("ask", "ask"),
        PermissionLevel::AutoEdit => ("allow", "ask"),
        PermissionLevel::FullAccess => ("allow", "allow"),
    };
    let config = json!({
        "permission": { "edit": edit, "bash": bash, "webfetch": "ask" },
    });
    vec![("OPENCODE_CONFIG_CONTENT".into(), config.to_string())]
}

/// `opencode models`: one `provider/model` id per line.
pub(crate) async fn list_models(config: &SessionConfig) -> Result<Vec<ModelInfo>> {
    let output = tokio::time::timeout(
        Duration::from_secs(25),
        Command::new(&config.program)
            .arg("models")
            .current_dir(&config.cwd)
            .env("PATH", &config.env_path)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| AgentError::Protocol("Timed out listing OpenCode models".into()))?
    .map_err(|e| AgentError::Spawn(e.to_string()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AgentError::Protocol(format!(
            "opencode models failed: {}",
            stderr.trim()
        )));
    }
    Ok(parse_models(
        &String::from_utf8_lossy(&output.stdout),
        configured_default().as_deref(),
    ))
}

/// Local model runtimes. Their models are listed under "Older models" so the hosted ones
/// lead the picker.
const LOCAL_PROVIDERS: [&str; 4] = ["ollama", "lmstudio", "llama.cpp", "llamacpp"];

fn parse_models(text: &str, default: Option<&str>) -> Vec<ModelInfo> {
    let mut models: Vec<ModelInfo> = text
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && !line.contains(char::is_whitespace) && line.contains('/')
        })
        .map(|id| {
            let (provider, name) = id.split_once('/').unwrap_or(("", id));
            ModelInfo {
                id: id.to_owned(),
                display_name: display_name(name),
                description: Some(provider.to_owned()).filter(|p| !p.is_empty()),
                efforts: Vec::new(),
                default_effort: None,
                is_default: default == Some(id),
                is_secondary: LOCAL_PROVIDERS.contains(&provider),
                resolved_id: None,
            }
        })
        .collect();
    // The default first, then free models, then the rest, keeping OpenCode's order within each.
    models.sort_by_key(|m| (!m.is_default, !m.id.ends_with("-free")));
    models
}

/// `muse-ember-1.1-free` → `Muse Ember 1.1 Free`.
fn display_name(name: &str) -> String {
    name.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) if first.is_ascii_alphabetic() => {
                    first.to_uppercase().chain(chars).collect()
                }
                _ => word.to_owned(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The `model` set in the user's global OpenCode config, if any.
fn configured_default() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let dir = std::path::Path::new(&home).join(".config/opencode");
    ["opencode.json", "opencode.jsonc", "config.json"]
        .iter()
        .find_map(|name| std::fs::read_to_string(dir.join(name)).ok())
        .and_then(|text| {
            // Good enough for the `"model": "provider/id"` line; avoids a JSONC parser.
            let at = text.find("\"model\"")?;
            let rest = &text[at + 7..];
            let start = rest.find('"')? + 1;
            let end = start + rest[start..].find('"')?;
            let value = &rest[start..end];
            value.contains('/').then(|| value.to_owned())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_list() {
        let text = "ollama/qwen2.5-1.5b-instruct\nopencode/big-pickle\nopencode/muse-ember-1.1-free\n\nsome warning text\n";
        let models = parse_models(text, Some("opencode/big-pickle"));
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "opencode/big-pickle",
                "opencode/muse-ember-1.1-free",
                "ollama/qwen2.5-1.5b-instruct"
            ]
        );
        assert!(models[0].is_default);
        assert_eq!(models[1].display_name, "Muse Ember 1.1 Free");
        assert_eq!(models[1].description.as_deref(), Some("opencode"));
        assert!(models[2].is_secondary);
        assert!(!models[1].is_secondary);
    }

    #[test]
    fn permission_config_follows_level() {
        let env = environment(PermissionLevel::Explain);
        assert_eq!(env[0].0, "OPENCODE_CONFIG_CONTENT");
        let config: serde_json::Value = serde_json::from_str(&env[0].1).unwrap();
        assert_eq!(config["permission"]["edit"], "ask");
        assert_eq!(config["permission"]["bash"], "ask");
        let full: serde_json::Value =
            serde_json::from_str(&environment(PermissionLevel::FullAccess)[0].1).unwrap();
        assert_eq!(full["permission"]["edit"], "allow");
    }
}

#[cfg(test)]
#[tokio::test]
#[ignore = "runs the real OpenCode CLI"]
async fn opencode_models_live() {
    let env = crate::env::ShellEnvironment::detect().await;
    let Some(program) = env.find("opencode") else {
        return;
    };
    let config = SessionConfig {
        program,
        env_path: env.path.clone(),
        cwd: std::env::temp_dir(),
        level: PermissionLevel::Explain,
        resume_cursor: None,
        model: None,
        effort: None,
        mcp_url: None,
        env: Vec::new(),
    };
    let started = std::time::Instant::now();
    let models = super::list_models(crate::types::Provider::OpenCode, config).await;
    println!(
        "{:?} in {:?}",
        models.as_ref().map(|m| m
            .iter()
            .map(|m| (m.id.clone(), m.display_name.clone(), m.is_default))
            .collect::<Vec<_>>()),
        started.elapsed()
    );
}
