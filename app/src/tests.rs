//! The studio without its interface: changes, undo, export, and two
//! studios making music together over a real (loopback) session.

use std::time::{Duration, Instant};

use studio_core::effects::EffectKind;
use studio_core::model::*;
use studio_core::ops::{Op, Target, TrackField};

use crate::settings::Settings;
use crate::studio::Studio;

pub(crate) fn studio(name: &str) -> Studio {
    std::env::set_var("AWRA_STUDIO_NO_AUDIO", "1");
    // no sound card here: pretend two microphones and two outputs
    std::env::set_var("AWRA_STUDIO_FAKE_DEVICES", "Micro USB Shure MV7;Micro intégré|Casque;Haut-parleurs");
    let settings = Settings { user_name: name.into(), try_upnp: false, ..Default::default() };
    let (doc, bufs) = crate::demo::demo_document();
    let mut s = Studio::new(doc, settings);
    for (id, b) in bufs {
        s.assets.insert(&id, b);
    }
    s.rebuild_graph();
    s
}

fn pump_until(studios: &mut [&mut Studio], mut done: impl FnMut(&[&mut Studio]) -> bool) {
    let start = Instant::now();
    while !done(studios) {
        for s in studios.iter_mut() {
            s.tick();
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn edits_undo_and_engine_follow() {
    let mut s = studio("Sam");
    let voice = s.doc.project.tracks[1].id;
    s.commit_ops("eq", vec![Op::AddEffect { target: Target::Track(voice), slot: EffectSlot::new(EffectKind::Eq), index: 0 }]);
    assert_eq!(s.doc.project.tracks[1].effects.len(), 1);
    s.commit_ops("vol", vec![Op::SetTrack { id: voice, field: TrackField::VolumeDb(-6.0) }]);
    s.engine.play();
    std::thread::sleep(Duration::from_millis(150));
    s.tick();
    assert!(s.engine.position() > 0.05);
    let m = s.engine.shared.meters.lock().clone();
    assert!(m.master.0 > 0.01, "the mix plays: {:?}", m.master);
    s.undo();
    s.undo();
    assert!(s.doc.project.tracks[1].effects.is_empty());
    assert_eq!(s.doc.project.tracks[1].volume_db, 0.0);
    s.redo();
    assert_eq!(s.doc.project.tracks[1].effects.len(), 1);
}

/// A tool called as an agent would: from another thread, while the studio
/// lives.
fn agent(s: &mut Studio, tool: &'static str, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let mut host = crate::aihost::ProxyHost::new(s.req_tx.clone());
    let worker = std::thread::spawn(move || crate::studio::call_tool(&mut host, tool, args));
    pump_until(&mut [s], |_| worker.is_finished());
    worker.join().unwrap()
}

#[test]
fn an_agent_edits_through_the_worker() {
    let mut s = studio("Sam");
    let voice = s.doc.project.tracks[1].id;
    agent(&mut s, "build_vocal_chain", serde_json::json!({"track": voice.to_string(), "style": "autotune"})).unwrap();
    assert!(!s.doc.project.tracks[1].effects.is_empty());
    let last = s.doc.history.undo.last().unwrap().forward.clone();
    assert_eq!(last.actor, Actor::Ai);
    // its own undo button
    assert!(s.undo_transaction(last.id));
    assert!(s.doc.project.tracks[1].effects.is_empty());
}

#[test]
fn the_built_in_engineer_works_from_buttons() {
    let mut s = studio("Sam");
    s.engineer_tool("Mastering…", "master", serde_json::json!({"style": "loud"}), "Mastering prêt.");
    assert!(s.working().is_some());
    pump_until(&mut [&mut s], |s| s[0].engineer.is_none());
    assert!(!s.doc.project.master.effects.is_empty());
    assert!(s.toasts.iter().any(|t| t == "Mastering prêt."), "{:?}", s.toasts);
}

#[test]
fn export_renders_the_song() {
    let mut s = studio("Sam");
    let path = std::env::temp_dir().join(format!("awra-export-{}.wav", std::process::id()));
    s.export(path.clone(), studio_dsp::io::WavFormat::Pcm16);
    pump_until(&mut [&mut s], |s| !s[0].export_busy);
    let (p, lufs, _) = s.last_export.clone().expect("exported");
    assert_eq!(p, path);
    assert!(lufs > -40.0 && lufs < -5.0, "{lufs}");
    let b = studio_dsp::io::decode_file(&path).unwrap();
    assert!(b.duration() > 15.0);
    let before=s.doc.project.clone();
    s.play_export(path.clone()).unwrap();
    pump_until(&mut [&mut s],|s|s[0].create.job.is_none());
    let preview=s.create.preview.as_ref().unwrap();
    assert_eq!(preview.project.tracks.len(),1);
    assert!(preview.tx.ops.is_empty());
    s.discard_preview();
    assert_eq!(s.doc.project,before);
    std::fs::remove_file(path).ok();
}

#[test]
fn stems_line_up() {
    let mut s = studio("Sam");
    s.doc.project.tracks[2].name=s.doc.project.tracks[1].name.clone();
    let dir = std::env::temp_dir().join(format!("awra-stems-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    s.export_stems(dir.clone());
    pump_until(&mut [&mut s], |s| !s[0].export_busy);
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 4);
    let lens: Vec<usize> = files.iter().map(|f| studio_dsp::io::decode_file(&f.path()).unwrap().frames()).collect();
    assert!(lens.windows(2).all(|w| w[0] == w[1]), "{lens:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn two_studios_in_a_session() {
    let mut a = studio("Sam");
    a.host_session();
    let code = a.session.as_ref().unwrap().invite.clone().unwrap();
    let mut b = Studio::new(studio_core::Document::new(Project::new("vide")), Settings { user_name: "Léa".into(), ..Default::default() });
    // join blocks until the host answers: the host must keep ticking
    let joiner = std::thread::spawn(move || studio_collab::Session::join(&code, "Léa"));
    pump_until(&mut [&mut a], |_| joiner.is_finished());
    b.session = Some(joiner.join().unwrap().unwrap());
    pump_until(&mut [&mut a, &mut b], |s| s[1].doc.project.tracks.len() == 4);
    assert_eq!(b.doc.project.name, a.doc.project.name);
    // the files come over
    pump_until(&mut [&mut a, &mut b], |s| s[1].doc.project.assets.keys().all(|k| s[1].assets.store.contains_key(k)));

    // Léa changes her track, Sam sees it
    let lea = b.doc.project.tracks[2].id;
    b.commit_ops("vol", vec![Op::SetTrack { id: lea, field: TrackField::VolumeDb(-4.5) }]);
    pump_until(&mut [&mut a, &mut b], |s| s[0].doc.project.track(lea).unwrap().volume_db == -4.5);

    // Sam adds a section of lyrics, Léa sees it
    let sec = LyricSection { id: new_id(), title: "Pont".into(), text: "la la".into(), start: None };
    a.commit_ops("pont", vec![Op::AddSection { section: sec, index: 2 }]);
    pump_until(&mut [&mut a, &mut b], |s| s[1].doc.project.lyrics.len() == 3);

    // concurrent edits converge
    let sam = a.doc.project.tracks[1].id;
    a.commit_ops("pan", vec![Op::SetTrack { id: sam, field: TrackField::Pan(-0.3) }]);
    b.commit_ops("pan", vec![Op::SetTrack { id: sam, field: TrackField::Pan(0.4) }]);
    pump_until(&mut [&mut a, &mut b], |s| {
        s[0].replica.pending() == 0 && s[1].replica.pending() == 0 && s[0].doc.project == s[1].doc.project
    });

    // chat
    b.send_chat("on enregistre le refrain ?");
    pump_until(&mut [&mut a, &mut b], |s| s[0].chat.iter().any(|c| c.1.contains("refrain")));
    a.leave_session();
}

#[test]
fn dropped_files_land_on_a_track_or_a_new_one() {
    let mut s = studio("Sam");
    let dir = std::env::temp_dir().join(format!("awra-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rate = s.doc.project.sample_rate;
    let mut files = Vec::new();
    for (name, secs) in [("a.wav", 1.0), ("b.wav", 2.0)] {
        let p = dir.join(name);
        let tone: Vec<f32> = (0..(rate as f64 * secs) as usize).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        studio_dsp::io::write_wav(&p, &studio_dsp::AudioBuffer::from_mono(rate, tone), studio_dsp::io::WavFormat::Pcm16).unwrap();
        files.push(p);
    }
    // onto an existing track: one after the other from the drop point
    let voice = s.doc.project.tracks[1].id;
    let before = s.doc.project.track(voice).unwrap().clips.len();
    s.import_files(&files, Some(voice), 3.0);
    assert_eq!(s.pending_imports.len(), 2);
    pump_until(&mut [&mut s], |s| s[0].pending_imports.is_empty());
    let t = s.doc.project.track(voice).unwrap();
    assert_eq!(t.clips.len(), before + 2);
    let mut starts: Vec<f64> = t.clips.iter().filter(|c| c.name == "a" || c.name == "b").map(|c| c.start).collect();
    starts.sort_by(f64::total_cmp);
    assert!((starts[0] - 3.0).abs() < 1e-6, "{starts:?}");
    assert!((starts[1] - starts[0]).abs() > 0.9, "{starts:?}");
    // onto nothing: a new track, undone in one step
    let n = s.doc.project.tracks.len();
    s.import_files(&files[..1], None, 0.5);
    pump_until(&mut [&mut s], |s| s[0].pending_imports.is_empty());
    assert_eq!(s.doc.project.tracks.len(), n + 1);
    let last = s.doc.project.tracks.last().unwrap();
    assert_eq!(last.kind, TrackKind::Audio);
    assert!((last.clips[0].start - 0.5).abs() < 1e-6);
    s.undo();
    assert_eq!(s.doc.project.tracks.len(), n);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_agent_sees_and_drives_the_whole_app() {
    let mut s = studio("Sam");
    let act = |s: &mut Studio, v: serde_json::Value| agent(s, "app_action", v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
    use serde_json::json;
    act(&mut s, json!({"action": "set_audio", "input": "intégré", "output": "haut-parleurs", "buffer_frames": 64, "monitor_mode": "direct"}));
    assert_eq!(s.settings.audio_input.as_deref(), Some("Micro intégré"));
    assert_eq!(s.engine.input_name.as_deref(), Some("Micro intégré"));
    assert_eq!(s.settings.audio_output.as_deref(), Some("Haut-parleurs"));
    assert_eq!(s.settings.buffer_frames, 64);
    assert_eq!(s.settings.monitor_mode, 0);
    // transport, appearance
    act(&mut s, json!({"action": "seek", "time": "1:05"}));
    assert!((s.engine.position() - 65.0).abs() < 0.01);
    act(&mut s, json!({"action": "metronome", "on": true}));
    assert!(s.settings.metronome);
    act(&mut s, json!({"action": "set_appearance", "theme": "dark"}));
    assert_eq!(s.settings.appearance.theme, 2);
    // split the voice at 4 s
    let voice = s.doc.project.tracks[1].clone();
    act(&mut s, json!({"action": "split_clip", "track": voice.id.to_string(), "time": "0:04"}));
    assert_eq!(s.doc.project.tracks[1].clips.len(), voice.clips.len() + 1);
    // the full state, as the model reads it
    let st = crate::appctl::state(&s);
    assert_eq!(st["audio"]["input"], "Micro intégré");
    assert_eq!(st["transport"]["metronome"], true);
    assert_eq!(st["audio"]["monitor_mode"], "direct");
    // and any action by name
    let r = crate::appctl::action(&mut s, &serde_json::json!({"action": "set_loop", "start": "0:10", "end": 20}));
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.doc.project.loop_region, Some((10.0, 20.0)));
    let r = crate::appctl::action(&mut s, &serde_json::json!({"action": "new_track", "kind": "adlib", "name": "Choeurs"}));
    assert!(r.is_ok());
    assert!(s.doc.project.tracks.iter().any(|t| t.name == "Choeurs"));
    assert!(crate::appctl::action(&mut s, &serde_json::json!({"action": "fly"})).is_err());
}

#[test]
fn everyday_editing() {
    use crate::edit;
    let mut s = studio("Sam");
    let voice = s.doc.project.tracks[1].id;
    let first = s.doc.project.tracks[1].clips[0].clone();
    let n0 = s.doc.project.tracks[1].clips.len();
    // split where the playhead is (the right-click "Couper ici" does the same at the click)
    let at = first.start + first.length / 2.0;
    assert!(edit::split_at(&mut s, voice, first.id, at));
    let t = s.doc.project.track(voice).unwrap();
    assert_eq!(t.clips.len(), n0 + 1);
    let left = t.clip(first.id).unwrap().clone();
    let right = t.clips.iter().find(|c| (c.start - at).abs() < 1e-9).unwrap().clone();
    assert!((left.end() - at).abs() < 1e-9);
    assert!((right.offset - (first.offset + first.length / 2.0)).abs() < 1e-9, "the sound continues where it was cut");
    // undo puts it back in one step
    s.undo();
    assert_eq!(s.doc.project.track(voice).unwrap().clips.len(), n0);
    assert!(edit::split_at(&mut s, voice, first.id, at));

    // duplicating the left half replaces what was under it (the right half): nothing doubles
    let dup = edit::duplicate(&mut s, voice, first.id).unwrap();
    let t = s.doc.project.track(voice).unwrap();
    let d = t.clip(dup).unwrap();
    assert!((d.start - at).abs() < 1e-9);
    for c in t.clips.iter().filter(|c| c.id != dup) {
        assert!(c.end() <= d.start + 1e-9 || c.start >= d.end() - 1e-9, "{c:?} under the copy");
    }

    // copy / paste at a time on another track
    let adlibs = s.doc.project.tracks[3].id;
    edit::copy(&mut s, voice, first.id);
    assert!(edit::paste(&mut s, Some(adlibs), Some(30.0)));
    assert!(s.doc.project.track(adlibs).unwrap().clips.iter().any(|c| (c.start - 30.0).abs() < 1e-9));

    // trim the left edge: the sound stays where it was on the timeline
    let c = s.doc.project.track(voice).unwrap().clip(first.id).unwrap().clone();
    edit::trim(&mut s, voice, first.id, c.start + 1.0, c.length - 1.0);
    let c2 = s.doc.project.track(voice).unwrap().clip(first.id).unwrap().clone();
    assert!((c2.offset - (c.offset + 1.0)).abs() < 1e-9 && (c2.end() - c.end()).abs() < 1e-9);

    // fades, gain, mute, normalize
    edit::set_fades(&mut s, voice, first.id, 0.2, 0.5);
    let c3 = s.doc.project.track(voice).unwrap().clip(first.id).unwrap().clone();
    assert_eq!((c3.fade_in, c3.fade_out), (0.2, 0.5));
    edit::toggle_mute(&mut s, voice, first.id);
    assert!(s.doc.project.track(voice).unwrap().clip(first.id).unwrap().muted);
    let g = edit::normalize(&mut s, voice, first.id).expect("normalized");
    assert!((s.doc.project.track(voice).unwrap().clip(first.id).unwrap().gain_db - g).abs() < 1e-9);

    // tracks and markers
    let copy = edit::duplicate_track(&mut s, voice).unwrap();
    let p = &s.doc.project;
    let i = p.tracks.iter().position(|t| t.id == copy).unwrap();
    assert_eq!(p.tracks[i - 1].id, voice);
    assert_eq!(p.tracks[i].clips.len(), p.tracks[i - 1].clips.len());
    edit::move_track(&mut s, copy, -1);
    assert_eq!(s.doc.project.tracks[i - 1].id, copy);
    edit::add_marker(&mut s, 12.0, None);
    assert_eq!(s.doc.project.markers.len(), 1);
}

#[test]
fn exclusive_mode_follows_the_microphone() {
    let mut s = studio("Sam");
    // asked while nothing is armed: nothing is reserved yet
    let r = crate::appctl::action(&mut s, &serde_json::json!({"action": "set_audio", "exclusive": "mic"}));
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.settings.exclusive, 1);
    assert_eq!(s.engine.exclusive_asked, 0);
    // a track armed: taken at once
    let id = s.doc.project.tracks[1].id;
    s.commit_ops("Armer", vec![Op::SetTrack { id, field: TrackField::Armed(true) }]);
    s.tick();
    assert_eq!(s.engine.exclusive_asked, 1);
    assert_eq!(crate::appctl::state(&s)["audio"]["exclusive"], "mic");
    // disarmed: given back after a moment, not at once (arming again
    // right away doesn't reopen the devices)
    s.commit_ops("Désarmer", vec![Op::SetTrack { id, field: TrackField::Armed(false) }]);
    s.tick();
    assert_eq!(s.engine.exclusive_asked, 1);
    pump_until(&mut [&mut s], |s| s[0].engine.exclusive_asked == 0);
    // a take reserves the devices before it starts
    let r = crate::appctl::action(&mut s, &serde_json::json!({"action": "set_audio", "exclusive": "both"}));
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(s.engine.exclusive_asked, 0, "nothing in use: still shared");
    s.toggle_record();
    assert_eq!(s.engine.exclusive_asked, 2);
    s.stop_recording();
    // turned off: given back
    assert!(crate::appctl::action(&mut s, &serde_json::json!({"action": "set_audio", "exclusive": "off"})).is_ok());
    pump_until(&mut [&mut s], |s| s[0].engine.exclusive_asked == 0);
    assert!(crate::appctl::action(&mut s, &serde_json::json!({"action": "set_audio", "exclusive": "loud"})).is_err());
}

mod creation;

/// Every action the tools announce is known to the studio, and the other
/// way round nothing answers "inconnue".
#[test]
fn every_announced_action_exists() {
    let mut s = studio("Sam");
    for name in studio_ai::tools::APP_ACTION_NAMES {
        if ["quit", "agent_access", "record"].contains(name) || crate::appctl::worker_action(&serde_json::json!({"action": name})).is_some() {
            continue;
        }
        if let Err(e) = crate::appctl::action(&mut s, &serde_json::json!({"action": name})) {
            assert!(!e.contains("action inconnue"), "{name}: {e}");
        }
        s.create.job = None;
        s.stop_recording();
    }
}

#[test]
fn a_former_configuration_keeps_its_key() {
    let s = Settings::parse(r#"{"user_name":"Sam","ai":{"kind":"OpenAi","api_key":"abc"},"chatgpt":{"active":0}}"#).unwrap();
    assert_eq!((s.user_name.as_str(), s.openai_key.as_str(), s.agent_access), ("Sam", "abc", true));
    let s = Settings::parse(r#"{"ai":{"kind":"Ollama","api_key":"abc"}}"#).unwrap();
    assert_eq!(s.openai_key, "");
}

#[test]
fn the_door_opens_to_the_token_only_and_drives_the_studio() {
    use serde_json::{json, Value};
    let mut s = studio("Sam");
    let dir = std::env::temp_dir().join(format!("awra-door-{}", new_id()));
    let server = crate::control::server::Server::start(s.req_tx.clone(), &dir).unwrap();
    let (base, token) = (format!("http://127.0.0.1:{}", server.port), server.token.clone());
    let status = |r: Result<ureq::Response, ureq::Error>| match r {
        Ok(r) => r.status(),
        Err(ureq::Error::Status(n, _)) => n,
        Err(e) => panic!("{e}"),
    };
    let ping = format!("{base}/v1/ping");
    assert_eq!(status(ureq::get(&ping).call()), 401);
    assert_eq!(status(ureq::get(&ping).set("Authorization", "Bearer nope").call()), 401);
    let auth = format!("Bearer {token}");
    assert_eq!(status(ureq::get(&ping).set("Authorization", &auth).call()), 200);
    // a web page, or a name pointing here
    assert_eq!(status(ureq::get(&ping).set("Authorization", &auth).set("Origin", "https://example.com").call()), 403);
    assert_eq!(status(ureq::get(&ping).set("Authorization", &auth).set("Host", "evil.example").call()), 403);

    let worker = std::thread::spawn(move || {
        let post = |path: &str, v: Value, sid: Option<&str>| {
            let mut r = ureq::post(&format!("{base}{path}")).set("Authorization", &auth);
            if let Some(x) = sid {
                r = r.set("Mcp-Session-Id", x);
            }
            r.send_json(v).unwrap()
        };
        let r: Value = post("/v1/call", json!({"tool": "app_action", "args": {"action": "new_track", "name": "Choeurs", "kind": "adlib"}, "client": "Test"}), None).into_json().unwrap();
        assert_eq!(r["error"], false, "{r}");

        // the same through MCP, under the name the client gave
        let r = post("/mcp", json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "robot"}}}), None);
        let sid = r.header("Mcp-Session-Id").unwrap().to_string();
        let r: Value = r.into_json().unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(post("/mcp", json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), Some(&sid)).status(), 202);
        let r: Value = post("/mcp", json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}), Some(&sid)).into_json().unwrap();
        assert!(r["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "ui" && t["inputSchema"].is_object()));
        let r: Value = post("/mcp", json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "get_project", "arguments": {}}}), Some(&sid)).into_json().unwrap();
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("Choeurs"));
        let r: Value = post("/mcp", json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "set_track", "arguments": {"track": "personne"}}}), Some(&sid)).into_json().unwrap();
        assert_eq!(r["result"]["isError"], true);
    });
    pump_until(&mut [&mut s], |_| worker.is_finished());
    worker.join().unwrap();
    s.tick();
    assert!(s.doc.project.tracks.iter().any(|t| t.name == "Choeurs"));
    assert!(s.activity.iter().any(|a| a.client == "Test" && a.tool == "app_action"), "{:?}", s.activity);
    assert!(s.activity.iter().any(|a| a.client == "robot" && a.error.is_some()));
    // closed: nobody answers, and the address says so
    drop(server);
    assert_eq!(crate::control::Door::load(&dir).unwrap().pid, 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_command_line_reads_like_a_sentence() {
    use serde_json::json;
    let p = |w: &[&str]| crate::control::cli::parse(&w.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    assert_eq!(p(&["play"]).unwrap(), ("app_action".into(), json!({"action": "play"})));
    assert_eq!(p(&["seek", "time=1:30"]).unwrap().1, json!({"action": "seek", "time": "1:30"}));
    assert_eq!(p(&["build_vocal_chain", "track=Voix 1", "style=autotune"]).unwrap(), ("build_vocal_chain".into(), json!({"track": "Voix 1", "style": "autotune"})));
    assert_eq!(p(&["set_track", "track=808", "volume_db=-3.5", "mute=true"]).unwrap().1, json!({"track": "808", "volume_db": -3.5, "mute": true}));
    assert_eq!(p(&["click", "text=Exporter"]).unwrap(), ("ui".into(), json!({"command": "click", "text": "Exporter"})));
    assert_eq!(p(&["suno", "status"]).unwrap().1, json!({"command": "status"}));
    assert_eq!(p(&["state"]).unwrap().0, "get_app_state");
    assert_eq!(p(&["ui", r#"{"command":"read","panel":"mixer"}"#]).unwrap().1, json!({"command": "read", "panel": "mixer"}));
    assert!(p(&["mastr"]).is_err());
    assert!(p(&["play", "{bad"]).is_err());
}
