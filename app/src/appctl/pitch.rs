use super::*;
use crate::create::{pitch::Editor, Page};
use anyhow::{bail, ensure, Context, Result};
use std::hash::{DefaultHasher, Hash, Hasher};

fn allowed(s: &Studio, id: Id, span: (f64, f64)) -> bool {
    s.dialogue.scope.as_ref().is_none_or(|sc| {
        (sc.ids.is_empty() || sc.ids.contains(&id))
            && sc.range.is_none_or(|(a, b)| span.0 >= a && span.1 <= b)
    })
}
fn version(ed: &Editor) -> String {
    let mut h = DefaultHasher::new();
    ed.id.hash(&mut h);
    serde_json::to_vec(&(&ed.lane, &ed.regions))
        .unwrap()
        .hash(&mut h);
    format!("{:x}", h.finish())
}
pub fn summary(s: &Studio) -> Value {
    let drafts = s
        .create
        .pitch_drafts
        .iter()
        .filter(|e| allowed(s, e.id, e.span) && s.pitch_compatible(e))
        .map(|e| json!([e.id.to_string(), e.span]))
        .collect::<Vec<_>>();
    let current=s.pitch_editor().filter(|e|allowed(s,e.id,e.span)).map(|e|json!({
 "track":e.id.to_string(),"span":e.span,"version":version(e),"view":e.view,"loop":e.range,"solo":e.solo,"bypass":e.bypass,"tab":if e.target_mode{"targets"}else if e.notes_mode{"blocks"}else{"intensity"},
 "strength":e.lane.strength,"speed_ms":e.lane.speed_ms,"targets":e.lane.targets.len(),"keys":e.lane.keys.len(),"regions":e.regions.len(),"sections":e.lane.sections.len(),"undo":e.can_step(false),"redo":e.can_step(true)
 }));
    json!({"position":s.engine.position(),"current":current,"drafts":drafts,"busy":s.create.job.is_some(),"preview":s.create.preview.as_ref().is_some_and(|p|p.tx.label=="Courbe de justesse")})
}
fn num(o: &Value, k: &str, a: f64, b: f64) -> Result<f64> {
    let x = o[k].as_f64().with_context(|| format!("{k} attendu"))?;
    ensure!((a..=b).contains(&x), "{k} hors limites [{a}, {b}]");
    Ok(x)
}
fn interval(o: &Value, (a, b): (f64, f64)) -> Result<(f64, f64)> {
    let x = num(o, "start", a, b)?;
    let y = num(o, "end", a, b)?;
    ensure!(y - x >= 0.01, "Intervalle trop court");
    Ok((x, y))
}
fn edit(ed: &mut Editor, ops: &[Value]) -> Result<()> {
    ensure!(
        !ops.is_empty() && ops.len() <= 1024,
        "1 à 1024 retouches par lot"
    );
    let mut lane = ed.lane.clone();
    let mut blocks = ed.regions.clone();
    let (a, b) = ed.span;
    for o in ops {
        let kind = o["op"].as_str().context("op attendue")?;
        let index = || {
            o["index"]
                .as_u64()
                .map(|n| n as usize)
                .context("index attendu")
        };
        match kind {
            "target" | "key" => {
                let target = kind == "target";
                let keys = if target {
                    &mut lane.targets
                } else {
                    &mut lane.keys
                };
                let old = if o.get("index").is_some() {
                    let i = index()?;
                    ensure!(
                        i < keys.len() && (a..=b).contains(&keys[i].time),
                        "Point absent du passage"
                    );
                    Some(keys.remove(i))
                } else {
                    None
                };
                if o["delete"] == true {
                    ensure!(old.is_some(), "index requis");
                    continue;
                }
                let t = if o.get("time").is_none() {
                    old.as_ref().context("time requis")?.time
                } else {
                    num(o, "time", a, b)?
                };
                let value = if o.get("value").is_none() {
                    old.as_ref().context("value requise")?.value
                } else if target {
                    num(o, "value", 24., 96.)?
                } else {
                    num(o, "value", 0., 1.)?
                };
                let unchanged_time = old.as_ref().is_some_and(|k| k.time == t);
                let shape = match o.get("shape") {
                    Some(v) => serde_json::from_value::<PitchShape>(v.clone())
                        .context("Interpolation inconnue")?,
                    None => old.map_or(PitchShape::Smooth, |k| k.shape),
                };
                if let PitchShape::Bezier(x, y) = shape {
                    ensure!(
                        !target && (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y),
                        "Bézier réservé à l’intensité, poignées entre 0 et 1"
                    )
                }
                let i = if unchanged_time {
                    index()?
                } else {
                    keys.partition_point(|k| k.time < t)
                };
                ensure!(
                    unchanged_time || !keys.iter().any(|k| (k.time - t).abs() < 0.001),
                    "Point déjà présent, utilise son index"
                );
                keys.insert(
                    i,
                    PitchKey {
                        time: t,
                        value,
                        shape,
                    },
                );
            }
            "settings" => {
                ensure!(
                    o.get("strength").is_some() || o.get("speed_ms").is_some(),
                    "Réglage manquant"
                );
                if o.get("strength").is_some() {
                    lane.strength = num(o, "strength", 0., 1.)?
                }
                if o.get("speed_ms").is_some() {
                    lane.speed_ms = num(o, "speed_ms", 1., 250.)?
                }
            }
            "section" => {
                let (x, y) = interval(o, ed.span)?;
                lane.set_section(x, y, num(o, "value", 0., 1.)?)
            }
            "block" | "split" => {
                let i = index()?;
                let r = blocks.get_mut(i).context("Bloc introuvable")?;
                if kind == "split" {
                    let t = num(o, "time", r.start + 0.03, r.end - 0.03)?;
                    crate::create::pitch::split_keys(&mut lane, t, r.start);
                    let right = PitchRegion {
                        start: t,
                        ..r.clone()
                    };
                    r.end = t;
                    blocks.insert(i + 1, right);
                } else {
                    ensure!(
                        o.get("note").is_some() || o.get("amount").is_some(),
                        "Note ou intensité manquante"
                    );
                    if o.get("note").is_some() {
                        let n = num(o, "note", 24., 96.)?;
                        ensure!(n.fract() == 0., "Note MIDI entière");
                        r.note = n as u8;
                        if lane.voiced_only {
                            crate::create::pitch::set_block_anchor(&mut lane, r);
                        }
                    }
                    if o.get("amount").is_some() {
                        r.amount = num(o, "amount", 0., 1.)?
                    }
                }
            }
            "reset" => match o["part"].as_str() {
                Some("targets") => {
                    lane.targets = ed.initial.targets.clone();
                    lane.voiced_only = ed.initial.voiced_only;
                }
                Some("detected") => {
                    lane.targets = crate::create::pitch::detected_targets(&blocks);
                    lane.voiced_only = true;
                }
                Some("blocks") => blocks = ed.original.clone(),
                Some("intensity") => {
                    lane = PitchLane {
                        targets: lane.targets,
                        voiced_only: lane.voiced_only,
                        ..ed.initial.clone()
                    }
                }
                Some("all") => {
                    blocks = ed.original.clone();
                    lane = ed.initial.clone()
                }
                _ => bail!("part attendue"),
            },
            _ => bail!("Retouche inconnue : {kind}"),
        }
    }
    if ed.lane != lane || ed.regions != blocks {
        ed.checkpoint();
        ed.lane = lane;
        ed.regions = blocks;
        ed.key = None;
        ed.target_key = None;
        ed.selected = ed.selected.min(ed.regions.len() - 1);
    }
    Ok(())
}

pub fn run(s: &mut Studio, v: &Value) -> Result<Value> {
    let cmd = v["command"].as_str().context("command attendue")?;
    if cmd == "status" {
        return Ok(summary(s));
    }
    ensure!(s.create.job.is_none(), "Calcul en cours");
    if cmd == "open" {
        let id = if v.get("track").is_some() {
            track_id(s, v).map_err(anyhow::Error::msg)?
        } else {
            s.voice().context("Sélectionne la voix")?.id
        };
        let span = if v.get("start").is_some() || v.get("end").is_some() {
            interval(v, (0., s.doc.project.duration()))?
        } else {
            s.dialogue
                .scope
                .as_ref()
                .and_then(|sc| sc.range)
                .unwrap_or_else(|| s.span())
        };
        ensure!(allowed(s, id, span), "Piste ou passage hors sélection");
        s.open_pitch_for(id, span)?;
        s.create.page = Page::Voice;
        s.create.voice_tab = 4;
        s.ui_revision += 1;
        return Ok(json!({"requested":[id.to_string(),span],"state":summary(s)}));
    }
    let ed = s.pitch_editor().context("Ouvre la voix avec open")?;
    ensure!(
        allowed(s, ed.id, ed.span),
        "Brouillon hors sélection, ouvre le passage sélectionné"
    );
    if cmd == "read" {
        let offset = v["offset"].as_u64().unwrap_or(0) as usize;
        let mut result = summary(s);
        let kind = v["part"].as_str().unwrap_or("regions");
        macro_rules! page {
            ($list:expr) => {{
                let list = &$list;
                result["total"] = json!(list.len());
                result["items"] = json!(list.iter().skip(offset).take(48).collect::<Vec<_>>())
            }};
        }
        match kind {
            "regions" | "blocks" => page!(ed.regions),
            "targets" => page!(ed.lane.targets),
            "keys" => page!(ed.lane.keys),
            "sections" => page!(ed.lane.sections),
            "sung" => page!(ed.points),
            _ => bail!("part inconnue"),
        }
        result["offset"] = json!(offset);
        result["part"] = json!(kind);
        return Ok(result);
    }
    ensure!(
        v["version"] == version(ed),
        "Le brouillon a changé ou version absente. Relis son état."
    );
    ensure!(
        s.recording.is_none() && s.create.count.is_none(),
        "Termine la prise"
    );
    ensure!(
        s.create
            .preview
            .as_ref()
            .is_none_or(|p| p.tx.label == "Courbe de justesse"),
        "Un autre essai est ouvert. Garde-le ou écarte-le d’abord."
    );
    let mut committed = None;
    match cmd {
        "reset_range" => {
            let range = interval(v, ed.span)?;
            s.create
                .pitch
                .as_mut()
                .unwrap()
                .reset_range(range, v["part"].as_str().unwrap_or("all"))?;
            s.update_pitch()?;
        }
        "edit" => {
            edit(
                s.create.pitch.as_mut().unwrap(),
                v["edits"].as_array().context("edits attendu")?,
            )?;
            s.update_pitch()?;
        }
        "undo" | "redo" => {
            ensure!(ed.can_step(cmd == "redo"), "Aucune retouche disponible");
            s.step_pitch(cmd == "redo")?;
        }
        "view" => {
            let tab = v["tab"].as_str();
            ensure!(
                matches!(tab, None | Some("targets" | "intensity" | "blocks")),
                "Onglet inconnu"
            );
            let view = v.get("view").map(|o| interval(o, ed.span)).transpose()?;
            let range = v
                .get("loop")
                .map(|o| {
                    if o.is_null() {
                        Ok(None)
                    } else {
                        interval(o, ed.span).map(Some)
                    }
                })
                .transpose()?;
            let e = s.create.pitch.as_mut().unwrap();
            if let Some(tab) = tab {
                e.notes_mode = tab == "blocks";
                e.target_mode = tab == "targets"
            }
            if let Some(x) = view {
                e.view = x
            }
            if let Some(x) = range {
                e.range = x
            }
            if let Some(x) = v["solo"].as_bool() {
                e.solo = x
            }
            if let Some(x) = v["bypass"].as_bool() {
                e.bypass = x
            }
            s.update_pitch()?;
        }
        "seek" => s.seek_pitch(num(v, "time", ed.span.0, ed.span.1)?)?,
        "play" => s.try_pitch()?,
        "preview" => s.stage_pitch()?,
        "pause" => s.pause_here(),
        "stop" => {
            if s.engine.is_playing() {
                s.engine.stop_and_return();
            }
        }
        "close" => {
            s.discard_preview();
            s.create.voice_tab = 0;
        }
        "apply" => {
            s.stage_pitch()?;
            s.create.preview.as_mut().unwrap().tx.actor = Actor::Ai;
            committed = Some(s.create.preview.as_ref().unwrap().tx.id.to_string());
            s.keep()?;
        }
        _ => bail!("Commande AutoTune inconnue"),
    }
    if cmd != "close" {
        s.create.page = Page::Voice;
        s.create.voice_tab = 4;
    }
    s.ui_revision += 1;
    let mut data = summary(s);
    data["committed"] = json!(committed);
    Ok(data)
}
