//! The tools driving a real document: render, analyze, act, undo.

use std::sync::Arc;

use serde_json::json;
use studio_ai::host::{LayoutCommand, PluginDesc, StudioHost};
use studio_analysis::Analysis;
use studio_core::effects::EffectKind;
use studio_core::model::*;
use studio_core::ops::Transaction;
use studio_core::Document;
use studio_dsp::graph::{render_project, render_track, AssetStore};
use studio_dsp::AudioBuffer;

struct TestHost {
    doc: Document,
    assets: AssetStore,
    layouts: Vec<LayoutCommand>,
    /// What app_action was asked (answered "ok").
    actions: Vec<serde_json::Value>,
}

impl StudioHost for TestHost {
    fn project(&self) -> Project {
        self.doc.project.clone()
    }
    fn analyze_track(&mut self, track: Id, processed: bool) -> Result<Analysis, String> {
        let t = self.doc.project.track(track).ok_or("no track")?;
        let buf = render_track(&self.doc.project, &self.assets, track, processed, None).ok_or("empty")?;
        Ok(studio_analysis::analyze(&buf, t.kind != TrackKind::Instrumental))
    }
    fn analyze_mix(&mut self) -> Result<Analysis, String> {
        Ok(studio_analysis::analyze(&render_project(&self.doc.project, &self.assets, None), false))
    }
    fn analyze_reference(&mut self, _r: Id) -> Result<Analysis, String> {
        Err("none".into())
    }
    fn measure_lufs(&mut self, p: &Project) -> Result<f64, String> {
        let b = render_project(p, &self.assets, None);
        let (l, r) = b.lr();
        Ok(studio_dsp::loudness::integrated(&[l, r], b.sample_rate))
    }
    fn commit(&mut self, tx: Transaction) -> Result<Id, String> {
        let id = tx.id;
        self.doc.commit(tx).map_err(|e| e.to_string())?;
        Ok(id)
    }
    fn layout(&mut self, cmd: LayoutCommand) -> Result<String, String> {
        self.layouts.push(cmd);
        Ok("ok".into())
    }
    fn plugins(&self) -> Vec<PluginDesc> {
        Vec::new()
    }
    fn app_action(&mut self, action: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.actions.push(action.clone());
        Ok(serde_json::json!({"ok": true}))
    }
    fn undo_ai(&mut self) -> Result<String, String> {
        self.doc.undo_last_by(&Actor::Ai).map(|t| t.label).ok_or("rien".into())
    }
}

fn host() -> TestHost {
    let sr = 48000u32;
    let n = sr as usize * 6;
    let mut seed = 3u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
    };
    // a "voice": phrases of a slightly flat A3 with harmonics, room noise
    let voice: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let on = (t % 1.5) < 1.0;
            let f = 216.0 + 2.0 * (t * 5.0).sin();
            let s = if on {
                let ph = 2.0 * std::f32::consts::PI * f * t;
                (ph.sin() * 0.3 + (2.0 * ph).sin() * 0.15 + (3.0 * ph).sin() * 0.08) * 0.8
            } else {
                0.0
            };
            s + noise() * 0.01
        })
        .collect();
    let beat: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / sr as f32;
            let kick = if (t % 0.625) < 0.08 { (2.0 * std::f32::consts::PI * 55.0 * t).sin() * (1.0 - (t % 0.625) / 0.08) } else { 0.0 };
            kick * 0.8 + (2.0 * std::f32::consts::PI * 220.0 * t).sin() * 0.1 + (2.0 * std::f32::consts::PI * 261.6 * t).sin() * 0.08
        })
        .collect();
    let mut assets = AssetStore::new();
    assets.insert("voice".into(), Arc::new(AudioBuffer::from_mono(sr, voice)));
    assets.insert("beat".into(), Arc::new(AudioBuffer::from_mono(sr, beat)));
    let mut p = Project::new("Test");
    let mk = |name: &str, kind, asset: &str| {
        let mut t = Track::new(name, kind);
        t.clips.push(Clip { id: new_id(), asset: asset.into(), name: name.into(), start: 0.0, offset: 0.0, length: 6.0, gain_db: 0.0, fade_in: 0.0, fade_out: 0.0, muted: false });
        t
    };
    p.tracks.push(mk("Instru", TrackKind::Instrumental, "beat"));
    p.tracks.push(mk("Voix", TrackKind::Vocal, "voice"));
    p.tracks.push(mk("Adlibs", TrackKind::Adlib, "voice"));
    TestHost { doc: Document::new(p), assets, layouts: Vec::new(), actions: Vec::new() }
}

fn run(h: &mut TestHost, tool: &str, args: serde_json::Value) -> serde_json::Value {
    let o = studio_ai::tools::execute(tool, &args, h);
    assert!(!o.error, "{tool}: {}", o.output);
    serde_json::from_str(&o.output).unwrap_or(serde_json::Value::String(o.output))
}

#[test]
fn clean_then_autotune_then_master_then_undo() {
    let mut h = host();
    run(&mut h, "build_vocal_chain", json!({"track": "voix", "style": "clean"}));
    let voix = h.doc.project.tracks[1].clone();
    assert!(voix.effects.iter().any(|s| s.kind == EffectKind::Eq));
    assert!(voix.effects.iter().any(|s| s.kind == EffectKind::Compressor));

    let a = run(&mut h, "analyze_track", json!({"track": "instru"}));
    assert!(a["analysis"]["key"].is_array(), "{a}");
    run(&mut h, "set_song_info", json!({"key": "La mineur", "name": "Nuit"}));
    assert_eq!(h.doc.project.key, Some(9));
    assert_eq!(h.doc.project.name, "Nuit");

    run(&mut h, "build_vocal_chain", json!({"track": "voix", "style": "autotune"}));
    let at = h.doc.project.tracks[1].effects.iter().find(|s| s.kind == EffectKind::Autotune).cloned();
    assert_eq!(at.unwrap().param("key"), 9.);

    run(&mut h, "master", json!({}));
    assert_eq!(h.doc.project.master.effects.len(), 4);
    let lufs = h.measure_lufs(&h.doc.project.clone()).unwrap();
    assert!((lufs + 12.0).abs() < 1.5, "mastered at {lufs} LUFS");

    run(&mut h, "undo_last_ai", json!({}));
    assert!(h.doc.project.master.effects.is_empty());
}

#[test]
fn finish_song_and_layout() {
    let mut h = host();
    let o = studio_ai::tools::execute("finish_song", &json!({"style": "melodic"}), &mut h);
    assert!(!o.error && o.committed.len() >= 4, "{}", o.output);
    let p = &h.doc.project;
    assert!(!p.tracks[0].effects.is_empty(), "instru gets room for vocals");
    assert!(p.tracks[2].pan.abs() > 0.2, "adlibs panned");
    assert!(p.tracks[1].effects.iter().any(|s| s.kind == EffectKind::Delay));
    run(&mut h, "set_layout", json!({"action": "move", "panel": "lyrics", "area": "right"}));
    run(&mut h, "set_layout", json!({"action": "set", "layout": "h(0.6,timeline,lyrics)"}));
    assert_eq!(
        h.layouts,
        vec![
            LayoutCommand::Move { panel: "lyrics".into(), area: "right".into() },
            LayoutCommand::Set { layout: "h(0.6,timeline,lyrics)".into() }
        ]
    );
}

#[test]
fn variants_are_comparable() {
    let mut h = host();
    run(&mut h, "create_variants", json!({}));
    assert_eq!(h.doc.project.variants.len(), 4);
    assert!(h.doc.project.tracks[1].effects.is_empty(), "the current mix is untouched");
    run(&mut h, "apply_variant", json!({"name": "mélodique"}));
    assert!(!h.doc.project.tracks[1].effects.is_empty());
}

#[test]
fn a_whole_chain_in_one_op() {
    let mut h = host();
    run(&mut h, "apply_ops", json!({"ops": [{"op": "set_chain", "target": "Voix", "chain": [
        {"kind": "eq"}, {"kind": "autotune", "params": {"speed": 0.8}}, {"kind": "reverb", "enabled": false}]}]}));
    let fx = &h.doc.project.tracks[1].effects;
    assert_eq!(fx.len(), 3);
    assert_eq!(fx[1].param("speed"), 0.8);
    assert!(!fx[2].enabled);
    assert_ne!(fx[0].id, fx[1].id);
}

#[test]
fn definitions_are_valid_schemas() {
    let mut names = std::collections::HashSet::new();
    for d in studio_ai::tools::definitions() {
        assert!(names.insert(d.name), "{} twice", d.name);
        assert!(!d.description.is_empty());
        assert_eq!(d.parameters["type"], "object", "{}", d.name);
        for r in d.parameters["required"].as_array().unwrap() {
            assert!(d.parameters["properties"].get(r.as_str().unwrap()).is_some(), "{}: {r}", d.name);
        }
    }
    // every action has its line in the description
    for a in studio_ai::tools::APP_ACTION_NAMES {
        assert!(studio_ai::tools::APP_ACTIONS.contains(a), "{a} undocumented");
    }
    for c in studio_ai::tools::UI_COMMANDS {
        assert!(studio_ai::tools::UI_DOC.contains(c), "{c} undocumented");
    }
}

#[test]
fn raw_ops_reach_every_detail() {
    let mut h = host();
    // what a model would write after reading get_project_full
    let full = studio_ai::tools::execute("get_project_full", &serde_json::json!({}), &mut h);
    let v: serde_json::Value = serde_json::from_str(&full.output).unwrap();
    let voice = v["tracks"][1]["id"].as_str().unwrap().to_string();
    let clip = v["tracks"][1]["clips"][0]["id"].as_str().unwrap().to_string();
    let args = serde_json::json!({"label": "Retouches", "ops": [
        {"op": "set_clip", "track": voice, "clip": clip, "field": {"field": "fade_in", "value": 0.25}},
        {"op": "set_track", "id": "Adlibs", "field": {"field": "pan", "value": -0.4}},
        {"op": "add_effect", "target": "master", "slot": {"kind": "eq"}},
        {"op": "add_effect", "target": "Voix", "slot": {"kind": "deesser", "params": {"amount": 0.7}}, "index": 0},
        {"op": "add_track", "track": {"name": "Choeurs", "kind": "adlib"}},
        {"op": "add_section", "section": {"title": "Pont", "text": "la la la"}},
        {"op": "add_marker", "marker": {"name": "Drop", "time": 12.0}}
    ]});
    let o = studio_ai::tools::execute("apply_ops", &args, &mut h);
    assert!(!o.error, "{}", o.output);
    assert_eq!(o.committed.len(), 1, "one undoable transaction");
    let p = &h.doc.project;
    assert_eq!(p.tracks[1].clips[0].fade_in, 0.25);
    assert_eq!(p.tracks.iter().find(|t| t.name == "Adlibs").unwrap().pan, -0.4);
    assert_eq!(p.master.effects.len(), 1);
    assert_eq!(p.tracks[1].effects[0].kind, EffectKind::DeEsser);
    assert_eq!(p.tracks[1].effects[0].added_by, Actor::Ai);
    assert!(p.tracks.iter().any(|t| t.name == "Choeurs" && t.kind == TrackKind::Adlib));
    assert!(p.lyrics.iter().any(|l| l.title == "Pont"));
    assert_eq!(p.markers.len(), 1);
    // all of it undone at once
    h.doc.undo();
    assert_eq!(h.doc.project.tracks.len(), 3);
    assert_eq!(h.doc.project.tracks[1].clips[0].fade_in, 0.0);
    // a broken op says why, and nothing is applied
    let bad = studio_ai::tools::execute("apply_ops", &serde_json::json!({"ops": [{"op": "set_track", "id": "Voix", "field": {"field": "volume_db", "value": -3.0}}, {"op": "explode"}]}), &mut h);
    assert!(bad.error && bad.output.contains("opération 2"), "{}", bad.output);
    assert_eq!(h.doc.project.tracks[1].volume_db, 0.0);
}
