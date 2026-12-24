//! Creative actions share a single, private audition. Only Keep commits to the
//! document (and therefore the collaborative session).
use crate::studio::{AiEntry, Studio};
use anyhow::{bail, ensure, Context, Result};
use crossbeam_channel::Receiver;
use std::path::PathBuf;
use studio_core::{effects::EffectKind, model::*, ops::*};
use studio_dsp::{backing, graph, rhythm, AudioBuffer};
use studio_engine::Cmd;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[default]
    Sing,
    Music,
    Voice,
    Example,
    Arrange,
    Finish,
}
pub struct VoiceTrial {
    pub source: Id,
    pub span: (f64, f64),
    pub effects: Vec<TrialEffect>,
}
pub struct TrialEffect {
    pub mode: String,
    pub amount: f64,
    pub layer: Option<Id>,
    // The effect slots created by this trial, at full intensity.
    pub slots: Vec<EffectSlot>,
}
pub struct Preview {
    pub voice: Option<VoiceTrial>,
    pub target_after_keep: Option<Id>,
    pub phone: bool,
    /// LUFS of the trial minus LUFS of the original. Only used for playback.
    pub difference: Option<f64>,
    pub revision: u64,
    pub active: bool,
    pub project: Project,
    pub tx: Transaction,
    pub span: (f64, f64),
}
pub enum Output {
    MixReview(String, String),
    Pitch(pitch::Editor),
    SunoListen(String, bool, AudioBuffer),
    Performance(guide::Guide, Vec<(String, AudioBuffer, usize)>),
    SunoBrief(guide::Guide, String),
    Playback(AudioBuffer),
    SoundDemo(String, AudioBuffer),
    ImportedSound(String),
    Matched(f64),
    Melody(&'static str, AudioBuffer, Vec<Option<u8>>),
    Humming(f64, Vec<Option<u8>>),
    Brief(String, String),
    Mix(MixSnapshot, f64, f64),
    Words(Vec<(String, f64, f64)>),
    Dictated(String),
    Credit(String),
    Layers(f64, Vec<(String, AudioBuffer, usize)>),
    Audio(Vec<(String, AudioBuffer)>, Option<(f64, u8, bool)>),
    Timing(Id, (f64, f64), Vec<(f64, AudioBuffer)>, usize),
    Listen(String, String, Option<f64>, Option<(f64, f64)>),
    Message(String),
    Suggestions(Vec<(String, String)>, Option<String>),
}
pub struct Job {
    reference: (Option<Id>, Option<(f64, f64)>),
    preview: Option<Id>,
    levels: Vec<(String, f64)>,
    revision: u64,
    pub(crate) selection: (Option<Id>, (f64, f64)),
    pub label: String,
    pub chat: Option<&'static str>,
    rx: Receiver<Result<Output>>,
}
pub struct RackTrial {
    tx: Id,
    pub chain: serde_json::Value,
    ids: Vec<Vec<Id>>,
}
pub struct Creation {
    rack: Option<RackTrial>,
    pub listening: Option<(String, bool)>,
    pub isolated: Option<Id>,
    pub samples: Vec<(String, std::sync::Arc<AudioBuffer>)>,
    pub voice_tab: usize,
    pub music_tab: usize,
    pub precise_loop: bool,
    pub pitch: Option<pitch::Editor>,
    pub pitch_drafts: Vec<pitch::Editor>,
    pub next_voice_db: f64,
    pub mute_input: bool,
    pub unsaved_take: Option<studio_engine::Take>,
    pub locked: Vec<(Id, f64, f64)>,
    pub staged: std::collections::HashMap<AssetId, Vec<u8>>,
    pub drop_files: Vec<PathBuf>,
    pub melody: Vec<Option<u8>>,
    pub note_edit: Option<usize>,
    pub melody_start: Option<f64>,
    pub melody_source: Option<Id>,
    pub words: Vec<(String, f64, f64)>,
    pub words_track: Option<Id>,
    pub first_word: Option<usize>,
    pub dictating: bool,
    pub credit: Option<String>,
    pub pending: Option<crate::services::SunoRequest>,
    pub suno_source: Option<(String, String)>,
    pub next_page: Option<String>,
    pub page: Page,
    pub guide: Option<Id>,
    pub selected_take: Option<Id>,
    pub intensity: f64,
    pub preview: Option<Preview>,
    pub job: Option<Job>,
    pub status: String,
    pub brief: String,
    pub sounds: [String; 2],
    pub ref_id: Option<Id>,
    pub variant: usize,
    pub steps: u16,
    pub results: Vec<(String, String)>,
    pub recipe: String,
    pub ref_view: Option<(f64, f64)>,
    pub count: Option<(f64, u8)>,
    pub stars: Vec<usize>,
    pub draft_rev: u64,
    pub draft_time: f64,
    pub tap: Vec<f64>,
    pub focus: Option<(f64, f64)>,
    pub action: String,
}
impl Default for Creation {
    fn default() -> Self {
        Self {
            listening: None,
            isolated: None,
            samples: vec![],
            voice_tab: 0,
            music_tab: 0,
            precise_loop: false,
            pitch: None,
            pitch_drafts: vec![],
            next_voice_db: 0.,
            mute_input: false,
            unsaved_take: None,
            locked: vec![],
            staged: Default::default(),
            drop_files: vec![],
            melody: Vec::new(),
            note_edit: None,
            melody_start: None,
            melody_source: None,
            words: vec![],
            words_track: None,
            first_word: None,
            dictating: false,
            credit: None,
            pending: None,
            suno_source: None,
            next_page: None,
            page: Page::Sing,
            guide: None,
            selected_take: None,
            intensity: 0.72,
            preview: None,
            job: None,
            status: String::new(),
            brief: String::new(),
            sounds: ["gs:0:0".into(), "rack:1".into()],
            rack: None,
            ref_id: None,
            variant: 0,
            steps: 0x4141,
            results: vec![],
            recipe: String::new(),
            ref_view: None,
            count: None,
            stars: vec![],
            draft_rev: 0,
            draft_time: 0.,
            tap: vec![],
            focus: None,
            action: String::new(),
        }
    }
}

fn slice(c: &Clip, a: f64, z: f64) -> Option<Clip> {
    let s = a.max(c.start);
    let end = z.min(c.end());
    (end - s > 0.001).then(|| Clip {
        id: new_id(),
        offset: c.offset + (s - c.start),
        start: s,
        length: end - s,
        fade_in: if s > c.start { 0.005 } else { c.fade_in },
        fade_out: if end < c.end() { 0.008 } else { c.fade_out },
        ..c.clone()
    })
}
fn place(p: &Project, track: Id, c: Clip) -> Vec<Op> {
    let mut ops = crate::edit::make_room(p, track, c.start, c.end(), 0);
    ops.push(Op::AddClip { track, clip: c });
    ops
}
fn audio_clip(i: &AssetInfo, start: f64) -> Clip {
    Clip {
        id: new_id(),
        name: i.name.clone(),
        asset: i.id.clone(),
        offset: 0.,
        start,
        length: i.duration,
        gain_db: 0.,
        fade_in: 0.004,
        fade_out: 0.008,
        muted: false,
    }
}
pub(crate) fn raw(
    p: &Project,
    assets: &graph::AssetStore,
    id: Id,
    span: (f64, f64),
) -> AudioBuffer {
    let mut q = p.clone();
    q.tracks.retain(|t| t.id == id);
    q.master = Master::default();
    for t in &mut q.tracks {
        t.mute = false;
        t.effects.clear();
        t.volume_db = 0.;
        t.pan = 0.;
    }
    graph::render_range(&q, assets, None, span.0, span.1)
}

mod assistant;
mod audition;
pub mod chat;
mod compose;
mod finish;
pub mod guide;
mod listen;
mod music;
pub mod pitch;
mod takes;
mod vocals;

impl Studio {
    pub fn change_page(&mut self, page: Page) {
        if page != Page::Voice
            && self
                .create
                .preview
                .as_ref()
                .is_some_and(|p| p.tx.label == "Courbe de justesse")
        {
            self.discard_preview();
        }
        self.create.page = page;
        self.ui_revision += 1;
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.create.status = s.into();
        self.ui_revision += 1;
    }

    pub fn run_create(&mut self, f: impl FnOnce(&mut Studio) -> Result<()>) {
        if let Err(e) = f(self) {
            let trial = self.create.preview.take();
            self.release_staged(trial.as_ref().map(|p| &p.project));
            self.create.preview = trial;
            self.toasts.push(e.to_string());
            self.note(e.to_string());
        }
    }

    pub fn begin(
        &mut self,
        label: &str,
        f: impl FnOnce() -> Result<Output> + Send + 'static,
    ) -> Result<()> {
        ensure!(self.create.job.is_none(), "Un calcul est en cours.");
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.create.job = Some(Job {
            reference: (self.create.ref_id, self.create.ref_view),
            preview: self.create.preview.as_ref().map(|p| p.tx.id),
            levels: self.trial_levels(),
            label: label.into(),
            chat: None,
            revision: self.doc.revision,
            selection: (self.selected, self.span()),
            rx,
        });
        self.note(label);
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        Ok(())
    }

    pub fn pump_creation(&mut self) {
        if self.create.dictating && self.engine.recording_seconds() >= 15. {
            self.run_create(|s| s.dictate())
        }
        if let Some((when, n)) = self.create.count {
            if awra::now_ms() >= when {
                if n == 0 {
                    self.create.count = None;
                    self.engine.send(Cmd::Metronome(self.settings.metronome));
                    self.engine.stop();
                    self.engine
                        .seek(self.doc.project.loop_region.map_or(0., |r| r.0));
                    self.toggle_record();
                } else {
                    self.create.count = Some((when + 60000. / self.doc.project.bpm, n - 1));
                }
                self.ui_revision += 1;
            }
        }
        if self.doc.dirty
            && self.doc.revision != self.create.draft_rev
            && self.recording.is_none()
            && awra::now_ms() - self.create.draft_time > 3500.
        {
            self.save_draft();
        }
        let Some(j) = self.create.job.as_ref() else {
            return;
        };
        let res = match j.rx.try_recv() {
            Ok(r) => r,
            Err(crossbeam_channel::TryRecvError::Empty) => return,
            _ => Err(anyhow::anyhow!("Le calcul a été interrompu.")),
        };
        let stale = j.revision != self.doc.revision
            || j.selection != (self.selected, self.span())
            || j.reference != (self.create.ref_id, self.create.ref_view)
            || j.preview != self.create.preview.as_ref().map(|p| p.tx.id)
            || j.levels != self.trial_levels();
        let chat = j.chat;
        self.create.job = None;
        self.ui_revision += 1;
        let mut ok = false;
        self.run_create(|s| {
            let output = match (chat, res?) {
                (Some("Suno"), Output::Audio(tracks, _)) => {
                    let span = s.dialogue.current().range;
                    s.dialogue.current_mut().library = false;
                    Output::Layers(
                        span.map_or(0., |r| r.0),
                        tracks
                            .into_iter()
                            .map(|(n, b)| {
                                let audio = if let Some((a, z)) = span {
                                    b.slice(0., (z - a).min(b.duration()))
                                } else {
                                    b
                                };
                                (n, audio, 0)
                            })
                            .collect(),
                    )
                }
                (Some("Suno"), output) => {
                    let t = s.dialogue.current_mut();
                    match &output {
                        Output::Suggestions(v, cursor) => {
                            t.prompt = None;
                            t.results = v.clone();
                            t.cursor = cursor.clone();
                        }
                        Output::Credit(id) => t.credit = Some(id.clone()),
                        Output::Message(_) => {
                            t.prompt = None;
                            t.results.clear();
                        }
                        _ => {}
                    }
                    output
                }
                (_, output) => output,
            };
            s.complete_creation(output, stale)?;
            ok = true;
            Ok(())
        });
        if let Some(source) = chat {
            self.ai_report = if source == "Écoute Suno" {
                self.create.status.clone()
            } else if source == "Guide" && ok {
                "Suno · confirmation attendue".into()
            } else if !ok {
                format!("Échec · {source}")
            } else if source == "GPT mix" {
                "Terminé · GPT a analysé l’extrait du mix".into()
            } else if self.create.preview.is_some() {
                format!("Essai prêt · {source} · Écoute avant d’appliquer")
            } else {
                format!("Terminé · {source}")
            };
            if !ok || source == "Local" || source == "Suno" || source == "Studio" {
                self.ai_history.push(studio_ai::ChatMessage {
                    role: "assistant".into(),
                    text: self.create.status.clone(),
                });
                self.ai_entries.push(AiEntry {
                    user: false,
                    text: self.create.status.clone(),
                    actions: vec![],
                    undone: vec![],
                    note: Some(self.ai_report.clone()),
                });
            }
        }
    }

    fn complete_creation(&mut self, output: Output, stale: bool) -> Result<()> {
        let s = self;
        if stale && !matches!(output, Output::Suggestions(..) | Output::Message(_)) {
            bail!("Le montage a changé. Relance l’essai sur la version actuelle.")
        }
        match output {
            Output::MixReview(prompt, text) => {
                s.ai_history.push(studio_ai::ChatMessage {
                    role: "user".into(),
                    text: prompt,
                });
                s.ai_history.push(studio_ai::ChatMessage {
                    role: "assistant".into(),
                    text: format!("Diagnostic GPT audio du mix : {text}"),
                });
                s.ai_entries.push(AiEntry {
                    user: false,
                    text,
                    actions: vec![],
                    undone: vec![],
                    note: Some("GPT audio · Analyse du mix · Aucune modification".into()),
                });
                s.note("Analyse du mix disponible dans le chat.");
            }
            Output::SunoListen(id, mix, b) => {
                s.cache_sample(id.clone(), b);
                s.play_sample(&id, mix)?;
            }
            Output::Pitch(editor) => {
                s.install_editor(editor);
                s.note("");
            }
            Output::ImportedSound(id) => {
                s.create.sounds[0] = id;
                s.note("Son ajouté à ta bibliothèque. Écoute-le ou rejoue ta mélodie.");
            }
            Output::SoundDemo(id, b) => {
                s.cache_sample(id.clone(), b);
                s.play_sample(&id, false)?;
                s.note("Démo en boucle · Arrêter pour revenir au morceau.");
            }
            Output::Playback(buffer) => {
                ensure!(
                    s.recording.is_none() && s.create.count.is_none(),
                    "Termine la prise."
                );
                let mut project = Project::new("Export");
                project.sample_rate = buffer.sample_rate;
                let mut track = Track::new("Export", TrackKind::Audio);
                let info = s.cache_audio("Export", buffer)?;
                track.clips.push(audio_clip(&info, 0.));
                let span = (0., info.duration);
                project.assets.insert(info.id.clone(), info);
                project.tracks.push(track);
                s.create.preview = Some(Preview {
                    voice: None,
                    target_after_keep: None,
                    phone: false,
                    difference: None,
                    revision: s.doc.revision,
                    active: true,
                    project,
                    tx: Transaction::new("Export", Actor::User, vec![]),
                    span,
                });
                s.audition(true);
                s.note("Écoute du fichier exporté.");
            }
            Output::Matched(delta) => {
                let preview = s.create.preview.as_mut().context("Essai terminé.")?;
                preview.difference = Some(delta);
                s.rebuild_graph();
                s.note(format!(
                    "Écoute équilibrée · écart mesuré {delta:+.1} dB. Le mix reste inchangé."
                ));
            }
            Output::Brief(previous, brief) => {
                ensure!(
                    previous == s.create.brief,
                    "La description a changé pendant l’écoute. Ta saisie a été conservée."
                );
                s.create.brief = brief;
                s.note(
                    "GPT propose une direction. Modifie-la, puis lance la version locale ou Suno.",
                );
            }
            Output::Humming(a, steps) => {
                ensure!(
                    steps.iter().any(Option::is_some),
                    "Je n’ai pas identifié de notes. Fredonne une seule voix sans accompagnement."
                );
                s.create.melody = steps;
                s.create.note_edit = None;
                s.create.melody_start = Some(a);
                s.create.melody_source = None;
                s.melody()?;
            }
            Output::Melody(name, b, steps) => {
                let info = s.cache_audio(name, b)?;
                let mut t = Track::new(name, TrackKind::Instrumental);
                let mut ops = vec![Op::AddAsset {
                    asset: info.clone(),
                }];
                let mut a = s.doc.project.loop_region.map_or(0., |r| r.0);
                if !steps.is_empty() {
                    a = s.create.melody_start.unwrap_or(a);
                    t.melody = steps;
                    if let Some(id) = s
                        .create
                        .melody_source
                        .filter(|id| s.doc.project.track(*id).is_some())
                    {
                        ops.push(Op::SetTrack {
                            id,
                            field: TrackField::Mute(true),
                        });
                    }
                }
                t.clips.push(audio_clip(&info, a));
                let end = t.end();
                ops.push(Op::AddTrack { track: t, index: 0 });
                s.preview("Mélodie au clavier", ops, (a, end))?;
            }
            Output::Mix(mix, lufs, peak) => {
                let span = (0., s.doc.project.duration() + 2.);
                s.preview("Mix et mastering", vec![Op::ApplyMix { mix }], span)?;
                s.note(format!("Essai final · {lufs:.1} LUFS · crête {peak:.1} dBTP. Écoute puis garde pour exporter."));
            }
            Output::Dictated(t) => {
                s.create.action = t;
                s.note("Vérifie ta consigne, puis lance l’écoute.");
            }
            Output::Words(words) => {
                s.create.voice_tab = 1;
                s.create.words = words;
                s.create.words_track = s.voice().map(|t| t.id);
                s.create.first_word = None;
                s.note(
                    "Choisis un mot, puis le dernier du passage. Les repères sont approximatifs.",
                );
            }
            Output::Credit(id) => {
                s.create.credit = Some(id);
                s.note("Suno demande un crédit de téléchargement pour ce titre.");
            }
            Output::Message(t) => s.note(t),
            Output::Suggestions(v, cursor) => {
                s.create.credit = None;
                s.create.next_page = cursor;
                s.create.results = v;
                s.create.pending = None;
                s.note(if s.create.results.is_empty() {
                    "Suno connecté · aucun titre disponible."
                } else {
                    "Suno · compare les versions en solo ou avec le morceau avant de choisir."
                });
            }
            Output::Listen(mut text, action, intensity, passage) => {
                if let Some((a, z)) = passage.filter(|_| !action.is_empty()) {
                    let (origin, end) = s.span();
                    ensure!(
                        a >= 0. && z - a >= 0.04 && z <= (end - origin).min(25.) + 0.01,
                        "GPT n’a pas pu isoler ce passage. Sélectionne les mots à la main."
                    );
                    let target = (origin + a, (origin + z).min(end));
                    s.create.focus = Some(target);
                    text.push_str(&format!(
                        " · Cible estimée de {:.2} à {:.2} s",
                        target.0, target.1
                    ));
                }
                s.ai_entries.push(AiEntry {
                    user: false,
                    text: text.clone(),
                    actions: vec![],
                    undone: vec![],
                    note: None,
                });
                if !action.is_empty() {
                    if let Some(m) = intensity {
                        s.create.intensity = m;
                    }
                    if action == "timing" {
                        s.timing(false)?;
                    } else {
                        s.voice_fx(&action)?;
                    }
                }
                s.note(text);
            }
            Output::Timing(id, range, parts, n) => {
                let mut ops = vec![];
                let mut q = s.doc.project.clone();
                for (start, b) in parts {
                    let info = s.cache_audio("Voix recalée", b)?;
                    let clip = audio_clip(&info, start);
                    let mut changes = vec![Op::AddAsset { asset: info }];
                    changes.extend(place(&q, id, clip));
                    Transaction::new("Segment", Actor::User, changes.clone()).apply(&mut q)?;
                    ops.extend(changes);
                }
                s.preview("Recaler ma voix", ops, range)?;
                s.note(format!("{n} repères ajustés · compare avec ta prise."));
            }
            Output::Performance(guide, tracks) => {
                s.preview_layers(guide.range.0, tracks)?;
                s.dialogue.current_mut().melody = Some(guide);
            }
            Output::SunoBrief(guide, description) => {
                let t = s.dialogue.current_mut();
                t.range = Some(guide.range);
                t.melody = Some(guide.clone());
                t.attachment = Some(guide);
                t.prompt = Some(description);
                s.note(
                    "Relevé prêt. Vérifie le guide MIDI et la description avant l’envoi à Suno.",
                );
            }
            Output::Layers(start, tracks) => s.preview_layers(start, tracks)?,
            Output::Audio(tracks, meta) => s.backing_preview(tracks, meta)?,
        }
        Ok(())
    }

    pub fn save_draft(&mut self) {
        self.create.draft_time = awra::now_ms();
        if cfg!(test) {
            return;
        }
        self.save_draft_in(crate::settings::config_dir().join("Brouillons"));
    }

    pub(crate) fn save_draft_in(&mut self, root: PathBuf) {
        if !self.doc.dirty || self.session.is_some() || self.doc.project.tracks.is_empty() {
            return;
        }
        if !self.doc.is_temporary() && !self.doc.dir.as_ref().is_some_and(|p| p.starts_with(&root))
        {
            return;
        }
        if self
            .doc
            .project
            .assets
            .keys()
            .any(|id| self.doc.asset_path(id).is_none_or(|p| !p.is_file()))
        {
            return;
        }
        let dir = root.join(format!("Idée-{:x}.awra", self.doc.project.id));
        match self.doc.save_to(&dir) {
            Ok(()) => {
                self.create.draft_rev = self.doc.revision;
                self.settings.add_recent(&dir.to_string_lossy());
                if !cfg!(test) {
                    self.settings.save();
                }
            }
            Err(e) => self.note(format!("Brouillon non sauvegardé · {e}")),
        }
    }

    pub fn voice(&self) -> Option<&Track> {
        self.selected
            .and_then(|id| self.doc.project.track(id))
            .filter(|t| t.kind != TrackKind::Instrumental)
            .or_else(|| {
                self.doc
                    .project
                    .tracks
                    .iter()
                    .find(|t| t.kind == TrackKind::Vocal)
            })
    }

    pub fn span(&self) -> (f64, f64) {
        let p = &self.doc.project;
        if let Some(r) = self
            .create
            .focus
            .or(p.loop_region)
            .filter(|(a, b)| *a >= 0. && b - a > 0.01)
        {
            return r;
        }
        if let Some((t, c)) = self.selected_clip {
            if Some(t) == self.selected {
                if let Some(c) = p.track(t).and_then(|t| t.clip(c)) {
                    return (c.start, c.end());
                }
            }
        }
        if let Some(t) = self.voice().filter(|t| !t.clips.is_empty()) {
            return (
                t.clips.iter().map(|c| c.start).fold(f64::MAX, f64::min),
                t.end(),
            );
        }
        (0., p.duration().max(0.1))
    }
}
