//! What creation works on: the selected tracks and passage (or the ones an
//! agent names), the last melody read from the voice, and the Suno proposal
//! waiting for its confirmation.
use super::*;
use crate::services::SunoTask;

#[derive(Default, Clone)]
pub struct Scope {
    pub ids: Vec<Id>,
    pub range: Option<(f64, f64)>,
}
#[derive(Default)]
pub struct Workspace {
    /// Tracks selected besides `Studio::selected` (Ctrl+click).
    pub extra: Vec<Id>,
    /// Set while a call names its own tracks and passage.
    pub scope: Option<Scope>,
    pub melody: Option<guide::Guide>,
    /// The Suno proposal: its text, the melody sent with it, its place.
    pub prompt: Option<String>,
    pub attachment: Option<guide::Guide>,
    pub range: Option<(f64, f64)>,
}
impl Studio {
    pub fn toggle_track(&mut self, id: Id) {
        if self.selected.is_none() {
            self.selected = Some(id)
        } else if self.selected == Some(id) {
            if let Some(other) = self.work.extra.pop() {
                self.selected = Some(other);
                self.selected_clip = None;
            }
        } else if self.work.extra.contains(&id) {
            self.work.extra.retain(|i| *i != id)
        } else {
            self.work.extra.push(id)
        }
        self.ui_revision += 1;
    }
    /// The tracks and passage selected on screen.
    pub fn live_scope(&self) -> Scope {
        let ids = self
            .selected
            .into_iter()
            .chain(self.work.extra.iter().copied())
            .filter(|id| self.doc.project.track(*id).is_some())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let range = self
            .create
            .focus
            .or(self.doc.project.loop_region)
            .or_else(|| {
                let (t, c) = self.selected_clip?;
                let clip = self.doc.project.track(t)?.clip(c)?;
                (self.selected == Some(t)).then(|| (clip.start, clip.end()))
            });
        Scope { ids, range }
    }
    pub fn work_scope(&self) -> Scope {
        self.work.scope.clone().unwrap_or_else(|| self.live_scope())
    }
    pub fn work_context(&self) -> serde_json::Value {
        let sc = self.work_scope();
        serde_json::json!({
            "tracks": sc.ids.iter().filter_map(|id| self.doc.project.track(*id)).map(|t| serde_json::json!({"id": t.id.to_string(), "name": t.name})).collect::<Vec<_>>(),
            "range": sc.range.map(|(a, z)| serde_json::json!({"start": a, "end": z, "bars": (z - a) * self.doc.project.bpm / 240.})),
            "last_melody": self.work.melody.as_ref().map(|g| serde_json::json!({"summary": g.label(), "instrument": g.instrument, "range": g.range})),
        })
    }
    /// The Suno side: the proposal, the titles listed, what waits for a yes.
    pub fn suno_state(&self) -> serde_json::Value {
        serde_json::json!({
            "proposal": self.work.prompt,
            "proposal_melody": self.work.attachment.as_ref().map(|g| g.label()),
            "variation_of": self.create.suno_source.as_ref().map(|(id, name)| serde_json::json!({"id": id, "name": name})),
            "titles": self.create.results.iter().map(|(id, name)| serde_json::json!({"id": id, "name": name})).collect::<Vec<_>>(),
            "more": self.create.next_page,
            "needs_credit": self.create.credit,
            "listening": self.create.listening.as_ref().map(|(id, mix)| serde_json::json!({"id": id, "with_song": mix})),
        })
    }
    pub fn work_voices(&self) -> Vec<Id> {
        let sc = self.work_scope();
        if sc.ids.is_empty() {
            return self.voice().map(|t| vec![t.id]).unwrap_or_default();
        }
        sc.ids
            .into_iter()
            .filter(|id| {
                self.doc
                    .project
                    .track(*id)
                    .is_some_and(|t| t.kind != TrackKind::Instrumental)
            })
            .collect()
    }
    pub fn play_notes(&mut self, mode: &str) -> Result<()> {
        self.transcribe(mode, None)
    }
    pub(super) fn transcribe(&mut self, mode: &str, prompt: Option<String>) -> Result<()> {
        self.perform(mode, prompt, serde_json::Value::Null)
    }
    pub fn perform(
        &mut self,
        mode: &str,
        prompt: Option<String>,
        params: serde_json::Value,
    ) -> Result<()> {
        let guide_only = prompt.is_some();
        let (name, sound) = match mode {
            "guide" => ("Mélodie chantée", backing::Sound::Lead),
            "trumpet" => ("Trompette", backing::Sound::Trumpet),
            "bass" => ("Basse", backing::Sound::Bass),
            _ => ("Piano", backing::Sound::Keys),
        };
        let instrument = mode.to_owned();
        let name = crate::bank::library(false)
            .into_iter()
            .find(|x| x["id"] == mode)
            .and_then(|x| x["name"].as_str().map(String::from))
            .unwrap_or_else(|| name.to_owned());
        let ids = self.work_voices();
        ensure!(
            !ids.is_empty(),
            "Sélectionne ta piste de voix dans la timeline."
        );
        ensure!(
            self.recording.is_none(),
            "Termine la prise avant de relever les notes."
        );
        let p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let span = self.work_scope().range.unwrap_or((0., p.duration()));
        ensure!(span.1 > span.0, "Enregistre ta mélodie d’abord.");
        let transcribe = move || {
            let mut layers = Vec::new();
            let mut scores = Vec::new();
            for id in ids {
                let t = p.track(id).context("Piste introuvable")?;
                let available = t
                    .clips
                    .iter()
                    .filter(|c| !c.muted && c.start < span.1 && c.end() > span.0)
                    .all(|c| assets.contains_key(&c.asset));
                ensure!(
                    available,
                    "Audio indisponible sur « {} ». Vérifie le chargement.",
                    t.name
                );
                let b = raw(&p, &assets, id, span);
                let notes = backing::transcribe(&b, sound);
                ensure!(!notes.is_empty(),"Aucune note stable sur « {} ». Vérifie le passage ou chante une mélodie seule.",t.name);
                if !guide_only {
                    let audio = crate::bank::render(
                        &instrument,
                        &params,
                        b.sample_rate,
                        b.duration(),
                        &notes,
                    )?;
                    layers.push((format!("{name} · {}", t.name), audio, notes.len()));
                }
                scores.push((t.name.clone(), notes));
            }
            let guide = guide::Guide::build(&scores, span, p.bpm, &name)?;
            if let Some(prompt) = prompt {
                Ok(Output::SunoBrief(guide, prompt))
            } else {
                Ok(Output::Performance(guide, layers))
            }
        };
        self.begin("Je relève les notes et les silences…", transcribe)
    }
    pub(super) fn preview_layers(
        &mut self,
        start: f64,
        tracks: Vec<(String, AudioBuffer, usize)>,
    ) -> Result<()> {
        let mut ops = vec![];
        let mut end = start;
        let mut details = vec![];
        for (i, (name, b, count)) in tracks.into_iter().enumerate() {
            end = end.max(start + b.duration());
            let peak = b.peak();
            let measure = if peak < 1e-6 {
                "silence".into()
            } else {
                format!(
                    "crête {:.1} dBFS{}",
                    20. * peak.log10(),
                    if peak >= 1. {
                        " · risque de saturation"
                    } else {
                        ""
                    }
                )
            };
            let info = self.cache_audio(&name, b)?;
            let mut t = Track::new(&name, TrackKind::Instrumental);
            t.color = "#54bea6".into();
            t.clips.push(audio_clip(&info, start));
            ops.push(Op::AddAsset { asset: info });
            ops.push(Op::AddTrack {
                track: t,
                index: self.doc.project.tracks.len() + i,
            });
            details.push(if count > 0 {
                format!("{name} · {count} notes détectées · {measure}")
            } else {
                format!("{name} · {measure}")
            });
        }
        self.preview("Ajouter les pistes", ops, (start, end))?;
        self.note(format!(
            "{}\nÉcoute avec le morceau. Appliquer ajoute les pistes et garde les originales.",
            details.join("\n")
        ));
        Ok(())
    }
    pub fn prepare_suno(&mut self, prompt: String) -> Result<()> {
        ensure!(!prompt.trim().is_empty(), "Décris la musique à générer.");
        self.work.range = self.work_scope().range;
        self.work.attachment = None;
        self.work.prompt = Some(prompt);
        self.create.music_tab = 2;
        self.change_page(Page::Music);
        Ok(())
    }
    pub fn cancel_suno(&mut self) {
        self.work.prompt = None;
        self.work.attachment = None;
        self.ui_revision += 1;
    }
    /// Sends the proposal (spends Suno credits), or runs `task`; what comes
    /// back is laid beside the song, on tracks of its own.
    pub fn send_suno(&mut self, task: Option<SunoTask>) -> Result<()> {
        self.stop_sample();
        if let Some(task) = task {
            self.work.range = self.work_scope().range;
            self.suno(task)?
        } else {
            self.create.brief = self.work.prompt.clone().context("Aucune proposition à envoyer.")?;
            let midi = self.work.attachment.as_ref().map(|g| g.midi.clone());
            self.generate_suno_with(midi)?;
        }
        self.create.job.as_mut().unwrap().layered = true;
        Ok(())
    }
}
