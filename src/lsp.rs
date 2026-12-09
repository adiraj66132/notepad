//! A small Language Server Protocol client.
//!
//! Notepad speaks LSP over stdio to the language server installed on the
//! machine (`rust-analyzer`, `pyright-langserver`, `clangd`, ...). It shows
//! diagnostics, hover information and completions for the open document.
//!
//! Nothing is bundled: if no server for the file type is installed the status
//! bar says so and the editor keeps working as a plain text editor.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Pos2};
use serde_json::{Value, json};

const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub severity: u8,
    pub message: String,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct CompletionItem {
    pub label: String,
    /// Pre-lowercased label for fast, allocation-free prefix filtering.
    pub label_lower: String,
    pub detail: String,
    pub insert: String,
}

#[derive(Clone, Debug)]
pub struct HoverPopup {
    pub text: String,
    pub pos: Pos2,
    pub expires: f64,
}

#[derive(Clone, Debug)]
pub struct CompletionPopup {
    pub items: Vec<CompletionItem>,
    pub selected: usize,
    pub start: usize,
}

#[derive(Clone, Copy)]
pub struct ServerSpec {
    pub language_id: &'static str,
    pub label: &'static str,
    pub commands: &'static [(&'static str, &'static [&'static str])],
}

const NO_ARGS: &[&str] = &[];
const STDIO_ARG: &[&str] = &["--stdio"];

pub fn server_for_path(path: &Path) -> Option<ServerSpec> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let spec = |language_id, label, commands| ServerSpec {
        language_id,
        label,
        commands,
    };

    Some(match extension.as_str() {
        "rs" => spec("rust", "Rust", &[("rust-analyzer", NO_ARGS)]),
        "py" | "pyi" | "pyw" => spec(
            "python",
            "Python",
            &[("pyright-langserver", STDIO_ARG), ("pylsp", NO_ARGS)],
        ),
        "ts" | "tsx" | "mts" | "cts" => spec(
            "typescript",
            "TypeScript",
            &[("typescript-language-server", STDIO_ARG)],
        ),
        "js" | "jsx" | "mjs" | "cjs" => spec(
            "javascript",
            "JavaScript",
            &[("typescript-language-server", STDIO_ARG)],
        ),
        "c" | "h" => spec("c", "C", &[("clangd", NO_ARGS)]),
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => spec("cpp", "C++", &[("clangd", NO_ARGS)]),
        "go" => spec("go", "Go", &[("gopls", NO_ARGS)]),
        _ => return None,
    })
}

/// Pick the folder a language server should treat as its workspace root.
///
/// Starting the server in the file's own folder (the old behaviour) means
/// rust-analyzer, for example, never sees the surrounding `Cargo.toml` and
/// reports spurious errors. Walk up until a language marker (or the repository
/// root) is found instead.
fn workspace_root(file: &Path, language_id: &str) -> PathBuf {
    let markers: &[&str] = match language_id {
        "rust" => &["Cargo.toml"],
        "python" => &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
        ],
        "typescript" | "javascript" => &["package.json", "tsconfig.json", "jsconfig.json"],
        "c" | "cpp" => &["compile_commands.json", "CMakeLists.txt", "Makefile"],
        "go" => &["go.mod"],
        _ => &[],
    };
    let Some(parent) = file.parent() else {
        return PathBuf::from(".");
    };

    for directory in parent.ancestors().take(12) {
        if markers
            .iter()
            .any(|marker| directory.join(marker).is_file())
            || directory.join(".git").exists()
        {
            return directory.to_path_buf();
        }
    }
    parent.to_path_buf()
}

// ----------------------------------------------------------------------
// UI-facing state

#[derive(Default)]
pub struct LspState {
    client: Option<LspClient>,
    path: Option<PathBuf>,
    pub status: String,
    pub error: Option<String>,
    dirty_at: Option<f64>,
    next_hover_at: f64,
    hover_request_pos: Option<Pos2>,
    pub hover: Option<HoverPopup>,
    pub completion: Option<CompletionPopup>,
    completion_start: usize,
    pub completion_pending: bool,
}

impl LspState {
    pub fn diagnostics(&self) -> &[Diagnostic] {
        self.client
            .as_ref()
            .map_or(&[], |client| client.diagnostics.as_slice())
    }

    pub fn server_name(&self) -> Option<&'static str> {
        self.client.as_ref().map(|client| client.server)
    }

    /// Start or stop the server for `path`, exchange messages and pick up results.
    pub fn sync(&mut self, ctx: &egui::Context, path: Option<&Path>, text: &str, now: f64) {
        let changed = match (path, self.path.as_deref()) {
            (Some(a), Some(b)) => a != b,
            (None, None) => false,
            _ => true,
        };
        if changed {
            self.client = None;
            self.path = path.map(Path::to_path_buf);
            self.error = None;
            self.hover = None;
            self.completion = None;
            self.dirty_at = None;

            match path {
                Some(path) => match server_for_path(path) {
                    Some(spec) => match LspClient::start(path, spec, text, ctx) {
                        Ok(client) => {
                            self.status = format!("{} · {}", spec.label, client.server);
                            self.client = Some(client);
                        }
                        Err(error) => {
                            self.status = "LSP unavailable".to_owned();
                            self.error = Some(error);
                        }
                    },
                    None => {
                        self.status = "No language server for this file type".to_owned();
                    }
                },
                None => {
                    self.status = "LSP idle".to_owned();
                }
            }
        }

        let Some(client) = &mut self.client else {
            return;
        };
        client.poll();
        if let Some(error) = client.error.take() {
            self.status = "LSP stopped".to_owned();
            self.error = Some(error);
            self.client = None;
            return;
        }

        if let Some(dirty_at) = self.dirty_at
            && now - dirty_at >= 0.18
        {
            client.sync_text(text);
            self.dirty_at = None;
        }

        // Text changes are debounced. Make sure a frame still happens when the
        // debounce expires, otherwise diagnostics would wait for the next
        // keystroke once the user stops typing.
        if let Some(dirty_at) = self.dirty_at {
            let wait = (dirty_at + 0.18 - now).max(0.01);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }

        if let Some(text) = client.take_hover() {
            let pos = self.hover_request_pos.unwrap_or(Pos2::ZERO);
            self.hover = Some(HoverPopup {
                text,
                pos,
                expires: now + 9.0,
            });
        }

        if let Some(items) = client.take_completions() {
            self.completion_pending = false;
            self.completion = if items.is_empty() {
                None
            } else {
                Some(CompletionPopup {
                    items,
                    selected: 0,
                    start: self.completion_start,
                })
            };
        }

        if self.hover.as_ref().is_some_and(|hover| hover.expires < now) {
            self.hover = None;
        }
    }

    pub fn mark_dirty(&mut self, now: f64) {
        self.dirty_at = Some(now);
    }

    pub fn request_hover(&mut self, line: usize, character: usize, pointer: Pos2, now: f64) {
        let Some(client) = &mut self.client else {
            return;
        };
        if !client.is_ready() {
            return;
        }
        self.hover_request_pos = Some(pointer);
        self.next_hover_at = now + 0.85;
        client.request_hover(line, character);
    }

    pub fn hover_request_allowed(&self, now: f64) -> bool {
        now >= self.next_hover_at
    }

    pub fn request_completion(
        &mut self,
        line: usize,
        character: usize,
        start: usize,
    ) -> Result<(), &'static str> {
        let Some(client) = &mut self.client else {
            return Err("No language server for this file type");
        };
        if !client.is_ready() {
            return Err("Language server is still starting");
        }
        client.request_completion(line, character);
        self.completion_start = start;
        self.completion_pending = true;
        Ok(())
    }

    pub fn dismiss_completion(&mut self) {
        self.completion = None;
        self.completion_pending = false;
    }
}

// ----------------------------------------------------------------------
// Protocol client

#[derive(Clone, Copy)]
enum Pending {
    Initialize,
    Hover,
    Completion,
}

struct LspClient {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    pending: HashMap<i64, Pending>,
    next_id: i64,
    opened: bool,
    version: i64,
    uri: String,
    root_uri: String,
    root_name: String,
    language_id: &'static str,
    server: &'static str,
    initial_text: String,
    pub diagnostics: Vec<Diagnostic>,
    hover: Option<String>,
    completions: Option<Vec<CompletionItem>>,
    error: Option<String>,
}

impl LspClient {
    fn start(
        path: &Path,
        spec: ServerSpec,
        text: &str,
        ctx: &egui::Context,
    ) -> Result<Self, String> {
        let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let root = workspace_root(&absolute, spec.language_id);
        let root_uri = path_to_uri(&root);
        let root_name = root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "workspace".to_owned());
        let uri = path_to_uri(&absolute);

        let mut last_error = String::new();
        for (command, args) in spec.commands {
            let mut process = Command::new(command);
            process
                .args(*args)
                .current_dir(&root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt as _;
                // CREATE_NO_WINDOW: don't flash a console for the server.
                process.creation_flags(0x0800_0000);
            }

            let mut child = match process.spawn() {
                Ok(child) => child,
                Err(error) => {
                    last_error = format!("{command}: {error}");
                    continue;
                }
            };
            let Some(stdin) = child.stdin.take() else {
                last_error = format!("{command}: stdin unavailable");
                continue;
            };
            let Some(stdout) = child.stdout.take() else {
                last_error = format!("{command}: stdout unavailable");
                continue;
            };

            let (tx, rx) = mpsc::channel();
            let repaint = ctx.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("notepad-lsp".to_owned())
                .spawn(move || {
                    let mut reader = BufReader::new(stdout);
                    while let Some(message) = read_message(&mut reader) {
                        if tx.send(message).is_err() {
                            break;
                        }
                        repaint.request_repaint();
                    }
                })
            {
                last_error = format!("{command}: {error}");
                continue;
            }

            let mut client = Self {
                child,
                stdin,
                rx,
                pending: HashMap::new(),
                next_id: 1,
                opened: false,
                version: 0,
                uri,
                root_uri,
                root_name,
                language_id: spec.language_id,
                server: command,
                initial_text: text.to_owned(),
                diagnostics: Vec::new(),
                hover: None,
                completions: None,
                error: None,
            };
            client.initialize();
            return Ok(client);
        }

        Err(format!(
            "could not start a language server ({last_error}). Install one to enable diagnostics, hover and completions."
        ))
    }

    fn is_ready(&self) -> bool {
        self.opened && self.error.is_none()
    }

    fn initialize(&mut self) {
        let id = self.next_request_id();
        self.pending.insert(id, Pending::Initialize);
        let root_uri = self.root_uri.clone();
        let root_name = self.root_name.clone();
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "clientInfo": { "name": "Notepad" },
                "rootUri": root_uri,
                "workspaceFolders": [{ "uri": root_uri, "name": root_name }],
                "capabilities": {
                    "workspace": {
                        "workspaceFolders": true,
                        "configuration": true
                    },
                    "textDocument": {
                        "synchronization": {
                            "dynamicRegistration": false,
                            "willSave": false,
                            "willSaveWaitUntil": false,
                            "didSave": false
                        },
                        "hover": {
                            "dynamicRegistration": false,
                            "contentFormat": ["plaintext", "markdown"]
                        },
                        "completion": {
                            "dynamicRegistration": false,
                            "contextSupport": true,
                            "completionItem": {
                                "snippetSupport": false,
                                "documentationFormat": ["plaintext", "markdown"]
                            }
                        },
                        "publishDiagnostics": {
                            "relatedInformation": false,
                            "versionSupport": true
                        }
                    }
                }
            }
        }));
    }

    fn poll(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            self.handle_message(message);
        }
        if let Ok(Some(status)) = self.child.try_wait() {
            self.error
                .get_or_insert_with(|| format!("language server exited ({status})"));
        }
    }

    fn handle_message(&mut self, message: Value) {
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            if let Some(id) = message.get("id").cloned() {
                let result = self.handle_server_request(method, &message);
                self.respond(id, result);
            } else if method == "textDocument/publishDiagnostics" {
                self.handle_diagnostics(message.get("params").unwrap_or(&Value::Null));
            }
            return;
        }

        let Some(id) = message.get("id").and_then(Value::as_i64) else {
            return;
        };
        match self.pending.remove(&id) {
            Some(Pending::Initialize) => {
                self.send(json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
                self.open_document();
            }
            Some(Pending::Hover) => {
                self.hover = message.get("result").and_then(parse_hover);
            }
            Some(Pending::Completion) => {
                self.completions = message
                    .get("result")
                    .map(parse_completions)
                    .or(Some(Vec::new()));
            }
            None => {}
        }
    }

    fn handle_server_request(&self, method: &str, message: &Value) -> Value {
        match method {
            "workspace/configuration" => {
                let count = message
                    .pointer("/params/items")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                Value::Array(vec![Value::Null; count])
            }
            "workspace/workspaceFolders" => json!([{
                "uri": self.root_uri,
                "name": self.root_name
            }]),
            _ => Value::Null,
        }
    }

    fn open_document(&mut self) {
        if self.opened {
            return;
        }
        self.opened = true;
        self.version = 1;
        let text = std::mem::take(&mut self.initial_text);
        let uri = self.uri.clone();
        let language_id = self.language_id;
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": self.version,
                    "text": text
                }
            }
        }));
    }

    fn sync_text(&mut self, text: &str) {
        if !self.opened {
            self.initial_text = text.to_owned();
            return;
        }
        self.version += 1;
        let uri = self.uri.clone();
        self.send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": self.version },
                "contentChanges": [{ "text": text }]
            }
        }));
    }

    fn request_hover(&mut self, line: usize, character: usize) {
        let id = self.next_request_id();
        self.pending.insert(id, Pending::Hover);
        self.hover = None;
        let uri = self.uri.clone();
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            }
        }));
    }

    fn request_completion(&mut self, line: usize, character: usize) {
        let id = self.next_request_id();
        self.pending.insert(id, Pending::Completion);
        self.completions = None;
        let uri = self.uri.clone();
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "context": { "triggerKind": 1 }
            }
        }));
    }

    fn handle_diagnostics(&mut self, params: &Value) {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if uri != self.uri {
            return;
        }

        let mut diagnostics = Vec::new();
        for item in params
            .get("diagnostics")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(range) = item.get("range") else {
                continue;
            };
            let Some(start) = range.get("start") else {
                continue;
            };
            let Some(end) = range.get("end") else {
                continue;
            };
            diagnostics.push(Diagnostic {
                start_line: position_component(start, "line"),
                start_col: position_component(start, "character"),
                end_line: position_component(end, "line"),
                end_col: position_component(end, "character"),
                severity: item.get("severity").and_then(Value::as_u64).unwrap_or(3) as u8,
                message: item
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                source: item
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
        self.diagnostics = diagnostics;
    }

    fn take_hover(&mut self) -> Option<String> {
        self.hover.take()
    }

    fn take_completions(&mut self) -> Option<Vec<CompletionItem>> {
        self.completions.take()
    }

    fn next_request_id(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn respond(&mut self, id: Value, result: Value) {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }));
    }

    fn send(&mut self, message: Value) {
        if let Err(error) = write_message(&mut self.stdin, &message) {
            self.error.get_or_insert_with(|| error.to_string());
        }
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.stdin.flush();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ----------------------------------------------------------------------
// Framing and parsing

fn write_message(writer: &mut impl Write, message: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(message)?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut content_length = None;
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).ok()?;
        if read == 0 {
            return None;
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("Content-Length:") {
            content_length = value.trim().parse::<usize>().ok();
        }
    }

    let length = content_length?;
    if length > MAX_MESSAGE_BYTES {
        return None;
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn position_component(position: &Value, key: &str) -> usize {
    position.get(key).and_then(Value::as_u64).unwrap_or(0) as usize
}

fn parse_hover(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    let mut parts = Vec::new();
    collect_hover_parts(contents, &mut parts);
    let text = clean_markdown(&parts.join("\n\n"));
    (!text.trim().is_empty()).then_some(text)
}

fn collect_hover_parts(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                collect_hover_parts(item, out);
            }
        }
        Value::Object(map) => {
            if let Some(Value::String(text)) = map.get("value") {
                out.push(text.clone());
            }
        }
        _ => {}
    }
}

pub fn clean_markdown(input: &str) -> String {
    let mut lines = Vec::new();
    let mut in_code = false;
    for line in input.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            lines.push(line.to_owned());
        } else {
            lines.push(
                line.replace("`", "")
                    .replace("**", "")
                    .replace("__", "")
                    .replace("<br>", "\n")
                    .replace("<br/>", "\n"),
            );
        }
    }
    lines.join("\n").trim().to_owned()
}

fn parse_completions(result: &Value) -> Vec<CompletionItem> {
    let items = result
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| result.as_array())
        .cloned()
        .unwrap_or_default();

    let mut parsed: Vec<CompletionItem> = items
        .iter()
        .filter_map(|item| {
            let label = item.get("label")?.as_str()?.to_owned();
            let detail = item
                .get("detail")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let insert = item
                .get("textEdit")
                .and_then(|edit| edit.get("newText"))
                .and_then(Value::as_str)
                .or_else(|| item.get("insertText").and_then(Value::as_str))
                .or_else(|| item.get("label").and_then(Value::as_str))
                .unwrap_or(&label)
                .to_owned();
            let insert = if item.get("insertTextFormat").and_then(Value::as_u64) == Some(2) {
                snippet_to_plain(&insert)
            } else {
                insert
            };
            Some(CompletionItem {
                label_lower: label.to_lowercase(),
                label,
                detail,
                insert,
            })
        })
        .collect();

    parsed.truncate(500);
    parsed
}

pub fn snippet_to_plain(input: &str) -> String {
    let mut output = String::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '$' if chars.peek() == Some(&'{') => {
                chars.next();
                let mut placeholder = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    placeholder.push(c);
                }
                if let Some((_, text)) = placeholder.split_once(':') {
                    output.push_str(text);
                }
            }
            '$' => {
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
            }
            '\\' => {
                if let Some(next) = chars.next() {
                    output.push(next);
                }
            }
            _ => output.push(c),
        }
    }
    output
}

/// Convert a Windows or POSIX path to a `file://` URI.
pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let text = text.replace('\\', "/");
    let text = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };

    let mut uri = String::from("file://");
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn reads_framed_messages() {
        let body = br#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let input = format!(
            "Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n",
            body.len()
        );
        let mut bytes = input.into_bytes();
        bytes.extend_from_slice(body);

        let mut reader = BufReader::new(Cursor::new(bytes));
        let message = read_message(&mut reader).expect("message");
        assert_eq!(message["id"], 1);
        assert!(read_message(&mut reader).is_none());
    }

    #[test]
    fn writes_content_length_header() {
        let mut buffer = Vec::new();
        write_message(&mut buffer, &json!({"a": 1})).unwrap();
        let text = String::from_utf8(buffer).unwrap();
        assert!(text.starts_with("Content-Length: 7\r\n\r\n"));
        assert!(text.ends_with(r#"{"a":1}"#));
    }

    #[test]
    fn converts_paths_to_uris() {
        let uri = path_to_uri(Path::new(r"C:\Users\me\my file.rs"));
        assert_eq!(uri, "file:///C:/Users/me/my%20file.rs");
    }

    #[test]
    fn strips_snippet_placeholders() {
        assert_eq!(snippet_to_plain("println!(\"$1\")"), "println!(\"\")");
        assert_eq!(
            snippet_to_plain("fn ${1:name}($2) {\n\t$0\n}"),
            "fn name() {\n\t\n}"
        );
        assert_eq!(snippet_to_plain("plain"), "plain");
    }

    #[test]
    fn parses_diagnostics() {
        let mut client = TestDiagnostics::default();
        client.handle(
            json!({
                "uri": "file:///a.rs",
                "diagnostics": [{
                    "range": {
                        "start": { "line": 2, "character": 4 },
                        "end": { "line": 2, "character": 9 }
                    },
                    "severity": 1,
                    "message": "expected `;`",
                    "source": "rust-analyzer"
                }]
            }),
            "file:///a.rs",
        );
        assert_eq!(client.diagnostics.len(), 1);
        assert_eq!(client.diagnostics[0].start_line, 2);
        assert_eq!(client.diagnostics[0].severity, 1);
    }

    #[test]
    fn cleans_markdown_code_fences() {
        let text = "```rust\nfn main() {}\n```\n\nSee **docs**.";
        assert_eq!(clean_markdown(text), "fn main() {}\n\nSee docs.");
    }

    #[test]
    fn parses_completion_lists() {
        let value = json!({
            "isIncomplete": false,
            "items": [
                { "label": "push", "detail": "fn push(&mut self)", "insertText": "push" },
                { "label": "pop", "kind": 2, "textEdit": { "newText": "pop" } }
            ]
        });
        let items = parse_completions(&value);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label, "push");
        assert_eq!(items[0].label_lower, "push");
        assert_eq!(items[1].insert, "pop");
    }

    #[test]
    fn finds_workspace_root_markers() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("notepad-lsp-test-{nanos}"));
        let nested = base.join("src");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(base.join("Cargo.toml"), "").unwrap();

        let file = nested.join("main.rs");
        assert_eq!(workspace_root(&file, "rust"), base);
        // Without a marker for this language we fall back to the file's folder.
        assert_eq!(workspace_root(&file, "python"), nested);

        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Small harness that reuses the parsing code without spawning a process.
    #[derive(Default)]
    struct TestDiagnostics {
        diagnostics: Vec<Diagnostic>,
    }

    impl TestDiagnostics {
        fn handle(&mut self, params: Value, uri: &str) {
            let mut diagnostics = Vec::new();
            if params.get("uri").and_then(Value::as_str) == Some(uri) {
                for item in params
                    .get("diagnostics")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let range = item.get("range").unwrap();
                    diagnostics.push(Diagnostic {
                        start_line: position_component(&range["start"], "line"),
                        start_col: position_component(&range["start"], "character"),
                        end_line: position_component(&range["end"], "line"),
                        end_col: position_component(&range["end"], "character"),
                        severity: item["severity"].as_u64().unwrap_or(3) as u8,
                        message: item["message"].as_str().unwrap_or_default().to_owned(),
                        source: item["source"].as_str().unwrap_or_default().to_owned(),
                    });
                }
            }
            self.diagnostics = diagnostics;
        }
    }
}
