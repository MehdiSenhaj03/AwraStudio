//! The door agents come in by: a tiny HTTP server on 127.0.0.1, behind a
//! token kept in the user's configuration folder.
//!
//! GET /v1/ping, /v1/tools, /v1/guide · POST /v1/call {tool, args, client}
//! · POST /mcp (Model Context Protocol, one JSON answer per request).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Sender;
use parking_lot::Mutex;
use serde_json::{json, Value};

use super::{mcp, Door, Reply};
use crate::aihost::{ProxyHost, Request};
use crate::studio::Activity;

/// Always tried first, so that an address given to an agent stays good.
const PORT: u16 = 47800;
const MAX_BODY: usize = 32 << 20;

struct Shared {
    req: Sender<Request>,
    token: String,
    stop: AtomicBool,
    /// Gestures of two agents must not mix.
    hand: Mutex<()>,
    /// MCP sessions: the client's name.
    sessions: Mutex<HashMap<String, String>>,
}

pub struct Server {
    pub port: u16,
    pub token: String,
    dir: PathBuf,
    shared: Arc<Shared>,
}

fn random_token() -> std::io::Result<String> {
    let mut b = [0u8; 24];
    getrandom::fill(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Server {
    pub fn start(req: Sender<Request>, dir: &Path) -> std::io::Result<Server> {
        // the token outlives the process: agents set up once keep working
        let token = match Door::load(dir).map(|d| d.token).filter(|t| t.len() >= 32) {
            Some(t) => t,
            None => random_token()?,
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?;
        let port = listener.local_addr()?.port();
        Door { port, token: token.clone(), pid: std::process::id() }.save(dir)?;
        let shared = Arc::new(Shared { req, token: token.clone(), stop: AtomicBool::new(false), hand: Mutex::new(()), sessions: Default::default() });
        let sh = shared.clone();
        std::thread::Builder::new().name("awra-studio-agent".into()).spawn(move || {
            for stream in listener.incoming() {
                if sh.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let sh = sh.clone();
                std::thread::spawn(move || {
                    let _ = serve(stream, &sh);
                });
            }
        })?;
        Ok(Server { port, token, dir: dir.to_path_buf(), shared })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/mcp", self.port)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // wakes the listener so that it sees the flag
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), Duration::from_millis(300));
        if let Some(mut d) = Door::load(&self.dir).filter(|d| d.pid == std::process::id() && d.port == self.port) {
            d.pid = 0;
            let _ = d.save(&self.dir);
        }
    }
}

struct Incoming {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> std::io::Result<Option<Incoming>> {
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    let mut r = BufReader::new(stream.take(MAX_BODY as u64 + 65536));
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut first = line.split_whitespace();
    let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() || headers.len() > 100 {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let n = headers.get("content-length").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    if n > MAX_BODY {
        return Err(std::io::Error::other("requête trop longue"));
    }
    let mut body = vec![0; n];
    r.read_exact(&mut body)?;
    Ok(Some(Incoming { method, path, headers, body }))
}

fn respond(mut stream: &TcpStream, status: &str, body: &[u8], kind: &str, extra: &str) -> std::io::Result<()> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n{extra}\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// Same length of work whatever the first wrong character.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn serve(stream: TcpStream, sh: &Shared) -> std::io::Result<()> {
    let r = match read_request(&stream) {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(()),
        Err(e) => return respond(&stream, "400 Bad Request", e.to_string().as_bytes(), "text/plain; charset=utf-8", ""),
    };
    let send = |status: &str, v: &Value, extra: &str| respond(&stream, status, v.to_string().as_bytes(), "application/json", extra);
    // A web page must never reach the studio, even through a name pointing
    // at this computer: browsers send Origin, and Host tells the name.
    let host = r.headers.get("host").map(|h| h.rsplit_once(':').map_or(h.as_str(), |x| x.0).to_string()).unwrap_or_default();
    if r.headers.contains_key("origin") || !matches!(host.as_str(), "127.0.0.1" | "localhost") {
        return send("403 Forbidden", &json!({"error": "origine refusée"}), "");
    }
    let given = r.headers.get("authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
    if !same(given.trim(), &sh.token) || sh.stop.load(Ordering::SeqCst) {
        return send("401 Unauthorized", &json!({"error": "jeton absent ou faux (voir le panneau Agent IA)"}), "");
    }
    let body = || serde_json::from_slice::<Value>(&r.body);
    match (r.method.as_str(), r.path.split('?').next().unwrap_or("")) {
        ("GET", "/v1/ping") => send("200 OK", &json!({"app": "awra-studio", "version": env!("CARGO_PKG_VERSION"), "pid": std::process::id()}), ""),
        ("GET", "/v1/tools") => send("200 OK", &super::tools_json(), ""),
        ("GET", "/v1/guide") => respond(&stream, "200 OK", super::GUIDE.as_bytes(), "text/markdown; charset=utf-8", ""),
        ("POST", "/v1/call") => {
            let v = match body() {
                Ok(v) => v,
                Err(e) => return send("400 Bad Request", &json!({"error": format!("JSON illisible : {e}")}), ""),
            };
            let Some(tool) = v["tool"].as_str() else { return send("400 Bad Request", &json!({"error": "tool attendu"}), "") };
            let args = v.get("args").cloned().filter(|a| !a.is_null()).unwrap_or(json!({}));
            let reply = call(sh, tool, &args, v["client"].as_str().unwrap_or("API"));
            send("200 OK", &serde_json::to_value(reply)?, "")
        }
        ("POST", "/mcp") => {
            let v = match body() {
                Ok(v) => v,
                Err(_) => return send("400 Bad Request", &mcp::error(&Value::Null, -32700, "JSON illisible"), ""),
            };
            let sid = r.headers.get("mcp-session-id").cloned();
            let mut client = sid.as_ref().and_then(|s| sh.sessions.lock().get(s).cloned()).unwrap_or_else(|| "Agent MCP".into());
            let answer = mcp::handle(&v, &mut client, &|tool, args, client| call(sh, tool, args, client));
            let mut extra = String::new();
            if v["method"] == "initialize" {
                let id = random_token()?;
                extra = format!("Mcp-Session-Id: {id}\r\n");
                sh.sessions.lock().insert(id, client);
            }
            match answer {
                Some(a) => send("200 OK", &a, &extra),
                None => respond(&stream, "202 Accepted", b"", "application/json", &extra),
            }
        }
        ("DELETE", "/mcp") => {
            if let Some(s) = r.headers.get("mcp-session-id") {
                sh.sessions.lock().remove(s);
            }
            send("200 OK", &json!({}), "")
        }
        (_, "/mcp" | "/v1/call" | "/v1/ping" | "/v1/tools" | "/v1/guide") => send("405 Method Not Allowed", &json!({"error": "méthode refusée"}), ""),
        _ => send("404 Not Found", &json!({"error": "adresse inconnue"}), ""),
    }
}

/// Runs a tool on the live studio and writes it in the journal.
fn call(sh: &Shared, tool: &str, args: &Value, client: &str) -> Reply {
    let _hand = (tool == "ui").then(|| sh.hand.lock());
    let mut host = ProxyHost::new(sh.req.clone());
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| studio_ai::tools::execute(tool, args, &mut host)));
    let o = run.unwrap_or_else(|_| studio_ai::tools::ToolOutcome::err("erreur interne de cet outil"));
    if tool != "wait" {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        let _ = sh.req.send(Request::Log(Activity {
            time: now,
            client: client.chars().take(40).collect(),
            tool: tool.into(),
            summary: super::summary(tool, args, if o.error { "" } else { &o.output }),
            error: o.error.then(|| o.output.trim_start_matches("Erreur : ").chars().take(200).collect()),
            actions: o.committed.clone(),
            ..Default::default()
        }));
    }
    Reply { output: o.output, error: o.error, committed: o.committed.into_iter().map(|(id, l)| (id.to_string(), l)).collect() }
}
