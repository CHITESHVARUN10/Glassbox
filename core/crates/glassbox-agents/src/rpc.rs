//! Line-delimited JSON-RPC over a child process's stdio.
//!
//! Used by both Codex's app-server (JSON-RPC without the `"jsonrpc"` member) and ACP agents
//! (JSON-RPC 2.0). Handles request/response correlation and surfaces server notifications and
//! server→client requests as [`Incoming`] messages.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout},
    sync::{mpsc, oneshot},
};

use crate::{AgentError, Result};

/// A message initiated by the other side.
#[derive(Debug)]
pub(crate) enum Incoming {
    Notification {
        method: String,
        params: Value,
    },
    Request {
        id: Value,
        method: String,
        params: Value,
    },
}

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, String>>>>>;

pub(crate) struct RpcClient {
    stdin: tokio::sync::Mutex<ChildStdin>,
    next_id: AtomicU64,
    pending: Pending,
    /// Include `"jsonrpc": "2.0"` in outgoing messages.
    jsonrpc_member: bool,
}

impl RpcClient {
    /// Start reading `stdout`. Returns the client and the stream of incoming messages, which
    /// ends when the process closes stdout.
    pub(crate) fn start(
        stdin: ChildStdin,
        stdout: ChildStdout,
        jsonrpc_member: bool,
    ) -> (Arc<Self>, mpsc::UnboundedReceiver<Incoming>) {
        let pending: Pending = Arc::default();
        let (tx, rx) = mpsc::unbounded_channel();
        let client = Arc::new(Self {
            stdin: tokio::sync::Mutex::new(stdin),
            next_id: AtomicU64::new(1),
            pending: Arc::clone(&pending),
            jsonrpc_member,
        });

        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let Ok(message) = serde_json::from_str::<Value>(line) else {
                    tracing::debug!(line, "ignoring non-JSON output from agent");
                    continue;
                };
                let method = message
                    .get("method")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let id = message.get("id").cloned().filter(|v| !v.is_null());
                match (method, id) {
                    (Some(method), Some(id)) => {
                        let params = message.get("params").cloned().unwrap_or(Value::Null);
                        let _ = tx.send(Incoming::Request { id, method, params });
                    }
                    (Some(method), None) => {
                        let params = message.get("params").cloned().unwrap_or(Value::Null);
                        let _ = tx.send(Incoming::Notification { method, params });
                    }
                    (None, Some(id)) => {
                        let Some(id) = id.as_u64() else { continue };
                        let Some(waiter) = pending.lock().unwrap().remove(&id) else {
                            continue;
                        };
                        let result = match message.get("error") {
                            Some(error) => Err(error
                                .get("message")
                                .and_then(Value::as_str)
                                .map_or_else(|| error.to_string(), str::to_owned)),
                            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                        };
                        let _ = waiter.send(result);
                    }
                    (None, None) => {}
                }
            }
            // Process gone: fail everything still waiting.
            for (_, waiter) in pending.lock().unwrap().drain() {
                let _ = waiter.send(Err("the agent process exited".into()));
            }
        });

        (client, rx)
    }

    async fn write(&self, mut message: Value) -> Result<()> {
        if self.jsonrpc_member {
            message["jsonrpc"] = json!("2.0");
        }
        let mut line =
            serde_json::to_vec(&message).map_err(|e| AgentError::Protocol(e.to_string()))?;
        line.push(b'\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(&line)
            .await
            .map_err(|_| AgentError::Exited)?;
        stdin.flush().await.map_err(|_| AgentError::Exited)?;
        Ok(())
    }

    /// Send a request and wait for its result.
    pub(crate) async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        if let Err(error) = self
            .write(json!({ "id": id, "method": method, "params": params }))
            .await
        {
            self.pending.lock().unwrap().remove(&id);
            return Err(error);
        }
        match rx.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(message)) => Err(AgentError::Protocol(format!("{method}: {message}"))),
            Err(_) => Err(AgentError::Exited),
        }
    }

    pub(crate) async fn notify(&self, method: &str, params: Option<Value>) -> Result<()> {
        let mut message = json!({ "method": method });
        if let Some(params) = params {
            message["params"] = params;
        }
        self.write(message).await
    }

    pub(crate) async fn respond(&self, id: Value, result: Value) -> Result<()> {
        self.write(json!({ "id": id, "result": result })).await
    }

    pub(crate) async fn respond_error(&self, id: Value, code: i64, message: &str) -> Result<()> {
        self.write(json!({ "id": id, "error": { "code": code, "message": message } }))
            .await
    }
}
