//! The browser and the model use the same IDs and render path.
use crate::plugins;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    sync::{Arc, OnceLock},
};
use studio_core::{
    effects::{self, EffectKind},
    model::EffectSlot,
};
use studio_dsp::{
    backing::{self, Note},
    AudioBuffer,
};
mod import;
mod racks;
pub use import::import;
#[cfg(test)]
mod tests;
use racks::racks;
pub use racks::{chain, slots};
const GROUPS: [&str; 17] = [
    "Pianos",
    "Maillets",
    "Orgues",
    "Guitares",
    "Basses",
    "Cordes",
    "Orchestre",
    "Cuivres",
    "Sax & anches",
    "Flûtes",
    "Leads",
    "Nappes",
    "Textures",
    "Monde",
    "Percussions",
    "Bruitages",
    "Batteries",
];
fn factory() -> &'static Vec<Value> {
    static INDEX: OnceLock<Vec<Value>> = OnceLock::new();
    INDEX.get_or_init(factory_items)
}
fn factory_items() -> Vec<Value> {
    let index: Vec<Value> = serde_json::from_str(include_str!("../bank/index.json")).unwrap();
    let mut list = vec![];
    for x in index {
        let (b, p) = (x["bank"].as_u64().unwrap(), x["program"].as_u64().unwrap());
        let group = GROUPS[if b >= 128 { 16 } else { p as usize / 8 }];
        list.push(json!({"id":format!("gs:{b}:{p}"),"name":x["name"],"group":group}));
    }
    for (name, wave, attack, decay, sustain, release, cutoff, detune, vibrato) in [
        ("808 longue", "sine", 2, 750, 0.42, 220, 950, 0, 0),
        ("Sub ronde", "sine", 7, 140, 0.8, 90, 600, 0, 0),
        ("Basse acide", "saw", 2, 155, 0.21, 60, 1300, 4, 0),
        ("Pluck de verre", "triangle", 3, 210, 0.08, 150, 5800, 9, 2),
        ("Cuivres analogiques", "saw", 46, 250, 0.7, 140, 2200, 12, 6),
        ("Lead arcade", "square", 5, 130, 0.6, 100, 3900, 3, 12),
        ("Nappe de nuit", "triangle", 320, 230, 0.8, 900, 1700, 18, 8),
        ("Super saw", "saw", 25, 210, 0.85, 350, 4800, 22, 3),
        ("Cloche FM", "fm", 2, 480, 0.06, 450, 7000, 3, 0),
        ("Orgue FM", "fm", 12, 170, 0.85, 60, 2800, 4, 2),
    ] {
        list.push(json!({"id":format!("synth:{}",list.len()),"name":name,"group":"Synthèse","params":{"wave":wave,"attack_ms":attack,"decay_ms":decay,"sustain":sustain,"release_ms":release,"cutoff":cutoff,"detune":detune,"vibrato":vibrato}}));
    }
    list
}
fn folder() -> std::path::PathBuf {
    crate::settings::config_dir().join("sons")
}
pub fn library(fx: bool) -> Vec<Value> {
    let mut list = if fx { racks() } else { factory().clone() };
    for p in plugins::known() {
        if (p.category == "instrument") != fx {
            list.push(json!({"id":format!("vst:{}",p.id),"group":"VST3","name":p.name}));
        }
    }
    let mut custom = vec![];
    for e in fs::read_dir(folder()).into_iter().flatten().flatten() {
        if !fx && e.path().extension().is_some_and(|x| x == "index") {
            if let Some(items) = fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
            {
                custom.extend(items);
            }
        }
        if e.path().extension().is_some_and(|x| x == "json") {
            if let Some(v) = fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            {
                if v["chain"].is_array() == fx {
                    custom.push(v);
                }
            }
        }
    }
    custom.sort_by_key(|v| v["name"].to_string());
    list.extend(custom);
    list
}
fn lookup(id: &str, fx: bool) -> Result<Value> {
    library(fx)
        .into_iter()
        .find(|x| x["id"] == id)
        .with_context(|| format!("Son introuvable · {id}"))
}
pub fn tool(v: &Value) -> Result<Value> {
    let id = v["id"].as_str().unwrap_or("");
    let q = v["query"].as_str().unwrap_or("").to_lowercase();
    let fx = v["kind"] == "effect";
    match v["action"].as_str().unwrap_or("") {
        "search_vst3" => Ok(plugins::search(&q)),
        "install_vst3" => plugins::install(id),
        "sound_library" if !id.is_empty() => {
            if id.starts_with("vst:") {
                let p = plugins::find(id)?;
                let params = plugins::parameters(&p)?;
                return Ok(
                    json!({"name":p.name,"category":p.category,"normalized":true,"parameters":params.as_array().unwrap().iter().filter(|x|x["name"].to_string().to_lowercase().contains(&q)).take(60).map(|p|json!([p["id"],p["name"],p["value"]])).collect::<Vec<_>>()}),
                );
            }
            if let Some(k) = EffectKind::from_key(id).filter(|_| fx) {
                return Ok(
                    json!({"params":effects::spec(&k).params.iter().map(|p|json!([p.id,p.min,p.max,p.default,p.choices])).collect::<Vec<_>>()}),
                );
            }
            lookup(id, fx)
        }
        "sound_library" => {
            let mut hits = vec![];
            for x in library(fx) {
                let row = json!([x["id"], x["name"], x["group"]]);
                if row.to_string().to_lowercase().contains(&q) {
                    hits.push(row);
                }
            }
            let start = v["offset"].as_u64().unwrap_or(0) as usize;
            Ok(
                json!({"total":hits.len(),"items":hits.iter().skip(start).take(48).collect::<Vec<_>>()}),
            )
        }
        "save_sound" => {
            let name = v["name"].as_str().context("Nom manquant")?.trim();
            ensure!(!name.is_empty() && name.len() <= 96, "Nom invalide");
            let key = format!(
                "user-{}",
                blake3::hash(format!("{fx}:{name}").as_bytes()).to_hex()
            );
            let mut x = json!({"name":name,"group":"Mes sons","id":key});
            if fx {
                slots(&v["chain"], None, false)?;
                x["chain"] = v["chain"].clone();
            } else {
                let base = lookup(id, false)?;
                x["source"] = base.get("source").unwrap_or(&base["id"]).clone();
                x["params"] = merge(&base["params"], &v["params"])?;
                let _ = render(
                    x["source"].as_str().unwrap(),
                    &x["params"],
                    44100,
                    0.5,
                    &demo_notes(false)[..1],
                )?;
            }
            fs::create_dir_all(folder())?;
            let dest = folder().join(format!("{key}.json"));
            let tmp = dest.with_extension(format!("{}.tmp", studio_core::model::new_id()));
            fs::write(&tmp, serde_json::to_vec(&x)?)?;
            fs::rename(tmp, dest)?;
            Ok(x)
        }
        _ => bail!("Action inconnue"),
    }
}
fn merge(base: &Value, patch: &Value) -> Result<Value> {
    let mut x = if base.is_object() {
        base.clone()
    } else {
        json!({})
    };
    ensure!(patch.is_null() || patch.is_object(), "Réglages invalides");
    for (k, v) in patch.as_object().into_iter().flatten() {
        x[k] = v.clone();
    }
    Ok(x)
}
pub fn demo_notes(drums: bool) -> Vec<Note> {
    (if drums {
        [36, 42, 38, 42, 36, 46, 38, 49]
    } else {
        [60, 63, 67, 70, 72, 67, 65, 63]
    })
    .into_iter()
    .enumerate()
    .map(|(i, pitch)| Note {
        beat: i as f64 * 0.27,
        length: if i == 7 { 0.6 } else { 0.23 },
        pitch,
        velocity: 0.41,
        sound: backing::Sound::Lead,
    })
    .collect()
}
pub fn render(id: &str, params: &Value, sr: u32, secs: f64, notes: &[Note]) -> Result<AudioBuffer> {
    if matches!(
        id,
        "lead" | "kick" | "snare" | "hat" | "trumpet" | "bass" | "piano"
    ) {
        return Ok(backing::synth(sr, 60., secs, notes));
    }
    let item = lookup(id, false)?;
    let id = item["source"].as_str().unwrap_or(id);
    let p = merge(&item["params"], params)?;
    let n = (secs * sr as f64).round() as usize;
    let mut buf = AudioBuffer::new(sr, 2, n);
    if id.starts_with("vst:") {
        buf = plugins::render(&plugins::find(id)?, &p, sr, secs, notes)?;
    } else {
        for k in p.as_object().unwrap().keys() {
            ensure!(
                matches!(
                    k.as_str(),
                    "cutoff" | "transpose" | "drive" | "pan" | "gain_db"
                ) || id.starts_with("sample-") && k == "root"
                    || id.starts_with("synth:")
                        && matches!(
                            k.as_str(),
                            "wave"
                                | "attack_ms"
                                | "decay_ms"
                                | "sustain"
                                | "release_ms"
                                | "detune"
                                | "vibrato"
                                | "lfo_hz"
                        ),
                "Paramètre inconnu · {k}"
            )
        }
        let val =
            |k: &str, d: f64, lo: f64, hi: f64| p[k].as_f64().unwrap_or(d).clamp(lo, hi) as f32;
        let shift = val("transpose", 0., -48., 48.).round() as i32;
        if id.starts_with("sample-") {
            import::sample(
                id,
                sr,
                notes,
                val("root", 60., 0., 127.).round() as i32 - shift,
                &mut buf,
            )?;
        } else if id.starts_with("gs:") || id.starts_with("sf2-") {
            use rustysynth::*;
            static BANK: OnceLock<std::result::Result<Arc<SoundFont>, String>> = OnceLock::new();
            let imported;
            let bank = if id.starts_with("sf2-") {
                imported = Arc::new(SoundFont::new(&mut std::io::BufReader::new(
                    fs::File::open(import::data(id)?)?,
                ))?);
                &imported
            } else {
                BANK.get_or_init(|| {
                    SoundFont::new(&mut &include_bytes!("../bank/GeneralUser-GS.sf2")[..])
                        .map(Arc::new)
                        .map_err(|e| e.to_string())
                })
                .as_ref()
                .map_err(|s| anyhow::anyhow!("{s}"))?
            };
            let mut synth = Synthesizer::new(bank, &SynthesizerSettings::new(sr as i32))?;
            let mut ids = id.split(':').skip(1);
            let b = ids.next().unwrap().parse::<i32>()?;
            let program = ids.next().unwrap().parse::<i32>()?;
            let ch = if b >= 128 { 9 } else { 0 };
            synth.process_midi_message(ch, 0xB0, 0, b % 128);
            synth.process_midi_message(ch, 0xC0, program, 0);
            let mut events = vec![];
            for a in notes {
                let key = (a.pitch as i32 + shift).clamp(0, 127);
                events.push((
                    (a.beat * sr as f64).round() as usize,
                    key,
                    ((a.velocity * 230.) as i32).clamp(1, 127),
                ));
                events.push((((a.beat + a.length) * sr as f64).round() as usize, key, 0));
            }
            events.sort_by_key(|e| (e.0, e.2 > 0));
            let mut pos = 0;
            let (l, r) = buf.channels.split_at_mut(1);
            for (at, k, v) in events.into_iter().chain([(n, 0, 0)]) {
                let end = at.min(n);
                if end > pos {
                    synth.render(&mut l[0][pos..end], &mut r[0][pos..end]);
                    pos = end;
                }
                if v > 0 {
                    synth.note_on(ch, k, v)
                } else {
                    synth.note_off(ch, k)
                }
            }
        } else {
            use std::f32::consts::TAU;
            let a = val("attack_ms", 5., 1., 4000.) / 1000.;
            let d = val("decay_ms", 100., 1., 5000.) / 1000.;
            let s = val("sustain", 0.7, 0., 1.);
            let r = val("release_ms", 100., 1., 4000.) / 1000.;
            let detune = val("detune", 0., 0., 100.);
            let vibrato = val("vibrato", 0., 0., 150.);
            let rate = val("lfo_hz", 5., 0.1, 20.);
            let wave = p["wave"].as_str().unwrap_or("sine");
            ensure!(
                matches!(wave, "sine" | "triangle" | "square" | "saw" | "fm"),
                "Onde inconnue"
            );
            for note in notes {
                let f = 440. * 2f32.powf((note.pitch as f32 + shift as f32 - 69.) / 12.);
                for (side, ch) in buf.channels.iter_mut().enumerate() {
                    let mut phase = 0f32;
                    let len = note.length as f32;
                    for (i, y) in ch
                        .iter_mut()
                        .skip((note.beat * sr as f64) as usize)
                        .take(((len + r) * sr as f32) as usize)
                        .enumerate()
                    {
                        let t = i as f32 / sr as f32;
                        let h = t.min(len);
                        let env = (h / a).min(1.)
                            * (1. - (1. - s) * ((h - a) / d).clamp(0., 1.))
                            * (1. - (t - len).max(0.) / r);
                        let cents = (side as f32 - 0.5) * detune + vibrato * (TAU * t * rate).sin();
                        phase = (phase + f * 2f32.powf(cents / 1200.) / sr as f32).fract();
                        let z = phase * TAU;
                        *y += env
                            * note.velocity
                            * match wave {
                                "saw" => 2. * phase - 1.,
                                "square" => {
                                    if phase < 0.5 {
                                        1.
                                    } else {
                                        -1.
                                    }
                                }
                                "triangle" => 4. * (phase - 0.5).abs() - 1.,
                                "fm" => (z + env * 3. * (2. * z).sin()).sin(),
                                _ => z.sin(),
                            };
                    }
                }
            }
        }
        let alpha =
            1. - (-std::f32::consts::TAU * val("cutoff", 20000., 25., 22000.) / sr as f32).exp();
        let drive = val("drive", 0., 0., 12.);
        let pan = val("pan", 0., -1., 1.);
        for (i, ch) in buf.channels.iter_mut().enumerate() {
            let mut lp = 0.;
            for x in ch {
                lp += alpha * (*x - lp);
                *x = if drive > 0. { (lp * drive).tanh() } else { lp };
                *x *= if i == 0 {
                    1. - pan.max(0.)
                } else {
                    1. + pan.min(0.)
                };
            }
        }
    }
    let peak = buf
        .channels
        .iter()
        .flatten()
        .fold(0f32, |a, x| a.max(x.abs()));
    ensure!(
        peak > 1e-6,
        "Aucun son pour ces notes. Vérifie le registre."
    );
    let gain = (0.42 / peak).min(6.)
        * 10f32.powf(p["gain_db"].as_f64().unwrap_or(0.).clamp(-36., 6.) as f32 / 20.);
    for x in buf.channels.iter_mut().flatten() {
        *x *= gain
    }
    Ok(buf)
}
