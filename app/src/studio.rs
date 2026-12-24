//! The studio: the document, the engine, plugins, collaboration and the
//! AI, tied together. Everything that changes the song goes through
//! [`Studio::commit`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{unbounded, Receiver, Sender};
use studio_ai::host::{LayoutCommand, PluginDesc};
use studio_ai::{ChatMessage, ProviderKind};
use studio_collab::{Event, PeerInfo, Replica, Session, TransportMsg};
use studio_core::model::*;
use studio_core::ops::{Op, Transaction};
use studio_core::Document;
use studio_dsp::graph::{AssetStore, MixGraph, ProcessorFactory};
use studio_dsp::AudioBuffer;
use studio_engine::{Cmd, Engine};
use studio_plugins::PluginManager;

use crate::aihost::{self, AiMsg, Request};
use crate::assets::{AssetCache, Prepared};
use crate::settings::Settings;

/// A line of the assistant's conversation.
#[derive(Clone, Debug,serde::Serialize,serde::Deserialize)]
pub struct AiEntry {
    pub user: bool,
    pub text: String,
    /// (transaction id, label): what can be undone from here.
    pub actions: Vec<(Id, String)>,
    pub undone: Vec<Id>,
    pub note: Option<String>,
}

/// A file being decoded before it lands in the timeline.
#[derive(Clone, Debug)]
pub struct PendingImport {
    pub id: Id,
    pub batch: Id,
    pub name: String,
    /// The track it goes to (None: a new one).
    pub track: Option<Id>,
    pub at: f64,
}

/// Things the interface does for the studio (dialogs, menus).
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    ImportDialog,
    Demo,
    OpenSettings(u32),
    Editing(bool),
    /// maximize, minimize, fullscreen, restore
    Window(String),
    /// The settings' appearance changed (the agent): apply it.
    ApplyAppearance,
}

type ImportResult = (Id, PathBuf, Result<Prepared, String>);

pub struct Studio {
    pub create: crate::create::Creation,
    pub doc: Document,
    pub pending_imports: Vec<PendingImport>,
    batch_ends: std::collections::HashMap<Id, f64>,
    import_tx: Sender<ImportResult>,
    import_rx: Receiver<ImportResult>,
    pub ui_actions: Vec<UiAction>,
    pub control_requests: Vec<(serde_json::Value, Sender<Result<serde_json::Value,String>>)>,
    /// A track that just appeared (highlighted for a moment).
    pub flash: Option<(Id, f64)>,
    /// Files are being dragged over the window.
    pub drag_over: bool,
    pub assets: AssetCache,
    pub engine: Engine,
    pub plugins: PluginManager,
    pub settings: Settings,
    pub profile_revision:u64,
    pub selected: Option<Id>,
    pub selected_clip: Option<(Id, Id)>,
    /// Shown in the effects panel: a track's chain or the master's.
    pub show_master_chain: bool,
    // collaboration
    pub session: Option<Session>,
    pub replica: Replica,
    pub peers: Vec<PeerInfo>,
    pub chat: Vec<(String, String)>,
    // the engine's view of slots (see MixGraph::create_new)
    pub(crate) engine_slots: Vec<Id>,
    // AI
    pub dialogue:crate::create::chat::Chat,
    pub ai_entries: Vec<AiEntry>,
    pub ai_history: Vec<ChatMessage>,
    pub ai_sender: Option<String>,
    pub ai_busy: Option<String>,
    pub ai_report: String,
    pub ai_retry: Option<String>,
    pub(crate) req_tx: Sender<Request>,
    req_rx: Receiver<Request>,
    ai_tx: Sender<AiMsg>,
    ai_rx: Receiver<AiMsg>,
    // things for the UI to show or do
    pub toasts: Vec<String>,
    pub layout_requests: Vec<LayoutCommand>,
    pub recording: Option<Id>,
    pub rec_start: f64,
    pub zoom: f64,
    pub scroll_x: f64,
    pub scroll_y: f64,
    /// Bumped when the UI must rebuild panels.
    pub ui_revision: u64,
    pub last_export: Option<(PathBuf, f64, f64)>,
    pub export_busy: bool,
    export_rx: Option<Receiver<Result<(PathBuf, f64, f64), String>>>,
    pub scan_busy: bool,
    join_rx: Option<Receiver<Result<Session, String>>>,
    last_autosave: f64,
    scan_rx: Option<Receiver<Vec<studio_plugins::PluginDesc>>>,
    /// The track whose live input the engine plays (last sent).
    monitor_sent: Option<Option<Id>>,
    /// What the interface shows (layout, panels…), kept by the UI for
    /// the agent.
    pub ui_info: serde_json::Value,
    /// A copied clip and the track it came from (Ctrl+C / Ctrl+V).
    pub clipboard: Option<(Id, Clip)>,
    /// Since when the microphone is no longer in use while the devices
    /// are still exclusive (they are given back after a moment).
    excl_idle_since: Option<f64>,
}

pub(crate) fn factory(pm: &PluginManager) -> impl Fn(&EffectSlot, f64, usize) -> Option<Box<dyn studio_dsp::Processor>> + 'static {
    let pm = pm.clone();
    move |s, sr, mb| pm.create(s, sr, mb)
}

impl Studio {
    pub fn new(doc: Document, settings: Settings) -> Studio {
        let plugins = PluginManager::new();
        let g = MixGraph::build(&doc.project, &AssetStore::new(), None, true);
        // exclusive only once the microphone is used (see sync_exclusive)
        let mut engine = Engine::with_devices(doc.project.sample_rate, g, &settings.device_choice(false));
        engine.latency_ms = settings.latency_ms;
        engine.send(Cmd::MonitorMode(settings.monitor_mode));
        engine.send(Cmd::MonitorGainDb(settings.monitor_gain_db));
        let (req_tx, req_rx) = unbounded();
        let (ai_tx, ai_rx) = unbounded();
        let (import_tx, import_rx) = unbounded();
        let mut s = Studio {
            create: Default::default(),
            doc,
            pending_imports: Vec::new(),
            batch_ends: Default::default(),
            import_tx,
            import_rx,
            ui_actions: Vec::new(),
            control_requests: Vec::new(),
            flash: None,
            drag_over: false,
            assets: AssetCache::new(),
            engine,
            plugins,
            settings,
            selected: None,
            selected_clip: None,
            show_master_chain: false,
            session: None,
            replica: Replica::new(0),
            peers: Vec::new(),
            chat: Vec::new(),
            engine_slots: Vec::new(),
            dialogue:Default::default(),ai_entries: Vec::new(),
            ai_history: Vec::new(),
            ai_sender: None,
            ai_busy: None,
            ai_report: String::new(),
            ai_retry: None,
            req_tx,
            req_rx,
            ai_tx,
            ai_rx,
            toasts: Vec::new(),
            layout_requests: Vec::new(),
            recording: None,
            rec_start: 0.0,
            zoom: 60.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            ui_revision: 1,
            profile_revision:0,
            last_export: None,
            export_busy: false,
            export_rx: None,
            scan_busy: false,
            join_rx: None,
            last_autosave: awra::now_ms(),
            scan_rx: None,
            monitor_sent: None,
            ui_info: serde_json::Value::Null,
            clipboard: None,
            excl_idle_since: None,
        };
        s.engine.send(Cmd::Metronome(s.settings.metronome));
        s.restore_latency();
        s.restore_loop();
        s.engine.send(Cmd::Bpm(s.doc.project.bpm));
        s.load_assets();
        s.rebuild_graph();
        s.selected = s.doc.project.tracks.iter().find(|t| t.kind != TrackKind::Instrumental).or(s.doc.project.tracks.first()).map(|t| t.id);
        s.ai_entries.push(AiEntry {
            user: false,
            text: "Sélectionne ta voix et demande « Rejoue mes notes à la trompette ». Pour une nouvelle instru, essaie « Crée un beat jazz à 92 BPM avec Suno ».".into(),
            actions: Vec::new(),
            undone: Vec::new(),
            note: None,
        });
        s.load_threads();s
    }

    /// Replaces the document (open, new, join).
    pub fn set_document(&mut self, doc: Document) {
        if self.create.dictating{self.engine.stop_recording();}
        if self.recording.is_some(){self.stop_recording();}
        if self.create.unsaved_take.is_some() {
            self.toasts.push("Sauvegarde la prise en attente avant de changer de projet.".into());
            return;
        }
        self.save_draft();self.save_threads();
        self.create=Default::default();
        self.last_export=None;
        self.pending_imports.clear();
        self.batch_ends.clear();
        (self.req_tx,self.req_rx)=unbounded();
        (self.ai_tx,self.ai_rx)=unbounded();
        self.ai_busy=None;
        self.ai_report.clear();
        self.ai_retry=None;
        let revision=self.dialogue.revision+1;self.dialogue=Default::default();self.dialogue.revision=revision;self.ai_history.clear();
        self.ai_sender=None;
        self.ai_entries.clear();
        self.engine.stop();
        self.doc = doc;self.load_threads();
        self.assets = AssetCache::new();
        self.engine_slots.clear();
        self.plugins.retain(&[]);
        self.load_assets();
        self.rebuild_graph();
        self.selected = self.doc.project.tracks.iter().find(|t| t.kind != TrackKind::Instrumental).map(|t| t.id);
        self.selected_clip = None;
        self.engine.seek(0.0);
        self.engine.send(Cmd::Bpm(self.doc.project.bpm));
        self.restore_loop();
        if let Some(s) = &self.session {
            if s.role == studio_collab::Role::Host {
                // everyone switches to the new song (files follow on request)
                s.reset(self.doc.project.clone());
                for (id, info) in self.doc.project.assets.clone() {
                    if let Some(p) = self.doc.asset_path(&id) {
                        if let Ok(bytes) = std::fs::read(p) {
                            s.share_asset(&id, &info.file, Arc::new(bytes));
                        }
                    }
                }
            }
        }
        self.ui_revision += 1;
    }

    pub fn load_assets(&mut self) {
        let rate = self.doc.project.sample_rate;
        let ids: Vec<String> = self.doc.project.assets.keys().cloned().collect();
        for id in ids {
            if let Some(path) = self.doc.asset_path(&id) {
                if path.exists() {
                    self.assets.request(&id, path, rate, self.doc.project.assets[&id].kind == AssetKind::Import);
                } else if let Some(s) = &self.session {
                    s.request_asset(&id);
                }
            }
        }
    }

    pub fn rebuild_graph(&mut self) {
        if self.create.listening.take().is_some(){self.restore_loop();self.engine.send(Cmd::Bpm(self.doc.project.bpm));self.ui_revision+=1;}
        if self.create.preview.as_ref().is_some_and(|p|p.revision!=self.doc.revision) {
            self.create.preview=None;
            self.release_staged(None);
            self.engine.stop();
            self.engine.send(Cmd::Bpm(self.doc.project.bpm));
            self.restore_loop();
        }
        let f = factory(&self.plugins);
        let fref: &ProcessorFactory = &f;
        let project=self.create.preview.as_ref().filter(|p|p.active).map_or(&self.doc.project,|p|&p.project);
        let isolated=self.isolated_project();
        let project=isolated.as_ref().unwrap_or(project);
        let headphones=self.recording.map(|id|self.headphone_mix(id));
        let project=headphones.as_ref().unwrap_or(project);
        let mut simulated;
        let project = if self.create.preview.as_ref().is_some_and(|p| p.phone) {
            simulated = project.clone();
            use studio_core::effects::EffectKind;
            simulated.master.effects.extend([
                EffectSlot::new(EffectKind::StereoWidth).with("width", 0.),
                EffectSlot::new(EffectKind::Eq)
                    .with("hp_freq", 285.)
                    .with("mid_gain", 2.)
                    .with("air_gain", -12.),
            ]);
            &simulated
        } else { project };
        let mut g = MixGraph::build(project, &self.assets.store, Some(fref), false);
        if let Some(p) = &self.create.preview {
            if let Some(delta) = p.difference {
                // Attenuate only the louder side, without changing either document.
                let attenuation = if p.active { delta } else { -delta }.max(0.);
                g.master_volume.set(studio_core::model::db_to_gain(project.master.volume_db - attenuation));
            }
        }
        g.create_new(project, &self.engine_slots, Some(fref));
        self.engine_slots = MixGraph::all_slot_ids(project);
        self.plugins.retain(&self.engine_slots);
        g.set_monitor(self.monitor_target());
        self.engine.set_graph(g);
    }

    /// What follows any change: the engine and the views.
    fn after_change(&mut self, tx: &Transaction) {
        let mut rebuild = self.create.preview.is_some();
        for op in &tx.ops {
            match op {
                Op::AddAsset { asset } => {
                    if let Some(p) = self.doc.asset_path(&asset.id) {
                        if p.exists() {
                            self.assets.request(&asset.id, p, self.doc.project.sample_rate, asset.kind == AssetKind::Import);
                        } else if let Some(s) = &self.session {
                            s.request_asset(&asset.id);
                        }
                    }
                }
                Op::SetProject { field: studio_core::ops::ProjectField::Bpm(b) } => {
                    self.engine.send(Cmd::Bpm(*b));
                }
                _ => {}
            }
            if !rebuild && is_light(op) {
                continue;
            }
            rebuild = true;
        }
        if self.create.preview.as_ref().is_some_and(|p|p.tx.label=="Courbe de justesse")
            && self.pitch_editor().is_some() && self.update_pitch().is_ok() {
            // The refreshed trial incorporates the new mix, without stopping playback.
        } else if rebuild {
            self.rebuild_graph();
        } else {
            for op in &tx.ops {
                if op.touches_audio() {
                    self.engine.send(Cmd::Light(op.clone()));
                }
            }
        }
        if let Some(sel) = self.selected {
            if self.doc.project.track(sel).is_none() {
                self.selected = self.doc.project.tracks.first().map(|t| t.id);
            }
        }
        if tx.ops.iter().any(|op| matches!(op, Op::SetProject { field: studio_core::ops::ProjectField::LoopRegion(_) })) {self.restore_loop();}
    }

    /// Applies a change made here (by the user or the AI) and shares it.
    pub fn commit(&mut self, tx: Transaction) -> Result<Id, String> {
        let id = tx.id;
        let applied = if self.session.is_some() {
            self.replica.local(&mut self.doc, tx).map_err(|e| e.to_string())?
        } else {
            self.doc.commit(tx).map_err(|e| e.to_string())?
        };
        self.after_change(&applied);
        if let Some(s) = &self.session {
            s.propose(applied);
        }
        Ok(id)
    }

    pub fn commit_ops(&mut self, label: &str, ops: Vec<Op>) {
        if let Err(e) = self.commit(Transaction::new(label, Actor::User, ops)) {
            self.toasts.push(format!("Impossible : {e}"));
        }
    }

    fn share_applied(&mut self, applied: Transaction) {
        self.after_change(&applied);
        if let Some(s) = &self.session {
            // the undo of a change is a new change for the others
            if let Some(inv) = self.doc.last_inverse.take() {
                self.replica.local_applied(applied.clone(), inv);
            }
            s.propose(applied);
        }
    }

    pub fn undo(&mut self) {
        match self.doc.undo() {
            Some(t) => {
                self.toasts.push(format!("Annulé : {}", t.label));
                self.share_applied(t);
            }
            None => self.toasts.push("Rien à annuler".into()),
        }
    }

    pub fn redo(&mut self) {
        if let Some(t) = self.doc.redo() {
            self.toasts.push(format!("Rétabli : {}", t.label));
            self.share_applied(t);
        }
    }

    /// Undoes one transaction (the assistant's "Annuler" buttons).
    pub fn undo_transaction(&mut self, id: Id) -> bool {
        match self.doc.undo_transaction(id) {
            Some(t) => {
                self.share_applied(t);
                for e in &mut self.ai_entries {
                    if e.actions.iter().any(|a| a.0 == id) {
                        e.undone.push(id);
                    }
                }
                true
            }
            None => false,
        }
    }

    // ------------------------------------------------------------------
    // Files

    /// Imports audio files: decoded in the background, placed when ready.
    /// Into `track` at `at`, one after the other; without a track, each
    /// file makes a new track (the first an instrumental when there is
    /// none).
    pub fn import_files(&mut self, paths: &[PathBuf], track: Option<Id>, at: f64) {
        let batch = new_id();
        for p in paths {
            if !studio_dsp::io::is_audio_file(p) {
                self.toasts.push(format!("{} n'est pas un fichier audio", p.display()));
                continue;
            }
            let name = p.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let id = new_id();
            self.pending_imports.push(PendingImport { id, batch, name, track, at: at.max(0.0) });
            let (tx, path, rate) = (self.import_tx.clone(), p.clone(), self.doc.project.sample_rate);
            std::thread::spawn(move || {
                crate::assets::prepare(&path, rate, true, |r| {
                    let _ = tx.send((id, path.clone(), r));
                });
            });
        }
        self.ui_revision += 1;
    }

    /// Places the imports that finished decoding.
    fn pump_imports(&mut self) -> bool {
        let mut any = false;
        while let Ok((id, path, r)) = self.import_rx.try_recv() {
            any = true;
            let Some(i) = self.pending_imports.iter().position(|p| p.id == id) else { continue };
            let pend = self.pending_imports.remove(i);
            match r.map_err(anyhow::Error::msg).and_then(|buf| self.place_import(&path, buf, &pend)) {
                Ok(name) => self.toasts.push(format!("« {name} » importé")),
                Err(e) => self.toasts.push(format!("Import impossible ({}) : {e}", pend.name)),
            }
        }
        any
    }

    fn place_import(&mut self, path: &Path, prepared: Prepared, pend: &PendingImport) -> anyhow::Result<String> {
        let buf = &prepared.buf;
        let (id, file) = self.doc.store_asset_file(path)?;
        let info = AssetInfo {
            id,
            name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            file,
            kind: AssetKind::Import,
            duration: buf.duration(),
            channels: buf.channel_count() as u16,
            sample_rate: buf.sample_rate,
            author: Some(self.settings.user_name.clone()),
        };
        let stem = pend.name.clone();
        // files of one drop on a track follow each other
        let offset = self.batch_ends.get(&pend.batch).copied().unwrap_or(pend.at);
        let start = if pend.track.is_some() { offset } else { pend.at };
        self.batch_ends.insert(pend.batch, start + buf.duration());
        let clip = Clip {
            id: new_id(),
            asset: info.id.clone(),
            name: stem.clone(),
            start,
            offset: 0.0,
            length: buf.duration(),
            gain_db: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            muted: false,
        };
        self.assets.insert_prepared(&info.id, prepared);
        let mut ops = vec![Op::AddAsset { asset: info.clone() }];
        let has_beat = self.doc.project.tracks.iter().any(|t| t.kind == TrackKind::Instrumental);
        let mut is_beat = false;
        let mut new_track = None;
        match pend.track.filter(|t| self.doc.project.track(*t).is_some()) {
            Some(t) => {
                ops.push(Op::AddClip { track: t, clip });
                self.selected = Some(t);
            }
            None => {
                let kind = if has_beat { TrackKind::Audio } else { TrackKind::Instrumental };
                is_beat = kind == TrackKind::Instrumental;
                let mut t = Track::new(if is_beat { "Instru" } else { &stem }, kind);
                if is_beat {
                    t.color = "#e8b25c".into();
                }
                t.clips.push(clip);
                new_track = Some(t.id);
                let index = if is_beat { 0 } else { self.doc.project.tracks.len() };
                ops.push(Op::AddTrack { track: t, index });
            }
        }
        self.commit(Transaction::new(format!("Import de « {stem} »"), Actor::User, ops)).map_err(anyhow::Error::msg)?;
        if let Some(t) = new_track {
            self.selected = Some(t);
            self.flash = Some((t, awra::now_ms()));
        }
        if let Some(s) = &self.session {
            if let Ok(bytes) = std::fs::read(path) {
                s.share_asset(&info.id, &info.file, Arc::new(bytes));
            }
        }
        if is_beat && self.doc.project.key.is_none() {
            // tempo and key of the beat, quietly in the background
            self.ask_ai_local("Trouve la tonalité et le tempo de l'instru");
        }
        Ok(stem)
    }

    fn store_audio(&mut self, path: &Path, kind: AssetKind) -> anyhow::Result<(AssetInfo, AudioBuffer)> {
        let buf = studio_dsp::io::load(path, self.doc.project.sample_rate)?;
        let (id, file) = self.doc.store_asset_file(path)?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let info = AssetInfo {
            id,
            name,
            file,
            kind,
            duration: buf.duration(),
            channels: buf.channel_count() as u16,
            sample_rate: buf.sample_rate,
            author: Some(self.settings.user_name.clone()),
        };
        Ok((info, buf))
    }

    pub fn add_reference(&mut self, path: &Path) {
        match self.store_audio(path, AssetKind::Reference) {
            Ok((info, buf)) => {
                self.assets.insert(&info.id, buf);
                let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let r = Reference { range: Some((0.,info.duration.min(8.))),id: new_id(), asset: info.id.clone(), name: name.clone(), note: String::new() };
                self.commit_ops("Référence ajoutée", vec![Op::AddAsset { asset: info }, Op::AddReference { reference: r }]);
                self.toasts.push(format!("Référence « {name} » prête : demande « inspire-toi de la référence »"));
            }
            Err(e) => self.toasts.push(format!("Référence impossible : {e}")),
        }
    }

    pub fn new_track(&mut self, kind: TrackKind) -> Id {
        let n = self.doc.project.tracks.iter().filter(|t| t.kind == kind).count() + 1;
        let name = match kind {
            TrackKind::Vocal => format!("Voix {n}"),
            TrackKind::Adlib => "Adlibs".to_string(),
            TrackKind::Instrumental => "Instru".to_string(),
            TrackKind::Audio => format!("Audio {n}"),
        };
        let mut t = Track::new(&name, kind);
        if kind == TrackKind::Vocal {
            t.volume_db = std::mem::take(&mut self.create.next_voice_db);
        }
        if self.session.is_some() {
            t.owner = Some(self.settings.user_name.clone());
        }
        let id = t.id;
        let index = self.doc.project.tracks.len();
        self.commit_ops("Nouvelle piste", vec![Op::AddTrack { track: t, index }]);
        self.selected = Some(id);
        id
    }

    pub fn save(&mut self, dir: Option<PathBuf>) -> Result<PathBuf, String> {
        // plugin states go into their slots
        for (slot, state) in self.plugins.states() {
            for ch in self.doc.project.tracks.iter_mut().map(|t| &mut t.effects).chain(std::iter::once(&mut self.doc.project.master.effects)) {
                if let Some(s) = ch.iter_mut().find(|s| s.id == slot) {
                    s.plugin_state = Some(state.clone());
                }
            }
        }
        let r = match dir {
            Some(d) => self.doc.save_to(&d).map(|_| d),
            None => self.doc.save().map(|_| self.doc.dir.clone().unwrap_or_default()),
        };
        match r {
            Ok(d) => {
                self.settings.add_recent(&d.to_string_lossy());
                self.settings.save();
                Ok(d)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    // ------------------------------------------------------------------
    // Transport and recording

    pub fn play_pause(&mut self) {
        if self.create.listening.is_some(){self.stop_sample();return;}
        if self.create.count.is_some(){self.sing_now();return;}
        if self.engine.is_playing() {
            if self.recording.is_some() {
                self.stop_recording();
                return;
            }
            let pos = self.engine.stop_and_return();
            self.share_transport(TransportMsg::Stop { pos });
        } else {
            self.engine.play();
            self.share_transport(TransportMsg::Play { pos: self.engine.position(), at_ms: 0.0 });
        }
    }

    /// Pause without rewinding. Never interrupt a recording or a count-in.
    pub fn pause_here(&mut self) {
        if self.recording.is_some() || self.create.count.is_some() || !self.engine.is_playing() {
            return;
        }
        if self.create.listening.is_some() {
            self.finish_sample(false);
            return;
        }
        self.engine.stop();
        self.share_transport(TransportMsg::Stop { pos: self.engine.position() });
    }

    pub fn stop(&mut self) {
        self.stop_sample();
        self.create.count=None;
        if self.recording.is_some() {
            self.stop_recording();
        }
        let pos = if self.engine.is_playing() {
            self.engine.stop_and_return()
        } else {
            self.engine.stop();
            self.engine.position()
        };
        self.share_transport(TransportMsg::Stop { pos });
    }

    pub fn seek(&mut self, t: f64) {
        self.engine.seek(t.max(0.0));
        if !self.engine.is_playing() {
            self.share_transport(TransportMsg::Seek { pos: t.max(0.0) });
        }
    }

    fn share_transport(&self, msg: TransportMsg) {
        if self.settings.sync_transport {
            if let Some(s) = &self.session {
                s.transport(msg);
            }
        }
    }

    pub fn toggle_record(&mut self) {
        if self.create.unsaved_take.is_some(){self.retry_take();return;}
        if self.create.dictating{self.note("Termine la dictée avant de chanter.");return}
        if self.create.count.is_some(){self.sing_now();return}
        self.discard_preview();
        if self.recording.is_some() {
            self.stop_recording();
            return;
        }
        // nothing to record from: say so before touching the project
        if self.engine.input_name.is_none() {
            self.toasts.push("Aucun micro : choisis-le avec le bouton micro, en haut à côté du métronome".into());
            return;
        }
        let track = match self.selected.filter(|t| self.doc.project.track(*t).is_some_and(|t| t.kind != TrackKind::Instrumental)) {
            Some(t) => t,
            None => self.new_track(TrackKind::Vocal),
        };
        // exclusive devices now: switching them during the take would stop it
        self.sync_exclusive(true);
        // Keep the intended punch point separate from the captured lead-in.
        let pos = self.engine.position();
        self.rec_start = pos;
        if let Some((a, b)) = self.doc.project.loop_region {
            if pos < a || pos >= b {
                self.engine.seek(a);
                self.rec_start = a;
            }
        } else if self.settings.count_in && pos > 0.0 {
            self.engine.seek((pos - self.doc.project.beat() * 4.0).max(0.0));
        }
        match self.engine.start_recording(track) {
            Ok(()) => {
                self.recording = Some(track);
                self.monitor_sent = None;
                self.engine.monitor(self.monitor_target());
                self.ui_revision += 1;
                self.rebuild_graph();
                if let Some(s) = &self.session {
                    s.set_status("recording");
                }
            }
            Err(e) => self.toasts.push(format!("Enregistrement impossible : {e}")),
        }
    }

    /// The track the microphone is heard through: the one recording, or
    /// (when wanted) the armed one, else the selected voice.
    pub fn monitor_target(&self) -> Option<Id> {
        if let Some(t) = self.recording {
            return (!self.create.mute_input).then_some(t);
        }
        if !self.settings.monitor_armed || !self.engine.has_input() {
            return None;
        }
        let p = &self.doc.project;
        p.tracks
            .iter()
            .find(|t| t.armed)
            .or_else(|| self.selected.and_then(|id| p.track(id)).filter(|t| t.kind != TrackKind::Instrumental))
            .map(|t| t.id)
    }

    /// The microphone is in use: a take, an armed track, or a track heard.
    pub fn mic_in_use(&self) -> bool {
        self.create.dictating || self.create.count.is_some() || self.recording.is_some() || self.doc.project.tracks.iter().any(|t| t.armed) || self.monitor_target().is_some()
    }

    /// Exclusive mode follows the microphone: taken as soon as it is used
    /// (`now`: about to record, before the take since switching devices
    /// would stop it), given back to the other applications 3 s after it
    /// stops being used. Never during a take.
    pub fn sync_exclusive(&mut self, now: bool) {
        if self.recording.is_some() || self.create.dictating || self.create.count.is_some() {
            return;
        }
        let in_use = now || self.mic_in_use();
        let want = self.settings.device_choice(in_use).exclusive;
        if want == self.engine.exclusive_asked {
            self.excl_idle_since = None;
            return;
        }
        if want == 0 {
            let t = awra::now_ms();
            if t - *self.excl_idle_since.get_or_insert(t) < 3000.0 {
                return;
            }
        }
        self.excl_idle_since = None;
        let msg = self.reopen_devices(in_use);
        // said only when it went wrong (a device another application holds)
        if self.engine.last_error.is_some() {
            self.toasts.push(msg);
        }
    }

    /// Opens the sound devices of the settings again (another microphone,
    /// output or buffer size), keeping the transport where it is.
    pub fn reopen_audio(&mut self) -> String {
        let in_use = self.mic_in_use();
        self.excl_idle_since = None;
        self.reopen_devices(in_use)
    }

    fn reopen_devices(&mut self, exclusive: bool) -> String {
        if self.create.dictating{self.engine.stop_recording();self.create.dictating=false;self.note("Dictée annulée · changement de micro.");}
        if self.recording.is_some() {
            self.stop_recording();
        }
        let pos = self.engine.position();
        let latency = self.engine.latency_ms;
        // the old streams close before the new ones open (some cards
        // can't be opened twice)
        self.engine.close();
        let rate = self.doc.project.sample_rate;
        let g = MixGraph::build(&self.doc.project, &AssetStore::new(), None, true);
        self.engine = Engine::with_devices(rate, g, &self.settings.device_choice(exclusive));
        self.engine.latency_ms = latency;
        self.restore_latency();
        self.engine.send(Cmd::MonitorMode(self.settings.monitor_mode));
        self.engine.send(Cmd::MonitorGainDb(self.settings.monitor_gain_db));
        self.engine.send(Cmd::Metronome(self.settings.metronome));
        self.engine.send(Cmd::Bpm(self.doc.project.bpm));
        let sr = rate as f64;
        self.engine.send(Cmd::Loop(self.doc.project.loop_region.map(|(a, b)| ((a * sr) as i64, (b * sr) as i64))));
        self.engine_slots.clear();
        self.plugins.retain(&[]);
        self.rebuild_graph();
        self.engine.seek(pos);
        self.monitor_sent = None;
        self.ui_revision += 1;
        let mut msg = format!(
            "Micro : {} · Sortie : {}",
            self.engine.input_name.clone().unwrap_or_else(|| "aucun".into()),
            self.engine.output_name
        );
        if let Some(e) = &self.engine.last_error {
            msg.push_str(&format!(" ({e})"));
        }
        msg
    }

    pub fn stop_recording(&mut self) {
        let Some(_) = self.recording.take() else { return };
        self.monitor_sent=None;
        self.ui_revision+=1;
        self.engine.monitor(None);
        if let Some(s) = &self.session {
            s.set_status("idle");
        }
        let captured = self.engine.stop_recording();
        self.rebuild_graph();
        let Some(take) = captured else {
            self.toasts.push("Prise vide (aucun son reçu du micro)".into());
            return;
        };
        if take.start + take.buffer.duration() <= self.rec_start + 0.001 {
            self.note("Arrêt avant le début de la prise. Le montage reste intact.");
            return;
        }
        self.create.unsaved_take=Some(take);
        self.retry_take();
    }

    pub fn retry_take(&mut self) {
        let Some(take)=self.create.unsaved_take.take() else {return};
        let track=take.track;
        let n = self.doc.project.assets.values().filter(|a| a.kind == AssetKind::Take).count() + 1;
        let track_name = self.doc.project.track(track).map(|t| t.name.clone()).unwrap_or_default();
        let name = format!("Prise {n} — {track_name}");
        let bytes = match studio_dsp::io::wav_bytes(&take.buffer, studio_dsp::io::WavFormat::Pcm24) {
            Ok(b) => b,
            Err(e) => {
                self.create.unsaved_take=Some(take);
                self.note(format!("Ta prise est en mémoire. Échec de l’encodage · {e}"));
                return;
            }
        };
        let (id,file)=match self.doc.store_asset_bytes(&bytes,"wav") {
            Ok(stored)=>stored,
            Err(e)=>{
                self.create.unsaved_take=Some(take);
                self.note(format!("Ta prise est en mémoire. Vérifie l’espace libre ou enregistre le projet ailleurs, puis réessaie · {e}"));
                return;
            }
        };
        let info = AssetInfo {
            id: id.clone(),
            name: name.clone(),
            file: file.clone(),
            kind: AssetKind::Take,
            duration: take.buffer.duration(),
            channels: 1,
            sample_rate: take.buffer.sample_rate,
            author: Some(self.settings.user_name.clone()),
        };
        let clip = Clip {
            id: new_id(),
            asset: id.clone(),
            name: name.clone(),
            start: take.start.max(self.rec_start),
            offset: (self.rec_start - take.start).max(0.),
            length: take.buffer.duration() - (self.rec_start - take.start).max(0.),
            gain_db: 0.0,
            fade_in: 0.005,
            fade_out: 0.02,
            muted: false,
        };
        self.assets.insert(&id, take.buffer.clone());
        let mut ops=self.take_ops(track,clip,info);
        if self.doc.project.track(track).is_none(){
            let mut restored=Track::new("Prise retrouvée",TrackKind::Vocal);
            restored.id=track;
            ops.insert(0,Op::AddTrack{track:restored,index:self.doc.project.tracks.len()});
        }
        if let Err(e)=self.commit(Transaction::new(&format!("Enregistrement « {name} »"),Actor::User,ops)){
            self.create.unsaved_take=Some(take);
            self.note(format!("Ta prise est en mémoire. Impossible de la placer · {e}"));
            return;
        }
        let peak=take.buffer.peak();
        self.note(if peak<0.001 {"La prise est presque silencieuse. Vérifie le micro et le niveau d’entrée."}
            else if peak>=0.999 {"La voix risque de saturer. Baisse un peu le gain du micro pour la prochaine prise."}
            else {"Prise enregistrée. Réécoute-la ou choisis un autre tour."});
        self.save_draft();
        if let Some(s) = &self.session {
            s.share_asset(&id, &file, Arc::new(bytes));
        }
        if self.settings.ai.proactive {
            aihost::spawn_take_note(take.buffer, track_name, self.ai_tx.clone());
        }
    }

    // ------------------------------------------------------------------
    // AI

    pub fn ask_ai(&mut self, text: &str) {
        let text=text.trim();
        if text.is_empty() || self.ai_busy.is_some(){return;}
        self.ai_report.clear();
        self.ai_retry=None;
        if self.create.job.is_some()||self.chat_request(text){return}
        if self.creation_request(text) {self.dialogue.scope=None;return}
        self.ai_entries.push(AiEntry { user: true, text: text.to_string(), actions: Vec::new(), undone: Vec::new(), note: None });
        self.run_ai(text, self.settings.ai.clone());
    }

    /// Runs a request with the local engineer (buttons of the panels).
    pub fn ask_ai_local(&mut self, text: &str) {
        if self.ai_busy.is_some() {
            return;
        }
        let mut cfg = self.settings.ai.clone();
        cfg.kind = ProviderKind::Local;
        self.ai_entries.push(AiEntry { user: true, text: text.to_string(), actions: Vec::new(), undone: Vec::new(), note: None });
        self.run_ai(text, cfg);
    }

    fn run_ai(&mut self, text: &str, mut cfg: studio_ai::ProviderConfig) {
        self.ai_sender=None;
        if cfg.kind == ProviderKind::CodexCli {
            let p=&self.settings.chatgpt;
            cfg.codex_home=p.home();
            cfg.codex_choice=p.items[p.index()].choice.clone();
            if cfg.command.trim().is_empty(){cfg.audio_workspace=Some(aihost::workspace_path(self.doc.project.id));}
            self.ai_sender=Some(p.items[p.index()].name.clone());
        }
        self.ai_retry=None;
        self.ai_report.clear();
        self.ai_busy = Some("Je prépare la demande…".into());
        aihost::spawn_turn(
            cfg,
            self.ai_history.clone(),
            text.to_string(),
            self.selected,
            self.settings.plugins.iter().map(to_ai_desc).collect(),
            self.req_tx.clone(),
            self.ai_tx.clone(),
        );
        self.ai_history.push(ChatMessage { role: "user".into(), text: text.to_string() });
        self.ui_revision += 1;
    }

    /// Serves the agent's requests and collects its answers.
    fn pump_ai(&mut self) -> bool {
        let mut changed = false;
        while let Ok(r) = self.req_rx.try_recv() {
            match r {
                Request::Analysis(tx) => {
                    let project = self.isolated_project().unwrap_or_else(|| {
                        self.create.preview.as_ref().filter(|p| p.active)
                            .map_or(&self.doc.project, |p| &p.project).clone()
                    });
                    let _ = tx.send((project, self.assets.store.clone(), self.chat_scope().range));
                }
                Request::Snapshot(tx) => {
                    let _ = tx.send((self.doc.project.clone(), self.assets.store.clone()));
                }
                Request::Commit(t, tx) => {
                    let _ = tx.send(if self.dialogue.scope.as_ref().is_some_and(|sc|sc.range.is_some()){Err("Passage protégé. Utilise audition sur la sélection ou demande de choisir Tout le morceau.".into())}else{self.commit(t)});
                    changed = true;
                }
                Request::Layout(cmd, tx) => {
                    self.layout_requests.push(cmd);
                    let _ = tx.send(Ok("interface modifiée".into()));
                }
                Request::AppState(tx) => {
                    let _ = tx.send(Ok(crate::appctl::state(self)));
                }
                Request::AppAction(v, tx) if v["action"]=="studio_controls" => {
                    self.control_requests.push((v,tx));
                }
                Request::AppAction(v, tx) => {
                    let _ = tx.send(crate::appctl::action(self, &v));
                    changed = true;
                }
                Request::UndoAi(tx) => {
                    let r = self.doc.undo_last_by(&Actor::Ai).map(|t| {
                        let label = t.label.clone();
                        self.share_applied(t);
                        format!("annulé : {label}")
                    });
                    let _ = tx.send(r.ok_or_else(|| "aucune intervention de l'IA à annuler".to_string()));
                    changed = true;
                }
            }
        }
        while let Ok(m) = self.ai_rx.try_recv() {
            changed = true;
            match m {
                AiMsg::Progress(p) => self.ai_busy = Some(p),
                AiMsg::Done(kind,r) => {self.dialogue.scope=None;
                    self.ai_busy = None;
                    let mut by=self.ai_sender.take().map(|name| format!("ChatGPT · {name}")).unwrap_or_else(||kind.label().into());
                    if let Some(runtime)=&r.runtime{by.push_str(&format!(" · {runtime}"));}
                    let n=r.committed.len();
                    let edits=match n {
                        0 if self.dialogue.current().prompt.is_some()=>"Suno · confirmation attendue".into(),
                        0 if self.create.job.is_some()=>"Calcul en cours".into(),
                        0 if self.create.preview.is_some()=>"Essai disponible".into(),
                        0 if r.log.is_empty() => "Réponse".into(),
                        0 => "Aucune modification enregistrée dans l’historique".into(),
                        1 => "1 modification appliquée".into(),
                        _ => format!("{n} modifications appliquées"),
                    };
                    let failed=r.failure.is_some();
                    let report=if failed {
                        if n==0 && r.log.is_empty() {
                            self.ai_retry=self.ai_history.pop().map(|m|m.text);
                        }
                        format!("{} · {by} · {edits}",if n>0 {"Interrompu"}else{"Échec"})
                    }else if r.fallback_reason.is_some(){
                        format!("Modèle indisponible · Réponse locale · {edits}")
                    }else{
                        format!("Terminé · {by} · {edits}")
                    };
                    self.ai_report=report.clone();
                    let note=Some(if let Some(reason)=r.fallback_reason{format!("{report}\n{reason}")}else{report});
                    if !failed || self.ai_retry.is_none(){
                        self.ai_history.push(ChatMessage { role: "assistant".into(), text: r.reply.clone() });
                    }
                    self.ai_entries.push(AiEntry { user: false, text: r.reply, actions: r.committed, undone: Vec::new(), note });
                }
                AiMsg::Note(text) => {
                    self.ai_entries.push(AiEntry { user: false, text, actions: Vec::new(), undone: Vec::new(), note: None });
                }
            }
        }
        changed
    }

    // ------------------------------------------------------------------
    // Collaboration

    pub fn host_session(&mut self) {
        match Session::host(&self.settings.user_name, 0, self.settings.try_upnp) {
            Ok(s) => {
                self.replica = Replica::new(0);
                self.peers = vec![PeerInfo { id: 1, name: self.settings.user_name.clone(), color: "#e86a5c".into(), status: "idle".into() }];
                self.toasts.push(if s.upnp {
                    "Session ouverte (accessible par Internet grâce à l'UPnP de ta box)".into()
                } else {
                    "Session ouverte : partage le code d'invitation".into()
                });
                self.session = Some(s);
            }
            Err(e) => self.toasts.push(format!("Impossible d'héberger : {e}")),
        }
        self.ui_revision += 1;
    }

    /// Joins in the background (connecting can take a few seconds).
    pub fn join_session(&mut self, code: &str) {
        if self.join_rx.is_some() {
            return;
        }
        let (tx, rx) = unbounded();
        let (code, name) = (code.to_string(), self.settings.user_name.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Session::join(&code, &name).map_err(|e| e.to_string()));
        });
        self.join_rx = Some(rx);
        self.toasts.push("Connexion à la session…".into());
        self.ui_revision += 1;
    }

    pub fn leave_session(&mut self) {
        if let Some(s) = self.session.take() {
            s.leave();
        }
        self.peers.clear();
        self.ui_revision += 1;
    }

    pub fn send_chat(&mut self, text: &str) {
        if let Some(s) = &self.session {
            s.chat(text);
            self.chat.push((self.settings.user_name.clone(), text.to_string()));
            self.ui_revision += 1;
        }
    }

    fn pump_session(&mut self) -> bool {
        let Some(s) = &self.session else { return false };
        let events = s.poll();
        if events.is_empty() {
            return false;
        }
        for e in events {
            match e {
                Event::Welcome { project, seq, .. } => {
                    let mut doc = Document::new(*project);
                    let _ = doc.ensure_dir();
                    self.replica = Replica::new(seq);
                    self.set_document(doc);
                    self.toasts.push("Projet de la session reçu".into());
                }
                Event::Remote { seq, author, tx } => {
                    let pending = self.replica.pending() > 0;
                    let ok = self.replica.remote(&mut self.doc, seq, &tx);
                    if ok || pending {
                        if pending {
                            self.rebuild_graph();
                        } else {
                            self.after_change(&tx);
                        }
                    }
                    if author != 0 && tx.ops.iter().any(|o| matches!(o, Op::AddClip { .. })) {
                        let who = self.peers.iter().find(|p| p.id == author).map(|p| p.name.clone()).unwrap_or_default();
                        self.toasts.push(format!("{who} : {}", tx.label));
                    }
                }
                Event::Ack { seq, tx } => self.replica.ack(seq, tx),
                Event::Reset { project, seq } => {
                    let mut doc = Document::new(*project);
                    let _ = doc.ensure_dir();
                    self.replica = Replica::new(seq);
                    self.set_document(doc);
                }
                Event::Peers(p) => self.peers = p,
                Event::PeerJoined(p) => self.toasts.push(format!("{} a rejoint la session", p.name)),
                Event::PeerLeft { name, .. } => self.toasts.push(format!("{name} est parti")),
                Event::Chat { name, text, .. } => self.chat.push((name, text)),
                Event::Transport { msg, delay_ms, from } => {
                    if Some(from) == self.session.as_ref().map(|s| s.me) {
                        continue;
                    }
                    match msg {
                        TransportMsg::Play { pos, .. } => {
                            // start together: wait for the agreed moment, or
                            // catch up if it has passed
                            let late = (-delay_ms).max(0.0) / 1000.0;
                            self.engine.seek(pos + late);
                            let engine_cmd = self.engine_play_later(delay_ms.max(0.0));
                            if !engine_cmd {
                                self.engine.play();
                            }
                        }
                        TransportMsg::Stop { pos } => {
                            self.engine.stop();
                            self.engine.seek(pos);
                        }
                        TransportMsg::Seek { pos } => self.engine.seek(pos),
                    }
                }
                Event::WantsProject { peer } => {
                    if let Some(s) = &self.session {
                        s.welcome(peer, self.doc.project.clone(), self.replica.seq);
                    }
                }
                Event::WantsAsset { peer, id } => {
                    if let (Some(s), Some(path)) = (&self.session, self.doc.asset_path(&id)) {
                        if let Ok(bytes) = std::fs::read(&path) {
                            let file = self.doc.project.assets.get(&id).map(|a| a.file.clone()).unwrap_or_default();
                            s.send_asset_to(peer, &id, &file, Arc::new(bytes));
                        }
                    }
                }
                Event::Asset { id, name, bytes } => {
                    // name is the asset's file name
                    let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_string();
                    if let Ok(dir) = self.doc.ensure_dir() {
                        let file = self.doc.project.assets.get(&id).map(|a| a.file.clone()).unwrap_or_else(|| format!("{}.{ext}", &id[..id.len().min(24)]));
                        let path = dir.join("assets").join(&file);
                        if std::fs::write(&path, &*bytes).is_ok() {
                            let import = self.doc.project.assets.get(&id).is_some_and(|a| a.kind == AssetKind::Import);
                            self.assets.request(&id, path, self.doc.project.sample_rate, import);
                        }
                    }
                }
                Event::AssetProgress { .. } => {}
                Event::Disconnected { reason } => {
                    self.toasts.push(format!("Session terminée : {reason}"));
                    self.session = None;
                    self.peers.clear();
                }
                Event::Info(t) => self.toasts.push(t),
            }
        }
        self.ui_revision += 1;
        true
    }

    /// Schedules a synchronized start (true when scheduled).
    fn engine_play_later(&mut self, delay_ms: f64) -> bool {
        if delay_ms < 5.0 {
            return false;
        }
        PENDING_PLAY.with(|p| p.set(Some(awra::now_ms() + delay_ms)));
        true
    }

    // ------------------------------------------------------------------
    // Export

    pub fn export(&mut self, path: PathBuf, fmt: studio_dsp::io::WavFormat) {
        if !self.can_render(){return}
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        let project = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let pm = self.plugins.clone();
        let (tx, rx) = unbounded();
        self.export_rx = Some(rx);
        std::thread::spawn(move || {
            let f = move |s: &EffectSlot, sr: f64, mb: usize| pm.create_detached(s, sr, mb);
            let buf = studio_dsp::graph::render_project(&project, &assets, Some(&f));
            let (l, r) = buf.lr();
            let lufs = studio_dsp::loudness::integrated(&[l, r], buf.sample_rate);
            let tp = studio_dsp::loudness::true_peak_db(&[l, r]);
            let res = match path.extension().and_then(|e| e.to_str()) {
                Some(ext) if ext.eq_ignore_ascii_case("mp3") => crate::services::mp3(&path,&buf),
                _ => studio_dsp::io::write_wav(&path, &buf, fmt),
            };
            let _ = tx.send(res.map(|_| (path, lufs, tp)).map_err(|e| e.to_string()));
        });
    }

    /// Each track alone, with its effects, as WAV files in `dir`.
    pub fn export_stems(&mut self, dir: PathBuf) {
        if !self.can_render(){return}
        if self.export_busy {
            return;
        }
        self.export_busy = true;
        let project = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let pm = self.plugins.clone();
        let (tx, rx) = unbounded();
        self.export_rx = Some(rx);
        std::thread::spawn(move || {
            let f = move |s: &EffectSlot, sr: f64, mb: usize| pm.create_detached(s, sr, mb);
            let end = project.duration() + 2.0;
            let mut n = 0;
            let mut err = None;
            for t in &project.tracks {
                if t.clips.is_empty() {
                    continue;
                }
                // every stem spans the whole song, so they line up in any DAW
                let mut solo = project.clone();
                for o in solo.tracks.iter_mut() {
                    o.mute = o.id != t.id;
                    o.solo = false;
                }
                solo.master = Master::default();
                let buf = studio_dsp::graph::render_range(&solo, &assets, Some(&f), 0.0, end);
                let name = crate::ui::header::sanitize(&t.name);
                let mut path=dir.join(format!("{name}.wav"));
                let mut suffix=2;
                while path.exists(){
                    path=dir.join(format!("{name} ({suffix}).wav"));
                    suffix+=1;
                }
                if let Err(e) = studio_dsp::io::write_wav(&path, &buf, studio_dsp::io::WavFormat::Pcm24) {
                    err = Some(e.to_string());
                }
                n += 1;
            }
            let _ = tx.send(match err {
                Some(e) => Err(e),
                None => Ok((dir, n as f64, f64::NAN)),
            });
        });
    }

    pub fn scan_plugins(&mut self) {
        if self.scan_busy {
            return;
        }
        self.scan_busy = true;
        let (tx, rx) = unbounded();
        self.scan_rx = Some(rx);
        let exe = std::env::current_exe().unwrap_or_default();
        std::thread::spawn(move || {
            let _ = tx.send(studio_plugins::scan_all(&exe));
        });
    }

    /// Everything that happens between frames. True when the views must
    /// refresh.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        self.sync_exclusive(false);
        let mon = self.monitor_target();
        if self.monitor_sent != Some(mon) {
            self.monitor_sent = Some(mon);
            self.engine.monitor(mon);
        }
        if self.assets.poll() {
            self.rebuild_graph();
            changed = true;
        }
        for e in std::mem::take(&mut self.assets.errors) {
            self.toasts.push(format!("Lecture audio impossible : {e}"));
        }
        changed |= self.pump_ai();
        changed |= self.pump_imports();
        if let Some(rx) = &self.join_rx {
            if let Ok(r) = rx.try_recv() {
                self.join_rx = None;
                match r {
                    Ok(s) => {
                        self.session = Some(s);
                        self.toasts.push("Connecté : réception du projet…".into());
                    }
                    Err(e) => self.toasts.push(format!("Connexion impossible : {e}")),
                }
                changed = true;
            }
        }
        changed |= self.pump_session();
        self.engine.pump_recording();
        self.engine.collect_garbage();
        self.plugins.idle();
        if let Some(due) = PENDING_PLAY.with(|p| p.get()) {
            if awra::now_ms() >= due {
                PENDING_PLAY.with(|p| p.set(None));
                self.engine.play();
            }
        }
        if let Some(rx) = &self.export_rx {
            if let Ok(r) = rx.try_recv() {
                self.export_busy = false;
                self.export_rx = None;
                match r {
                    Ok((p, n, tp)) if tp.is_nan() => {
                        self.toasts.push(format!("{n:.0} piste(s) exportée(s) dans {}", p.display()));
                    }
                    Ok((p, lufs, tp)) => {
                        self.toasts.push(format!("Exporté : {} ({lufs:.1} LUFS, crête {tp:.1} dBTP)", p.display()));
                        self.last_export = Some((p, lufs, tp));
                    }
                    Err(e) => self.toasts.push(format!("Export impossible : {e}")),
                }
                changed = true;
            }
        }
        if let Some(rx) = &self.scan_rx {
            if let Ok(list) = rx.try_recv() {
                self.scan_busy = false;
                self.scan_rx = None;
                self.toasts.push(format!("{} plugin(s) trouvé(s)", list.len()));
                self.settings.plugins = list;
                self.settings.save();
                changed = true;
            }
        }
        self.pump_creation();
        // autosave a saved project every two minutes
        let now = awra::now_ms();
        if now - self.last_autosave > 120_000.0 {
            self.last_autosave = now;
            if self.doc.dirty && !self.doc.is_temporary() && self.recording.is_none() {
                let _ = self.save(None);
            }
        }
        if changed {
            self.ui_revision += 1;
        }
        changed
    }
}

thread_local! {
    static PENDING_PLAY: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

fn is_light(op: &Op) -> bool {
    use studio_core::ops::{ProjectField, TrackField};
    matches!(
        op,
        Op::SetParam { .. }
            | Op::SetEffectEnabled { .. }
            | Op::SetTrack { field: TrackField::VolumeDb(_) | TrackField::Pan(_) | TrackField::Mute(_) | TrackField::Solo(_), .. }
            | Op::SetProject { field: ProjectField::MasterVolumeDb(_) | ProjectField::Bpm(_) }
    ) || !op.touches_audio()
}

pub fn to_ai_desc(p: &studio_plugins::PluginDesc) -> PluginDesc {
    PluginDesc {
        name: p.name.clone(),
        vendor: p.vendor.clone(),
        format: p.format,
        path: p.path.clone(),
        id: p.id.clone(),
        category: p.category.clone(),
    }
}
