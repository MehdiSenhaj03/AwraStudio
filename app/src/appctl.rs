//! The whole application, for the agent: its state as JSON and every
//! action a user could take by hand (on the UI thread).

mod pitch;
use std::path::PathBuf;

use serde_json::{json, Value};
use studio_ai::tools::resolve_track;
use studio_core::model::*;
use studio_core::ops::{Op, ProjectField, Target};

use crate::studio::{Studio, UiAction};
use crate::ui::appearance::{Appearance, ACCENTS};

const MODES: [&str; 3] = ["direct", "low_latency", "full"];

fn sv(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(|x| match x {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}
fn fv(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| parse_time(s))))
}
fn bv(v: &Value, k: &str) -> Option<bool> {
    v.get(k).and_then(|x| x.as_bool().or_else(|| x.as_str().map(|s| matches!(s, "true" | "on" | "oui" | "1"))))
}

/// "1:30", "90", "1m30" → seconds.
pub fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim().replace(['m', 'h'], ":").replace('s', "");
    let mut t = 0.0;
    for part in s.split(':').filter(|p| !p.is_empty()) {
        t = t * 60.0 + part.trim().replace(',', ".").parse::<f64>().ok()?;
    }
    Some(t)
}

fn track_id(s: &Studio, v: &Value) -> Result<Id, String> {
    let q = sv(v, "track").ok_or("track : la piste (nom ou id) est attendue")?;
    match resolve_track(&s.doc.project, &q) {
        Some(Target::Track(id)) => Ok(id),
        _ => Err(format!("piste « {q} » introuvable")),
    }
}

fn mode_name(m: u8) -> &'static str {
    MODES[m.min(2) as usize]
}

fn exclusive_name(x: u8) -> &'static str {
    ["off", "mic", "both"][x.min(2) as usize]
}

/// Everything about the application besides the project.
pub fn state(s: &Studio) -> Value {
    let p = &s.doc.project;
    let e = &s.engine;
    let name_of = |id: Id| p.track(id).map(|t| t.name.clone());
    let set = &s.settings;
    let hist = &s.doc.history;
    json!({
        "creation": {
            "autotune":pitch::summary(s),
            "instrument_id":s.create.sounds[0],"rack_id":s.create.sounds[1],
            "target_s":s.span(),"voice":s.voice().map(|t|t.name.as_str()),
            "guide_take":s.create.guide,"reference_s":s.create.ref_view.or(s.reference().and_then(|r|r.range)),
            "takes":p.takes.iter().map(|(_,c)|json!({"id":c.id,"name":c.name,"start":c.start,"end":c.end()})).collect::<Vec<_>>(),
            "preview":s.create.preview.as_ref().map(|p|&p.tx.label),
            "working":s.working(),
            "status":s.create.status,
            "page":format!("{:?}",s.create.page).to_lowercase(),
            "suno":s.suno_state(),
        },
        "transport": {
            "playing": e.is_playing(),
            "position_s": (e.position() * 100.0).round() / 100.0,
            "recording": s.recording.map(|t| json!({"track": name_of(t), "since_s": s.rec_start})),
            "loop": p.loop_region,
            "metronome": set.metronome,
            "count_in": set.count_in,
            "bpm": p.bpm,
            "duration_s": (p.duration() * 10.0).round() / 10.0,
        },
        "audio": {
            "input": e.input_name,
            "input_open": e.has_input(),
            "input_level": (e.input_level() * 1000.0).round() / 1000.0,
            "output": e.output_name,
            "output_open": e.has_device(),
            "device_rate": e.device_rate(),
            "project_rate": p.sample_rate,
            "chosen": {"input": set.audio_input, "output": set.audio_output, "no_input": set.no_input},
            "buffer_frames": set.buffer_frames,
            "monitor_mode": mode_name(set.monitor_mode),
            "monitor_gain_db": set.monitor_gain_db,
            "monitor_armed": set.monitor_armed,
            "exclusive": exclusive_name(set.exclusive),
            "exclusive_now": {"input": e.exclusive_in, "output": e.exclusive_out},
            "monitor_latency_ms": e.monitor_latency_ms(set.monitor_mode).map(|x| x.round()),
            "monitored_track": s.monitor_target().and_then(name_of),
            "recording_latency_compensation_ms": set.latency_ms,
            "problem": e.last_error,
        },
        "selection": { "workspace":s.work_context(),
            "track": s.selected.and_then(|id| p.track(id).map(|t| json!({"id": id.to_string(), "name": t.name}))),
            "clip": s.selected_clip.map(|(t, c)| json!({"track": t.to_string(), "clip": c.to_string()})),
            "master_chain_shown": s.show_master_chain,
        },
        "project_file": {
            "name": p.name,
            "folder": s.doc.dir.as_ref().filter(|_| !s.doc.is_temporary()).map(|d| d.display().to_string()),
            "saved_once": !s.doc.is_temporary(),
            "unsaved_changes": s.doc.dirty,
        },
        "settings": {
            "user_name": set.user_name,
            "openai_key_set": !set.openai_key.trim().is_empty(),
            "agent_access": set.agent_access,
            "try_upnp": set.try_upnp,
            "sync_transport": set.sync_transport,
        },
        "appearance": set.appearance,
        "interface": s.ui_info,
        "view": {"zoom_px_per_s": s.zoom, "scroll_s": s.scroll_x},
        "session": s.session.as_ref().map(|x| json!({
            "role": format!("{:?}", x.role).to_lowercase(),
            "invite_code": x.invite,
            "port": x.port,
            "upnp": x.upnp,
            "participants": s.peers.iter().map(|p| json!({"name": p.name, "status": p.status})).collect::<Vec<_>>(),
            "chat": s.chat.iter().rev().take(15).rev().map(|(w, t)| json!({"from": w, "text": t})).collect::<Vec<_>>(),
        })),
        "history": {
            "undo": hist.undo.iter().rev().take(12).map(|t| json!({"id": t.forward.id.to_string(), "label": t.forward.label, "by": format!("{:?}", t.forward.actor)})).collect::<Vec<_>>(),
            "redo": hist.redo.iter().rev().take(6).map(|t| t.forward.label.clone()).collect::<Vec<_>>(),
        },
        "export": {"busy": s.export_busy, "last": s.last_export.as_ref().map(|(p, l, tp)| json!({"path": p.display().to_string(), "lufs": l, "true_peak": tp}))},
        "imports_in_progress": s.pending_imports.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "messages": s.messages,
        "plugins_known": set.plugins.len(),
        "recent_projects": set.recent,
        "default_folder": crate::settings::music_dir().display().to_string(),
        "platform": {"os": std::env::consts::OS, "app_version": env!("CARGO_PKG_VERSION")},
    })
}

fn ok(say: impl Into<String>) -> Result<Value, String> {
    Ok(json!({"ok": true, "say": say.into()}))
}

fn wav_format(v: &Value) -> studio_dsp::io::WavFormat {
    match sv(v, "format").unwrap_or_default().to_lowercase().as_str() {
        f if f.contains("16") => studio_dsp::io::WavFormat::Pcm16,
        f if f.contains("32") || f.contains("float") => studio_dsp::io::WavFormat::Float32,
        _ => studio_dsp::io::WavFormat::Pcm24,
    }
}

fn file_name(s: &Studio) -> String {
    crate::ui::header::sanitize(&s.doc.project.name)
}

/// Does one action (see studio_ai::tools::APP_ACTIONS).
pub fn action(s: &mut Studio, v: &Value) -> Result<Value, String> {
    let a = sv(v, "action").ok_or("action manquante")?;
    if a == "pitch_editor" {
        return pitch::run(s,v).map_err(|e|e.to_string());
    }
    match a.as_str() {
        "compose_audio" | "import_generated_audio" => {
            s.agent_audio(&a, v).map_err(|e| e.to_string())?;
            ok("Rendu lancé : appelle wait, puis audition keep pour le garder.")
        }
        "audition" => audition(s, v),
        "suno" => suno(s, v),
        // transport
        "play" => {
            if !s.engine.is_playing() {
                s.play_pause();
            }
            ok("Lecture.")
        }
        "pause" => {
            s.pause_here();
            ok("Pause.")
        }
        "stop" => {
            s.stop();
            ok("Arrêt, retour au point de départ de la lecture.")
        }
        "seek" => {
            let t = fv(v, "time").ok_or("time (s) attendu")?;
            s.seek(t);
            ok(format!("Tête de lecture à {}.", crate::ui::fmt_time(t)))
        }
        "set_loop" => {
            let (a, b) = (fv(v, "start").ok_or("start attendu")?, fv(v, "end").ok_or("end attendu")?);
            if b <= a {
                return Err("la fin doit suivre le début".into());
            }
            s.commit_ops("Boucle", vec![Op::SetProject { field: ProjectField::LoopRegion(Some((a, b))) }]);
            ok(format!("Boucle de {} à {}.", crate::ui::fmt_time(a), crate::ui::fmt_time(b)))
        }
        "clear_loop" => {
            s.commit_ops("Boucle retirée", vec![Op::SetProject { field: ProjectField::LoopRegion(None) }]);
            ok("Boucle retirée.")
        }
        "metronome" => {
            let on = bv(v, "on").unwrap_or(!s.settings.metronome);
            s.settings.metronome = on;
            s.engine.send(studio_engine::Cmd::Metronome(on));
            s.ui_revision += 1;
            ok(if on { "Métronome activé." } else { "Métronome coupé." })
        }
        "record" => {
            let on = bv(v, "on").unwrap_or(s.recording.is_none());
            if v.get("track").is_some() {
                s.selected = Some(track_id(s, v)?);
            }
            if on != s.recording.is_some() {
                s.toggle_record();
            }
            if on && s.recording.is_none() {
                return Err(s.toasts.last().cloned().unwrap_or_else(|| "enregistrement impossible".into()));
            }
            ok(if on { "Enregistrement lancé." } else { "Prise terminée." })
        }
        // selection and view
        "select_track" => {
            let id = track_id(s, v)?;
            s.selected = Some(id);
            s.show_master_chain = false;
            s.ui_revision += 1;
            ok("Piste sélectionnée.")
        }
        "select_tracks" => {
            let ids = v["tracks"].as_array().ok_or("tracks : liste de pistes")?.iter().map(|q| track_id(s, &json!({"track": q}))).collect::<Result<Vec<_>, _>>()?;
            s.selected = ids.first().copied();
            s.work.extra = ids.iter().skip(1).copied().collect();
            s.show_master_chain = false;
            s.ui_revision += 1;
            ok(format!("{} piste(s) sélectionnée(s).", ids.len()))
        }
        "select_range" => {
            let r = fv(v, "start").zip(fv(v, "end"));
            if let Some((a, b)) = r {
                if a < 0. || b <= a {
                    return Err("la fin doit suivre le début".into());
                }
            }
            s.set_loop(r);
            ok(if r.is_some() { "Passage de travail choisi." } else { "Plus de passage : tout le morceau." })
        }
        "page" => {
            use crate::create::Page;
            let page = match sv(v, "page").unwrap_or_default().as_str() {
                "sing" => Page::Sing,
                "music" => Page::Music,
                "voice" => Page::Voice,
                "example" => Page::Example,
                "arrange" => Page::Arrange,
                "finish" => Page::Finish,
                other => return Err(format!("page « {other} » : sing, music, voice, example, arrange ou finish")),
            };
            s.change_page(page);
            if let Some(tab) = v["tab"].as_u64() {
                match page {
                    Page::Voice => s.create.voice_tab = tab.min(5) as usize,
                    Page::Music => s.create.music_tab = tab.min(3) as usize,
                    _ => {}
                }
                s.ui_revision += 1;
            }
            if s.ui_info["panels_shown"].as_array().is_some_and(|p| !p.iter().any(|x| x == "create")) {
                s.layout_requests.push(studio_ai::LayoutCommand::Show { panel: "create".into() });
            }
            ok("Page affichée.")
        }
        "select_clip" => {
            let t = track_id(s, v)?;
            let c = sv(v, "clip").and_then(|c| c.parse::<u64>().ok()).ok_or("clip (id) attendu")?;
            s.selected = Some(t);
            s.selected_clip = Some((t, c));
            s.ui_revision += 1;
            ok("Clip sélectionné.")
        }
        "show_master_chain" => {
            s.show_master_chain = bv(v, "on").unwrap_or(true);
            s.ui_revision += 1;
            ok("Effets du master affichés.")
        }
        "zoom" => {
            let secs = fv(v, "seconds").ok_or("seconds (durée visible) attendu")?.max(1.0);
            let w = s.ui_info.get("timeline_width").and_then(Value::as_f64).unwrap_or(900.0);
            s.zoom = (w / secs).clamp(2.0, 800.0);
            s.ui_revision += 1;
            ok(format!("{secs:.0} s visibles."))
        }
        "scroll_to" => {
            s.scroll_x = fv(v, "time").ok_or("time attendu")?.max(0.0);
            s.ui_revision += 1;
            ok("Vue déplacée.")
        }
        "editing" => {
            s.ui_actions.push(UiAction::Editing(bv(v, "on").unwrap_or(true)));
            ok("Mode personnalisation changé.")
        }
        "open_settings" => {
            s.ui_actions.push(UiAction::OpenSettings(v.get("tab").and_then(Value::as_u64).unwrap_or(0) as u32));
            ok("Réglages ouverts.")
        }
        "window" => {
            s.ui_actions.push(UiAction::Window(sv(v, "state").unwrap_or_else(|| "maximize".into())));
            ok("Fenêtre modifiée.")
        }
        // quick edits
        "new_track" => {
            let kind = match sv(v, "kind").unwrap_or_default().to_lowercase().as_str() {
                "adlib" | "adlibs" => TrackKind::Adlib,
                "instrumental" | "instru" | "beat" => TrackKind::Instrumental,
                "audio" => TrackKind::Audio,
                _ => TrackKind::Vocal,
            };
            let id = s.new_track(kind);
            if let Some(n) = sv(v, "name") {
                s.commit_ops("Renommer", vec![Op::SetTrack { id, field: studio_core::ops::TrackField::Name(n) }]);
            }
            s.flash = Some((id, awra::now_ms()));
            Ok(json!({"ok": true, "track": id.to_string(), "say": "Piste créée."}))
        }
        "split_clip" => {
            let t = track_id(s, v)?;
            let at = fv(v, "at").or_else(|| fv(v, "time")).ok_or("at (s) attendu")?;
            let clip = match sv(v, "clip").and_then(|c| c.parse::<u64>().ok()) {
                Some(c) => c,
                None => s.doc.project.track(t).and_then(|tr| tr.clips.iter().find(|c| c.start < at && c.end() > at)).map(|c| c.id).ok_or("aucun clip à cet endroit")?,
            };
            crate::ui::timeline::split_at(s, t, clip, at);
            ok(format!("Clip coupé à {}.", crate::ui::fmt_time(at)))
        }
        "duplicate_clip" | "normalize_clip" | "mute_clip" | "set_fades" | "trim_clip" | "move_clip" | "copy_clip" | "cut_clip" | "set_clip_gain" => {
            let t = track_id(s, v)?;
            let clip = match sv(v, "clip").and_then(|c| c.parse::<u64>().ok()) {
                Some(c) => c,
                // the clip under a time, else the track's first
                None => {
                    let at = fv(v, "at").or_else(|| fv(v, "time")).unwrap_or(-1.0);
                    let tr = s.doc.project.track(t).ok_or("piste introuvable")?;
                    tr.clips.iter().find(|c| c.start <= at && c.end() >= at).or(tr.clips.first()).map(|c| c.id).ok_or("cette piste n'a aucun clip")?
                }
            };
            match a.as_str() {
                "duplicate_clip" => {
                    let id = crate::edit::duplicate(s, t, clip).ok_or("clip introuvable")?;
                    Ok(json!({"ok": true, "clip": id.to_string(), "say": "Clip dupliqué juste après."}))
                }
                "normalize_clip" => {
                    let g = crate::edit::normalize(s, t, clip).ok_or("normalisation impossible")?;
                    ok(format!("Clip normalisé ({g:+.1} dB)."))
                }
                "mute_clip" => {
                    crate::edit::toggle_mute(s, t, clip);
                    ok("Clip muet / réactivé.")
                }
                "set_fades" => {
                    crate::edit::set_fades(s, t, clip, fv(v, "fade_in").unwrap_or(0.0), fv(v, "fade_out").unwrap_or(0.0));
                    ok("Fondus réglés.")
                }
                "trim_clip" => {
                    let c = s.doc.project.track(t).and_then(|x| x.clip(clip)).cloned().ok_or("clip introuvable")?;
                    let start = fv(v, "start").unwrap_or(c.start).max(c.start - c.offset).max(0.0);
                    let end = fv(v, "end").unwrap_or(c.end()).min(c.start - c.offset + crate::edit::asset_len(s, &c));
                    if end - start < crate::edit::MIN_CLIP {
                        return Err("le clip serait vide".into());
                    }
                    crate::edit::trim(s, t, clip, start, end - start);
                    ok("Clip rogné.")
                }
                "move_clip" => {
                    if let Some(to) = sv(v, "to_track") {
                        let to = match resolve_track(&s.doc.project, &to) {
                            Some(Target::Track(id)) => id,
                            _ => return Err(format!("piste « {to} » introuvable")),
                        };
                        crate::edit::move_to_track(s, t, clip, to);
                        if let Some(st) = fv(v, "start") {
                            crate::edit::move_clip(s, to, clip, st.max(0.0));
                        }
                    } else {
                        crate::edit::move_clip(s, t, clip, fv(v, "start").ok_or("start attendu")?.max(0.0));
                    }
                    ok("Clip déplacé.")
                }
                "cut_clip" => {
                    crate::edit::cut(s, t, clip);
                    ok("Clip coupé (paste pour le coller).")
                }
                "set_clip_gain" => {
                    crate::edit::set_gain(s, t, clip, fv(v, "db").ok_or("db attendu")?);
                    ok("Volume du clip réglé.")
                }
                _ => {
                    crate::edit::copy(s, t, clip);
                    ok("Clip copié (paste pour le coller).")
                }
            }
        }
        "paste" => {
            let track = if v.get("track").is_some() { Some(track_id(s, v)?) } else { None };
            if crate::edit::paste(s, track, fv(v, "at").or_else(|| fv(v, "time"))) {
                ok("Collé.")
            } else {
                Err("rien à coller".into())
            }
        }
        "duplicate_track" => {
            let t = track_id(s, v)?;
            let id = crate::edit::duplicate_track(s, t).ok_or("piste introuvable")?;
            Ok(json!({"ok": true, "track": id.to_string(), "say": "Piste dupliquée."}))
        }
        "move_track" => {
            let t = track_id(s, v)?;
            crate::edit::move_track(s, t, v.get("delta").and_then(Value::as_i64).unwrap_or(1) as i32);
            ok("Piste déplacée.")
        }
        "remove_track" => {
            let id = track_id(s, v)?;
            s.commit_ops("Supprimer la piste", vec![Op::RemoveTrack { id }]);
            ok("Piste supprimée (annulable).")
        }
        "count_in" => {
            s.settings.count_in = bv(v, "on").unwrap_or(!s.settings.count_in);
            s.settings.save();
            s.ui_revision += 1;
            ok(if s.settings.count_in { "Une mesure sera comptée avant la prise." } else { "Prise immédiate." })
        }
        // creation
        "arrange" => {
            match sv(v, "what").unwrap_or_default().as_str() {
                "repeat" => s.arrange(false),
                "remove" => s.arrange(true),
                "move" => {
                    let to = fv(v, "to").ok_or("to (s) attendu")?;
                    s.move_section(to)
                }
                _ => return Err("what : repeat, remove ou move".into()),
            }
            .map_err(|e| e.to_string())?;
            ok(s.create.status.clone())
        }
        "find_sections" => done(s, |s| s.find_sections()),
        "tap_tempo" => {
            s.tap_tempo();
            ok(format!("Tempo : {:.0} BPM.", s.doc.project.bpm))
        }
        "melody" => {
            let notes = v["notes"].as_array().ok_or("notes : [MIDI ou null, …]")?;
            s.create.melody = notes.iter().map(|n| n.as_u64().filter(|n| *n < 128).map(|n| n as u8)).collect();
            s.create.note_edit = None;
            s.create.melody_source = None;
            s.create.melody_start = fv(v, "start");
            done(s, |s| s.melody())
        }
        "drum_steps" => {
            let steps = v["steps"].as_array().filter(|x| x.len() == 16).ok_or("steps : 16 booléens")?;
            s.create.steps = steps.iter().enumerate().fold(0, |bits, (i, on)| if on == true || on == 1 { bits | 1 << i } else { bits });
            s.ui_revision += 1;
            ok("Grosse caisse réglée : audition mode instrumental pour l'entendre.")
        }
        "star_take" => {
            s.star_take();
            ok(s.create.status.clone())
        }
        "phone_check" => done(s, |s| s.phone()),
        "match_level" => done(s, |s| s.match_level()),
        "save_version" => done(s, |s| s.version()),
        "play_export" => {
            let path = sv(v, "path").map(PathBuf::from).or_else(|| s.last_export.as_ref().map(|x| x.0.clone())).ok_or("aucun export à écouter")?;
            done(s, |s| s.play_export(path))
        }
        "import_midi" => {
            let path = PathBuf::from(sv(v, "path").ok_or("path attendu")?);
            done(s, |s| s.midi(path))
        }
        "reference_range" => {
            let (a, z) = (fv(v, "start").ok_or("start attendu")?, fv(v, "end").ok_or("end attendu")?);
            done(s, |s| s.set_example(a, z))
        }
        "listen_gpt" => {
            let prompt = sv(v, "prompt").unwrap_or_default();
            match sv(v, "what").unwrap_or_else(|| "mix".into()).as_str() {
                "mix" => done(s, |s| s.ask_mix_audio(prompt)),
                "words" => done(s, |s| s.words()),
                "describe" => done(s, |s| {
                    if !prompt.is_empty() {
                        s.create.brief = prompt;
                    }
                    s.describe_instrumental()
                }),
                what @ ("voice" | "compare") => done(s, |s| {
                    s.create.action = prompt;
                    s.ask_audio(what == "compare")
                }),
                _ => Err("what : mix, voice, compare, words ou describe".into()),
            }
        }
        "add_marker" => {
            let t = fv(v, "time").unwrap_or_else(|| s.engine.position());
            crate::edit::add_marker(s, t, sv(v, "name"));
            ok(format!("Repère ajouté à {}.", crate::ui::fmt_time(t)))
        }
        "zoom_to_fit" => {
            crate::edit::zoom_to_fit(s);
            ok("Tout le morceau est visible.")
        }
        "delete_clip" => {
            let t = track_id(s, v)?;
            let c = sv(v, "clip").and_then(|c| c.parse::<u64>().ok()).ok_or("clip (id) attendu")?;
            s.commit_ops("Supprimer le clip", vec![Op::RemoveClip { track: t, clip: c }]);
            ok("Clip supprimé.")
        }
        // audio
        "set_audio" => {
            let mut reopen = false;
            if let Some(i) = sv(v, "input") {
                match i.to_lowercase().as_str() {
                    "none" | "aucun" | "off" => s.settings.no_input = true,
                    "system" | "default" | "défaut" | "systeme" | "système" => {
                        s.settings.no_input = false;
                        s.settings.audio_input = None;
                    }
                    _ => {
                        s.settings.no_input = false;
                        s.settings.audio_input = Some(match_device(&i, &studio_engine::list_devices().inputs)?);
                    }
                }
                reopen = true;
            }
            if let Some(o) = sv(v, "output") {
                s.settings.audio_output = match o.to_lowercase().as_str() {
                    "system" | "default" | "défaut" | "systeme" | "système" => None,
                    _ => Some(match_device(&o, &studio_engine::list_devices().outputs)?),
                };
                reopen = true;
            }
            if let Some(b) = v.get("buffer_frames").and_then(Value::as_u64) {
                s.settings.buffer_frames = b as u32;
                reopen = true;
            }
            if let Some(db) = fv(v, "monitor_gain_db") {s.set_monitor_gain(db);}
            if let Some(m) = sv(v, "monitor_mode") {
                let m = match m.as_str() {
                    "direct" | "0" => 0,
                    "full" | "2" => 2,
                    _ => 1,
                };
                s.settings.monitor_mode = m;
                s.engine.send(studio_engine::Cmd::MonitorMode(m));
            }
            if let Some(b) = bv(v, "monitor_armed") {
                s.settings.monitor_armed = b;
            }
            if let Some(x) = sv(v, "exclusive") {
                s.settings.exclusive = match x.to_lowercase().as_str() {
                    "off" | "none" | "non" | "aucun" | "0" | "false" => 0,
                    "both" | "all" | "mic+output" | "micro et casque" | "2" => 2,
                    "mic" | "micro" | "input" | "1" | "true" => 1,
                    other => return Err(format!("exclusive : off, mic ou both (pas « {other} »)")),
                };
                // the devices follow at once when the microphone is in use
                reopen |= s.engine.exclusive_asked != s.settings.device_choice(s.mic_in_use()).exclusive;
            }
            if let Some(l) = fv(v, "latency_ms") {
                s.remember_latency(l);
            }
            s.settings.save();
            let msg = if reopen { s.reopen_audio() } else { "Réglage audio appliqué.".into() };
            s.ui_revision += 1;
            Ok(json!({"ok": true, "say": msg, "latency_ms": s.engine.monitor_latency_ms(s.settings.monitor_mode).map(|x| x.round())}))
        }
        // settings
        "set_settings" => {
            let st = &mut s.settings;
            if let Some(n) = sv(v, "user_name") {
                st.user_name = n;
            }
            if let Some(b) = bv(v, "count_in") {
                st.count_in = b;
            }
            if let Some(b) = bv(v, "try_upnp") {
                st.try_upnp = b;
            }
            if let Some(b) = bv(v, "sync_transport") {
                st.sync_transport = b;
            }
            st.save();
            s.ui_revision += 1;
            ok("Réglages enregistrés.")
        }
        "set_appearance" => {
            let mut ap: Appearance = match sv(v, "preset").as_deref() {
                Some("opaque") => Appearance::opaque(),
                Some("clear") => Appearance::clear_glass(),
                Some("glass") => Appearance::default(),
                _ => s.settings.appearance.clone(),
            };
            if let Some(t) = sv(v, "theme") {
                ap.theme = match t.to_lowercase().as_str() {
                    "light" | "clair" => 1,
                    "dark" | "sombre" => 2,
                    _ => 0,
                };
            }
            if let Some(acc) = sv(v, "accent") {
                ap.accent = if acc.starts_with('#') {
                    Some(acc)
                } else {
                    ACCENTS.iter().find(|x| x.0.to_lowercase() == acc.to_lowercase()).map(|x| x.1.to_string()).filter(|x| !x.is_empty())
                };
            }
            if let Some(b) = bv(v, "blur") {
                ap.blur = b;
            }
            for part in ["window", "header", "panels", "cards", "menus", "lanes"] {
                if let Some(x) = v.get(part) {
                    ap.set(part, x.as_f64().map(|f| if f > 1.0 { f / 100.0 } else { f }));
                }
            }
            s.settings.appearance = ap;
            s.settings.save();
            s.ui_actions.push(UiAction::ApplyAppearance);
            ok("Apparence appliquée.")
        }
        // files
        "save" => {
            let dir = match sv(v, "dir") {
                Some(d) => Some(PathBuf::from(d)),
                None if s.doc.is_temporary() => Some(crate::settings::music_dir().join(format!("{}.awra", file_name(s)))),
                None => None,
            };
            let d = s.save(dir)?;
            Ok(json!({"ok": true, "folder": d.display().to_string(), "say": format!("Projet enregistré dans {}.", d.display())}))
        }
        "export" => {
            if !s.can_render() {
                return Err(s.toasts.last().cloned().unwrap_or_else(|| "export impossible".into()));
            }
            let mp3 = sv(v, "format").is_some_and(|f| f.eq_ignore_ascii_case("mp3"));
            let mut path = sv(v, "path").map(PathBuf::from).unwrap_or_else(|| crate::settings::music_dir().join(format!("{}.wav", file_name(s))));
            if mp3 || path.extension().is_none() {
                path.set_extension(if mp3 { "mp3" } else { "wav" });
            }
            if let Some(d) = path.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            s.export(path.clone(), wav_format(v));
            Ok(json!({"ok": true, "path": path.display().to_string(), "say": format!("Export lancé vers {} (il se termine en arrière-plan).", path.display())}))
        }
        "export_stems" => {
            let dir = sv(v, "dir").map(PathBuf::from).unwrap_or_else(|| crate::settings::music_dir().join(format!("{} - pistes", file_name(s))));
            let _ = std::fs::create_dir_all(&dir);
            s.export_stems(dir.clone());
            ok(format!("Export des pistes séparées vers {}.", dir.display()))
        }
        "import_audio" => {
            let paths: Vec<PathBuf> = match v.get("paths").or_else(|| v.get("path")) {
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(PathBuf::from).collect(),
                Some(Value::String(p)) => vec![PathBuf::from(p)],
                _ => return Err("paths : les fichiers à importer".into()),
            };
            if let Some(p) = paths.iter().find(|p| !p.exists()) {
                return Err(format!("{} n'existe pas", p.display()));
            }
            let track = if v.get("track").is_some() { Some(track_id(s, v)?) } else { None };
            s.import_files(&paths, track, fv(v, "at").or_else(|| fv(v, "time")).unwrap_or(0.0));
            ok(format!("{} fichier(s) en cours d'import.", paths.len()))
        }
        "add_reference" => {
            let p = PathBuf::from(sv(v, "path").ok_or("path attendu")?);
            s.add_reference(&p);
            ok("Référence ajoutée.")
        }
        "new_project" => {
            crate::ui::new_project_studio(s);
            ok("Nouveau projet.")
        }
        "open_project" => {
            let p = PathBuf::from(sv(v, "path").ok_or("path attendu (dossier .awra)")?);
            let doc = studio_core::Document::open(&p).map_err(|e| e.to_string())?;
            s.set_document(doc);
            s.settings.add_recent(&p.to_string_lossy());
            ok(format!("Projet « {} » ouvert.", s.doc.project.name))
        }
        "load_demo" => {
            s.ui_actions.push(UiAction::Demo);
            ok("Projet de démonstration chargé.")
        }
        // history
        "undo" => {
            if let Some(id) = sv(v, "id").and_then(|x| x.parse().ok()) {
                return if s.undo_transaction(id) { ok("Annulé.") } else { Err("transaction introuvable ou déjà annulée".into()) };
            }
            if !s.doc.history.can_undo() {
                return Err("rien à annuler".into());
            }
            s.undo();
            ok("Annulé.")
        }
        "redo" => {
            if !s.doc.history.can_redo() {
                return Err("rien à rétablir".into());
            }
            s.redo();
            ok("Rétabli.")
        }
        // session
        "host_session" => {
            s.host_session();
            let code = s.session.as_ref().and_then(|x| x.invite.clone());
            Ok(json!({"ok": code.is_some(), "invite_code": code, "say": "Session ouverte."}))
        }
        "join_session" => {
            s.join_session(&sv(v, "code").ok_or("code attendu")?);
            ok("Connexion en cours.")
        }
        "leave_session" => {
            s.leave_session();
            ok("Session quittée.")
        }
        "send_chat" => {
            if s.session.is_none() {
                return Err("aucune session ouverte".into());
            }
            s.send_chat(&sv(v, "text").ok_or("text attendu")?);
            ok("Message envoyé.")
        }
        "scan_plugins" => {
            s.scan_plugins();
            ok("Recherche des plugins lancée.")
        }
        "toast" => {
            s.toasts.push(sv(v, "text").unwrap_or_default());
            ok("Message affiché.")
        }
        "agent_access" => {
            // answered first: closing the door also closes this connection
            s.ui_actions.push(UiAction::AgentAccess(bv(v, "on").ok_or("on attendu")?));
            ok("Accès des agents modifié.")
        }
        "quit" => {
            s.ui_actions.push(UiAction::Window("close".into()));
            ok("Fermeture demandée : le projet est enregistré avant.")
        }
        other => Err(format!("action inconnue : {other}")),
    }
}

/// A creation step, answered with what the studio says about it.
fn done(s: &mut Studio, f: impl FnOnce(&mut Studio) -> anyhow::Result<()>) -> Result<Value, String> {
    f(s).map_err(|e| e.to_string())?;
    s.ui_revision += 1;
    let working = s.create.job.as_ref().map(|j| j.label.clone());
    Ok(json!({"ok": true, "say": s.create.status, "working": working, "next": working.as_ref().map(|_| "wait")}))
}

/// A trial on the tracks and passage named (or selected), heard before it
/// is kept.
fn audition(s: &mut Studio, v: &Value) -> Result<Value, String> {
    use crate::create::Page;
    let mode = sv(v, "mode").ok_or("mode manquant")?;
    match mode.as_str() {
        "keep" => {
            let p = s.create.preview.as_mut().ok_or("aucun essai à garder")?;
            p.tx.actor = Actor::Ai;
            let (id, label) = (p.tx.id.to_string(), p.tx.label.clone());
            s.keep().map_err(|e| e.to_string())?;
            return Ok(json!({"ok": true, "committed": id, "label": label, "say": "Essai gardé (annulable)."}));
        }
        "discard" => {
            s.discard_preview();
            return ok("Essai retiré.");
        }
        "original" | "after" => {
            if s.create.preview.is_none() {
                return Err("aucun essai en cours".into());
            }
            s.audition(mode == "after");
            return ok("Écoute lancée.");
        }
        "solo" => return done(s, |s| s.solo_trial()),
        _ => {}
    }
    let mut sc = s.work_scope();
    if let Some(list) = v["tracks"].as_array().filter(|l| !l.is_empty()) {
        sc.ids = list.iter().map(|q| track_id(s, &json!({"track": q}))).collect::<Result<Vec<_>, _>>()?;
    } else if v.get("track").is_some() {
        sc.ids = vec![track_id(s, v)?];
    }
    if let (Some(a), Some(b)) = (fv(v, "start"), fv(v, "end")) {
        if a < 0. || b <= a {
            return Err("la fin doit suivre le début".into());
        }
        sc.range = Some((a, b));
    }
    if let Some(i) = fv(v, "intensity").filter(|v| v.is_finite()) {
        s.create.intensity = i.clamp(0.01, 1.)
    }
    if s.create.job.is_some() {
        return Err("Un traitement est déjà en cours : appelle wait.".into());
    }
    let saved = (s.selected, s.create.focus, s.work.scope.replace(sc.clone()));
    s.selected = sc.ids.first().copied().or(s.selected);
    s.create.focus = Some(sc.range.unwrap_or((0., s.doc.project.duration())));
    if matches!(mode.as_str(), "align" | "follow") && sc.ids.len() > 1 && s.work_voices().len() > 1 {
        (s.selected, s.create.focus, s.work.scope) = saved;
        return Err("Recale une voix à la fois (track).".into());
    }
    s.change_page(Page::Voice);
    let result = match mode.as_str() {
        "align" => s.timing(false),
        "follow" => s.timing(true),
        "take" => {
            s.change_page(Page::Sing);
            match sv(v, "id").and_then(|x| x.parse().ok()) {
                Some(id) => s.use_take(id, true),
                None => Err(anyhow::anyhow!("id de la prise manquant")),
            }
        }
        "instrument" => match sv(v, "instrument") {
            Some(i) => s.perform(&i, None, v["params"].clone()),
            None => Err(anyhow::anyhow!("instrument manquant")),
        },
        "rack" => s.try_rack(&sv(v, "id").unwrap_or_default(), &v["chain"]),
        "trumpet" | "piano" | "bass" => s.play_notes(&mode),
        "instrumental" => {
            s.change_page(Page::Music);
            s.create.brief = sv(v, "description").unwrap_or_default();
            s.generate(false)
        }
        "match" => {
            s.change_page(Page::Example);
            s.layer_fx("match")
        }
        _ => s.layer_fx(&mode),
    };
    (s.selected, s.create.focus, s.work.scope) = saved;
    // a job checks, when it ends, that the selection is still the one it
    // was started from
    let selection = (s.selected, s.span());
    if let Some(j) = &mut s.create.job {
        j.selection = selection;
    }
    result.map_err(|e| e.to_string())?;
    let working = s.create.job.as_ref().map(|j| j.label.clone());
    Ok(json!({"ok": true, "working": working, "trial": s.create.preview.as_ref().map(|p| &p.tx.label),
        "say": if working.is_some() { "Calcul lancé : wait, puis keep ou discard." } else { "Essai prêt : keep ou discard." }}))
}

fn suno(s: &mut Studio, v: &Value) -> Result<Value, String> {
    use crate::services::SunoTask;
    let show = |s: &mut Studio| {
        s.change_page(crate::create::Page::Music);
        s.create.music_tab = 2;
    };
    match sv(v, "command").unwrap_or_default().as_str() {
        "status" => Ok(s.suno_state()),
        "library" => {
            show(s);
            let cursor = sv(v, "cursor");
            done(s, |s| s.suno(SunoTask::Library(cursor)))
        }
        "prepare" => {
            let mut scope = s.work_scope();
            if let Some(r) = fv(v, "start").zip(fv(v, "end")).filter(|(a, b)| b > a) {
                scope.range = Some(r);
            }
            let guide = sv(v, "guide").unwrap_or_else(|| "none".into());
            show(s);
            s.plan_suno(sv(v, "description").unwrap_or_default(), &guide, scope).map_err(|e| e.to_string())?;
            Ok(json!({"ok": true, "working": s.working(), "state": s.suno_state(), "say": "Proposition prête : confirm l'envoie et dépense des crédits Suno."}))
        }
        "confirm" => {
            show(s);
            done(s, |s| s.send_suno(None))
        }
        "cancel" => {
            s.cancel_suno();
            ok("Proposition abandonnée.")
        }
        "listen" => {
            let id = sv(v, "id").ok_or("id attendu")?;
            let mix = bv(v, "mix").unwrap_or(true);
            done(s, |s| s.listen_suno(&id, mix))
        }
        "import" => {
            let id = sv(v, "id").ok_or("id attendu")?;
            let spend = bv(v, "spend_credit").unwrap_or(false);
            show(s);
            done(s, |s| s.send_suno(Some(SunoTask::Download(id, spend))))
        }
        "variation" => {
            s.create.suno_source = match sv(v, "id") {
                None => None,
                Some(id) => {
                    let name = s.create.results.iter().find(|(k, _)| *k == id).map_or_else(|| id.clone(), |x| x.1.clone());
                    Some((id, name))
                }
            };
            show(s);
            ok(if s.create.suno_source.is_some() { "La prochaine création partira de ce titre." } else { "La prochaine création partira de zéro." })
        }
        other => Err(format!("commande Suno inconnue : {other}")),
    }
}

/// A device by (part of) its name.
fn match_device(q: &str, list: &[String]) -> Result<String, String> {
    let l = q.to_lowercase();
    list.iter()
        .find(|d| d.to_lowercase() == l)
        .or_else(|| list.iter().find(|d| d.to_lowercase().contains(&l)))
        .cloned()
        .ok_or_else(|| format!("« {q} » introuvable ; disponibles : {}", if list.is_empty() { "aucun".into() } else { list.join(", ") }))
}

/// Actions done on the agent's thread (no studio state needed).
pub fn worker_action(v: &Value) -> Option<Result<Value, String>> {
    match sv(v, "action")?.as_str() {
        "search_vst3"|"install_vst3"|"sound_library"|"save_sound"=>Some(crate::bank::tool(v).map_err(|e|format!("{e:#}"))),
        "list_audio_devices" => {
            let d = studio_engine::list_devices();
            Some(Ok(json!({"inputs": d.inputs, "outputs": d.outputs, "system_input": d.default_input, "system_output": d.default_output})))
        }
        "list_files" => Some(list_files(v)),
        _ => None,
    }
}

fn list_files(v: &Value) -> Result<Value, String> {
    let dir = sv(v, "dir").map(PathBuf::from).or_else(dirs::home_dir).ok_or("dossier inconnu")?;
    let dir = if dir.starts_with("~") { dirs::home_dir().unwrap_or_default().join(dir.strip_prefix("~").unwrap_or(&dir)) } else { dir };
    let audio_only = bv(v, "audio_only").unwrap_or(false);
    let mut entries = Vec::new();
    for e in std::fs::read_dir(&dir).map_err(|e| format!("{} : {e}", dir.display()))?.flatten().take(400) {
        let p = e.path();
        let is_dir = p.is_dir();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let project = is_dir && p.join("project.json").exists();
        if audio_only && !is_dir && !studio_dsp::io::is_audio_file(&p) {
            continue;
        }
        entries.push(json!({"name": name, "path": p.display().to_string(), "dir": is_dir && !project, "awra_project": project,
                            "size_kb": if is_dir { None } else { e.metadata().ok().map(|m| m.len() / 1024) }}));
    }
    Ok(json!({"dir": dir.display().to_string(), "entries": entries}))
}
