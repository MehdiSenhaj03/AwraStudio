use super::*;

impl Studio {
    pub fn creation_request(&mut self, txt: &str) -> bool {
        let x = txt.to_lowercase();
        if self.settings.ai.kind != studio_ai::ProviderKind::Local
            || x.split_whitespace()
                .any(|w| matches!(w, "ne" | "pas" | "retire" | "enlève" | "désactive"))
        {
            return false;
        }
        if x.contains("finalise") || x.contains("finaliser") {
            self.change_page(Page::Finish);
            if self.chat_scope().range.is_some() {
                self.note("Choisis Tout le morceau pour finaliser le mix.");
            } else {
                self.run_create(|s| s.finish_mix(&x));
            }
            self.chat_reply(txt);
            return true;
        }
        let mode = if x.contains("crée une instru") || x.contains("génère une instru") {
            "music"
        } else if x.contains("double ma voix")
            || x.contains("doublement")
            || x.contains("voix doublée")
        {
            "double"
        } else if x.contains("autotune") || x.contains("auto-tune") {
            if x.contains("naturel") {
                "natural"
            } else {
                "tune"
            }
        } else if x.contains("recal")
            || x.contains("mets ma voix à temps")
            || x.contains("cale ma voix")
        {
            "timing"
        } else if x.contains("comme l’exemple") || x.contains("comme l'exemple") {
            "match"
        } else if x.contains("harmonis") || x.contains("une harmonie") {
            "harmony"
        } else if x.contains("écho") || x.contains("echo sur") {
            "delay"
        } else if (x.contains("moins fort") || x.contains("plus discret"))
            && self.create.preview.is_some()
            && !self.create.recipe.is_empty()
        {
            self.create.intensity = (self.create.intensity - 0.18).max(0.1);
            &self.create.recipe.clone()
        } else {
            return false;
        };

        self.change_page(if mode == "music" {
            Page::Music
        } else {
            Page::Voice
        });
        self.run_create(|s| match mode {
            "music" => {
                s.create.brief = if x == "crée une instru" {
                    String::new()
                } else {
                    txt.into()
                };
                s.note("Choisis l’instru locale ou la génération Suno.");
                Ok(())
            }
            "timing" => {
                let previous = s.create.focus;
                s.create.focus = Some(
                    s.chat_scope()
                        .range
                        .unwrap_or((0., s.doc.project.duration())),
                );
                let r = s.timing(x.contains("guide"));
                s.create.focus = previous;
                let selection = (s.selected, s.span());
                if let Some(j) = &mut s.create.job {
                    j.selection = selection;
                }
                r
            }
            m => {
                let mut recipe = m.to_owned();
                if x.contains("discret") || x.contains("léger") {
                    s.create.intensity = 0.32;
                } else if x.contains("très marqué") || x.contains("à fond") {
                    s.create.intensity = 1.;
                }
                if m == "double" && x.contains("autotune") {
                    recipe = if x.contains("naturel") {
                        "natural+double".into()
                    } else {
                        "tune+double".into()
                    };
                }
                for (fx, yes) in [
                    ("double", x.contains("doubl")),
                    ("delay", x.contains("écho") || x.contains("echo")),
                    ("space", x.contains("réverb") || x.contains("reverb")),
                    ("harmony", x.contains("harmoni")),
                ] {
                    if yes && !recipe.split('+').any(|name| name == fx) {
                        recipe.push('+');
                        recipe.push_str(fx);
                    }
                }
                s.chat_fx(&recipe)
            }
        });
        self.ai_report = if let Some(job) = &mut self.create.job {
            job.chat = Some("Local");
            "Traitement local en cours…"
        } else if self.voice_trial().is_some() {
            "Terminé · Essai vocal préparé en local"
        } else {
            "Réponse locale · Vérifie le panneau de création"
        }
        .into();
        self.chat_reply(txt);
        true
    }
    fn chat_reply(&mut self, txt: &str) {
        self.ai_history.push(studio_ai::ChatMessage {
            role: "user".into(),
            text: txt.into(),
        });
        self.ai_history.push(studio_ai::ChatMessage {
            role: "assistant".into(),
            text: self.create.status.clone(),
        });
        self.ai_entries.push(AiEntry {
            user: true,
            text: txt.into(),
            actions: vec![],
            undone: vec![],
            note: None,
        });
        self.ai_entries.push(AiEntry {
            user: false,
            text: self.create.status.clone(),
            actions: vec![],
            undone: vec![],
            note: None,
        });
        self.ui_revision += 1;
    }

    pub fn suno(&mut self, task: crate::services::SunoTask) -> Result<()> {
        if self.create.job.is_none() {
            self.create.credit = None;
        }
        let sr = self.doc.project.sample_rate;
        self.begin(
            "Suno · termine la connexion dans le navigateur si nécessaire…",
            move || crate::services::suno(task, sr),
        )
    }

    pub fn generate_suno(&mut self) -> Result<()> {
        self.generate_suno_with(None)
    }
    pub(super) fn generate_suno_with(&mut self, midi: Option<Vec<u8>>) -> Result<()> {
        let midi_hash = midi
            .as_ref()
            .map(|bytes| studio_core::Document::asset_identity(bytes, "mid").0);
        let description = self.create.brief.trim().to_owned();
        ensure!(!description.is_empty(), "Décris d’abord ton instru.");
        ensure!(self.create.job.is_none(), "Un calcul est en cours.");
        let reference = self.create.suno_source.clone();
        let same = |r: &crate::services::SunoRequest| {
            r.description == description && r.reference == reference && r.midi_hash == midi_hash
        };
        let request = self
            .create
            .pending
            .clone()
            .filter(same)
            .or_else(crate::services::pending_request)
            .filter(same)
            .unwrap_or_else(|| crate::services::SunoRequest {
                description,
                reference,
                midi_hash,
                midi_id: None,
                midi: None,
                key: format!("awra-{:x}-{:x}", self.doc.project.id, new_id()),
            });
        let mut request = request;
        request.midi = midi;
        self.create.pending = Some(request.clone());
        self.suno(crate::services::SunoTask::Create(request))
    }

    pub fn describe_instrumental(&mut self) -> Result<()> {
        let id = self.voice().context("Chante ou importe ta mélodie.")?.id;
        let (a, b) = self.span();
        let voice = raw(
            &self.doc.project,
            &self.assets.store,
            id,
            (a, b.min(a + 25.)),
        );
        ensure!(
            !rhythm::attacks(&voice).is_empty(),
            "Pas de voix sur ce passage."
        );
        let key = self.api_key();
        let prompt = self.create.brief.clone();
        let bpm = self.doc.project.bpm;
        self.begin(
            "GPT écoute la mélodie et prépare ta description…",
            move || crate::services::describe(key, prompt, voice, bpm),
        )
    }

    pub fn ask_mix_audio(&mut self, mut prompt: String) -> Result<()> {
        ensure!(
            self.recording.is_none() && !self.create.dictating,
            "Termine la prise ou la dictée."
        );
        let key = self.api_key();
        if key.trim().is_empty()
            && std::env::var("OPENAI_API_KEY")
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            self.ui_actions
                .push(crate::studio::UiAction::OpenSettings(1));
            bail!("L’écoute du mix utilise une clé API OpenAI séparée. Aucun audio envoyé.");
        }
        let trial = self.create.preview.as_ref().filter(|p| p.active);
        let p = self
            .isolated_project()
            .unwrap_or_else(|| trial.map_or(&self.doc.project, |p| &p.project).clone());
        let (a, z) = self
            .live_scope()
            .range
            .or(trial.map(|p| p.span))
            .unwrap_or((0., p.duration()));
        let b = z.min(p.duration()).min(a + 25.);
        ensure!(b > a, "Choisis un passage avec du son.");
        let assets = self.assets.store.clone();
        let plugins = self.plugins.clone();
        if prompt.trim().is_empty() {
            prompt = "Évalue la place de la voix, les instruments et l’équilibre du mix.".into();
        }
        let note = format!(
            "GPT audio · {} · {a:.1} à {b:.1} s · solos et sourdines respectés",
            if trial.is_some() { "essai" } else { "mix" }
        );
        let message = AiEntry {
            user: true,
            text: prompt.clone(),
            actions: vec![],
            undone: vec![],
            note: Some(note),
        };
        self.begin("Préparation du mix pour GPT…", move || {
            let factory =
                move |slot: &EffectSlot, sr: f64, n: usize| plugins.create_detached(slot, sr, n);
            let audio = studio_dsp::graph::render_range(&p, &assets, Some(&factory), a, b);
            let (l, r) = audio.lr();
            ensure!(
                l.iter().chain(r.iter()).any(|x| x.abs() > 1e-6),
                "Extrait silencieux. Vérifie les solos et les pistes coupées."
            );
            crate::services::review_mix(key, prompt, audio)
        })?;
        self.ai_retry = None;
        if let Some(job) = &mut self.create.job {
            job.chat = Some("GPT mix");
        }
        self.ai_report = "Analyse audio du mix en cours…".into();
        self.ai_entries.push(message);
        Ok(())
    }

    pub fn ask_audio(&mut self, example: bool) -> Result<()> {
        ensure!(
            self.recording.is_none() && !self.create.dictating,
            "Termine la prise ou la dictée."
        );
        let key = self.api_key();
        if key.trim().is_empty()
            && std::env::var("OPENAI_API_KEY")
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            self.ui_actions
                .push(crate::studio::UiAction::OpenSettings(1));
            bail!("Choisis OpenAI et ajoute une clé API pour faire écouter l’audio.");
        }
        let id = self.voice().context("Ajoute une voix à écouter.")?.id;
        let (a, b) = self.span();
        let voice = raw(
            &self.doc.project,
            &self.assets.store,
            id,
            (a, b.min(a + 25.)),
        );
        ensure!(
            !rhythm::attacks(&voice).is_empty(),
            "Pas de voix sur ce passage."
        );
        let reference = if example { Some(self.sample()?) } else { None };
        let prompt = if self.create.action.trim().is_empty() {
            "Propose une amélioration à ma voix en privilégiant l’effet de l’exemple si présent."
                .into()
        } else {
            self.create.action.clone()
        };
        let message = AiEntry {
            user: true,
            text: prompt.clone(),
            actions: vec![],
            undone: vec![],
            note: Some(format!(
                "GPT · voix de {a:.1} à {:.1} s{}",
                b.min(a + 25.),
                if example { " + exemple" } else { "" }
            )),
        };
        let prompt=format!("{prompt}\nDernier essai dans le studio : {}. Intensité actuelle : {:.0} %. L’audio joint est la prise brute.",self.create.recipe,self.create.intensity*100.);
        self.begin("GPT écoute la sélection…", move || {
            crate::services::listen(key, prompt, voice, reference)
        })?;
        self.ai_retry = None;
        if let Some(job) = &mut self.create.job {
            job.chat = Some("GPT audio");
        }
        self.ai_report = "GPT écoute la sélection…".into();
        self.ai_entries.push(message);
        Ok(())
    }

    fn api_key(&self) -> String {
        if self.settings.ai.kind == studio_ai::ProviderKind::OpenAi {
            self.settings.ai.api_key.clone()
        } else {
            String::new()
        }
    }

    pub fn dictate(&mut self) -> Result<()> {
        let key = self.api_key();
        if self.create.dictating {
            self.create.dictating = false;
            self.ui_revision += 1;
            let take = self.engine.stop_recording().context("Dictée vide.")?;
            let speech = take.buffer.slice(0., 15.);
            return self.begin("Transcription de la consigne…", move || {
                crate::services::speech(key, speech, None)
            });
        }
        ensure!(
            !key.is_empty() || std::env::var_os("OPENAI_API_KEY").is_some(),
            "Clé OpenAI nécessaire pour dicter."
        );
        ensure!(
            self.create.job.is_none() && self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise ou le calcul."
        );
        self.engine.stop();
        self.engine.capture(0)?;
        self.create.dictating = true;
        self.note("Dictée en cours · envoi à GPT à l’arrêt ou après 15 s.");
        Ok(())
    }

    pub fn words(&mut self) -> Result<()> {
        let key = self.api_key();
        let id = self.voice().context("Choisis ta voix.")?.id;
        let (a, b) = self.span();
        let audio = raw(
            &self.doc.project,
            &self.assets.store,
            id,
            (a, b.min(a + 25.)),
        );
        self.begin("Je repère les mots…", move || {
            crate::services::speech(key, audio, Some(a))
        })
    }

    pub fn select_word(&mut self, i: usize) -> Result<()> {
        let j = self.create.first_word.take().unwrap_or_else(|| {
            self.create.first_word = Some(i);
            i
        });
        let a = self
            .create
            .words
            .get(j.min(i))
            .context("Mot introuvable.")?
            .1;
        let b = self
            .create
            .words
            .get(j.max(i))
            .context("Mot introuvable.")?
            .2;
        ensure!(b > a, "Choisis un autre mot.");
        self.create.focus = Some((a, b));
        self.engine.seek(a);
        self.ui_revision += 1;
        Ok(())
    }
}
