//! `awra-studio ctl …` and `awra-studio mcp`: the studio from a terminal,
//! or from any program that can run one. The studio starts by itself when
//! it is not running.

use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use studio_ai::tools;

use super::{mcp, Door, Reply};

const HELP: &str = "Awra Studio en ligne de commande : pilote le studio ouvert (il se lance tout seul).

  awra-studio ctl guide                      mode d'emploi pour un agent IA (à lire en premier)
  awra-studio ctl tools [outil]              liste des outils, ou détail d'un outil
  awra-studio ctl <outil> clé=valeur …       appelle un outil
  awra-studio ctl <outil> '{\"clé\": valeur}'  pareil, en JSON (ou - pour lire l'entrée standard)
  awra-studio ctl batch                      un appel JSON par ligne : {\"tool\": …, \"args\": {…}}
  awra-studio ctl status | open              état de la connexion | ouvre le studio
  awra-studio mcp                            serveur MCP (stdio) pour Claude, Codex, Cursor…

Raccourcis : une action ou une commande d'interface s'écrit directement.
  awra-studio ctl play
  awra-studio ctl seek time=1:30
  awra-studio ctl build_vocal_chain track=Voix style=autotune
  awra-studio ctl set_appearance theme=dark accent=orange
  awra-studio ctl read panel=mixer
  awra-studio ctl click text=Exporter
  awra-studio ctl screenshot file=C:\\temp\\studio.png
Options : --as Nom (nom affiché dans le journal), --no-launch, --raw.";

struct Link {
    door: Door,
    http: ureq::Agent,
}

impl Link {
    /// The running studio, if there is one.
    fn find() -> Option<Link> {
        let door = Door::load(&Door::dir()).filter(|d| d.port != 0)?;
        let http = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(900)).build();
        let link = Link { door, http };
        link.request("GET", "/v1/ping").timeout(Duration::from_secs(5)).call().ok()?;
        Some(link)
    }

    fn open(launch: bool) -> Result<Link, String> {
        if let Some(l) = Link::find() {
            return Ok(l);
        }
        if !crate::settings::Settings::load().agent_access {
            return Err("L'accès des agents est coupé dans Awra Studio : réactive-le dans le panneau Agent IA.".into());
        }
        if !launch {
            return Err("Awra Studio n'est pas ouvert.".into());
        }
        start_studio()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(40) {
            std::thread::sleep(Duration::from_millis(250));
            if let Some(l) = Link::find() {
                return Ok(l);
            }
        }
        Err("Awra Studio ne répond pas après son lancement.".into())
    }

    fn request(&self, method: &str, path: &str) -> ureq::Request {
        self.http
            .request(method, &format!("http://127.0.0.1:{}{path}", self.door.port))
            .set("Authorization", &format!("Bearer {}", self.door.token))
    }

    fn call(&self, tool: &str, args: &Value, client: &str) -> Result<Reply, String> {
        self.request("POST", "/v1/call")
            .send_json(json!({"tool": tool, "args": args, "client": client}))
            .map_err(|e| match e {
                ureq::Error::Status(_, r) => r.into_string().unwrap_or_default(),
                ureq::Error::Transport(t) => format!("connexion perdue : {t}"),
            })?
            .into_json()
            .map_err(|e| e.to_string())
    }
}

/// The studio's window, independent from this command.
fn start_studio() -> Result<(), String> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let make = || {
        let mut c = Command::new(&exe);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NEW_GROUP: u32 = 0x200;
        const BREAKAWAY: u32 = 0x0100_0000;
        const NO_WINDOW: u32 = 0x0800_0000;
        // The desktop starts it when it can. Started from here inside a store
        // application (Claude Desktop), the studio would live on that
        // application's private copy of the settings and drafts. A variable
        // set for this command would be lost on the way.
        if std::env::var_os("AWRA_STUDIO_CONFIG").is_none() && Command::new("explorer.exe").arg(&exe).spawn().is_ok() {
            return Ok(());
        }
        // out of the caller's job when it allows it: the studio stays open
        // after the agent has gone
        if make().creation_flags(NO_WINDOW | NEW_GROUP | BREAKAWAY).spawn().is_ok() {
            return Ok(());
        }
        make().creation_flags(NO_WINDOW | NEW_GROUP).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        make().process_group(0).spawn().map(|_| ()).map_err(|e| e.to_string())
    }
}

/// Who is typing, for the journal.
fn guess_client() -> String {
    if std::env::var_os("CLAUDECODE").is_some() {
        "Claude Code".into()
    } else if std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("CODEX_")) {
        "Codex".into()
    } else {
        "Console".into()
    }
}

/// What the words after `ctl` call: (tool, its arguments).
pub fn parse(words: &[String]) -> Result<(String, Value), String> {
    let first = words.first().ok_or("outil attendu")?;
    let defs = tools::definitions();
    let mut args = Map::new();
    let mut rest = &words[1..];
    let tool = if defs.iter().any(|d| d.name == first) {
        first.clone()
    } else if tools::UI_COMMANDS.contains(&first.as_str()) {
        args.insert("command".into(), json!(first));
        "ui".into()
    } else if tools::APP_ACTION_NAMES.contains(&first.as_str()) {
        args.insert("action".into(), json!(first));
        "app_action".into()
    } else if first == "state" {
        "get_app_state".into()
    } else {
        let near: Vec<&str> = defs.iter().map(|d| d.name).chain(tools::APP_ACTION_NAMES.iter().copied()).filter(|n| n.contains(first.as_str())).take(6).collect();
        return Err(format!("outil inconnu : {first}{}", if near.is_empty() { " (voir : ctl tools)".into() } else { format!(" — peut-être {} ?", near.join(", ")) }));
    };
    let schema = &defs.iter().find(|d| d.name == tool).ok_or("outil absent")?.parameters;
    // the word that says what to do comes without its key: `suno status`
    if let Some(w) = rest.first().filter(|w| !w.contains('=') && !w.starts_with(['{', '-'])) {
        let key = ["action", "command", "mode", "track", "query"].into_iter().find(|k| schema["properties"].get(k).is_some() && !args.contains_key(*k));
        if let Some(k) = key {
            args.insert(k.into(), json!(w));
            rest = &rest[1..];
        }
    }
    for w in rest {
        if w == "-" || w.starts_with('{') {
            let mut text = w.clone();
            if w == "-" {
                text.clear();
                std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
            }
            match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
                Ok(Value::Object(o)) => args.extend(o),
                Ok(_) => return Err("un objet JSON est attendu".into()),
                Err(e) => return Err(format!("JSON illisible : {e}. Sous PowerShell, préfère clé=valeur ou l'entrée standard (-).")),
            }
            continue;
        }
        let (k, v) = w.split_once('=').ok_or_else(|| format!("« {w} » : écris clé=valeur"))?;
        // a text stays a text, even when it looks like a number
        let text = schema["properties"][k]["type"] == "string" || matches!(k, "track" | "clip" | "id" | "name" | "text" | "path" | "dir" | "time" | "code");
        let value = if text { json!(v) } else { serde_json::from_str(v).unwrap_or_else(|_| json!(v)) };
        args.insert(k.trim_start_matches("--").into(), value);
    }
    Ok((tool, Value::Object(args)))
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

/// `awra-studio ctl …`; the exit code.
pub fn ctl(words: &[String]) -> i32 {
    let mut words = words.to_vec();
    let mut client = guess_client();
    if let Some(i) = words.iter().position(|w| w == "--as") {
        if i + 1 < words.len() {
            client = words.remove(i + 1);
        }
        words.remove(i);
    }
    let mut flag = |name: &str| {
        let n = words.len();
        words.retain(|w| w != name);
        words.len() != n
    };
    let launch = !flag("--no-launch");
    let raw = flag("--raw");
    let r = match words.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            print(HELP);
            return 0;
        }
        Some("guide") => {
            print(super::GUIDE);
            return 0;
        }
        Some("tools") => list_tools(words.get(1)),
        Some("status") => {
            match Link::find() {
                Some(l) => print(&format!("Studio ouvert, prêt pour les agents (http://127.0.0.1:{}/mcp).", l.door.port)),
                None => print("Studio fermé (ou accès des agents coupé). Le prochain appel l'ouvrira."),
            }
            return 0;
        }
        Some("open") => Link::open(true).map(|_| print("Studio ouvert.")),
        Some("batch") => batch(launch, &client),
        _ => parse(&words).and_then(|(tool, args)| {
            let r = Link::open(launch)?.call(&tool, &args, &client)?;
            show(&r, raw)
        }),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Erreur : {e}");
            1
        }
    }
}

fn show(r: &Reply, raw: bool) -> Result<(), String> {
    if raw {
        print(&serde_json::to_string(r).unwrap_or_default());
        return if r.error { Err("voir ci-dessus".into()) } else { Ok(()) };
    }
    if r.error {
        return Err(r.output.trim_start_matches("Erreur : ").to_string());
    }
    print(&r.output);
    for (id, label) in &r.committed {
        print(&format!("[annulable] {label} (undo id={id})"));
    }
    Ok(())
}

fn list_tools(one: Option<&String>) -> Result<(), String> {
    let defs = tools::definitions();
    if let Some(name) = one {
        let d = defs.iter().find(|d| d.name == name).ok_or("outil inconnu")?;
        print(&format!("{}\n\n{}\n\nParamètres : {}", d.name, d.description, serde_json::to_string_pretty(&d.parameters).unwrap_or_default()));
        return Ok(());
    }
    for d in &defs {
        let short: String = d.description.split(['.', '\n']).next().unwrap_or("").chars().take(150).collect();
        let keys: Vec<&str> = d.parameters["properties"].as_object().map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
        print(&format!("{} ({})\n    {short}", d.name, keys.join(", ")));
    }
    print("\nDétail : awra-studio ctl tools <outil>");
    Ok(())
}

fn batch(launch: bool, client: &str) -> Result<(), String> {
    let link = Link::open(launch)?;
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(line).map_err(|e| format!("JSON illisible : {e}"))?;
        let r = link.call(v["tool"].as_str().ok_or("tool attendu")?, v.get("args").unwrap_or(&json!({})), client)?;
        print(&serde_json::to_string(&r).unwrap_or_default());
        if r.error {
            return Err("arrêt au premier échec".into());
        }
    }
    Ok(())
}

/// `awra-studio mcp`: MCP over the standard streams, one message a line.
/// The studio only starts when a tool is called.
pub fn stdio() -> i32 {
    let link: std::cell::RefCell<Option<Link>> = Default::default();
    let call = |tool: &str, args: &Value, client: &str| -> Reply {
        let mut l = link.borrow_mut();
        // the studio may have been closed since the last call
        if l.as_ref().is_none_or(|l| l.request("GET", "/v1/ping").timeout(Duration::from_secs(5)).call().is_err()) {
            match Link::open(true) {
                Ok(x) => *l = Some(x),
                Err(e) => return Reply::fail(e),
            }
        }
        l.as_ref().unwrap().call(tool, args, client).unwrap_or_else(Reply::fail)
    };
    let mut client = "Agent MCP".to_string();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        let answer = match serde_json::from_str(line) {
            Ok(m) => mcp::handle(&m, &mut client, &call),
            Err(_) => Some(mcp::error(&Value::Null, -32700, "JSON illisible")),
        };
        if let Some(a) = answer {
            print(&a.to_string());
        }
    }
    0
}

/// The command that starts this executable, as typed in a terminal.
pub fn exe() -> String {
    let p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("awra-studio"));
    p.display().to_string()
}
