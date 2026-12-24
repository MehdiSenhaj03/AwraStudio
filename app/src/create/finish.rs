use super::*;

impl Studio {
    pub fn arrange(&mut self, remove: bool) -> Result<()> {
        self.edit_section(remove, None)
    }

    pub fn move_section(&mut self, destination: f64) -> Result<()> {
        self.edit_section(false, Some(destination))
    }

    fn edit_section(&mut self, remove: bool, destination: Option<f64>) -> Result<()> {
        let p = &self.doc.project;
        let (a, z) = self
            .create
            .focus
            .or(p.loop_region)
            .context("Délimite le passage à arranger.")?;
        let d = z - a;
        ensure!(d > 0.02, "Passage trop court.");
        // Every source interval is half-open. The same mapping drives
        // audible clips, alternate takes, markers and timed lyrics.
        let last = f64::INFINITY;
        let (ranges, label, span) = if let Some(at) = destination {
            ensure!(
                at >= 0. && at <= p.duration() + 0.001 && (at < a - 0.01 || at > z + 0.01),
                "Choisis un point d’arrivée en dehors du passage."
            );
            if at < a {
                (
                    vec![(0., at, 0.), (a, z, at - a), (at, a, d), (z, last, 0.)],
                    "Déplacer le passage",
                    ((at - 1.).max(0.), at + d + 1.),
                )
            } else {
                (
                    vec![(0., a, 0.), (z, at, -d), (a, z, at - z), (at, last, 0.)],
                    "Déplacer le passage",
                    ((at - d - 1.).max(0.), at + 1.),
                )
            }
        } else if remove {
            (
                vec![(0., a, 0.), (z, last, -d)],
                "Retirer ce passage",
                ((a - 1.).max(0.), a + 3.),
            )
        } else {
            (
                vec![(0., a, 0.), (a, z, 0.), (a, z, d), (z, last, d)],
                "Répéter ce passage",
                ((a - 1.).max(0.), z + d),
            )
        };
        let pieces = |c: &Clip| -> Option<Vec<Clip>> {
            let mut out = Vec::new();
            for &(from, to, shift) in &ranges {
                if let Some(mut part) = slice(c, from, to) {
                    part.start += shift;
                    out.push(part);
                }
            }
            if out.len() == 1
                && (out[0].start - c.start).abs() < 1e-8
                && (out[0].length - c.length).abs() < 1e-8
            {
                None
            } else {
                Some(out)
            }
        };
        let mut ops = vec![Op::SetProject {
            field: ProjectField::LoopRegion(None),
        }];
        for t in &p.tracks {
            for c in &t.clips {
                let Some(parts) = pieces(c) else { continue };
                ops.push(Op::RemoveClip {
                    track: t.id,
                    clip: c.id,
                });
                for clip in parts {
                    ops.push(Op::AddClip { track: t.id, clip })
                }
            }
        }
        for (track, c) in &p.takes {
            let Some(parts) = pieces(c) else { continue };
            ops.push(Op::ForgetTake { id: c.id });
            for clip in parts {
                ops.push(Op::SaveTake {
                    track: *track,
                    clip,
                });
            }
        }
        let shifts = |x: f64| {
            ranges
                .iter()
                .filter_map(|&(from, to, shift)| (x >= from && x < to).then_some(x + shift))
                .collect::<Vec<_>>()
        };
        for m in &p.markers {
            let times = shifts(m.time);
            if times == [m.time] {
                continue;
            }
            ops.push(Op::RemoveMarker { id: m.id });
            for time in times {
                ops.push(Op::AddMarker {
                    marker: Marker {
                        id: new_id(),
                        time,
                        name: m.name.clone(),
                    },
                })
            }
        }
        let mut lyrics = Vec::new();
        for s in &p.lyrics {
            let Some(x) = s.start else {
                lyrics.push(s.clone());
                continue;
            };
            for (i, start) in shifts(x).into_iter().enumerate() {
                lyrics.push(LyricSection {
                    id: if i == 0 { s.id } else { new_id() },
                    start: Some(start),
                    ..s.clone()
                });
            }
        }
        let mut timed = lyrics
            .iter()
            .filter(|l| l.start.is_some())
            .cloned()
            .collect::<Vec<_>>();
        timed.sort_by(|x, y| x.start.unwrap().total_cmp(&y.start.unwrap()));
        let mut ordered = timed.into_iter();
        for section in &mut lyrics {
            if section.start.is_some() {
                *section = ordered.next().unwrap();
            }
        }
        if lyrics != p.lyrics {
            for s in &p.lyrics {
                ops.push(Op::RemoveSection { id: s.id });
            }
            for (index, section) in lyrics.into_iter().enumerate() {
                ops.push(Op::AddSection { section, index });
            }
        }
        self.preview(label, ops, span)
    }

    pub fn play_export(&mut self, path: PathBuf) -> Result<()> {
        let sr = self.doc.project.sample_rate;
        ensure!(
            self.recording.is_none()
                && self.create.count.is_none()
                && self.create.preview.is_none(),
            "Termine l’essai ou la prise."
        );
        self.begin("Je relis le fichier exporté…", move || {
            Ok(Output::Playback(studio_dsp::io::load(&path, sr)?))
        })
    }

    pub fn phone(&mut self) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise avant d’écouter le mix."
        );
        if self
            .create
            .preview
            .as_ref()
            .is_some_and(|p| p.tx.ops.is_empty())
        {
            let was_phone = self.create.preview.as_ref().unwrap().phone;
            self.discard_preview();
            if was_phone {
                return Ok(());
            }
        }
        let p = self.create.preview.get_or_insert_with(|| Preview {
            voice: None,
            target_after_keep: None,
            phone: false,
            difference: None,
            project: self.doc.project.clone(),
            revision: self.doc.revision,
            span: (0., self.doc.project.duration().max(0.1)),
            active: true,
            tx: Transaction::new("Téléphone", Actor::User, vec![]),
        });
        p.phone = !p.phone;
        let (active, phone) = (p.active, p.phone);
        self.audition(active);
        self.note(if phone {
            "Simulation mono · graves atténués, médiums en avant."
        } else {
            "Écoute normale."
        });
        Ok(())
    }

    pub fn version(&mut self) -> Result<()> {
        let dir = crate::settings::config_dir().join("Versions").join(format!(
            "{}-{:x}.awra",
            crate::ui::header::sanitize(&self.doc.project.name),
            new_id()
        ));
        let mut d = studio_core::Document::new(self.doc.project.clone());
        d.dir = self.doc.dir.clone();
        ensure!(
            d.project
                .assets
                .keys()
                .all(|id| d.asset_path(id).is_some_and(|p| p.exists())),
            "Des fichiers manquent dans le projet."
        );
        d.save_to(&dir)?;
        self.settings.add_recent(&dir.to_string_lossy());
        self.settings.save();
        self.note(format!("Version sauvegardée dans {}", dir.display()));
        Ok(())
    }

    pub fn find_sections(&mut self) -> Result<()> {
        let p = &self.doc.project;
        let t = p
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Instrumental && !t.mute)
            .or_else(|| self.voice())
            .context("Choisis un morceau.")?;
        let bar = p.beat() * 4.;
        let n = (t.end() / bar).ceil().min(1024.) as usize;
        ensure!(n >= 2, "Il faut au moins deux mesures.");
        // Compute a coarse energy profile from cached peaks, then mark large changes
        // and regular phrase boundaries. All suggested markers remain editable.
        let mut profile = vec![0f64; n];
        for (i, e) in profile.iter_mut().enumerate() {
            for c in &t.clips {
                if let Some(part) = slice(c, i as f64 * bar, (i + 1) as f64 * bar) {
                    if let Some(peaks) = self.assets.peaks.get(&part.asset) {
                        for k in 0..32 {
                            let a = part.offset + part.length * k as f64 / 32.;
                            let (l, r) = peaks.range(a, a + part.length / 32.);
                            *e += l.abs().max(r.abs()) as f64;
                        }
                    }
                }
            }
        }
        let mean = profile.iter().sum::<f64>() / n as f64;
        let mut ops = vec![];
        let mut prev = 0;
        for (i, &e) in profile.iter().enumerate() {
            if i == 0
                || i - prev >= 8
                || (i - prev >= 2 && (e - profile[i - 1]).abs() > mean * 0.36)
            {
                let name = if i == 0 {
                    "Début"
                } else if e > mean * 1.12 {
                    "Refrain ?"
                } else {
                    "Passage"
                };
                if !p
                    .markers
                    .iter()
                    .any(|m| (m.time - i as f64 * bar).abs() < 0.1)
                {
                    ops.push(Op::AddMarker {
                        marker: Marker {
                            id: new_id(),
                            name: name.into(),
                            time: i as f64 * bar,
                        },
                    })
                }
                prev = i;
            }
        }
        if !ops.is_empty() {
            self.commit_ops("Proposer des parties", ops)
        }
        self.note("Repères estimés à partir des variations de niveau et du tempo.");
        Ok(())
    }

    pub fn can_render(&mut self) -> bool {
        let msg = if self.create.preview.is_some() {
            Some("Garde ou abandonne l’essai avant l’export.")
        } else if self.recording.is_some() {
            Some("Termine la prise avant l’export.")
        } else if self.doc.project.duration() <= 0. {
            Some("Ajoute une voix ou une instru.")
        } else if self
            .doc
            .project
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .any(|c| !self.assets.store.contains_key(&c.asset))
        {
            Some("Un fichier audio manque ou se charge encore.")
        } else {
            None
        };
        if let Some(msg) = msg {
            self.toasts.push(msg.into());
            false
        } else {
            true
        }
    }

    pub fn finish_mix(&mut self, style: &str) -> Result<()> {
        use studio_ai::engineer;
        self.discard_preview();
        ensure!(self.can_render(), "Morceau indisponible pour le mix.");
        let mut p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let pm = self.plugins.clone();
        let style = engineer::master_style(style);
        self.begin(
            "Je mesure les voix, équilibre l’instru et vérifie le niveau final…",
            move || {
                let factory =
                    move |slot: &EffectSlot, sr: f64, n: usize| pm.create_detached(slot, sr, n);
                let mut levels = vec![];
                let instrumental_count = p
                    .tracks
                    .iter()
                    .filter(|t| t.kind == TrackKind::Instrumental && !t.mute)
                    .count();
                let mut new_chains = vec![];
                for t in p.tracks.iter().filter(|t| !t.mute && !t.clips.is_empty()) {
                    if t.kind == TrackKind::Adlib && !t.effects.is_empty() {
                        continue;
                    }
                    let Some(b) = graph::render_track(&p, &assets, t.id, true, Some(&factory))
                    else {
                        continue;
                    };
                    let (l, r) = b.lr();
                    let lufs = studio_dsp::loudness::integrated(&[l, r], b.sample_rate);
                    levels.push((t.id, lufs));
                    if t.effects.is_empty() && t.kind == TrackKind::Vocal {
                        let stats = studio_analysis::analyze(&b, true);
                        new_chains.push((
                            t.id,
                            engineer::vocal_chain(
                                Some(&stats),
                                engineer::VocalStyle::Clean,
                                t.kind,
                                p.key,
                                p.minor,
                            ),
                        ));
                    }
                }
                for (id, chain) in new_chains {
                    p.track_mut(id).unwrap().effects = chain;
                }
                for (id, volume, pan) in engineer::balance(&p, &levels) {
                    let t = p.track_mut(id).unwrap();
                    if t.kind == TrackKind::Instrumental && instrumental_count > 1 {
                        continue;
                    }
                    t.volume_db = volume;
                    if t.pan.abs() < 0.001 {
                        t.pan = pan;
                    }
                }
                let existing = p.master.effects.clone();
                let mut gain = 0.;
                let mut measured = (0., 0.);
                for round in 0..3 {
                    p.master.effects = existing.clone();
                    for effect in engineer::master_chain(style, gain) {
                        if !p.master.effects.iter().any(|e| e.kind == effect.kind) {
                            p.master.effects.push(effect);
                        }
                    }
                    let mix = graph::render_project(&p, &assets, Some(&factory));
                    let (l, r) = mix.lr();
                    measured = (
                        studio_dsp::loudness::integrated(&[l, r], mix.sample_rate),
                        studio_dsp::loudness::true_peak_db(&[l, r]),
                    );
                    ensure!(
                        measured.0.is_finite() && measured.0 > -65.,
                        "Aucun signal audible à finaliser."
                    );
                    if round == 2 {
                        break;
                    }
                    gain = (gain + style.target_lufs - measured.0).clamp(0., 20.);
                    if measured.1 > -0.5 {
                        p.master.volume_db -= (measured.1 + 1.).min(12.)
                    }
                }
                Ok(Output::Mix(p.snapshot_mix(), measured.0, measured.1))
            },
        )
    }
}
