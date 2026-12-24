//! Download only pinned, portable bundles. Probe and play MIDI in a child.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use studio_dsp::{backing::Note, AudioBuffer, Processor};
use studio_plugins::{vst3host::*, PluginDesc};
const PACKS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "snaptune",
        "2.6.1",
        "SnapTune",
        "effet · autotune, correction de justesse, voix",
        "ca1b5c9f5ed75b47ccf59b42fa074df9ffa65a0a54f513282124b486edd397d3",
    ),
    (
        "reevr",
        "1.4.0",
        "REEV-R",
        "effet · réverbération à convolution",
        "d22f2c2421f4d3b52040bad8878ec37c96f1c69413f231f689769833dfffb864",
    ),
    (
        "qdelay",
        "1.2.3",
        "QDelay",
        "effet · écho stéréo",
        "e2589d38dc99c5e91654afd5e95feca1609532f6752c4526387f62cf36134121",
    ),
    (
        "ripplerx",
        "1.5.20",
        "RipplerX",
        "instrument · synthèse physique, cordes, percussions",
        "92c77095c8f0881a1763307cea3aae7a1ffad23a1aae800e6f51aa056998bda3",
    ),
    (
        "gate12",
        "1.3.3",
        "GATE-12",
        "effet · gate rythmique",
        "93b1056a40a341452804260a165ce9ce0feaad65eedbcf192319910671f54cf5",
    ),
    (
        "time12",
        "1.2.3",
        "TIME-12",
        "effet · temps, répétition, glitch",
        "b5699e49850826a8279e315d51cc8cf92636fc98d5d649bcfadd7ae026982989",
    ),
    (
        "filtr",
        "1.3.0",
        "FILT-R",
        "effet · filtre modulé",
        "7d77c3369ebc6ca8cc85baef08b1d9d8164cf79da2a2f3f4ca48fb54a9d87b98",
    ),
];
fn root() -> PathBuf {
    crate::settings::config_dir().join("extensions")
}
pub fn known() -> Vec<PluginDesc> {
    let mut out = crate::settings::Settings::load().plugins;
    out.retain(|p| p.format == studio_core::effects::PluginFormat::Vst3);
    for &(id, ver, ..) in PACKS {
        if let Ok(bytes) = fs::read(root().join(format!("{id}-{ver}/plugin.json"))) {
            if let Ok(p) = serde_json::from_slice::<PluginDesc>(&bytes) {
                out.retain(|d| d.id != p.id);
                out.push(p);
            }
        }
    }
    out
}
pub fn find(id: &str) -> Result<PluginDesc> {
    known()
        .into_iter()
        .find(|p| id == format!("vst:{}", p.id))
        .context("VST3 introuvable. Analyse les plugins installés.")
}
fn client() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent("AwraStudio")
        .timeout(Duration::from_secs(45))
        .build()
}
pub fn search(q: &str) -> Value {
    let managed = PACKS
        .iter()
        .map(|(id, v, n, tag, _)| json!({"id":id,"version":v,"name":n,"role":tag}))
        .collect::<Vec<_>>();
    let remote = client()
        .get("https://api.github.com/search/repositories")
        .query(
            "q",
            &format!(
                "vst3 {} archived:false",
                q.chars().take(80).collect::<String>()
            ),
        )
        .query("per_page", "8")
        .call()
        .map_err(|e| e.to_string())
        .and_then(|r| r.into_json::<Value>().map_err(|e| e.to_string()));
    let links = match remote {
        Ok(v) => json!(v["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| r["html_url"].clone())
            .collect::<Vec<_>>()),
        Err(e) => json!({"error":e}),
    };
    json!({"automatic_install":managed,"github_discovery_only":links})
}
pub fn install(id: &str) -> Result<Value> {
    ensure!(
        cfg!(all(windows, target_arch = "x86_64")),
        "Ces paquets nécessitent Windows x64."
    );
    let &(_, ver, name, _, hash) = PACKS
        .iter()
        .find(|p| p.0 == id)
        .context("Paquet hors catalogue vérifié")?;
    let dir = root().join(format!("{id}-{ver}"));
    let bundle = dir.join(format!("{name}.vst3"));
    if !dir.exists() {
        let url = if id == "snaptune" {
            format!("https://github.com/NicoFerni/snaptune/releases/download/v{ver}/SnapTune-{ver}-Windows.zip")
        } else {
            format!("https://github.com/tiagolr/{id}/releases/download/v{ver}/{id}-win-v{ver}.zip")
        };
        let mut bytes = Vec::new();
        client()
            .get(&url)
            .call()?
            .into_reader()
            .take(16 << 20)
            .read_to_end(&mut bytes)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == hash,
            "Empreinte du téléchargement incorrecte"
        );
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
        let staging = root().join(format!("stage-{}", studio_core::model::new_id()));
        let prefix = match id {
            "snaptune" => format!("SnapTune-{ver}-Windows/"),
            "qdelay" => format!("{id}-win/"),
            _ => format!("{id}-win/VST3/"),
        };
        for suffix in [
            format!("{name}.vst3/Contents/x86_64-win/{name}.vst3"),
            format!("{name}.vst3/Contents/Resources/moduleinfo.json"),
        ] {
            let mut entry = zip.by_name(&format!("{prefix}{suffix}"))?;
            ensure!(entry.size() < 64 << 20, "Paquet trop grand");
            let dest = staging.join(suffix);
            fs::create_dir_all(dest.parent().unwrap())?;
            std::io::copy(&mut entry, &mut fs::File::create(dest)?)?;
        }
        fs::rename(staging, &dir)?;
    }
    let info = child(json!({"path":bundle}))?;
    let plugin: PluginDesc = serde_json::from_value(info["plugin"].clone())?;
    ensure!(plugin.name.eq_ignore_ascii_case(name), "Plugin inattendu");
    fs::write(
        dir.join("parameters.json"),
        serde_json::to_vec(&info["params"])?,
    )?;
    fs::write(dir.join("plugin.json"), serde_json::to_vec(&plugin)?)?;
    Ok(
        json!({"id":format!("vst:{}",plugin.id),"name":plugin.name,"role":plugin.category,"version":ver}),
    )
}
pub fn parameters(p: &PluginDesc) -> Result<Value> {
    if Path::new(&p.path).starts_with(root()) {
        if let Some(data) = Path::new(&p.path)
            .parent()
            .and_then(|d| fs::read(d.join("parameters.json")).ok())
        {
            return Ok(serde_json::from_slice(&data)?);
        }
    }
    Ok(child(json!({"path":p.path,"id":p.id}))?["params"].take())
}
pub fn render(
    p: &PluginDesc,
    params: &Value,
    sr: u32,
    secs: f64,
    notes: &[Note],
) -> Result<AudioBuffer> {
    let events = notes
        .iter()
        .map(|n| (n.beat, n.length, n.pitch, (n.velocity * 1.8).min(1.)))
        .collect::<Vec<_>>();
    let result = child(
        json!({"path":p.path,"id":p.id,"sr":sr,"duration":secs,"params":params,"notes":events}),
    )?;
    let path = Path::new(result["file"].as_str().context("Rendu absent")?);
    let audio = studio_dsp::io::load(path, sr);
    let _ = fs::remove_file(path);
    audio
}
fn child(mut request: Value) -> Result<Value> {
    use std::process::Command;
    let base = std::env::temp_dir().join(format!("awra-{}", studio_core::model::new_id()));
    let input = base.with_extension("json");
    let output = base.with_extension("result");
    request["file"] = json!(base.with_extension("wav"));
    fs::write(&input, serde_json::to_vec(&request)?)?;
    let exe = std::env::current_exe()?;
    #[cfg(test)]
    let exe = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("awra-studio.exe");
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut proc = cmd.arg("--instrument-worker").arg(&input).spawn()?;
    let start = Instant::now();
    while proc.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(75) {
            let _ = proc.kill();
            let _ = proc.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_file(input);
    let bytes = fs::read(&output).context("Le VST3 ne répond pas ou a quitté")?;
    let _ = fs::remove_file(output);
    let result: Value = serde_json::from_slice(&bytes)?;
    if let Some(e) = result["error"].as_str() {
        bail!("{e}")
    }
    Ok(result)
}
pub fn worker(path: &Path) {
    let result = run(path).unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
    let _ = fs::write(path.with_extension("result"), result.to_string());
}
fn run(path: &Path) -> Result<Value> {
    let req: Value = serde_json::from_slice(&fs::read(path)?)?;
    let module = Vst3Module::load(Path::new(req["path"].as_str().context("Chemin absent")?))?;
    let mut desc = module
        .descriptors()
        .into_iter()
        .find(|p| req["id"].as_str().is_none_or(|id| p.id == id))
        .context("Module sans classe audio")?;
    let sr = req["sr"].as_u64().unwrap_or(48000) as u32;
    let shared = Vst3Shared::create(module, &desc.id, sr as f64, 256)?;
    if !shared.has_input && shared.has_midi {
        desc.category = "instrument".into()
    }
    let params = shared.params();
    if req["notes"].is_null() {
        return Ok(json!({"plugin":desc,"params":params}));
    }
    ensure!(shared.has_midi, "Ce VST3 ne reçoit pas de notes.");
    let mut fx = Vst3Processor::new(shared, 256).context("Initialisation impossible")?;
    ensure!(
        req["params"].as_object().is_none_or(|o| o.len() <= 64),
        "64 réglages VST3 maximum"
    );
    for (k, v) in req["params"].as_object().into_iter().flatten() {
        ensure!(params.iter().any(|p| p.id == *k), "Paramètre inconnu {k}");
        let val = v.as_f64().context("Valeur VST3 invalide")?;
        ensure!((0.0..=1.0).contains(&val), "Valeur VST3 hors limites");
        fx.set_param(k, val);
    }
    let mut events = vec![];
    for (i, (a, len, pitch, vel)) in
        serde_json::from_value::<Vec<(f64, f64, u8, f32)>>(req["notes"].clone())?
            .into_iter()
            .enumerate()
    {
        for (t, v) in [(a, vel), (a + len, 0.)] {
            events.push(((t * sr as f64).round() as usize, pitch, v, i as i32));
        }
    }
    events.sort_by_key(|e| (e.0, e.2 > 0.));
    let mut events = events.into_iter().peekable();
    let frames = (req["duration"].as_f64().context("Durée absente")? * sr as f64).round() as usize;
    ensure!(frames <= 60_000_000, "Durée excessive");
    let mut l = vec![0.; frames];
    let mut r = l.clone();
    for (i, (a, b)) in l.chunks_mut(256).zip(r.chunks_mut(256)).enumerate() {
        while let Some((t, key, v, id)) = events.next_if(|e| e.0 < i * 256 + a.len()) {
            fx.note(t - i * 256, key, v, id)
        }
        fx.process(a, b);
    }
    ensure!(
        l.iter().chain(&r).all(|v| v.is_finite()) && l.iter().chain(&r).any(|v| v.abs() > 0.00001),
        "Rendu VST3 silencieux ou invalide"
    );
    let file = req["file"].as_str().context("Destination absente")?;
    studio_dsp::io::write_wav(
        Path::new(file),
        &AudioBuffer::from_stereo(sr, l, r),
        studio_dsp::io::WavFormat::Float32,
    )?;
    Ok(json!({"file":file}))
}
