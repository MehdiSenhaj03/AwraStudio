//! Any language model drives the running studio through here.
//!
//! The studio opens a small server on this computer only ([`server`]); two
//! fronts of the same executable talk to it: the command line
//! (`awra-studio ctl`, [`cli`]) and the Model Context Protocol
//! (`awra-studio mcp`, or the server's own `/mcp` address, [`mcp`]). All of
//! them run the same tools (studio_ai::tools), on the same live project.

pub mod audit;
pub mod cli;
pub mod mcp;
pub mod server;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// How to use the studio, for a model that has never seen it.
pub const GUIDE: &str = include_str!("guide.md");

/// Where the running studio listens (`agent.json` of the configuration).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Door {
    pub port: u16,
    pub token: String,
    /// The process listening (0: closed).
    pub pid: u32,
}

impl Door {
    /// Where the address is written. Not in the configuration folder: an
    /// agent running inside a Windows store application (Claude Desktop) is
    /// shown a private copy of it.
    pub fn dir() -> PathBuf {
        #[cfg(not(test))]
        if std::env::var_os("AWRA_STUDIO_CONFIG").is_none() {
            if let Some(h) = dirs::home_dir() {
                return h.join(".awra-studio");
            }
        }
        crate::settings::config_dir()
    }
    pub fn path(dir: &Path) -> PathBuf {
        dir.join("agent.json")
    }
    pub fn load(dir: &Path) -> Option<Door> {
        serde_json::from_str(&std::fs::read_to_string(Door::path(dir)).ok()?).ok()
    }
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = Door::path(dir);
        let text = serde_json::to_string_pretty(self)?;
        // the token lets anyone who reads it drive the studio: this user only
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
            f.write_all(text.as_bytes())
        }
        #[cfg(not(unix))]
        std::fs::write(path, text)
    }
}

/// The answer of a tool.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub output: String,
    pub error: bool,
    /// Undoable transactions: (id, label).
    pub committed: Vec<(String, String)>,
}

impl Reply {
    pub fn fail(e: impl Into<String>) -> Reply {
        Reply { output: e.into(), error: true, committed: vec![] }
    }
    /// Captures this answer points to (ui screenshot).
    pub fn images(&self) -> Vec<PathBuf> {
        fn walk(v: &Value, out: &mut Vec<PathBuf>) {
            if let Some(f) = v["screenshot"].as_str() {
                out.push(f.into());
            }
            for x in v["steps"].as_array().into_iter().flatten() {
                walk(x, out);
            }
        }
        let mut out = vec![];
        if let Ok(v) = serde_json::from_str(&self.output) {
            walk(&v, &mut out);
        }
        out
    }
}

/// The tools as every front lists them.
pub fn tools_json() -> Value {
    studio_ai::tools::definitions()
        .iter()
        .map(|d| json!({"name": d.name, "description": d.description, "inputSchema": d.parameters}))
        .collect()
}

/// One line for the journal, in the user's words: what the studio
/// answered, else what was asked.
pub fn summary(tool: &str, args: &Value, output: &str) -> String {
    if let Some(say) = serde_json::from_str::<Value>(output).ok().and_then(|v| v["say"].as_str().map(String::from)) {
        return say.chars().take(120).collect();
    }
    let what = match tool {
        "get_project" | "get_project_full" => "A lu le projet",
        "get_app_state" => "A regardé l'état du studio",
        "get_effect_params" => "A lu les réglages d'un effet",
        "list_plugins" => "A listé les plugins",
        "analyze_track" => "A mesuré une piste",
        "analyze_mix" => "A mesuré le mix",
        "analyze_reference" => "A mesuré la référence",
        "set_layout" => "A changé les panneaux",
        "pitch_editor" => "Éditeur AutoTune",
        "audition" => "Essai",
        "suno" => "Suno",
        "app_action" => "Action",
        "undo_last_ai" => "A annulé sa dernière action",
        "ui" => match args["command"].as_str().unwrap_or("") {
            "read" | "windows" | "shortcuts" => "A lu l'écran",
            "screenshot" => "A regardé l'écran",
            "click" => "Clic",
            "drag" => "Glissement",
            "key" | "type" => "Clavier",
            "set" => "Réglage",
            _ => "Interface",
        },
        other => other,
    };
    let mut parts = vec![what.to_string()];
    for k in ["action", "mode", "panel", "track", "text", "keys", "query"].iter().chain((tool != "ui").then_some(&"command")) {
        if let Some(x) = args[*k].as_str() {
            parts.push(x.chars().take(60).collect::<String>());
        }
    }
    parts.join(" · ")
}
