use super::*;

impl Studio {
    pub(super) fn listen_loop(&self, range: Option<(f64, f64)>) {
        let sr = self.doc.project.sample_rate as f64;
        self.engine.send(Cmd::Loop(
            range.map(|(a, b)| ((a * sr).round() as i64, (b * sr).round() as i64)),
        ));
    }

    pub fn restore_loop(&self) {
        self.listen_loop(self.doc.project.loop_region)
    }

    pub fn loop_clip(&self) -> Option<(f64, f64)> {
        let (track, id) = self.selected_clip?;
        if self.selected != Some(track) {
            return None;
        }
        let clip = self.doc.project.track(track)?.clip(id)?;
        Some((clip.start, clip.end()))
    }

    pub fn quick_loop(&mut self, bars: Option<u32>) {
        if self.recording.is_some() || self.create.count.is_some() || bars == Some(0) {
            return;
        }
        let bar = self.doc.project.beat() * 4.;
        let a = (self.engine.position() / bar + 1e-8).floor() * bar;
        let region = match bars {
            Some(n) => Some((a, a + bar * n as f64)),
            None if self.doc.project.loop_region.is_some() => None,
            None => Some(
                self.loop_clip()
                    .or(self.create.focus)
                    .unwrap_or((a, a + 4. * bar)),
            ),
        };
        self.discard_preview();
        self.set_loop(region);
    }

    pub fn set_loop(&mut self, r: Option<(f64, f64)>) {
        if self.recording.is_some() {
            return;
        }
        self.create.focus = None;
        self.selected_clip = None;
        self.commit_ops(
            "Choisir le passage",
            vec![Op::SetProject {
                field: ProjectField::LoopRegion(r),
            }],
        );
        if let Some((a, _)) = r {
            self.seek(a)
        }
    }

    pub fn preview(&mut self, label: &str, ops: Vec<Op>, span: (f64, f64)) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.create.count.is_none(),
            "Termine ta prise avant l’essai."
        );
        ensure!(
            !ops.is_empty() && span.1 > span.0,
            "Sélectionne un passage audible."
        );
        let tx = Transaction::new(label, Actor::User, ops);
        let mut project = self.doc.project.clone();
        tx.apply(&mut project)?;
        self.release_staged(Some(&project));
        self.create.preview = Some(Preview {
            voice: None,
            target_after_keep: None,
            phone: false,
            difference: None,
            revision: self.doc.revision,
            active: true,
            project,
            tx,
            span,
        });
        self.audition(true);
        self.note(label);
        Ok(())
    }

    pub fn match_level(&mut self) -> Result<()> {
        let preview = self.create.preview.as_mut().context("Choisis un essai.")?;
        if preview.difference.take().is_some() {
            self.rebuild_graph();
            self.note("Niveaux réels du mix.");
            return Ok(());
        }
        let (start, end) = preview.span;
        let end = end.min(start + 20.);
        let trial = preview.project.clone();
        let original = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let pm = self.plugins.clone();
        self.begin("Je mesure les deux versions…",move || {
            let factory = move |slot: &EffectSlot, sr: f64, n: usize| pm.create_detached(slot, sr, n);
            let level = |p:&Project| {
                let b = graph::render_range(p, &assets, Some(&factory), start, end);
                let (l,r) = b.lr();
                studio_dsp::loudness::integrated(&[l,r], b.sample_rate)
            };
            let (before,after) = (level(&original),level(&trial));
            ensure!(before > -70. && after > -70. && before.is_finite() && after.is_finite(), "Sélectionne un passage audible d’au moins une demi-seconde dans les deux versions.");
            Ok(Output::Matched(after-before))
        })
    }

    pub fn audition(&mut self, on: bool) {
        self.create.isolated = None;
        self.play_trial(on);
    }
    pub(super) fn play_trial(&mut self, on: bool) {
        let Some(p) = self.create.preview.as_mut() else {
            return;
        };
        p.active = on;
        let (a, b) = p.span;
        let bpm = if on {
            p.project.bpm
        } else {
            self.doc.project.bpm
        };
        self.rebuild_graph();
        self.engine.send(Cmd::Bpm(bpm));
        self.listen_loop(Some((a, b)));
        if !self.engine.is_playing() || self.engine.position() < a || self.engine.position() >= b {
            self.engine.seek(a);
        }
        self.engine.play();
        self.ui_revision += 1;
    }

    pub fn discard_preview(&mut self) {
        self.stop_sample();
        self.create.isolated = None;
        self.release_staged(None);
        if self.create.preview.take().is_some() {
            self.engine.stop();
            self.engine.send(Cmd::Bpm(self.doc.project.bpm));
            self.restore_loop();
            self.rebuild_graph();
            self.note("");
        }
    }

    pub fn keep(&mut self) -> Result<()> {
        ensure!(
            self.create
                .preview
                .as_ref()
                .is_some_and(|p| !p.tx.ops.is_empty()),
            "Ceci est une écoute seule."
        );
        // A draft may have moved since audition. Materialize only the chosen
        // audio, in the current folder. A write failure leaves the trial open.
        for (id, bytes) in &self.create.staged {
            let (stored, _) = self.doc.store_asset_bytes(bytes, "wav")?;
            ensure!(&stored == id, "Le fichier de l’essai a changé.");
        }
        let p = self
            .create
            .preview
            .take()
            .context("Aucun essai à garder.")?;
        self.engine.stop();
        self.restore_loop();
        self.rebuild_graph();
        ensure!(p.revision == self.doc.revision, "Le morceau a changé.");
        let files: Vec<_> =
            p.tx.ops
                .iter()
                .filter_map(|op| {
                    if let Op::AddAsset { asset } = op {
                        Some(asset.clone())
                    } else {
                        None
                    }
                })
                .collect();
        let saved = p.voice.as_ref().map(|_| p.tx.label.clone());
        let pitch = p.tx.label == "Courbe de justesse";
        self.commit(p.tx).map_err(anyhow::Error::msg)?;
        if pitch {
            if let Some(ed) = self.create.pitch.as_mut() {
                ed.source_fx = self
                    .doc
                    .project
                    .track(ed.id)
                    .and_then(|t| {
                        t.effects.iter().find(|f| {
                            f.enabled && f.kind == EffectKind::Autotune && f.param("harmony") == 0.
                        })
                    })
                    .cloned();
                ed.initial = ed.lane.clone();
                ed.original = ed.regions.clone();
                ed.clear_history();
            }
        }
        if let Some(track) = p.target_after_keep {
            self.selected = Some(track);
            self.selected_clip = None;
        }
        self.create.staged.clear();
        self.engine.send(Cmd::Bpm(self.doc.project.bpm));
        if let Some(session) = &self.session {
            for i in files {
                if let Some(path) = self.doc.asset_path(&i.id) {
                    if let Ok(bytes) = std::fs::read(path) {
                        session.share_asset(&i.id, &i.file, std::sync::Arc::new(bytes));
                    }
                }
            }
        }
        if let Some(name) = saved {
            self.note(format!(
                "Appliqué · {name}. Tu peux annuler ou commencer un nouvel essai."
            ));
        } else {
            self.note("Version gardée · tu peux toujours annuler.");
        }
        self.save_draft();
        Ok(())
    }

    pub(super) fn cache_audio(&mut self, name: &str, b: AudioBuffer) -> Result<AssetInfo> {
        let bytes = studio_dsp::io::wav_bytes(&b, studio_dsp::io::WavFormat::Pcm24)?;
        let (id, file) = studio_core::Document::asset_identity(&bytes, "wav");
        let info = AssetInfo {
            id,
            file,
            name: name.into(),
            kind: AssetKind::Render,
            duration: b.duration(),
            sample_rate: b.sample_rate,
            channels: b.channel_count() as u16,
            author: Some(self.settings.user_name.clone()),
        };
        if !self.doc.project.assets.contains_key(&info.id) {
            self.create.staged.insert(info.id.clone(), bytes);
        }
        self.assets.insert(&info.id, b);
        Ok(info)
    }

    pub fn release_staged(&mut self, keep: Option<&Project>) {
        self.create.staged.retain(|id, _| {
            if keep.is_some_and(|p| p.assets.contains_key(id)) {
                return true;
            }
            if !self.doc.project.assets.contains_key(id) {
                self.assets.store.remove(id);
                self.assets.peaks.remove(id);
                self.assets.loaded_at.remove(id);
            }
            false
        });
    }
}
