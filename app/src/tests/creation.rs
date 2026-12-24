use super::*;

#[test]
fn pitch_curve_is_reversible_and_reopens() {
    let mut s = studio("Sam");
    s.doc.project.loop_region = Some((2., 4.));
    let before = s.doc.project.clone();
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    let ed = s.create.pitch.as_mut().unwrap();
    assert!(ed.lane.voiced_only);
    assert_eq!(ed.lane.targets.len(),2*ed.regions.len());
    for (r,keys) in ed.regions.iter().zip(ed.lane.targets.chunks_exact(2)) {
        let k=&keys[0];
        assert_eq!((keys[1].time,keys[1].value,keys[1].shape),(r.end,r.note as f64,PitchShape::Hold));
        assert_eq!((k.time,k.value,k.shape),(r.start,r.note as f64,PitchShape::Linear));
        assert_eq!(ed.lane.target((r.start+r.end)/2.,r.start),Some(r.note as f64));
        assert_eq!(ed.lane.gap_target(r.end),None);
    }
    let i = ed
        .regions
        .iter()
        .position(|r| r.end - r.start > 0.1)
        .unwrap();
    ed.selected = i;
    ed.split().unwrap();
    ed.regions[i].amount = 0.;
    ed.set_block_note(i+1,67);
    ed.regions[i + 1].amount = 0.93;
    let id = ed.id;
    ed.insert(2., 0.2);
    ed.insert(4., 1.);
    ed.lane.keys[0].shape = studio_core::model::PitchShape::Bezier(0.2, 1.);
    ed.lane.set_section(2.5, 3.5, 0.5);
    ed.range = Some((2.5, 3.5));
    ed.solo = true;
    ed.bypass = true;
    assert!(ed.target_mode);
    ed.add_target(2.6,64.);
    ed.add_target(3.2,66.);
    let lane = ed.lane.clone();
    assert!((lane.intensity(3.) - 0.3).abs() < 0.0001);
    s.try_pitch().unwrap();
    assert_eq!(s.create.preview.as_ref().unwrap().span, (2.5, 3.5));
    let isolated = s.isolated_project().unwrap();
    assert_eq!(isolated.tracks.len(), 1);
    assert!(!isolated.tracks[0].effects[0].enabled);
    let ed = s.create.pitch.as_mut().unwrap();
    ed.solo = false;
    ed.bypass = false;
    s.update_pitch().unwrap();
    assert!(s.isolated_project().is_none());
    assert_eq!(s.doc.project, before);
    s.commit_ops("Volume",vec![Op::SetTrack{id,field:TrackField::VolumeDb(-4.)}]);
    assert_eq!(s.pitch_editor().unwrap().lane,lane);
    s.create.page = crate::create::Page::Voice;
    s.create.voice_tab = 4;
    let project = s.doc.project.clone();
    let ed = s.create.pitch.as_mut().unwrap();
    let original = ed.regions.clone();
    ed.checkpoint();
    ed.add_target(3.4, 69.);
    ed.checkpoint();
    ed.lane.strength = 0.41;
    ed.checkpoint();
    ed.regions[0].note = 82;
    ed.checkpoint(); // selecting a point without moving it
    assert!(s.pitch_history_active());
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().regions, original);
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane.targets.len(), lane.targets.len()+1);
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane, lane);
    assert!(s.pitch_history_active());
    assert!(!s.pitch_editor().unwrap().can_step(false));
    s.create.pitch.as_mut().unwrap().checkpoint();
    s.step_pitch(true).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane.targets.len(), lane.targets.len()+1);
    let ed = s.create.pitch.as_mut().unwrap();
    ed.checkpoint();
    ed.lane.speed_ms = 76.;
    assert!(!ed.can_step(true));
    s.step_pitch(false).unwrap();
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane, lane);
    assert_eq!(s.doc.project, project);
    assert_eq!(s.create.preview.as_ref().unwrap().project.track(id).unwrap().volume_db,-4.);
    s.undo();
    s.create.focus=Some((2.1,3.8));
    assert_eq!(s.pitch_editor().unwrap().lane,lane);
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    s.create.focus=None;
    s.open_pitch().unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane,lane);
    s.try_pitch().unwrap();
    s.keep().unwrap();
    let fx = &s.doc.project.track(id).unwrap().effects[0];
    let saved: studio_core::model::EffectSlot =
        serde_json::from_slice(&serde_json::to_vec(fx).unwrap()).unwrap();
    assert_eq!(saved.pitch_lanes[0], lane);
    assert_eq!(s.pitch_editor().unwrap().lane,lane);
    s.create.pitch=None; // Force a real re-analysis from the saved chain.
    assert!(saved
        .pitch_curve
        .iter()
        .all(|r| r.start >= 2. && r.end <= 4.));
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.pitch_editor().unwrap().lane, lane);
    assert!(s
        .pitch_editor()
        .unwrap()
        .regions
        .iter()
        .any(|r| r.note == 67 && r.amount == 0.93));
    s.undo();
    assert_eq!(s.doc.project, before);
}

#[test]
fn assistant_bank_respects_loop_and_keeps_originals() {
    use serde_json::json;
    let mut s = studio("Sam");
    s.doc.project.loop_region = Some((2., 4.));
    s.dialogue.scope = Some(s.live_scope());
    let before = s.doc.project.clone();
    let rack = json!({"action":"audition","mode":"rack","chain":[{"autotune":{"speed":0.95}},{"reverb":{"mix":0.23}}]});
    crate::appctl::action(&mut s, &rack).unwrap();
    let p = s.create.preview.as_ref().unwrap();
    assert_eq!(p.span, (2., 4.));
    assert!(p.project.tracks.iter().any(|t| t
        .effects
        .iter()
        .any(|fx| fx.params.get("speed") == Some(&0.95))));
    assert_eq!(s.doc.project, before);
    s.set_rack_level(0, "speed", 0.32).unwrap();
    assert_eq!(s.rack_trial().unwrap().chain[0]["autotune"]["speed"], 0.32);
    s.keep().unwrap();
    assert!(s
        .doc
        .project
        .tracks
        .iter()
        .flat_map(|t| &t.effects)
        .any(|fx| fx.params.get("speed") == Some(&0.32)));
    s.undo();
    assert_eq!(s.doc.project, before);
    let score = json!({"action":"compose_audio","beats":8,"parts":[{"instrument":"gs:0:65","name":"Sax alto","params":{"transpose":-1},"notes":[[0,1.5,65,0.8],[1.5,0.5,68,0.6]]}]});
    crate::appctl::action(&mut s, &score).unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.doc.project, before);
    s.keep().unwrap();
    let t = s.doc.project.tracks.last().unwrap();
    assert_eq!(t.name, "Sax alto");
    assert!(t.end() <= 4.001);
}

#[test]
fn comparing_suno_versions_preserves_trial_and_selection() {
    let mut s = studio("Sam");
    s.doc.project.loop_region = Some((2., 4.));
    let before = s.doc.project.clone();
    s.voice_fx("double").unwrap();
    let tx = s.create.preview.as_ref().unwrap().tx.id;
    let t = s.dialogue.current_mut();
    t.library = true;
    t.range = Some((2., 4.));
    t.results = vec![("a".into(), "Sunny".into()), ("b".into(), "Soul".into())];
    for id in ["a", "b"] {
        let id = id.to_string();
        s.begin("Écoute", move || {
            Ok(crate::create::Output::SunoListen(
                id,
                false,
                crate::demo::beat(2),
            ))
        })
        .unwrap();
        s.create.job.as_mut().unwrap().chat = Some("Écoute Suno");
        pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    }
    assert_eq!(s.create.listening, Some(("b".into(), false)));
    s.listen_suno("a", true).unwrap();
    assert!(s.create.job.is_none());
    assert_eq!(s.create.listening, Some(("a".into(), true)));
    assert!(s.ai_report.contains("Sunny") && s.ai_report.contains("2.0 s"));
    s.stop_sample();
    assert!(s.create.listening.is_none());
    assert_eq!(s.create.preview.as_ref().unwrap().tx.id, tx);
    assert_eq!(s.dialogue.current().results.len(), 2);
    s.dialogue.scope = Some(s.live_scope());
    crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"audition","mode":"solo"}),
    )
    .unwrap();
    assert_eq!(s.isolated_project().unwrap().tracks.len(), 1);
    crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"audition","mode":"after"}),
    )
    .unwrap();
    assert!(s.isolated_project().is_none());
    assert_eq!(s.doc.project, before);
}

#[test]
fn score_and_stems_land_in_the_loop_and_undo_together() {
    let mut s = studio("Sam");
    s.doc.project.loop_region = Some((2., 4.));
    let before = s.doc.project.clone();
    let score = serde_json::json!({"action":"compose_audio","beats":8,"parts":[
 {"instrument":"trumpet","name":"Cuivres","notes":[[0,1.5,65,0.8],[1.5,0.5,68,0.6]]},
 {"instrument":"kick","name":"Pulse","repeat_beats":1,"notes":[[0,0.5,36,0.75]]}]});
    crate::appctl::action(&mut s, &score).unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.doc.project, before);
    s.keep().unwrap();
    assert_eq!(s.doc.project.tracks.len(), before.tracks.len() + 2);
    for t in s.doc.project.tracks.iter().skip(before.tracks.len()) {
        assert_eq!(t.clips[0].start, 2.);
        assert!((t.end() - 4.).abs() < 0.001);
        assert!(s.assets.store[&t.clips[0].asset].channels[0]
            .iter()
            .any(|x| x.abs() > 0.01));
    }
    s.undo();
    assert_eq!(s.doc.project, before);
    let file = std::env::temp_dir().join(format!("studio-{}.wav", new_id()));
    studio_dsp::io::write_wav(
        &file,
        &crate::demo::beat(2),
        studio_dsp::io::WavFormat::Pcm16,
    )
    .unwrap();
    crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"import_generated_audio","paths":[file]}),
    )
    .unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    std::fs::remove_file(file).unwrap();
    s.keep().unwrap();
    let clip = &s.doc.project.tracks.last().unwrap().clips[0];
    assert_eq!(clip.start, 2.);
    assert_eq!(clip.end(), 4.);
    s.undo();
    assert_eq!(s.doc.project, before);
}

#[cfg(windows)]
#[test]
fn connected_chat_routes_every_message_and_reuses_the_original_performance() {
    let mut s = studio("Sam");
    s.settings.ai.kind = studio_ai::ProviderKind::CodexCli;
    s.create.focus = Some((2.8, 5.));
    let path = std::env::temp_dir().join(format!("studio conductor {}.cmd", new_id()));
    s.settings.ai.command = format!("\"{}\" exec -", path.display());
    let respond = |tool: &str, args: serde_json::Value| {
        let reply = serde_json::json!({"say":"Mon choix musical","calls":[{"tool":tool,"args":args}],"done":true});
        std::fs::write(&path, format!("@echo off\r\nmore >nul\r\necho {reply}\r\n")).unwrap();
    };
    respond("audition", serde_json::json!({"mode":"trumpet"}));
    s.ask_ai("Rajoute une piste de trompette qui reprend les notes que je chante");
    assert!(s.ai_busy.is_some());
    pump_until(&mut [&mut s], |s| {
        s[0].ai_busy.is_none() && s[0].create.job.is_none()
    });
    let original = s.dialogue.current().melody.clone().unwrap();
    assert_eq!(original.instrument, "Trompette");
    assert_eq!(original.sources[0], s.doc.project.tracks[1].name);
    assert!(midly::Smf::parse(&original.midi).is_ok());
    respond("audition", serde_json::json!({"mode":"discard"}));
    s.ask_ai("non c'est nul");
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert!(s.create.preview.is_none());
    s.selected = Some(s.doc.project.tracks[2].id);
    let brief =
        "Solo trumpet, warm and intimate, follow MIDI timing and rests, no backing or vocals";
    respond(
        "suno_generate",
        serde_json::json!({"description":brief,"guide":"previous"}),
    );
    s.ask_ai("non c'est nul, essaye avec suno");
    assert!(s.ai_busy.is_some());
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert_eq!(s.dialogue.current().prompt.as_deref(), Some(brief));
    assert_eq!(
        s.dialogue.current().attachment.as_ref().unwrap().midi,
        original.midi
    );
    assert_eq!(s.ai_entries.last().unwrap().text, "Mon choix musical");
    assert!(s.create.job.is_none());
    respond(
        "suno_generate",
        serde_json::json!({"description":"Solo trumpet in the pocket","guide":"selection"}),
    );
    s.selected = Some(s.doc.project.tracks[1].id);
    s.ask_ai("Prends les notes de cette sélection avec Suno");
    pump_until(&mut [&mut s], |s| {
        s[0].ai_busy.is_none() && s[0].create.job.is_none()
    });
    assert_eq!(
        s.dialogue.current().attachment.as_ref().unwrap().midi,
        original.midi
    );
    std::fs::remove_file(path).unwrap();
}

#[cfg(windows)]
#[test]
fn chatgpt_can_propose_suno_in_the_chat_and_obeys_the_opt_out() {
    let mut s = studio("Sam");
    let path = std::env::temp_dir().join(format!("studio chat {}.cmd", new_id()));
    std::fs::write(&path,"@echo off\r\nmore >nul\r\necho {\"say\":\"OK\",\"calls\":[{\"tool\":\"audition\",\"args\":{\"mode\":\"suno\",\"description\":\"funk brass\"}}],\"done\":false}\r\n").unwrap();
    s.settings.ai.kind = studio_ai::ProviderKind::CodexCli;
    s.settings.ai.command = format!("\"{}\" exec -", path.display());
    s.create.focus = Some((2., 5.));
    s.ask_ai("Surprends-moi avec des cuivres");
    s.create.focus = Some((6., 9.));
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert_eq!(
        s.dialogue.current().prompt.as_deref(),
        Some("funk brass"),
        "{}",
        s.ai_report
    );
    assert_eq!(s.dialogue.current().range, Some((2., 5.)));
    assert!(s.create.job.is_none());
    s.ask_ai("Essaie encore sans Suno");
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    std::fs::remove_file(path).unwrap();
    assert!(s.dialogue.current().prompt.is_none());
    assert!(s.create.job.is_none());
    assert!(s.ai_report.contains("Échec"));
}

#[test]
fn chat_suno_download_is_additive_and_trimmed_to_original_scope() {
    let mut s = studio("Sam");
    let before = s.doc.project.clone();
    s.dialogue.current_mut().range = Some((3., 4.));
    s.begin("Import", || {
        Ok(crate::create::Output::Audio(
            vec![("Suno".into(), crate::demo::beat(2))],
            None,
        ))
    })
    .unwrap();
    s.create.job.as_mut().unwrap().chat = Some("Suno");
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    s.keep().unwrap();
    let t = s.doc.project.tracks.last().unwrap();
    assert_eq!(t.clips[0].start, 3.);
    assert_eq!(t.end(), 4.);
    assert_eq!(
        &s.doc.project.tracks[..before.tracks.len()],
        before.tracks.as_slice()
    );
}

#[test]
fn chat_replays_the_selected_voices_as_separate_tracks() {
    let mut s = studio("Sam");
    let mut copy = s.doc.project.tracks[1].clone();
    s.selected = Some(copy.id);
    copy.id = new_id();
    for c in &mut copy.clips {
        c.id = new_id();
    }
    let other = copy.id;
    s.doc.project.tracks.push(copy);
    s.toggle_chat_track(other);
    s.doc.project.loop_region = Some((2.8, 5.));
    let before = s.doc.project.clone();
    assert_eq!(s.chat_context()["tracks"].as_array().unwrap().len(), 2);
    s.ask_ai("Rajoute une piste avec des trompettes avec les notes que j’ai chantées");
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.doc.project, before);
    assert!(s.create.preview.is_some(), "{}", s.create.status);
    s.keep().unwrap();
    assert_eq!(s.doc.project.tracks.len(), before.tracks.len() + 2);
    for t in s.doc.project.tracks.iter().skip(before.tracks.len()) {
        assert!(t.name.starts_with("Trompette"));
        assert_eq!(t.clips[0].start, 2.8);
        assert!((t.end() - 5.).abs() < 0.001);
    }
    assert_eq!(
        &s.doc.project.tracks[..before.tracks.len()],
        before.tracks.as_slice()
    );
    s.undo();
    assert_eq!(s.doc.project, before);
    s.chat_fx("double").unwrap();
    s.keep().unwrap();
    assert_eq!(s.doc.project.tracks.len(), before.tracks.len() + 2);
}

#[test]
fn chat_routes_and_isolates_threads_without_spending() {
    let mut s = studio("Sam");
    s.doc.project.loop_region = Some((1., 4.));
    s.ask_ai("As-tu accès à Suno ?");
    assert!(s.dialogue.current().library);
    assert!(s.dialogue.current().prompt.is_none());
    assert!(s.ai_entries.last().unwrap().text.contains("connecteur"));
    let messages = s.ai_history.len();
    s.switch_thread(1, "mon brouillon".into(), false);
    assert!(s.ai_history.is_empty());
    s.ask_ai("Crée un beat jazz avec Suno");
    assert!(s.dialogue.current().prompt.is_none());
    assert!(s.ai_entries.last().unwrap().text.contains("mode local"));
    assert!(s.create.job.is_none());
    s.switch_thread(0, String::new(), false);
    assert_eq!(s.dialogue.current().draft, "mon brouillon");
    assert_eq!(s.ai_history.len(), messages);
    let path = std::env::temp_dir().join(format!("chat-{}.json", new_id()));
    s.write_threads(&path).unwrap();
    let mut restored = studio("Sam");
    restored.read_threads(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(restored.ai_history, s.ai_history);
    assert_eq!(restored.dialogue.current().draft, "mon brouillon");
    restored.switch_thread(1, String::new(), false);
    assert!(restored.ai_history[0].text.contains("jazz"));
    assert!(restored.dialogue.current().prompt.is_none());
    assert!(s.dialogue.current().prompt.is_none());
    s.dialogue.route = 1;
    assert!(crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"audition","mode":"suno","description":"beat"})
    )
    .is_err());
    assert!(crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"audition","mode":"double","start":0,"end":5})
    )
    .is_err());
    s.dialogue.whole = true;
    assert!(s.chat_scope().range.is_none());
    assert_eq!(s.doc.project.loop_region, Some((1., 4.)));
}

#[test]
fn move_section_keeps_the_take_and_lyrics_on_the_same_beat() {
    let mut s = studio("Sam");
    let mut c = s.doc.project.tracks[1].clips[0].clone();
    c.start = 2.3;
    c.length = 1.4;
    c.id = new_id();
    s.doc.project.takes.push((s.doc.project.tracks[1].id, c));
    let before = s.doc.project.clone();
    s.create.focus = Some((2., 5.));
    s.move_section(10.).unwrap();
    s.keep().unwrap();
    assert!((s.doc.project.duration() - before.duration()).abs() < 1e-6);
    assert!((s.doc.project.takes[0].1.start - 7.3).abs() < 1e-6);
    assert!(
        (s.doc.project.lyrics[0].start.unwrap() - before.lyrics[0].start.unwrap() - 5.).abs()
            < 1e-6
    );
    s.undo();
    assert_eq!(s.doc.project.takes, before.takes);
    assert_eq!(s.doc.project.lyrics, before.lyrics);
    s.move_section(0.).unwrap();
    s.keep().unwrap();
    assert!((s.doc.project.takes[0].1.start - 0.3).abs() < 1e-6);
}

#[test]
fn headphone_balance_is_private_and_a_failed_write_can_be_retried() {
    let mut s = studio("Sam");
    let before = s.doc.project.clone();
    let track = before.tracks[1].id;
    s.rec_start = 3.;
    s.set_monitor_gain(12.);
    assert_eq!(s.settings.monitor_gain_db, 12.);
    let heard = s.headphone_mix(track);
    assert_eq!(heard.tracks[0].volume_db, before.tracks[0].volume_db);
    assert_eq!(heard.tracks[1].end(), 3.);
    assert_eq!(before, s.doc.project);
    let dir = s.doc.dir.clone();
    // A regular file cannot hold an assets directory.
    s.doc.dir = Some(std::env::current_exe().unwrap());
    s.create.unsaved_take = Some(studio_engine::Take {
        track,
        start: 2.5,
        buffer: crate::demo::beat(1),
    });
    s.retry_take();
    assert!(s.create.unsaved_take.is_some());
    assert_eq!(before, s.doc.project);
    s.doc.dir = dir;
    s.retry_take();
    assert!(s.create.unsaved_take.is_none());
    let c = &s.doc.project.takes[0].1;
    assert_eq!((c.start, c.offset), (3., 0.5));
}

#[test]
fn audio_advice_uses_relative_word_times_and_keeps_the_result_editable() {
    let mut s = studio("Sam");
    s.create.focus = Some((2., 6.));
    s.begin("GPT", || {
        Ok(crate::create::Output::Listen(
            "Essai".into(),
            "natural".into(),
            Some(0.5),
            Some((0.8, 1.9)),
        ))
    })
    .unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.span(), (2.8, 3.9));
    s.keep().unwrap();
    let voice = s.voice().unwrap();
    assert_eq!(voice.clips[0].start, 2.8);
    s.voice_fx("double").unwrap();
    s.discard_preview();
    s.begin("GPT", || {
        Ok(crate::create::Output::Listen(
            "Essai".into(),
            "delay".into(),
            None,
            Some((4., 7.)),
        ))
    })
    .unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert!(s.create.preview.is_none());
}

#[test]
fn draft_moves_during_audition_without_losing_or_publishing_the_trial() {
    let mut s = studio("Sam");
    let root = std::env::temp_dir().join(format!("awra-draft-{}", new_id()));
    s.set_loop(Some((0., 2.)));
    s.add_note(Some(60)).unwrap();
    s.melody().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    let id = s.create.staged.keys().next().unwrap().clone();
    let file = s.create.preview.as_ref().unwrap().project.assets[&id]
        .file
        .clone();
    assert!(!s.doc.assets_dir().unwrap().join(&file).exists());
    s.save_draft_in(root.clone());
    let path = s.doc.dir.clone().unwrap();
    assert!(path.starts_with(&root));
    let draft = studio_core::Document::open(&path).unwrap();
    assert!(!draft.project.assets.contains_key(&id));
    s.keep().unwrap();
    s.save_draft_in(root);
    let saved = studio_core::Document::open(&path).unwrap();
    let asset = saved.asset_path(&id).unwrap();
    assert!(studio_dsp::io::decode_file(&asset).unwrap().duration() > 0.);
    assert_eq!(saved.project, s.doc.project);
}

#[test]
fn guided_auditions_stay_private_and_undo_one_change() {
    let mut s = studio("Sam");
    let before = s.doc.project.clone();
    s.create.focus = Some((3., 4.));
    s.voice_fx("double").unwrap();
    assert_eq!(s.doc.project, before);
    let p = &s.create.preview.as_ref().unwrap().project;
    assert_eq!(p.tracks.len(), before.tracks.len() + 1);
    let extra = &p.tracks[2];
    assert_eq!(extra.clips[0].start, 3.);
    assert_eq!(extra.clips[0].length, 1.);
    assert_eq!(extra.effects[0].kind, EffectKind::Doubler);
    s.audition(false);
    assert!(!s.can_render());
    s.audition(true);
    s.keep().unwrap();
    assert!(s.can_render());
    s.undo();
    assert_eq!(s.doc.project, before);
    s.voice_fx("natural").unwrap();
    s.commit_ops(
        "nouveau volume",
        vec![Op::SetTrack {
            id: before.tracks[1].id,
            field: TrackField::VolumeDb(-3.),
        }],
    );
    assert!(s.create.preview.is_none());
    assert!(s.keep().is_err());
}

#[test]
fn loop_takes_comp_persist_and_reopen() {
    let mut s = studio("Sam");
    let track = s.doc.project.tracks[1].id;
    let c = s.doc.project.tracks[1].clips[0].clone();
    let info = s.doc.project.assets[&c.asset].clone();
    s.set_loop(Some((0., 2.)));
    s.create.stars.push(1);
    let ops = s.take_ops(track, Clip { length: 6.25, ..c }, info);
    s.commit_ops("prise", ops);
    assert_eq!(s.doc.project.takes.len(), 4);
    assert!(s.doc.project.takes[1].1.name.contains('★'));
    let id = s.doc.project.takes[2].1.id;
    s.create.focus = Some((0.45, 1.05));
    s.use_take(id, true).unwrap();
    s.keep().unwrap();
    let c = s
        .doc
        .project
        .track(track)
        .unwrap()
        .clips
        .iter()
        .find(|c| c.start == 0.45)
        .unwrap();
    assert!((c.offset - 4.45).abs() < 0.0001);
    s.doc.save().unwrap();
    let loaded = studio_core::Document::open(s.doc.dir.as_ref().unwrap()).unwrap();
    assert_eq!(loaded.project.takes.len(), 4);
    assert_eq!(loaded.project.track(track).unwrap().clips.len(), 4);
}

#[test]
fn arrange_and_import_a_reference_without_polluting_the_mix() {
    let mut s = studio("Sam");
    let before = s.doc.project.duration();
    let path = s
        .doc
        .asset_path(&s.doc.project.tracks[0].clips[0].asset)
        .unwrap();
    s.add_reference(&path);
    s.set_example(2., 2.5).unwrap();
    assert_eq!(s.sample().unwrap().frames(), 24000);
    s.play_example().unwrap();
    s.discard_preview();
    assert_eq!(s.doc.project.tracks.len(), 4);
    s.set_loop(Some((2., 5.)));
    s.arrange(false).unwrap();
    s.keep().unwrap();
    assert!((s.doc.project.duration() - before - 3.).abs() < 1e-5);
    assert_eq!(s.doc.project.lyrics.len(), 3);
    s.undo();
    assert_eq!(s.doc.project.lyrics.len(), 2);
    s.arrange(true).unwrap();
    s.keep().unwrap();
    assert!((s.doc.project.duration() - before + 3.).abs() < 1e-5);
}

#[test]
fn generated_backing_returns_as_editable_tracks() {
    let mut s = studio("Sam");
    s.create.brief = "Piano 96 BPM".into();
    s.generate(false).unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert!(s.create.preview.is_some(), "{}", s.create.status);
    s.keep().unwrap();
    assert_eq!(s.doc.project.bpm, 96.);
    assert_eq!(s.doc.project.tracks[2].name, "Batterie");
    assert!(s.doc.project.tracks[3].mute);
    s.undo();
    assert_eq!(s.doc.project.bpm, 92.);
    assert!(!s.doc.project.tracks[0].mute);
}

#[test]
fn mp3_roundtrip_when_ffmpeg_available() {
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return;
    }
    let path = std::env::temp_dir().join(format!("awra-{}.mp3", new_id()));
    let b = crate::demo::beat(1);
    crate::services::mp3(&path, &b).unwrap();
    let decoded = studio_dsp::io::decode_file(&path).unwrap();
    assert!((decoded.duration() - b.duration()).abs() < 0.15);
    std::fs::remove_file(path).ok();
}

#[test]
fn finishing_is_private_and_retains_the_effects_i_chose() {
    let mut s = studio("Sam");
    s.create.focus = Some((2.8, 4.6));
    s.voice_fx("delay").unwrap();
    s.keep().unwrap();
    let before = s.doc.project.clone();
    s.finish_mix("dynamique").unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.doc.project, before);
    let p = &s.create.preview.as_ref().expect("preview ready").project;
    assert!(!p.master.effects.is_empty());
    assert_eq!(p.tracks[2].effects, before.tracks[2].effects);
    s.keep().unwrap();
    assert!(!s.doc.project.master.effects.is_empty());
    s.undo();
    assert_eq!(s.doc.project, before);
}

#[test]
fn guided_controls_follow_the_current_selection_and_reject_stale_jobs() {
    use crate::create::Output;
    let mut s = studio("Sam");
    s.begin("Essai", || {
        Ok(Output::Listen(
            "Ancien conseil".into(),
            "double".into(),
            None,
            None,
        ))
    })
    .unwrap();
    s.selected = Some(s.doc.project.tracks[2].id);
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert!(s.create.preview.is_none());
    assert!(s.create.status.contains("changé"));
    s.create.words = vec![("dure".into(), 2.6, 3.), ("encore".into(), 3., 3.8)];
    s.select_word(0).unwrap();
    s.select_word(1).unwrap();
    assert_eq!(s.span(), (2.6, 3.8));
    s.ask_ai("Double ma voix");
    let p = &s.create.preview.as_ref().unwrap().project;
    assert_eq!(p.tracks[3].clips[0].start, 2.6);
    s.discard_preview();
    crate::appctl::action(
        &mut s,
        &serde_json::json!({"action":"audition","mode":"harmony","start":3.0,"end":4.0}),
    )
    .unwrap();
    assert_eq!(
        s.create.preview.as_ref().unwrap().project.tracks[3].effects[0].param("harmony"),
        3.
    );
}

#[test]
fn piano_and_midi_generate_real_audio() {
    let mut s = studio("Sam");
    for n in [Some(60), None, Some(64), Some(67)] {
        s.add_note(n).unwrap();
    }
    s.melody().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    s.keep().unwrap();
    assert_eq!(s.doc.project.tracks[0].name, "Mélodie");
    assert_eq!(
        s.doc.project.tracks[0].melody,
        vec![Some(60), None, Some(64), Some(67)]
    );
    s.create.note_edit = Some(2);
    s.add_note(Some(65)).unwrap();
    assert_eq!(s.create.melody, vec![Some(60), None, Some(65), Some(67)]);
    let id = &s.doc.project.tracks[0].clips[0].asset;
    assert!(s.assets.store[id].channels[0]
        .iter()
        .any(|v| v.abs() > 0.03));
    let midi = std::env::temp_dir().join(format!("awra-{}.mid", new_id()));
    let file=b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x60MTrk\x00\x00\x00\x0c\x00\x90\x3c\x64\x60\x80\x3c\x40\x00\xff\x2f\x00";
    std::fs::write(&midi, file).unwrap();
    s.midi(midi.clone()).unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    std::fs::remove_file(midi).ok();
    assert_eq!(
        s.create.preview.as_ref().unwrap().project.tracks[0].name,
        "Piano MIDI"
    );
    s.discard_preview();
    assert!(s.create.staged.is_empty());
}

#[test]
fn chatgpt_profiles_roundtrip_without_interrupting_a_turn() {
    use studio_ai::ProviderKind::CodexCli;
    let mut s = studio("Sam");
    let project = s.doc.project.clone();
    let mut profiles = crate::profiles::Profiles::default();
    assert!(profiles.home().is_none());
    assert!(profiles.rename("Perso"));
    s.select_profile(CodexCli, profiles.clone());
    s.settings.ai.command = "awra-nonexistent-xyz".into();
    s.ai_history.push(studio_ai::ChatMessage {
        role: "assistant".into(),
        text: "message initial".into(),
    });
    s.ask_ai("ma demande");
    let mut homes = std::collections::HashSet::new();
    for i in 1..=6 {
        profiles.add();
        assert!(!profiles.rename("perso"));
        assert!(profiles.rename(&format!("Pro {i}")));
        assert!(homes.insert(profiles.home().unwrap()));
        s.select_profile(CodexCli, profiles.clone());
        assert_eq!(s.ai_sender.as_deref(), Some("Perso"));
        assert_eq!(s.ai_history.len(), 2);
    }
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert!(s.ai_report.contains("Perso"));
    assert_eq!(s.ai_retry.as_deref(), Some("ma demande"));
    assert_eq!(s.ai_history[0].text, "message initial");
    let json = serde_json::to_string(&s.settings).unwrap();
    let restored: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.chatgpt, profiles);
    let old: Settings = serde_json::from_str("{}").unwrap();
    assert!(old.chatgpt.home().is_none());
    assert_eq!(s.doc.project, project);
}

#[cfg(windows)]
#[test]
fn switched_profile_receives_context_and_keeps_the_same_chat() {
    let mut s = studio("Sam");
    let mut p = crate::profiles::Profiles::default();
    let path = std::env::temp_dir().join(format!("profile switch {}.cmd", new_id()));
    let mut script = String::from(
        r#"@echo off
if "%1"=="login" (
 echo Logged in using ChatGPT
 exit /b 0
)
"#,
    );
    p.add();
    let first = p.home().unwrap();
    s.select_profile(studio_ai::ProviderKind::CodexCli, p.clone());
    p.add();
    let second = p.home().unwrap();
    script.push_str(&format!(
        r#"if "%CODEX_HOME%"=="{}" (
 more >nul
 echo {{"say":"continuityABC","calls":[],"done":true}}
 exit /b 0
)
if not "%CODEX_HOME%"=="{}" exit /b 2
findstr /c:"continuityABC" >nul
if errorlevel 1 exit /b 3
echo {{"say":"secondOK","calls":[],"done":true}}
"#,
        first.display(),
        second.display()
    ));
    std::fs::write(&path, script).unwrap();
    s.settings.ai.command = format!("\"{}\" exec -", path.display());
    s.ask_ai("premier message");
    s.select_profile(studio_ai::ProviderKind::CodexCli, p);
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert_eq!(s.ai_entries.last().unwrap().text, "continuityABC");
    s.ask_ai("continue");
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert_eq!(s.ai_entries.last().unwrap().text, "secondOK");
    assert_eq!(s.ai_history.len(), 4);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(first).unwrap();
    std::fs::remove_dir(second).unwrap();
}

#[test]
fn selected_chatgpt_handles_shortcuts_and_reports_a_failed_request_without_editing() {
    let mut s = studio("Sam");
    let original = s.doc.project.clone();
    s.settings.ai.kind = studio_ai::ProviderKind::CodexCli;
    s.settings.ai.command = "awra-missing-cli-test-xyz".into();
    let request = "Mets-moi un autotune bien calibré";
    s.ask_ai(request);
    assert!(s.ai_busy.is_some());
    pump_until(&mut [&mut s], |s| s[0].ai_busy.is_none());
    assert_eq!(s.ai_retry.as_deref(), Some(request));
    assert!(s.ai_report.contains("Échec") && s.ai_report.contains("ChatGPT"));
    assert!(s.ai_history.is_empty());
    assert_eq!(s.doc.project, original);
    assert!(s.create.preview.is_none());
}

#[test]
fn first_voice_can_be_set_up_before_recording_without_creating_empty_tracks() {
    let mut s = studio("Sam");
    s.doc.project.tracks.truncate(1);
    s.set_voice_level(8.).unwrap();
    s.set_voice_level(26.).unwrap();
    assert_eq!(s.doc.project.tracks.len(), 1);
    let voice = s.new_track(TrackKind::Vocal);
    assert_eq!(s.doc.project.track(voice).unwrap().volume_db, 24.);
    let other = s.new_track(TrackKind::Vocal);
    assert_eq!(s.doc.project.track(other).unwrap().volume_db, 0.);
}

#[test]
fn mix_gain_follows_the_recording_track_and_reaches_the_export() {
    let mut s = studio("Sam");
    let id = s.doc.project.tracks[1].id;
    let backing = s.doc.project.tracks[0].clone();
    s.selected = Some(s.doc.project.tracks[2].id);
    s.recording = Some(id);
    let render = |s: &Studio| {
        let mut p = s.doc.project.clone();
        p.tracks.retain(|t| t.id == id);
        p.master = Master::default();
        p.tracks[0].effects.clear();
        let b = studio_dsp::graph::render_range(&p, &s.assets.store, None, 2.8, 4.);
        b.lr().0.iter().fold(0f32, |peak, x| peak.max(x.abs()))
    };
    let original = render(&s);
    assert!(original > 0.);
    s.set_monitor_gain(12.);
    assert_eq!(render(&s), original);
    s.set_voice_level(18.).unwrap();
    s.recording = None;
    assert!((render(&s) / original - db_to_gain(18.) as f32).abs() < 0.001);
    assert_eq!(backing, s.doc.project.tracks[0]);
    assert_eq!(s.doc.project.tracks[2].volume_db, 0.);
    s.undo();
    assert_eq!(render(&s), original);
}

#[test]
fn effect_sliders_keep_each_other_and_mix_gain_when_auditioning() {
    let mut s = studio("Sam");
    s.create.focus = Some((2.8, 5.));
    let source = s.voice().unwrap().id;
    s.toggle_fx("natural").unwrap();
    s.toggle_fx("double").unwrap();
    s.set_fx_level("double", 0.31).unwrap();
    s.toggle_fx("delay").unwrap();
    s.toggle_fx("tune").unwrap();
    assert_eq!(
        s.trial_levels(),
        vec![
            ("tune".into(), 1.),
            ("double".into(), 0.31),
            ("delay".into(), 0.45)
        ]
    );
    s.set_fx_level("tune", 0.4).unwrap();
    s.set_fx_level("delay", 0.2).unwrap();
    s.set_voice_level(14.).unwrap();
    assert_eq!(s.doc.project.track(source).unwrap().volume_db, 14.);
    let p = s.create.preview.as_ref().unwrap();
    let layers = &p.voice.as_ref().unwrap().effects;
    let track = |i: usize| p.project.track(layers[i].layer.unwrap()).unwrap();
    assert_eq!(track(0).effects.last().unwrap().params["amount"], 0.4);
    assert_eq!(track(0).volume_db, 14.);
    assert_eq!(track(1).effects[0].params["width"], 0.31);
    assert!((track(2).volume_db - (14. + 20. * 0.16_f64.log10())).abs() < 0.001);
    let heard = p.project.clone();
    s.keep().unwrap();
    assert_eq!(s.doc.project, heard);
    s.undo();
    assert_eq!(s.doc.project.track(source).unwrap().volume_db, 14.);
    assert!(s.voice_trial().is_none());
}

#[test]
fn whole_track_sliders_are_reversible_and_never_change_existing_effects() {
    let mut s = studio("Sam");
    let initial = s.doc.project.clone();
    let id = s.voice().unwrap().id;
    s.toggle_fx("melody").unwrap();
    s.set_fx_level("melody", 0.25).unwrap();
    let p = s.create.preview.as_ref().unwrap();
    let chain = &p.project.track(id).unwrap().effects;
    assert_eq!(chain.last().unwrap().params["mix"], 0.06);
    let mut replay = initial.clone();
    p.tx.apply(&mut replay).unwrap();
    assert_eq!(p.project, replay);
    s.toggle_fx("space").unwrap();
    s.toggle_fx("melody").unwrap();
    assert_eq!(s.trial_levels(), vec![("space".into(), 0.45)]);
    s.toggle_fx("space").unwrap();
    assert!(s.create.preview.is_none());
    assert_eq!(initial, s.doc.project);
}

#[test]
fn multi_effect_recipe_and_equal_level_are_one_edit() {
    let mut s = studio("Sam");
    let original = s.doc.project.clone();
    s.create.focus = Some((2.8, 5.));
    s.ask_ai("Double ma voix avec de l’autotune et un écho discret");
    assert_eq!(s.create.recipe, "tune+double+delay");
    assert_eq!(s.create.intensity, 0.32);
    let trial = s.create.preview.as_ref().unwrap().project.clone();
    s.phone().unwrap();
    assert!(s.create.preview.as_ref().unwrap().phone);
    assert_eq!(trial, s.create.preview.as_ref().unwrap().project);
    s.phone().unwrap();
    assert!(!s.create.preview.as_ref().unwrap().phone);
    assert_eq!(trial.tracks.len(), original.tracks.len() + 3);
    s.match_level().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert!(
        s.create.preview.as_ref().unwrap().difference.is_some(),
        "{}",
        s.create.status
    );
    s.audition(false);
    assert_eq!(s.doc.project, original);
    s.keep().unwrap();
    assert_eq!(s.doc.project, trial);
    s.undo();
    assert_eq!(s.doc.project, original);
}

#[test]
fn timing_keeps_protected_audio_and_loop_punch_offsets() {
    let mut s = studio("Sam");
    let track = s.doc.project.tracks[1].id;
    let mut clip = s.doc.project.track(track).unwrap().clips[0].clone();
    let info = s.doc.project.assets[&clip.asset].clone();
    let sr = s.doc.project.sample_rate;
    let mut b = studio_dsp::AudioBuffer::new(sr, 1, 6 * sr as usize);
    for t in [0.31, 0.84, 1.34, 2.2, 2.72, 3.54, 4.2, 4.83, 5.36] {
        for i in 0..4000 {
            b.channels[0][(t * sr as f64) as usize + i] = (i as f32 * 0.055).sin() * 0.5;
        }
    }
    s.assets.insert(&clip.asset, b);
    clip.start = 0.;
    clip.offset = 0.;
    clip.length = 6.;
    s.doc.project.track_mut(track).unwrap().clips = vec![clip.clone()];
    s.selected = Some(track);
    s.create.focus = Some((2., 3.));
    s.lock_phrase(false).unwrap();
    s.create.focus = Some((0., 6.));
    s.timing(false).unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert!(s.create.preview.is_some(), "{}", s.create.status);
    s.keep().unwrap();
    let kept = s
        .doc
        .project
        .track(track)
        .unwrap()
        .clips
        .iter()
        .find(|c| c.start <= 2. && c.end() >= 3.)
        .unwrap();
    assert_eq!(kept.asset, clip.asset);
    assert!((kept.offset - kept.start).abs() < 0.0001);
    s.undo();
    s.set_loop(Some((0., 2.)));
    clip.offset = 0.15;
    clip.length = 4.;
    let ops = s.take_ops(track, clip, info);
    s.commit_ops("Deux tours", ops);
    assert!((s.doc.project.takes[1].1.offset - 2.15).abs() < 0.0001);
}

#[test]
fn ai_pitch_worker_edits_live_draft_and_commits_one_transaction() {
    use serde_json::{json,Value};
    let mut s=studio("Sam");
    let track=s.doc.project.tracks[1].id;
    let before=s.doc.project.clone();
    s.selected=Some(track);
    let mut scope=s.live_scope();
    scope.range=Some((2.,4.));
    s.dialogue.scope=Some(scope);
    let mut host=crate::aihost::ProxyHost::new(s.req_tx.clone(),vec![]);
    let worker=std::thread::spawn(move || {
        let mut call=|args:Value,ok:bool|{
            let out=studio_ai::tools::execute("pitch_editor",&args,&mut host);
            assert_eq!(out.error,!ok,"{} {}",args,out.output);
            if !ok{return Value::Null}
            if args["command"]=="apply"{assert_eq!(out.committed.len(),1);}
            serde_json::from_str::<Value>(&out.output).unwrap()
        };
        call(json!({"command":"open","start":1.,"end":3.}),false);
        let state=call(json!({"command":"open","track":track.to_string()}),true);
        let v=&state["current"]["version"];
        assert!(v.is_string());
        let data=call(json!({"command":"read","part":"sung"}),true);
        assert!(data["total"].as_u64().unwrap()>0);
        call(json!({"command":"edit","version":v,"edits":[{"op":"target","time":2.4,"value":65},{"op":"key","time":4.3,"value":0.5}]}),false);
        let data=call(json!({"command":"edit","version":v,"edits":[{"op":"target","time":2.4,"value":65},{"op":"target","time":3.2,"value":67,"shape":"Hold"},{"op":"settings","speed_ms":28},{"op":"key","time":3.,"value":0.6},{"op":"block","index":0,"amount":0.92}]}),true);
        let new=&data["current"]["version"];
        assert_ne!(new,v);
        call(json!({"command":"apply","version":v}),false);
        call(json!({"command":"view","version":new,"loop":{"start":2.1,"end":3.8}}),true);
        call(json!({"command":"seek","version":new,"time":2.75}),true);
        call(json!({"command":"undo","version":new}),true);
        call(json!({"command":"redo","version":v}),true);
        call(json!({"command":"preview","version":new}),true);
        call(json!({"command":"apply","version":new}),true);
    });
    pump_until(&mut [&mut s], |_|worker.is_finished());
    worker.join().unwrap();
    let ed=s.pitch_editor().unwrap();
    assert_eq!(ed.cursor,2.75);
    assert_eq!(ed.range,Some((2.1,3.8)));
    let saved=&s.doc.project.track(track).unwrap().effects[0].pitch_lanes[0];
    assert!(saved.targets.iter().any(|k|k.time==2.4 && k.value==65.));
    assert!(saved.targets.iter().any(|k|k.time==3.2 && k.value==67.));
    s.undo();
    assert_eq!(s.doc.project,before);
}

#[test]
fn default_note_points_are_local_reversible_and_persistent() {
    let mut s=studio("Sam");
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    let e=s.create.pitch.as_mut().unwrap();
    let original=e.lane.clone();
    assert!(original.targets.len()>2);
    e.checkpoint();
    e.lane.targets[1].value+=2.;
    for (i,r) in e.regions.iter().enumerate(){
        let expected=r.note as f64+if i==0{1.}else{0.};
        assert!((e.lane.target((r.start+r.end)/2.,r.start).unwrap()-expected).abs()<1e-6);
    }
    let edited=e.lane.clone();
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane,original);
    s.step_pitch(true).unwrap();
    s.stage_pitch().unwrap();
    s.keep().unwrap();
    s.create.pitch=None;
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    assert_eq!(s.pitch_editor().unwrap().lane,edited);
}


#[test]
fn transport_returns_to_launch_and_pause_preserves_position() {
    let mut s = studio("Sam");
    s.seek(2.375);
    s.play_pause();
    pump_until(&mut [&mut s], |s| s[0].engine.position() > 2.4);
    s.seek(3.0);
    s.play_pause();
    pump_until(&mut [&mut s], |s| !s[0].engine.is_playing());
    assert_eq!(s.engine.position(), 2.375);
    s.play_pause();
    pump_until(&mut [&mut s], |s| s[0].engine.position() > 2.45);
    s.pause_here();
    pump_until(&mut [&mut s], |s| !s[0].engine.is_playing());
    let paused = s.engine.position();
    assert!(paused > 2.45);
    s.play_pause();
    pump_until(&mut [&mut s], |s| s[0].engine.position() > paused + 0.04);
    s.play_pause();
    pump_until(&mut [&mut s], |s| !s[0].engine.is_playing());
    assert_eq!(s.engine.position(), paused);

    s.doc.project.loop_region = Some((2., 4.));
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    s.create.pitch.as_mut().unwrap().range = Some((2.5, 2.75));
    s.seek_pitch(2.625).unwrap();
    s.try_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].engine.is_playing() && s[0].engine.position() < 2.6);
    s.play_pause();
    pump_until(&mut [&mut s], |s| !s[0].engine.is_playing());
    assert_eq!(s.engine.position(), 2.625);
    assert_eq!(s.pitch_editor().unwrap().range, Some((2.5, 2.75)));
    assert!(s.create.preview.is_some());
}

#[test]
fn reset_inside_note_preserves_outside_and_undo() {
    let mut s=studio("Sam");
    s.open_pitch().unwrap();
    pump_until(&mut [&mut s], |s| s[0].create.job.is_none());
    let e=s.create.pitch.as_mut().unwrap();
    let i=e.regions.iter().position(|r|r.end-r.start>0.15).unwrap();
    let r=e.regions[i].clone();
    let dt=(r.end-r.start)/5.;
    let (a,b)=(r.start+dt,r.end-dt);
    e.lane.targets[2*i].value+=4.;
    e.lane.targets[2*i].shape=PitchShape::Smooth;
    e.lane.keys=vec![PitchKey{time:r.start,value:0.1,shape:PitchShape::Bezier(0.9,0.2)},PitchKey{time:r.end,value:0.6,shape:PitchShape::Hold}];
    e.lane.set_section(r.start,r.end,0.35);
    let before=e.lane.clone();
    e.range=Some((a,b));
    e.reset_range((a,b),"all").unwrap();
    let mid=(a+b)/2.;
    assert_eq!(e.lane.target(mid,a),Some(r.note as f64));
    assert_eq!(e.lane.intensity(mid),before.strength);
    for t in [a-dt/2.,b+dt/2.] {
        assert!((e.lane.intensity(t)-before.intensity(t)).abs()<1e-8);
        assert!((e.lane.target(t,r.start).unwrap()-before.target(t,r.start).unwrap()).abs()<1e-8);
    }
    s.step_pitch(false).unwrap();
    assert_eq!(s.pitch_editor().unwrap().lane,before);
    assert_eq!(s.pitch_editor().unwrap().range,Some((a,b)));
}
