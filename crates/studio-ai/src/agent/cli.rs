//! Resolve one executable for both authentication and conversation.
//! Windows CreateProcess does not search PATHEXT for npm's .cmd launchers.
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn login_url(value: &str) -> bool {
    [
        "https://auth.openai.com/",
        "https://chatgpt.com/",
        "https://auth0.openai.com/",
    ]
    .iter()
    .any(|prefix| value.starts_with(prefix))
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[test]
fn login_links_are_restricted_to_provider_origins() {
    assert!(login_url(
        "https://auth.openai.com/oauth/authorize?state=demo"
    ));
    assert!(login_url("https://chatgpt.com/auth/login?state=demo"));
    assert!(!login_url("https://auth.openai.com.example.net/"));
    assert!(!login_url("https://chatgpt.com@elsewhere.net/"));
}

/// Keep the official login callback running while the user opens the
/// authorization URL in a browser of their choice.
pub fn browser_login(
    custom: &str,
    home: Option<&Path>,
    show: impl FnOnce(String) + Send + 'static,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<CodexSession, String> {
    use std::io::{BufRead, BufReader};
    let state = profile_session(custom, home, false, || {})?;
    if state != CodexSession::SignedOut {
        return Ok(state);
    }
    let words = super::shell_words(custom);
    let program = resolve(words.first().map_or("codex", String::as_str));
    let mut child = command(&program, home)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| start_error(&program, e))?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok());
        let done = (|| {
            input.write_all(b"{\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"awra_studio\",\"version\":\"0.1.0\"},\"capabilities\":{}}}\n").ok()?;
            lines.find(|v| v["id"] == 1)?.get("result")?;
            input.write_all(b"{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"account/login/start\",\"params\":{\"type\":\"chatgpt\"}}\n").ok()?;
            let response = lines.find(|v| v["id"] == 2)?;
            let id = response["result"]["loginId"].as_str()?;
            let url = response["result"]["authUrl"]
                .as_str()
                .filter(|s| login_url(s))?;
            show(url.into());
            let completed = lines.find(|v| {
                v["method"] == "account/login/completed" && v["params"]["loginId"] == id
            })?;
            Some(completed["params"]["success"] == true)
        })();
        let _ = tx.send(done);
    });
    let start = Instant::now();
    let result = loop {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed)
            || start.elapsed() > Duration::from_secs(300)
        {
            break None;
        }
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(done) => break done,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
            Err(_) => continue,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    if result != Some(true) {
        return Err(
            "Lien indisponible ou expiré. Réessaie ou utilise la connexion classique.".into(),
        );
    }
    session(&program, home)
}

fn account_email(v: &serde_json::Value) -> Option<String> {
    let a = &v["result"]["account"];
    if a["type"] != "chatgpt" {
        return None;
    }
    let email = a["email"].as_str()?.trim();
    (email.contains('@')
        && email.len() <= 320
        && !email.chars().any(|c| c.is_control() || c.is_whitespace()))
    .then(|| email.to_owned())
}

/// Read only the account display field through Codex's public stdio protocol.
/// Never inspect the login store or forward arbitrary response text.
pub fn profile_email(custom: &str, home: Option<&Path>) -> Option<String> {
    use std::io::{BufRead, BufReader};
    if home.is_some_and(|p| !p.is_dir()) {
        return None;
    }
    let parts = super::shell_words(custom);
    let program = resolve(parts.first().map_or("codex", String::as_str));
    let mut child = command(&program, home)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let output = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut lines = BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok());
        let reply = (|| {
            input.write_all(b"{\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"awra_studio\",\"version\":\"0.1.0\"},\"capabilities\":{}}}\n").ok()?;
            lines.find(|v| v["id"] == 1)?.get("result")?;
            input.write_all(b"{\"method\":\"initialized\"}\n{\"id\":2,\"method\":\"account/read\",\"params\":{\"refreshToken\":false}}\n").ok()?;
            account_email(&lines.find(|v| v["id"] == 2)?)
        })();
        let _ = tx.send(reply);
    });
    let result = rx.recv_timeout(Duration::from_secs(10)).ok().flatten();
    let _ = child.kill();
    let _ = child.wait();
    result
}

#[test]
fn account_display_uses_only_chatgpt_email() {
    use serde_json::json;
    let account = |a| json!({"result":{"account":a}});
    assert_eq!(
        account_email(&account(
            json!({"type":"chatgpt","email":"a+b@example.org"})
        ))
        .as_deref(),
        Some("a+b@example.org")
    );
    for a in [
        json!(null),
        json!({"type":"apiKey","email":"wrong@example.org"}),
        json!({"type":"chatgpt","email":"a@b\nc"}),
    ] {
        assert_eq!(account_email(&account(a)), None);
    }
}

#[test]
#[ignore = "Requires an existing Codex ChatGPT login"]
fn browser_link_smoke() {
    let home = std::env::temp_dir().join(format!("awra-link-{:x}", studio_core::model::new_id()));
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancel.clone();
    let _ = browser_login(
        "",
        Some(&home),
        move |_| {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        },
        cancel.clone(),
    );
    assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
#[ignore = "Requires an existing Codex ChatGPT login"]
fn local_account_display_smoke() {
    assert!(profile_email("", None).is_some());
}

#[cfg(windows)]
fn windows_program(name: &str) -> PathBuf {
    use std::os::windows::process::CommandExt;
    if Path::new(name).components().count() != 1 {
        return name.into();
    }
    let mut dirs: Vec<_> = std::env::var_os("PATH")
        .map(|v| {
            std::env::split_paths(&v)
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if let Some(home) = std::env::var_os("USERPROFILE") {
        dirs.push(PathBuf::from(home).join(".local/bin"));
    }
    if let Some(home) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(home).join("npm"));
    }
    let find = |file: &str| dirs.iter().map(|d| d.join(file)).find(|p| p.is_file());
    // npm may place an extensionless POSIX shell script next to codex.cmd.
    let native = if Path::new(name).extension().is_some() {
        find(name)
    } else {
        find(&format!("{name}.exe"))
    };
    if let Some(p) = native {
        return p;
    }
    if name.eq_ignore_ascii_case("codex") || name.eq_ignore_ascii_case("codex.exe") {
        // The Store package directory includes a version and changes on update.
        if let Some(root) = std::env::var_os("SystemRoot") {
            let ps = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let query="[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-AppxPackage -Name OpenAI.Codex | Select-Object -First 1).InstallLocation";
            if let Ok(o) = Command::new(ps)
                .creation_flags(0x08000000)
                .args(["-NoProfile", "-NonInteractive", "-Command", query])
                .stdin(Stdio::null())
                .output()
            {
                let root = String::from_utf8_lossy(&o.stdout);
                let exe = Path::new(root.trim()).join("app/resources/codex.exe");
                if o.status.success() && exe.is_absolute() && exe.is_file() {
                    return exe;
                }
            }
        }
    }
    find(&format!("{name}.cmd"))
        .or_else(|| find(&format!("{name}.bat")))
        .unwrap_or_else(|| name.into())
}

fn resolve(name: &str) -> PathBuf {
    #[cfg(windows)]
    {
        windows_program(name)
    }
    #[cfg(not(windows))]
    {
        name.into()
    }
}

fn command(program: &Path, home: Option<&Path>) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    if let Some(home) = home {
        c.env("CODEX_HOME", home);
        for var in [
            "CODEX_API_KEY",
            "OPENAI_API_KEY",
            "CODEX_ACCESS_TOKEN",
            "CODEX_THREAD_ID",
            "CODEX_SESSION_ID",
        ] {
            c.env_remove(var);
        }
    }
    c.stdin(Stdio::null());
    c
}

fn start_error(program: &Path, err: std::io::Error) -> String {
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    if err.kind() == std::io::ErrorKind::NotFound {
        format!("« {name} » introuvable. Vérifie l’installation ou indique le chemin complet dans Commande.")
    } else {
        format!("Impossible de lancer « {name} » ({err}).")
    }
}

fn wait(
    child: &mut std::process::Child,
    timeout: Duration,
) -> Result<std::process::ExitStatus, String> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Délai dépassé. Vérifie ta connexion et réessaie.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexSession {
    ChatGpt,
    ApiKey,
    SignedOut,
}

fn session(program: &Path, home: Option<&Path>) -> Result<CodexSession, String> {
    let mut child = command(program, home)
        .args(["login", "status"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| start_error(program, e))?;
    let status = wait(&mut child, Duration::from_secs(12))?;
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    // Never forward login output to the UI. It can contain account details.
    let msg = format!(
        "{} {}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
    .to_lowercase();
    if status.success() {
        if msg.contains("chatgpt") {
            Ok(CodexSession::ChatGpt)
        } else if msg.contains("api key") {
            Ok(CodexSession::ApiKey)
        } else {
            Err("Codex a répondu mais le type de session est inconnu.".into())
        }
    } else if msg.contains("not logged in") || msg.contains("not signed in") {
        Ok(CodexSession::SignedOut)
    } else {
        Err(format!(
            "Échec de la vérification Codex ({status}). Vérifie la commande et réessaie."
        ))
    }
}

pub fn codex_session(
    custom: &str,
    login: bool,
    opening: impl FnOnce(),
) -> Result<CodexSession, String> {
    profile_session(custom, None, login, opening)
}

pub fn profile_session(
    custom: &str,
    home: Option<&Path>,
    login: bool,
    opening: impl FnOnce(),
) -> Result<CodexSession, String> {
    if let Some(dir) = home {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(dir)
            .map_err(|_| "Impossible de créer le dossier du profil ChatGPT.")?;
    }
    let parts = super::shell_words(custom);
    let program = resolve(parts.first().map_or("codex", String::as_str));
    let state = session(&program, home)?;
    if !login || state != CodexSession::SignedOut {
        return Ok(state);
    }
    let mut child = command(&program, home)
        .arg("login")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| start_error(&program, e))?;
    opening();
    if !wait(&mut child, Duration::from_secs(300))?.success() {
        return Err("Connexion interrompue. Réessaie depuis les réglages.".into());
    }
    session(&program, home)
}

// Display only the reset time, never account or prompt text from stderr.
fn usage_limit(log: &str) -> String {
    let time = log.lines().find_map(|line| {
        let rest = line.split_once("try again at ")?.1;
        let (hm, suffix) = rest.split_once(' ')?;
        let (h, m) = hm.split_once(':')?;
        let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
        if !(1..=12).contains(&h) || m > 59 {
            return None;
        }
        let hour = match suffix.split(|c: char| !c.is_ascii_alphabetic()).next()? {
            "pm" => h % 12 + 12,
            "am" => h % 12,
            _ => return None,
        };
        Some(format!("{hour} h {m:02}"))
    });
    let when = time.map_or("plus tard".to_string(), |t| format!("à {t}"));
    format!("Limite d’utilisation atteinte. Réessaie {when} ou choisis l’ingénieur local dans les réglages.")
}

#[cfg(test)]
fn run(line: &str, prompt: &str, home: Option<&Path>) -> Result<String, String> {
    run_configured(line, prompt, home, None, &mut None)
}
fn overrides(model: &str, effort: &str) -> Result<Vec<String>, String> {
    let mut args = vec![];
    if !model.is_empty() {
        if !model.starts_with("gpt-")
            || !model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
        {
            return Err("Modèle Codex invalide".into());
        }
        args.extend(["--model".into(), model.into()]);
        if !effort.is_empty() {
            if !matches!(
                effort,
                "minimal" | "low" | "medium" | "high" | "xhigh" | "max" | "ultra" | "persistent"
            ) {
                return Err("Effort Codex invalide".into());
            }
            args.extend(["-c".into(), format!("model_reasoning_effort={effort}")]);
        }
    }
    Ok(args)
}
fn reported(log: &str) -> Option<String> {
    let header = log
        .lines()
        .take(18)
        .take_while(|l| l.trim() != "user")
        .collect::<Vec<_>>();
    let field = |key: &str| {
        header
            .iter()
            .find_map(|s| s.trim().strip_prefix(key))
            .map(str::trim)
            .filter(|v| {
                !v.is_empty()
                    && v.len() < 64
                    && v.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
            })
    };
    let model = field("model:")?;
    Some(match field("reasoning effort:") {
        Some(e) => format!("{model} · {e}"),
        None => model.into(),
    })
}
#[test]
fn studio_model_options() {
    assert_eq!(
        overrides("gpt-6.3-astra", "high").unwrap(),
        [
            "--model",
            "gpt-6.3-astra",
            "-c",
            "model_reasoning_effort=high"
        ]
    );
    assert!(overrides("", "").unwrap().is_empty());
    assert!(overrides("gpt-bad --flag", "low").is_err());
    assert_eq!(
        reported("model: gpt-6.3-astra\nreasoning effort: high\nuser\n").as_deref(),
        Some("gpt-6.3-astra · high")
    );
}
pub(super) fn run_configured(
    line: &str,
    prompt: &str,
    home: Option<&Path>,
    choice: Option<&(String, String)>,
    runtime: &mut Option<String>,
) -> Result<String, String> {
    let parts = super::shell_words(line);
    let (prog, rest) = parts.split_first().ok_or("Commande vide.")?;
    let program = resolve(prog);
    let mut cmd = command(&program, home);
    let use_arg = rest.iter().any(|a| a.contains("{prompt}"));
    // Never interpolate a song, lyrics or tool results into a Windows batch file.
    if cfg!(windows)
        && use_arg
        && program
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        return Err(
            "Pour un lanceur .cmd, retire {prompt} de la commande et utilise l’entrée standard."
                .into(),
        );
    }
    let mut args = rest.to_vec();
    if let Some((model, effort)) = choice {
        args.splice(1..1, overrides(model, effort)?);
    }
    cmd.args(args.iter().map(|a| a.replace("{prompt}", prompt)))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !use_arg {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| start_error(&program, e))?;
    // Drain both streams while writing. The tool schema alone can exceed the
    // Windows command-line limit and the capacity of a pipe.
    fn drain(mut stream: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stream.read_to_end(&mut buf);
            buf
        })
    }
    let stdout = drain(child.stdout.take().unwrap());
    let stderr = drain(child.stderr.take().unwrap());
    let input = child.stdin.take().map(|mut stdin| {
        let text = prompt.to_owned();
        std::thread::spawn(move || stdin.write_all(text.as_bytes()))
    });
    let status = wait(
        &mut child,
        Duration::from_secs(
            if choice.is_some_and(|(_, e)| {
                matches!(
                    e.as_str(),
                    "high" | "xhigh" | "max" | "ultra" | "persistent"
                )
            }) {
                600
            } else {
                150
            },
        ),
    )?;
    let out = stdout
        .join()
        .map_err(|_| "Lecture de la réponse interrompue.")?;
    let err = stderr.join().unwrap_or_default();
    if choice.is_some() {
        *runtime = reported(&String::from_utf8_lossy(&err));
    }
    if !status.success() {
        let log = String::from_utf8_lossy(&err).to_lowercase();
        let log = log
            .lines()
            .rev()
            .find(|line| line.starts_with("error:"))
            .unwrap_or(&log);
        if log.contains("usage limit") || log.contains("rate limit") {
            return Err(usage_limit(log));
        }
        let reason = if log.contains("not logged in")
            || log.contains("unauthorized")
            || log.contains("http 401")
        {
            "Reconnecte ton compte dans Réglages → Assistant IA."
        } else if log.contains("unexpected argument") {
            "Vérifie la version et les options de la commande."
        } else {
            "Vérifie la connexion et les réglages du modèle."
        };
        return Err(format!("Échec de {prog} ({status}). {reason}"));
    }
    if input.is_some_and(|h| !matches!(h.join(), Ok(Ok(())))) {
        return Err("La demande n’a pas pu être envoyée entièrement.".into());
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quota_message_extracts_only_the_clock() {
        assert!(usage_limit("error: usage limit. try again at 6:19 pm.").contains("18 h 19"));
        assert!(usage_limit("try again at 12:01 am.").contains("0 h 01"));
        assert!(usage_limit("try again at 12:15 pm.").contains("12 h 15"));
        assert!(!usage_limit("try again at secret").contains("secret"));
    }
    #[cfg(windows)]
    #[test]
    fn separate_profiles_use_the_same_home_for_login_and_exec() {
        let dir =
            std::env::temp_dir().join(format!("awra profiles {}", studio_core::model::new_id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("fake.cmd");
        std::fs::write(
            &file,
            r#"@echo off
if "%1"=="exec" (
 more >nul
 echo %CODEX_HOME%
 exit /b 0
)
if "%2"=="status" (
 if exist "%CODEX_HOME%\ready" (
 echo Logged in using ChatGPT
 exit /b 0
 )
 echo Not logged in
 exit /b 1
)
echo ok>"%CODEX_HOME%\ready"
"#,
        )
        .unwrap();
        let cmd = format!("\"{}\" exec -", file.display());
        let original = std::env::var_os("CODEX_HOME");
        for i in 0..5 {
            let home = dir.join(format!("account {i}"));
            assert_eq!(
                profile_session(&cmd, Some(&home), false, || {}),
                Ok(CodexSession::SignedOut)
            );
            assert_eq!(
                profile_session(&cmd, Some(&home), true, || {}),
                Ok(CodexSession::ChatGpt)
            );
            assert_eq!(
                run(&cmd, "hello", Some(&home)).unwrap().trim(),
                home.to_string_lossy()
            );
            assert_eq!(std::env::var_os("CODEX_HOME"), original);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn windows_batch_auth_and_long_stdin() {
        let path = std::env::temp_dir().join(format!("test bridge {}.cmd", std::process::id()));
        std::fs::write(&path,"@echo off\r\nif \"%1\"==\"login\" (echo Logged in using ChatGPT 1>&2 & exit /b 0)\r\nmore >nul\r\necho answered\r\n").unwrap();
        let cmd = format!("\"{}\" exec -", path.display());
        let res = codex_session(&cmd, true, || panic!("already signed in"));
        let answer = run(&cmd, &"mixed lyrics 100% & |\r\n".repeat(3000), None);
        std::fs::remove_file(path).unwrap();
        assert_eq!(res, Ok(CodexSession::ChatGpt));
        assert_eq!(answer.unwrap().trim(), "answered");
    }
}
