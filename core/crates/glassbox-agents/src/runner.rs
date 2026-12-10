//! The run panel: shell commands the user starts in a project, with streamed output.

use std::{
    collections::HashMap,
    path::PathBuf,
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

use tokio::{io::AsyncReadExt, process::Command, sync::mpsc};

use crate::types::AgentEvent;

/// Output is sent in pieces of at most this many bytes, at most every [`FLUSH_EVERY`].
const CHUNK_BYTES: usize = 16 * 1024;
const FLUSH_EVERY: Duration = Duration::from_millis(50);

/// Running commands by run id → process group id.
#[derive(Default)]
pub(crate) struct Runner {
    running: Mutex<HashMap<String, i32>>,
}

pub(crate) struct RunSpec {
    pub run_id: String,
    pub command: String,
    pub cwd: PathBuf,
    pub path: String,
}

impl Runner {
    /// Start `spec.command` with the user's login shell `PATH`. Events go to `emit`.
    pub(crate) fn start(
        self: &std::sync::Arc<Self>,
        spec: RunSpec,
        emit: impl Fn(AgentEvent) + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| s.starts_with('/'))
            .unwrap_or_else(|| "/bin/zsh".to_owned());
        let mut child = Command::new(&shell)
            .arg("-c")
            .arg(&spec.command)
            .current_dir(&spec.cwd)
            .env("PATH", &spec.path)
            // Plain, unbuffered output for a non-terminal view.
            .env("TERM", "dumb")
            .env("PYTHONUNBUFFERED", "1")
            .env("CLICOLOR", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Own process group, so Stop ends everything the command started.
            .process_group(0)
            .kill_on_drop(true)
            .spawn()?;
        let pgid = child.id().map(|id| id as i32).unwrap_or_default();
        self.running
            .lock()
            .unwrap()
            .insert(spec.run_id.clone(), pgid);

        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        for pipe in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut pipe = pipe;
                let mut buffer = vec![0u8; 8192];
                while let Ok(n) = pipe.read(&mut buffer).await {
                    if n == 0 || tx.send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        let runner = std::sync::Arc::clone(self);
        let started = Instant::now();
        tokio::spawn(async move {
            let run_id = spec.run_id;
            let mut pending: Vec<u8> = Vec::new();
            let mut last_flush = Instant::now();
            let flush = |pending: &mut Vec<u8>, all: bool| {
                // Never split a UTF-8 sequence between events.
                let cut = if all {
                    pending.len()
                } else {
                    utf8_boundary(pending)
                };
                if cut == 0 {
                    return;
                }
                let text = String::from_utf8_lossy(&pending[..cut]).into_owned();
                pending.drain(..cut);
                emit(AgentEvent::RunOutput {
                    run_id: run_id.clone(),
                    text,
                });
            };
            loop {
                let timeout = tokio::time::timeout(FLUSH_EVERY, rx.recv()).await;
                match timeout {
                    Ok(Some(bytes)) => {
                        pending.extend_from_slice(&bytes);
                        if pending.len() >= CHUNK_BYTES || last_flush.elapsed() >= FLUSH_EVERY {
                            flush(&mut pending, false);
                            last_flush = Instant::now();
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        flush(&mut pending, false);
                        last_flush = Instant::now();
                    }
                }
            }
            flush(&mut pending, true);
            let status = child.wait().await.ok();
            runner.running.lock().unwrap().remove(&run_id);
            emit(AgentEvent::RunFinished {
                run_id,
                exit_code: status.and_then(|s| s.code()),
                duration_ms: started.elapsed().as_millis() as u64,
            });
        });
        Ok(())
    }

    /// Stop a run: SIGTERM to its process group, then SIGKILL if it is still running.
    pub(crate) fn stop(self: &std::sync::Arc<Self>, run_id: &str) {
        let Some(pgid) = self.running.lock().unwrap().get(run_id).copied() else {
            return;
        };
        if pgid <= 1 {
            return;
        }
        signal_group(pgid, "-TERM");
        let runner = std::sync::Arc::clone(self);
        let run_id = run_id.to_owned();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if runner.running.lock().unwrap().contains_key(&run_id) {
                signal_group(pgid, "-KILL");
            }
        });
    }

    pub(crate) fn stop_all(self: &std::sync::Arc<Self>) {
        let groups: Vec<i32> = self.running.lock().unwrap().values().copied().collect();
        for pgid in groups.into_iter().filter(|g| *g > 1) {
            signal_group(pgid, "-KILL");
        }
    }
}

fn signal_group(pgid: i32, signal: &str) {
    let _ = std::process::Command::new("/bin/kill")
        .args([signal, "--", &format!("-{pgid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Length of the longest prefix that doesn't end inside a UTF-8 sequence.
fn utf8_boundary(bytes: &[u8]) -> usize {
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => bytes.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn spec(command: &str) -> RunSpec {
        RunSpec {
            run_id: uuid::Uuid::new_v4().to_string(),
            command: command.to_owned(),
            cwd: std::env::temp_dir(),
            path: "/usr/bin:/bin".to_owned(),
        }
    }

    async fn collect(
        runner: &Arc<Runner>,
        spec: RunSpec,
        stop_after: Option<Duration>,
    ) -> (String, Option<i32>) {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let run_id = spec.run_id.clone();
        runner
            .start(spec, move |e| {
                let _ = tx.send(e);
            })
            .unwrap();
        if let Some(delay) = stop_after {
            tokio::time::sleep(delay).await;
            runner.stop(&run_id);
        }
        let mut output = String::new();
        while let Some(event) = rx.recv().await {
            match event {
                AgentEvent::RunOutput { text, .. } => output.push_str(&text),
                AgentEvent::RunFinished { exit_code, .. } => return (output, exit_code),
                _ => {}
            }
        }
        unreachable!()
    }

    #[tokio::test]
    async fn runs_and_reports_exit_codes() {
        let runner = Arc::new(Runner::default());
        let (output, code) =
            collect(&runner, spec("echo hello; echo oops >&2; exit 3"), None).await;
        assert!(
            output.contains("hello") && output.contains("oops"),
            "{output}"
        );
        assert_eq!(code, Some(3));
    }

    #[tokio::test]
    async fn stop_ends_the_process_group() {
        let runner = Arc::new(Runner::default());
        let started = Instant::now();
        let (_, code) = collect(
            &runner,
            spec("sleep 30 & sleep 30; wait"),
            Some(Duration::from_millis(300)),
        )
        .await;
        assert_eq!(code, None, "killed by a signal");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn utf8_boundaries() {
        let text = "héllo".as_bytes();
        assert_eq!(utf8_boundary(&text[..2]), 1);
        assert_eq!(utf8_boundary(text), text.len());
    }
}
