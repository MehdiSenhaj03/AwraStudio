use super::*;

impl Studio {
    /// The headphone mix is separate from the recorded signal. Hear the
    /// previous performance only during the lead-in to a punch.
    pub fn headphone_mix(&self, track: Id) -> Project {
        let mut p = self.doc.project.clone();
        let punch = p.loop_region.map_or(self.rec_start, |r| r.0);
        for t in &mut p.tracks {
            if t.id == track {
                // The live microphone must never inherit the old take's automation.
                // This copy is for monitoring only. Preserve the normal effects.
                for fx in &mut t.effects {
                    fx.pitch_curve.clear();
                    fx.pitch_lanes.clear();
                }
                t.clips.retain_mut(|clip| {
                    clip.length = clip.length.min(punch - clip.start);
                    clip.length > 0.
                });
            }
        }
        p
    }

    pub fn set_monitor_gain(&mut self, db: f64) {
        if !db.is_finite() {
            return;
        }
        self.settings.monitor_gain_db = db.clamp(-48., 24.);
        self.engine
            .send(Cmd::MonitorGainDb(self.settings.monitor_gain_db));
    }

    pub fn toggle_hearing(&mut self) {
        if self.recording.is_some() {
            self.create.mute_input = !self.create.mute_input;
        } else if self.monitor_target().is_some() {
            self.settings.monitor_armed = false;
        } else {
            if !self.engine.has_input() {
                self.ui_actions
                    .push(crate::studio::UiAction::OpenSettings(2));
                self.note("Choisis un micro pour t’entendre.");
                return;
            }
            self.selected = Some(
                self.voice()
                    .map(|t| t.id)
                    .unwrap_or_else(|| self.new_track(TrackKind::Vocal)),
            );
            self.settings.monitor_armed = true;
            self.create.mute_input = false;
        }
        self.ui_revision += 1;
    }

    pub fn volume_track(&self) -> Option<&Track> {
        self.recording
            .and_then(|id| self.doc.project.track(id))
            .or_else(|| self.voice())
    }

    /// The fader is a normal mix edit, even while trying effects. Keep the
    /// private layers at the same relative level without committing the trial.
    pub fn set_voice_level(&mut self, db: f64) -> Result<()> {
        ensure!(db.is_finite(), "Volume invalide.");
        let db = db.clamp(-96., 24.);
        let Some(track) = self.volume_track() else {
            // The very first vocal track is created by Record or M’entendre.
            self.create.next_voice_db = db;
            return Ok(());
        };
        let (id, old) = (track.id, track.volume_db);
        if let Some(p) = &self.create.preview {
            ensure!(
                p.revision == self.doc.revision && p.voice.as_ref().is_some_and(|v| v.source == id),
                "Termine l’essai avant de régler la piste."
            );
        }
        let mut trial = self.create.preview.take();
        let change = Op::SetTrack {
            id,
            field: TrackField::VolumeDb(db),
        };
        let result = self.commit(Transaction::new(
            "Volume de la voix",
            Actor::User,
            vec![change],
        ));
        if let Err(e) = result {
            self.create.preview = trial;
            bail!(e);
        }
        if let Some(p) = &mut trial {
            p.revision = self.doc.revision;
            if let Some(t) = p.project.track_mut(id) {
                t.volume_db = db;
            }
            for op in &mut p.tx.ops {
                if let Op::AddTrack { track, .. } = op {
                    track.volume_db += db - old;
                    if let Some(t) = p.project.track_mut(track.id) {
                        t.volume_db = track.volume_db;
                    }
                    if p.active {
                        self.engine.send(Cmd::Light(Op::SetTrack {
                            id: track.id,
                            field: TrackField::VolumeDb(track.volume_db),
                        }));
                    }
                }
            }
        }
        self.create.preview = trial;
        self.clear_level_match();
        Ok(())
    }

    pub fn clear_level_match(&mut self) {
        if self
            .create
            .preview
            .as_mut()
            .and_then(|p| p.difference.take())
            .is_some()
        {
            self.rebuild_graph();
            self.note("Niveaux réels du mix.");
        }
    }

    pub fn take_ops(&mut self, track: Id, clip: Clip, info: AssetInfo) -> Vec<Op> {
        let mut ops = vec![Op::AddAsset { asset: info }];
        let mut takes = vec![];
        if let Some((a, b)) = self
            .doc
            .project
            .loop_region
            .filter(|(a, b)| b - a > 0.1 && clip.start < *b)
        {
            let first = clip.start.max(a);
            let mut pos = first;
            let mut left = clip.length - (first - clip.start);
            while left > 0.03 && takes.len() < 2048 {
                let length = left.min(b - pos);
                let mut c = clip.clone();
                c.id = new_id();
                c.start = pos;
                c.offset = clip.offset + (clip.length - left);
                c.length = length;
                c.name = format!(
                    "{} · tour {}{}",
                    clip.name,
                    takes.len() + 1,
                    if self.create.stars.contains(&takes.len()) {
                        " ★"
                    } else {
                        ""
                    }
                );
                takes.push(c);
                pos = a;
                left -= length;
            }
        }
        if takes.is_empty() {
            takes.push(clip)
        }
        self.create.stars.clear();
        let chosen = takes
            .iter()
            .rev()
            .find(|c| c.name.ends_with('★'))
            .or_else(|| takes.iter().max_by(|a, b| a.length.total_cmp(&b.length)))
            .unwrap()
            .clone();
        self.create.selected_take = Some(chosen.id);
        for c in takes {
            ops.push(Op::SaveTake { track, clip: c });
        }
        let active = Clip {
            id: new_id(),
            ..chosen
        };
        self.selected_clip = Some((track, active.id));
        self.selected = Some(track);
        ops.extend(place(&self.doc.project, track, active));
        ops
    }

    pub fn use_take(&mut self, id: Id, part: bool) -> Result<()> {
        let (track, clip) = self
            .doc
            .project
            .takes
            .iter()
            .find(|(_, c)| c.id == id)
            .context("Prise introuvable.")?;
        let span = if part {
            self.span()
        } else {
            (clip.start, clip.end())
        };
        let c = slice(clip, span.0, span.1).context("Cette prise ne couvre pas ce passage.")?;
        let span = (c.start, c.end());
        let ops = place(&self.doc.project, *track, c);
        self.selected = Some(*track);
        self.create.selected_take = Some(id);
        self.preview("Montage de prises", ops, span)
    }

    pub fn sing_now(&mut self) {
        if self.create.dictating {
            self.note("Termine la dictée.");
            return;
        }
        if self.create.count.take().is_some() {
            self.engine.stop();
            self.engine.send(Cmd::Metronome(self.settings.metronome));
            self.ui_revision += 1;
            return;
        }
        if self.recording.is_some() {
            self.stop_recording();
            return;
        }
        self.discard_preview();
        if self.engine.input_name.is_none() {
            self.ui_actions
                .push(crate::studio::UiAction::OpenSettings(2));
            self.note("Choisis un micro pour chanter.");
            return;
        }
        self.selected = self.voice().map(|t| t.id);
        self.sync_exclusive(true);
        self.engine.stop();
        let pos = self
            .doc
            .project
            .loop_region
            .map_or(self.engine.position(), |r| r.0);
        self.engine.seek(pos);
        if self.settings.count_in && (pos < 0.001 || self.doc.project.loop_region.is_some()) {
            self.engine.send(Cmd::CountIn(4));
            self.create.count = Some((awra::now_ms() + 60000. / self.doc.project.bpm, 3));
            self.ui_revision += 1;
        } else {
            self.toggle_record()
        }
    }

    pub fn star_take(&mut self) {
        if let Some((a, z)) = self.doc.project.loop_region {
            let n = (self.engine.recording_seconds() / (z - a).max(0.1)) as usize;
            self.create.stars.push(n);
            self.note(format!("Tour {} marqué ★", n + 1));
        }
    }

    fn device_key(&self) -> String {
        format!(
            "{:?}|{}|{}|{}|{}",
            self.engine.input_name,
            self.engine.output_name,
            self.settings.buffer_frames,
            self.engine.device_rate(),
            self.engine.exclusive_asked
        )
    }

    pub fn remember_latency(&mut self, ms: f64) {
        let ms = ms.clamp(0., 300.);
        self.settings.latency_profiles.insert(self.device_key(), ms);
        self.settings.latency_ms = ms;
        self.engine.latency_ms = ms;
    }

    pub fn restore_latency(&mut self) {
        let default = if self.settings.latency_profiles.is_empty() {
            self.settings.latency_ms
        } else {
            20.
        };
        let ms = self
            .settings
            .latency_profiles
            .get(&self.device_key())
            .copied()
            .unwrap_or(default);
        self.engine.latency_ms = ms;
        self.settings.latency_ms = ms;
    }
}
