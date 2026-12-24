use super::*;
use crate::services::SunoTask;

impl Studio {
    pub fn isolated_project(&self) -> Option<Project> {
        let p = self.create.preview.as_ref()?;
        if p.tx.label == "Courbe de justesse" && p.active {
            let ed = self.pitch_editor()?;
            if !ed.solo && !ed.bypass {
                return None;
            }
            let mut q = p.project.clone();
            if ed.solo {
                q.tracks.retain(|t| t.id == ed.id);
                for t in &mut q.tracks {
                    t.mute = false;
                    t.solo = false;
                }
            }
            if ed.bypass {
                if let Some(t) = q.tracks.iter_mut().find(|t| t.id == ed.id) {
                    for fx in &mut t.effects {
                        if fx.kind == EffectKind::Autotune && fx.param("harmony") == 0. {
                            fx.enabled = false;
                        }
                    }
                }
            }
            return Some(q);
        }
        if self.create.isolated != Some(p.tx.id) || !p.active {
            return None;
        }
        let mut project = p.project.clone();
        project
            .tracks
            .retain(|t| self.doc.project.track(t.id).is_none());
        for t in &mut project.tracks {
            t.mute = false;
            t.solo = false
        }
        Some(project)
    }
    pub fn solo_trial(&mut self) -> Result<()> {
        let p = self
            .create
            .preview
            .as_ref()
            .context("Aucun essai à écouter.")?;
        ensure!(
            p.project
                .tracks
                .iter()
                .any(|t| self.doc.project.track(t.id).is_none()),
            "Aucune nouvelle piste à isoler."
        );
        self.create.isolated = Some(p.tx.id);
        self.play_trial(true);
        self.note("Solo · seules les nouvelles pistes jouent.");
        Ok(())
    }
    pub fn stop_sample(&mut self) {
        self.finish_sample(true);
    }
    pub(crate) fn finish_sample(&mut self, rewind: bool) {
        if self.create.listening.is_some() {
            if rewind && self.engine.is_playing() {
                self.engine.stop_and_return();
            } else {
                self.engine.stop();
            }
            self.rebuild_graph();
            if let Some(p) = &self.create.preview {
                self.listen_loop(Some(p.span));
                if p.active {
                    self.engine.send(Cmd::Bpm(p.project.bpm));
                }
            }
            self.ai_report.clear();
            self.note("Écoute terminée.");
        }
    }
    pub(super) fn cache_sample(&mut self, id: String, b: AudioBuffer) {
        self.create.samples.retain(|(k, _)| *k != id);
        self.create.samples.push((id, std::sync::Arc::new(b)));
        while self.create.samples.len() > 2 {
            self.create.samples.remove(0);
        }
    }
    pub fn listen_suno(&mut self, id: &str, mix: bool) -> Result<()> {
        ensure!(
            self.create.job.is_none() && self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise ou le calcul en cours."
        );
        ensure!(self.dialogue.route != 1, "Le mode Sans Suno est actif.");
        if self
            .create
            .listening
            .as_ref()
            .is_some_and(|(k, m)| k == id && *m == mix)
            && self.engine.is_playing()
        {
            self.stop_sample();
            return Ok(());
        }
        if self.create.samples.iter().any(|(k, _)| k == id) {
            return self.play_sample(id, mix);
        }
        self.stop_sample();
        self.engine.stop();
        let task = SunoTask::Preview(id.into(), mix);
        let sr = self.doc.project.sample_rate;
        self.begin("Chargement de la préécoute Suno…", move || {
            crate::services::suno(task, sr)
        })?;
        self.create.job.as_mut().unwrap().chat = Some("Écoute Suno");
        Ok(())
    }
    pub(super) fn play_sample(&mut self, id: &str, mix: bool) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise avant la préécoute."
        );
        let audio = self
            .create
            .samples
            .iter()
            .find(|(k, _)| k == id)
            .context("Extrait indisponible.")?
            .1
            .clone();
        let t = self.dialogue.current();
        let title = t
            .results
            .iter()
            .chain(&self.create.results)
            .find(|(k, _)| k == id)
            .map_or_else(
                || id.strip_prefix("demo:").unwrap_or("Suno"),
                |(_, n)| n.as_str(),
            );
        let range = if t.library && t.results.iter().any(|(k, _)| k == id) {
            t.range
        } else {
            self.live_scope().range
        };
        let mut project = self.doc.project.clone();
        let mut assets = self.assets.store.clone();
        let start = if mix { range.map_or(0., |r| r.0) } else { 0. };
        let duration = if mix {
            range.map_or(audio.duration(), |(a, z)| (z - a).min(audio.duration()))
        } else {
            audio.duration()
        };
        ensure!(duration > 0., "Extrait vide.");
        if !mix {
            project.tracks.clear();
            project.master = Master::default();
        }
        let mut track = Track::new(title, TrackKind::Instrumental);
        track.solo = project.tracks.iter().any(|t| t.solo);
        let asset = format!("listen-{}", new_id());
        assets.insert(asset.clone(), audio);
        track.clips.push(Clip {
            id: new_id(),
            name: title.into(),
            asset,
            start,
            length: duration,
            offset: 0.,
            gain_db: 0.,
            fade_in: 0.004,
            fade_out: 0.012,
            muted: false,
        });
        project.tracks.push(track);
        let f = crate::studio::factory(&self.plugins);
        let mut g = graph::MixGraph::build(&project, &assets, Some(&f), false);
        g.create_new(&project, &self.engine_slots, Some(&f));
        self.engine_slots = graph::MixGraph::all_slot_ids(&project);
        self.engine.set_graph(g);
        self.engine.send(Cmd::Bpm(project.bpm));
        self.listen_loop(Some((start, start + duration)));
        self.engine.stop();
        self.engine.seek(start);
        self.engine.play();
        self.create.listening = Some((id.into(), mix));
        self.ai_report = format!(
            "{} · {title} · {duration:.1} s",
            if mix { "Avec le morceau" } else { "Solo" }
        );
        self.note(self.ai_report.clone());
        Ok(())
    }
}
