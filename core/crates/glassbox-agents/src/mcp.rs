//! Glassbox's own MCP server, attached to every agent session so agents can drive the app:
//! point at code, see what the user has selected, and check or show diagrams.
//!
//! Transport: MCP "streamable HTTP" on `127.0.0.1`, answering each POST with plain JSON (no
//! server-initiated messages, so no SSE stream). Each thread gets its own unguessable URL
//! (`/mcp/<token>`), which tells the server which conversation a tool call belongs to and keeps
//! other local processes from calling it blindly. Requests carrying a non-local `Origin` are
//! refused (DNS-rebinding protection, as the MCP spec requires).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use crate::providers::MCP_SERVER_NAME;

/// Result of a tool call, as text for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolResult {
    pub text: String,
    pub is_error: bool,
}

impl ToolResult {
    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
        }
    }

    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

/// Runs a tool for a thread: `(thread_id, tool_name, arguments)`.
pub(crate) type ToolHandler = Arc<dyn Fn(&str, &str, &Value) -> ToolResult + Send + Sync>;

pub(crate) struct McpServer {
    port: u16,
    /// token → thread id
    tokens: Mutex<HashMap<String, String>>,
    /// thread id → token
    by_thread: Mutex<HashMap<String, String>>,
    handler: ToolHandler,
}

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
/// Keep-alive connections idle this long are closed (agents reconnect on their next call), so a
/// client that hangs can't hold a task and socket until the app quits.
const IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);
/// Once a request has started, the rest of it has to arrive within this.
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const SUPPORTED_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Tools for the Glassbox app the user is reading your answer in. \
Use highlight_code to point at the lines you are explaining, get_selection to see what the user \
has selected, and check_diagram to validate a ```glassbox diagram before writing it.";

impl McpServer {
    /// Bind to a free local port and start serving. Must run inside a Tokio runtime.
    pub(crate) async fn start(handler: ToolHandler) -> std::io::Result<Arc<Self>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let server = Arc::new(Self {
            port: listener.local_addr()?.port(),
            tokens: Mutex::new(HashMap::new()),
            by_thread: Mutex::new(HashMap::new()),
            handler,
        });
        let accepting = Arc::clone(&server);
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let server = Arc::clone(&accepting);
                        tokio::spawn(async move {
                            if let Err(error) = server.serve(stream).await {
                                tracing::debug!(%error, "MCP connection ended");
                            }
                        });
                    }
                    Err(error) => {
                        tracing::warn!(%error, "MCP accept failed");
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                }
            }
        });
        Ok(server)
    }

    /// The MCP endpoint for a thread (stable for the app's lifetime).
    pub(crate) fn url_for(&self, thread_id: &str) -> String {
        let mut by_thread = self.by_thread.lock().unwrap();
        let token = by_thread
            .entry(thread_id.to_owned())
            .or_insert_with(|| {
                let token = format!(
                    "{}{}",
                    uuid::Uuid::new_v4().simple(),
                    uuid::Uuid::new_v4().simple()
                );
                self.tokens
                    .lock()
                    .unwrap()
                    .insert(token.clone(), thread_id.to_owned());
                token
            })
            .clone();
        format!("http://127.0.0.1:{}/mcp/{token}", self.port)
    }

    pub(crate) fn forget(&self, thread_id: &str) {
        if let Some(token) = self.by_thread.lock().unwrap().remove(thread_id) {
            self.tokens.lock().unwrap().remove(&token);
        }
    }

    async fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        let (read, mut write) = stream.into_split();
        let mut reader = BufReader::new(read);
        loop {
            // Wait (bounded) for the next request to start, then give it a deadline to finish.
            let Ok(buffer) = tokio::time::timeout(IDLE_TIMEOUT, reader.fill_buf()).await else {
                return Ok(());
            };
            if buffer?.is_empty() {
                return Ok(());
            }
            let request =
                match tokio::time::timeout(REQUEST_TIMEOUT, read_request(&mut reader)).await {
                    Err(_) => return Err(invalid("request timed out")),
                    Ok(request) => request?,
                };
            let Some(request) = request else {
                return Ok(());
            };
            let response = self.route(&request);
            let mut head = format!(
                "HTTP/1.1 {}\r\nContent-Length: {}\r\n",
                response.status,
                response.body.len()
            );
            if !response.body.is_empty() {
                head.push_str("Content-Type: application/json\r\n");
            }
            if let Some(allow) = response.allow {
                head.push_str(&format!("Allow: {allow}\r\n"));
            }
            if request.close {
                head.push_str("Connection: close\r\n");
            } else {
                head.push_str(&format!(
                    "Keep-Alive: timeout={}\r\n",
                    IDLE_TIMEOUT.as_secs()
                ));
            }
            head.push_str("\r\n");
            write.write_all(head.as_bytes()).await?;
            write.write_all(response.body.as_bytes()).await?;
            write.flush().await?;
            if request.close {
                return Ok(());
            }
        }
    }

    fn route(&self, request: &HttpRequest) -> HttpResponse {
        if let Some(origin) = request.header("origin")
            && !is_local_origin(origin)
        {
            return HttpResponse::status("403 Forbidden");
        }
        let token = request.path.strip_prefix("/mcp/").unwrap_or_default();
        let token = token.split('?').next().unwrap_or_default();
        let Some(thread_id) = self.tokens.lock().unwrap().get(token).cloned() else {
            return HttpResponse::status("404 Not Found");
        };
        match request.method.as_str() {
            "POST" => {}
            // No server-initiated stream; sessions need no explicit teardown.
            "GET" => {
                let mut response = HttpResponse::status("405 Method Not Allowed");
                response.allow = Some("POST, DELETE");
                return response;
            }
            "DELETE" => return HttpResponse::status("200 OK"),
            _ => return HttpResponse::status("405 Method Not Allowed"),
        }
        let message: Value = match serde_json::from_slice(&request.body) {
            Ok(value) => value,
            Err(error) => {
                return HttpResponse::json(
                    "400 Bad Request",
                    rpc_error(Value::Null, -32700, &format!("Parse error: {error}")),
                );
            }
        };
        let replies: Vec<Value> = match &message {
            Value::Array(batch) => batch
                .iter()
                .filter_map(|m| self.handle(&thread_id, m))
                .collect(),
            single => self.handle(&thread_id, single).into_iter().collect(),
        };
        match (message.is_array(), replies.len()) {
            (_, 0) => HttpResponse::status("202 Accepted"),
            (false, _) => HttpResponse::json("200 OK", replies.into_iter().next().unwrap()),
            (true, _) => HttpResponse::json("200 OK", Value::Array(replies)),
        }
    }

    /// One JSON-RPC message → its reply (`None` for notifications and responses).
    fn handle(&self, thread_id: &str, message: &Value) -> Option<Value> {
        let method = message["method"].as_str()?;
        let id = message.get("id").cloned();
        let params = &message["params"];
        let result = match method {
            "initialize" => {
                let requested = params["protocolVersion"].as_str().unwrap_or_default();
                let version = SUPPORTED_VERSIONS
                    .iter()
                    .find(|v| **v == requested)
                    .unwrap_or(&SUPPORTED_VERSIONS[1]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": MCP_SERVER_NAME, "title": "Glassbox", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default();
                if !TOOL_NAMES.contains(&name) {
                    Err((-32602, format!("Unknown tool: {name}")))
                } else {
                    let empty = json!({});
                    let arguments = params.get("arguments").unwrap_or(&empty);
                    let result = (self.handler)(thread_id, name, arguments);
                    Ok(json!({
                        "content": [{ "type": "text", "text": result.text }],
                        "isError": result.is_error,
                    }))
                }
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        let id = id?;
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => rpc_error(id, code, &message),
        })
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn is_local_origin(origin: &str) -> bool {
    let host = origin
        .split("://")
        .nth(1)
        .unwrap_or(origin)
        .split('/')
        .next()
        .unwrap_or_default();
    let host = host
        .rsplit_once(':')
        .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    // Not "null": sandboxed iframes and file:// pages send that.
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

/// The tools Glassbox offers. Every one only reads editor state or draws in the app.
/// Glassbox's MCP tools. All of them only read or point at things, so every permission level
/// allows them.
pub(crate) const TOOL_NAMES: &[&str] = &[
    "highlight_code",
    "get_selection",
    "get_open_files",
    "check_diagram",
    "show_diagram",
];

/// Is a tool title such as "MCP Tool check_diagram", "glassbox/show_diagram",
/// "glassbox_check_diagram" (OpenCode) or "mcp__glassbox__highlight_code" one of Glassbox's tools?
pub(crate) fn is_glassbox_tool_title(title: &str) -> bool {
    let title = title.trim();
    let name = [
        "MCP Tool ",
        "MCP tool ",
        "glassbox/",
        "glassbox.",
        "mcp__glassbox__",
        "glassbox__",
        "glassbox_",
    ]
    .iter()
    .find_map(|prefix| title.strip_prefix(prefix))
    .unwrap_or(title);
    TOOL_NAMES.contains(&name.trim())
}

pub(crate) fn tool_definitions() -> Value {
    let read_only =
        json!({ "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false });
    json!([
        {
            "name": "highlight_code",
            "title": "Highlight code",
            "description": "Open a file in the user's Glassbox editor and highlight a line range, to point at the code you are explaining. Use project-relative paths.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Project-relative file path, e.g. src/auth.rs" },
                    "start_line": { "type": "integer", "minimum": 1, "description": "First line (1-based)" },
                    "end_line": { "type": "integer", "minimum": 1, "description": "Last line (inclusive); defaults to start_line" },
                    "note": { "type": "string", "description": "Optional short label shown with the highlight" }
                },
                "required": ["path", "start_line"]
            },
            "annotations": read_only,
        },
        {
            "name": "get_selection",
            "title": "Get the user's selection",
            "description": "The code the user currently has selected in the Glassbox editor (path, line range and text), if any.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "get_open_files",
            "title": "Get open files",
            "description": "The files open in the user's Glassbox editor, and which one is focused.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "check_diagram",
            "title": "Check a diagram",
            "description": "Validate a Glassbox diagram (the JSON you would put in a ```glassbox block) and report what will be drawn, or exactly what is wrong.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "diagram": { "type": ["string", "object"], "description": "The diagram JSON" }
                },
                "required": ["diagram"]
            },
            "annotations": read_only,
        },
        {
            "name": "show_diagram",
            "title": "Show a diagram on the canvas",
            "description": "Open a Glassbox diagram in the large explain canvas above the editor (optionally playing its steps, which highlight each step's code). Still include the ```glassbox block in your answer so it is saved with the chat.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "diagram": { "type": ["string", "object"], "description": "The diagram JSON" },
                    "autoplay": { "type": "boolean", "description": "Play the steps right away (default false)" }
                },
                "required": ["diagram"]
            },
            "annotations": read_only,
        },
    ])
}

// ---- Minimal HTTP/1.1 -----------------------------------------------------------------

struct HttpRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    close: bool,
}

impl HttpRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

struct HttpResponse {
    status: &'static str,
    body: String,
    allow: Option<&'static str>,
}

impl HttpResponse {
    fn status(status: &'static str) -> Self {
        Self {
            status,
            body: String::new(),
            allow: None,
        }
    }

    fn json(status: &'static str, value: Value) -> Self {
        Self {
            status,
            body: value.to_string(),
            allow: None,
        }
    }
}

fn invalid(message: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.to_owned())
}

/// Read one request; `None` when the client closed the connection between requests.
async fn read_request<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> std::io::Result<Option<HttpRequest>> {
    let mut line = String::new();
    // Skip blank lines between pipelined requests.
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            return Ok(None);
        }
        if !line.trim().is_empty() {
            break;
        }
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(|| invalid("no method"))?.to_owned();
    let path = parts.next().ok_or_else(|| invalid("no path"))?.to_owned();
    let version = parts.next().unwrap_or("HTTP/1.1").to_owned();

    let mut headers = Vec::new();
    let mut total = line.len();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).await?;
        total += n;
        if n == 0 || total > MAX_HEADER_BYTES {
            return Err(invalid("headers too large or truncated"));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };

    let body = if header("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        let mut body = Vec::new();
        loop {
            line.clear();
            reader.read_line(&mut line).await?;
            let size_text = line.trim().split(';').next().unwrap_or_default();
            let size = usize::from_str_radix(size_text, 16).map_err(|_| invalid("bad chunk"))?;
            if body.len() + size > MAX_BODY_BYTES {
                return Err(invalid("body too large"));
            }
            if size == 0 {
                // Trailers until a blank line.
                loop {
                    line.clear();
                    if reader.read_line(&mut line).await? == 0 || line.trim().is_empty() {
                        break;
                    }
                }
                break;
            }
            let start = body.len();
            body.resize(start + size, 0);
            reader.read_exact(&mut body[start..]).await?;
            line.clear();
            reader.read_line(&mut line).await?; // CRLF after the chunk
        }
        body
    } else {
        let length: usize = header("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if length > MAX_BODY_BYTES {
            return Err(invalid("body too large"));
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).await?;
        body
    };

    let connection = header("connection").unwrap_or_default();
    let close = connection.eq_ignore_ascii_case("close")
        || (version == "HTTP/1.0" && !connection.eq_ignore_ascii_case("keep-alive"));
    Ok(Some(HttpRequest {
        method,
        path,
        headers,
        body,
        close,
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn recognizes_glassbox_tool_titles() {
        use super::is_glassbox_tool_title as is;
        assert!(is("MCP Tool check_diagram"));
        assert!(is("glassbox/show_diagram"));
        assert!(is("mcp__glassbox__highlight_code"));
        assert!(is("glassbox.get_open_files"));
        assert!(is("glassbox_check_diagram"));
        assert!(!is("MCP Tool delete_everything"));
        assert!(!is("find . -name show_diagram.json"));
        assert!(!is("rm -rf / check_diagram"));
        assert!(!is("MCP Tool check_diagram; rm x"));
    }

    use super::*;
    use tokio::io::AsyncWriteExt;

    async fn post(url: &str, body: &str, extra: &str) -> (String, String) {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut stream = TcpStream::connect(host).await.unwrap();
        let request = format!(
            "POST /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (head.lines().next().unwrap().to_owned(), body.to_owned())
    }

    #[tokio::test]
    async fn speaks_mcp_over_http() {
        let handler: ToolHandler = Arc::new(|thread, tool, args| {
            ToolResult::ok(format!(
                "{thread}:{tool}:{}",
                args["path"].as_str().unwrap_or("")
            ))
        });
        let server = McpServer::start(handler).await.unwrap();
        let url = server.url_for("thread-1");
        assert_eq!(url, server.url_for("thread-1"), "stable per thread");

        let (status, body) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
            "",
        )
        .await;
        assert_eq!(status, "HTTP/1.1 200 OK");
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(value["result"]["serverInfo"]["name"], "glassbox");

        let (status, body) = post(
            &url,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "",
        )
        .await;
        assert_eq!(
            (status.as_str(), body.as_str()),
            ("HTTP/1.1 202 Accepted", "")
        );

        let (_, body) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            "",
        )
        .await;
        let value: Value = serde_json::from_str(&body).unwrap();
        let names: Vec<_> = value["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        assert!(names.contains(&"highlight_code".to_owned()));

        let (_, body) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"highlight_code","arguments":{"path":"src/a.rs","start_line":3}}}"#,
            "",
        )
        .await;
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            value["result"]["content"][0]["text"],
            "thread-1:highlight_code:src/a.rs"
        );
        assert_eq!(value["result"]["isError"], false);

        let (_, body) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rm_rf","arguments":{}}}"#,
            "",
        )
        .await;
        assert!(body.contains("Unknown tool"), "{body}");

        // Wrong token, foreign origin.
        let bad = url.replace("/mcp/", "/mcp/x");
        let (status, _) = post(&bad, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "").await;
        assert_eq!(status, "HTTP/1.1 404 Not Found");
        let (status, _) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            "Origin: https://evil.example\r\n",
        )
        .await;
        assert_eq!(status, "HTTP/1.1 403 Forbidden");
        let (status, _) = post(
            &url,
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            "Origin: http://localhost:5173\r\n",
        )
        .await;
        assert_eq!(status, "HTTP/1.1 200 OK");

        server.forget("thread-1");
        let (status, _) = post(&url, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#, "").await;
        assert_eq!(status, "HTTP/1.1 404 Not Found");
    }

    #[test]
    fn local_origins() {
        assert!(is_local_origin("http://127.0.0.1:1234"));
        assert!(is_local_origin("http://localhost"));
        assert!(!is_local_origin("https://example.com"));
        assert!(!is_local_origin("http://localhost.evil.com"));
        assert!(!is_local_origin("null"));
    }

    #[test]
    fn tool_names_match_definitions() {
        let defined: Vec<String> = tool_definitions()
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(defined, TOOL_NAMES);
    }
}
