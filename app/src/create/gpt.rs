//! One-off services: Suno, and OpenAI for listening to an extract, finding
//! words or dictating (each asked for explicitly, with the user's own key).
use super::*;

impl Studio {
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
            bail!("Ajoute une clé API OpenAI dans les réglages pour faire écouter l’audio.");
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
        let prompt=format!("{prompt}\nDernier essai dans le studio : {}. Intensité actuelle : {:.0} %. L’audio joint est la prise brute.",self.create.recipe,self.create.intensity*100.);
        self.begin("GPT écoute la sélection…", move || {
            crate::services::listen(key, prompt, voice, reference)
        })?;
        Ok(())
    }

    fn api_key(&self) -> String {
        self.settings.openai_key.clone()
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
