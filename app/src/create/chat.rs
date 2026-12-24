use super::*;
use crate::services::SunoTask;
use studio_ai::ChatMessage;
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Thread {
    pub melody: Option<guide::Guide>,
    #[serde(skip)]
    pub attachment: Option<guide::Guide>,
    pub title: String,
    pub draft: String,
    entries: Vec<AiEntry>,
    history: Vec<ChatMessage>,
    report: String,
    retry: Option<String>,
    #[serde(skip)]
    pub results: Vec<(String, String)>,
    #[serde(skip)]
    pub credit: Option<String>,
    #[serde(skip)]
    pub cursor: Option<String>,
    #[serde(skip)]
    pub prompt: Option<String>,
    #[serde(skip)]
    pub library: bool,
    #[serde(skip)]
    pub range: Option<(f64, f64)>,
}
#[derive(Default, Clone)]
pub struct Scope {
    pub ids: Vec<Id>,
    pub range: Option<(f64, f64)>,
    pub route: u32,
}
pub struct Chat {
    pub extra: Vec<Id>,
    pub whole: bool,
    pub route: u32,
    pub active: usize,
    pub threads: Vec<Thread>,
    pub scope: Option<Scope>,
    pub revision: u64,
}
impl Default for Chat {
    fn default() -> Self {
        Self {
            extra: vec![],
            whole: false,
            route: 0,
            active: 0,
            threads: vec![Thread::default()],
            scope: None,
            revision: 0,
        }
    }
}
impl Chat {
    pub fn current(&self) -> &Thread {
        &self.threads[self.active]
    }
    pub fn current_mut(&mut self) -> &mut Thread {
        &mut self.threads[self.active]
    }
}
impl Studio {
    fn thread_file(&self) -> PathBuf {
        crate::settings::config_dir()
            .join("conversations")
            .join(format!("{:x}.json", self.doc.project.id))
    }
    pub fn save_threads(&self) {
        if self.doc.is_temporary() || cfg!(test) {
            return;
        }
        let path = self.thread_file();
        if !path.exists()
            && self.dialogue.threads.len() == 1
            && !self.ai_entries.iter().any(|e| e.user)
            && self.dialogue.current().draft.is_empty()
        {
            return;
        }
        if let Err(e) = self.write_threads(&path) {
            eprintln!("Conversations : {e}");
        }
    }
    pub(crate) fn write_threads(&self, path: &std::path::Path) -> Result<()> {
        let mut threads = self.dialogue.threads.clone();
        let t = &mut threads[self.dialogue.active];
        t.entries = self.ai_entries.clone();
        t.history = self.ai_history.clone();
        for t in &mut threads {
            for e in &mut t.entries {
                e.actions.clear();
                e.undone.clear();
            }
            t.report.clear();
            t.retry = None;
        }
        std::fs::create_dir_all(path.parent().context("Dossier manquant")?)?;
        let temp = path.with_extension(format!("{}.tmp", new_id()));
        std::fs::write(&temp, serde_json::to_vec(&(self.dialogue.active, threads))?)?;
        std::fs::rename(temp, path)?;
        Ok(())
    }
    pub fn load_threads(&mut self) {
        if !self.doc.is_temporary() && !cfg!(test) {
            self.read_threads(&self.thread_file());
        }
    }
    pub(crate) fn read_threads(&mut self, path: &std::path::Path) {
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let Ok((active, mut threads)) = serde_json::from_slice::<(usize, Vec<Thread>)>(&bytes)
        else {
            return;
        };
        let Some(t) = threads.get_mut(active) else {
            return;
        };
        self.ai_entries = std::mem::take(&mut t.entries);
        self.ai_history = std::mem::take(&mut t.history);
        self.dialogue.threads = threads;
        self.dialogue.active = active;
        self.dialogue.revision += 1;
    }
    pub fn switch_thread(&mut self, index: usize, draft: String, close: bool) {
        if self.ai_busy.is_some()
            || self.create.job.is_some()
            || index > self.dialogue.threads.len()
        {
            return;
        }
        self.stop_sample();
        let chat = &mut self.dialogue;
        let old = chat.active;
        let t = chat.current_mut();
        t.draft = draft;
        t.entries = std::mem::take(&mut self.ai_entries);
        t.history = std::mem::take(&mut self.ai_history);
        t.report = std::mem::take(&mut self.ai_report);
        t.retry = self.ai_retry.take();
        if close {
            chat.threads.remove(old);
        }
        if chat.threads.is_empty() || (!close && index == chat.threads.len()) {
            chat.threads.push(Thread::default());
        }
        chat.active = index.min(chat.threads.len() - 1);
        chat.revision += 1;
        let t = chat.current_mut();
        self.ai_entries = std::mem::take(&mut t.entries);
        self.ai_history = std::mem::take(&mut t.history);
        self.ai_report = std::mem::take(&mut t.report);
        self.ai_retry = t.retry.take();
        self.ui_revision += 1;
    }
    pub fn toggle_chat_track(&mut self, id: Id) {
        if self.selected.is_none() {
            self.selected = Some(id)
        } else if self.selected == Some(id) {
            if let Some(other) = self.dialogue.extra.pop() {
                self.selected = Some(other);
                self.selected_clip = None;
            }
        } else if self.dialogue.extra.contains(&id) {
            self.dialogue.extra.retain(|i| *i != id)
        } else {
            self.dialogue.extra.push(id)
        }
        self.ui_revision += 1;
    }
    pub fn live_scope(&self) -> Scope {
        let ids = self
            .selected
            .into_iter()
            .chain(self.dialogue.extra.iter().copied())
            .filter(|id| self.doc.project.track(*id).is_some())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let range = if self.dialogue.whole {
            None
        } else {
            self.create
                .focus
                .or(self.doc.project.loop_region)
                .or_else(|| {
                    let (t, c) = self.selected_clip?;
                    let clip = self.doc.project.track(t)?.clip(c)?;
                    (self.selected == Some(t)).then(|| (clip.start, clip.end()))
                })
        };
        Scope {
            ids,
            range,
            route: self.dialogue.route,
        }
    }
    pub fn chat_scope(&self) -> Scope {
        self.dialogue
            .scope
            .clone()
            .unwrap_or_else(|| self.live_scope())
    }
    pub fn chat_context(&self) -> serde_json::Value {
        let sc = self.chat_scope();
        serde_json::json!({"instrument_id":self.create.sounds[0],"rack_id":self.create.sounds[1],"tracks":sc.ids.iter().filter_map(|id|self.doc.project.track(*id)).map(|t|serde_json::json!({"id":t.id.to_string(),"name":t.name})).collect::<Vec<_>>(),
 "previous_melody":self.dialogue.current().melody.as_ref().map(|g|serde_json::json!({"summary":g.label(),"instrument":g.instrument,"range":g.range})),
 "pending_suno":self.dialogue.current().prompt,
 "bpm":(self.doc.project.bpm*10.).round()/10.,
 "tonic":self.doc.project.key.map(|k|["C","C#","D","D#","E","F","F#","G","G#","A","A#","B"][k as usize%12]),
 "minor":self.doc.project.minor,
 "range":sc.range.map(|(a,z)|serde_json::json!({"start":a,"end":z,"bars":(z-a)*self.doc.project.bpm/240.})),
 "suno":match sc.route{1=>"forbidden",2=>"preferred for generation",_=>"auto"},"suno_access":"connector available, authentication checked on use"})
    }
    pub fn chat_voices(&self) -> Vec<Id> {
        let sc = self.chat_scope();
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
        self.transcribe_chat(mode, None)
    }
    pub(super) fn transcribe_chat(&mut self, mode: &str, prompt: Option<String>) -> Result<()> {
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
        let ids = self.chat_voices();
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
        let span = self.chat_scope().range.unwrap_or((0., p.duration()));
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
        self.begin("Je relève les notes et les silences…", transcribe)?;
        self.create.job.as_mut().unwrap().chat = Some(if guide_only { "Guide" } else { "Studio" });
        Ok(())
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
            "{}\nMesure locale · audio non transmis à GPT. Écoute avec le morceau. Appliquer ajoute les pistes et garde les originales.",
            details.join("\n")
        ));
        Ok(())
    }
    pub fn prepare_suno(&mut self, prompt: String) -> Result<()> {
        let sc = self.chat_scope();
        ensure!(sc.route != 1, "Suno est désactivé pour cette demande.");
        ensure!(!prompt.trim().is_empty(), "Décris la musique à générer.");
        let t = self.dialogue.current_mut();
        t.attachment = None;
        t.prompt = Some(prompt);
        t.range = sc.range;
        t.library = false;
        self.ui_revision += 1;
        Ok(())
    }
    pub fn chat_suno(&mut self, task: Option<SunoTask>) -> Result<()> {
        ensure!(self.dialogue.route != 1, "Suno est désactivé.");
        self.stop_sample();
        if let Some(task) = task {
            self.suno(task)?
        } else {
            self.create.brief = self
                .dialogue
                .current()
                .prompt
                .clone()
                .context("Décris ton idée.")?;
            self.create.suno_source = None;
            let midi = self
                .dialogue
                .current()
                .attachment
                .as_ref()
                .map(|g| g.midi.clone());
            self.generate_suno_with(midi)?;
        }
        self.create.job.as_mut().unwrap().chat = Some("Suno");
        let t = self.dialogue.current_mut();
        t.library = true;
        t.credit = None;
        self.ai_sender = None;
        Ok(())
    }
    pub fn chat_request(&mut self, text: &str) -> bool {
        if self.dialogue.current().title.is_empty() {
            self.dialogue.current_mut().title = text.chars().take(24).collect();
        }
        let x = text.to_lowercase().replace('’', "'");
        let has = |words: &[&str]| words.iter().any(|w| x.contains(w));
        let suno = x.contains("suno");
        let forbid = suno
            && has(&[
                "ne passe pas",
                "n'utilise pas",
                "n’utilise pas",
                "sans utiliser",
                "sans passer",
                "ne fais pas",
                "éviter suno",
                "pas du tout suno",
                "sans suno",
                "pas suno",
                "pas de suno",
                "pas utiliser suno",
                "pas avec suno",
                "évite suno",
                "pas passer par suno",
                "pas via suno",
                "pas que tu utilises suno",
            ]);
        // Connected conversations always go through the selected model. A denial
        // is also enforced at the execution boundary, even if a tool ignores it.
        if self.settings.ai.kind != studio_ai::ProviderKind::Local {
            let mut sc = self.live_scope();
            if forbid {
                sc.route = 1;
            }
            self.dialogue.scope = Some(sc);
            let t = self.dialogue.current_mut();
            t.library = false;
            t.credit = None;
            if let Some(previous) = t.prompt.take() {
                self.ai_history.push(ChatMessage {
                    role: "assistant".into(),
                    text: format!("Proposition Suno non envoyée : {previous}"),
                });
            }
            t.attachment = None;
            return false;
        }
        let wants_music = has(&[
            "génère",
            "genere",
            "générer",
            "crée",
            "cree",
            "créer",
            "compose",
            "fais",
            "produis",
            "rajoute",
            "ajoute",
            "utilise",
            "avec suno",
            "via suno",
        ]);
        let question = suno
            && !forbid
            && (!wants_music
                || has(&[
                    "accès",
                    "acces",
                    "disposition",
                    "disponible",
                    "connecté",
                    "c'est quoi",
                    "comment",
                ])
                || ((x.contains("peux-tu utiliser") || x.contains("tu peux utiliser"))
                    && !x.contains("pour ")));
        let instrument = if x.contains("trompette") {
            Some("trumpet")
        } else if x.contains("piano") {
            Some("piano")
        } else if x.contains("basse") {
            Some("bass")
        } else {
            None
        };
        let follow = instrument.is_some()
            && !has(&[
                "pas de piano",
                "pas de basse",
                "sans piano",
                "sans trompette",
                "sans basse",
                "est-ce",
                "pourquoi",
                "explique",
                "?",
            ])
            && has(&["chant", "notes", "mélodie", "melodie", "ma voix", "topline"])
            && !has(&[
                "ne joue",
                "pas de trompette",
                "retire",
                "enlève",
                "supprime",
                "comment",
            ]);
        let mut sc = self.live_scope();
        if forbid {
            sc.route = 1
        } else if suno && wants_music && sc.route != 1 {
            sc.route = 2
        }
        let local_music =
            !follow && wants_music && has(&["instru", "beat", "prod"]) && !suno && sc.route != 2;
        let generate = !question && !forbid && (suno || (sc.route == 2 && (wants_music || follow)));
        let t = self.dialogue.current_mut();
        t.prompt = None;
        t.library = false;
        t.credit = None;
        self.dialogue.scope = Some(sc.clone());
        let conflict = suno && !forbid && wants_music && self.dialogue.route == 1;
        if !question && !follow && !generate && !local_music && !conflict {
            return false;
        }
        self.ai_sender = None;
        self.ai_entries.push(AiEntry {
            user: true,
            text: text.into(),
            actions: vec![],
            undone: vec![],
            note: None,
        });
        self.ai_history.push(ChatMessage {
            role: "user".into(),
            text: text.into(),
        });
        let reply = if conflict {
            "Le mode Sans Suno est actif. Choisis Auto ou Avec Suno puis renvoie ta demande pour préparer une génération.".into()
        } else if question {
            self.dialogue.current_mut().library = true;
            self.dialogue.current_mut().range = sc.range;
            "Le connecteur Suno est intégré. Ouvre la bibliothèque pour vérifier ta connexion. Je peux préparer une génération ici. Pour rejouer tes notes, le studio peut aussi synthétiser une trompette, un piano ou une basse.".to_string()
        } else if local_music {
            if sc.range.is_some() {
                "Choisis Tout le morceau pour créer une instru locale complète.".into()
            } else {
                self.create.brief = text.into();
                match self.generate(false) {
                    Ok(()) => {
                        self.create.job.as_mut().unwrap().chat = Some("Studio");
                        String::new()
                    }
                    Err(e) => e.to_string(),
                }
            }
        } else if generate {
            self.ai_retry = Some(text.into());
            "Le chat est en mode local. Sélectionne ChatGPT dans les réglages puis réessaie pour lui confier la création avec Suno.".into()
        } else {
            match self.play_notes(instrument.unwrap()) {
                Ok(()) => String::new(),
                Err(e) => e.to_string(),
            }
        };
        if !reply.is_empty() {
            self.ai_entries.push(AiEntry {
                user: false,
                text: reply.clone(),
                actions: vec![],
                undone: vec![],
                note: None,
            });
            self.ai_history.push(ChatMessage {
                role: "assistant".into(),
                text: reply,
            });
        }
        self.dialogue.scope = None;
        self.ui_revision += 1;
        true
    }
}
