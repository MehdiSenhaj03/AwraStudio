use super::*;

fn is_layer(fx: &str) -> bool {
    matches!(fx, "double" | "harmony" | "delay" | "space")
}

impl TrialEffect {
    // Update only the slots added by this effect, never earlier effects
    // of the same kind on the user's voice. Keep and playback use the same ops.
    fn apply_level(&self, source: Id, base_db: f64, ops: &mut [Op], mut send: impl FnMut(Op)) {
        use EffectKind::*;
        let m = self.amount;
        let id = self.layer.unwrap_or(source);
        for op in ops {
            let chain = match op {
                Op::AddTrack { track, .. } if track.id == id => {
                    if is_layer(&self.mode) {
                        track.volume_db = base_db + 20. * (m * 0.8).log10();
                        send(Op::SetTrack {
                            id,
                            field: TrackField::VolumeDb(track.volume_db),
                        });
                    }
                    &mut track.effects
                }
                Op::SetChain {
                    target: Target::Track(t),
                    chain,
                } if *t == id => chain,
                _ => continue,
            };
            for full in &self.slots {
                let Some(slot) = chain.iter_mut().find(|s| s.id == full.id) else {
                    continue;
                };
                for (key, value) in &full.params {
                    let v = match (self.mode.as_str(), &full.kind, key.as_str()) {
                        ("clean" | "harmony", _, _) => continue,
                        ("double", Doubler, "width") => m,
                        ("delay", Delay, "feedback") => 0.22 + 0.35 * m,
                        ("space", Reverb, "size") => 0.45 + 0.5 * m,
                        ("double" | "delay" | "space", _, _) => continue,
                        (_, Autotune, "amount") | (_, Delay | Reverb | Doubler, "mix") => value * m,
                        ("match", Eq, k) if k.ends_with("_gain") => value * m,
                        _ => continue,
                    };
                    slot.params.insert(key.clone(), v);
                    send(Op::SetParam {
                        target: Target::Track(id),
                        slot: slot.id,
                        param: key.clone(),
                        value: v,
                    });
                }
            }
        }
    }
}

impl Studio {
    pub fn reference(&self) -> Option<&Reference> {
        self.doc
            .project
            .references
            .iter()
            .find(|r| Some(r.id) == self.create.ref_id)
            .or_else(|| self.doc.project.references.last())
    }

    pub fn sample(&self) -> Result<AudioBuffer> {
        let r = self.reference().context("Ajoute un exemple audio.")?;
        let b = self
            .assets
            .store
            .get(&r.asset)
            .context("Chargement de l’exemple…")?;
        let (a, z) = self
            .create
            .ref_view
            .or(r.range)
            .unwrap_or((0., b.duration().min(8.)));
        ensure!(
            z > a && a >= 0. && z <= b.duration() + 0.01,
            "Extrait invalide."
        );
        Ok(b.slice(a, (z - a).min(25.)))
    }

    pub fn set_example(&mut self, a: f64, z: f64) -> Result<()> {
        let mut r = self.reference().context("Choisis un exemple.")?.clone();
        ensure!(a >= 0. && z > a, "Place la fin après le début.");
        r.range = Some((a, z));
        self.create.ref_view = None;
        self.commit_ops(
            "Délimiter l’exemple",
            vec![
                Op::RemoveReference { id: r.id },
                Op::AddReference { reference: r },
            ],
        );
        Ok(())
    }

    pub fn play_example(&mut self) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise avant d’écouter l’exemple."
        );
        self.discard_preview();
        let r = self.reference().context("Choisis un exemple.")?;
        let info = self
            .doc
            .project
            .assets
            .get(&r.asset)
            .context("Fichier indisponible.")?;
        let range = self
            .create
            .ref_view
            .or(r.range)
            .unwrap_or((0., info.duration.min(8.)));
        let mut q = Project::new("Exemple");
        q.sample_rate = self.doc.project.sample_rate;
        let mut t = Track::new("Exemple", TrackKind::Audio);
        t.clips.push(audio_clip(info, 0.));
        q.tracks.push(t);
        let tx = Transaction::new("Écoute de la référence", Actor::User, vec![]);
        self.create.preview = Some(Preview {
            voice: None,
            target_after_keep: None,
            phone: false,
            difference: None,
            project: q,
            revision: self.doc.revision,
            span: range,
            active: true,
            tx,
        });
        self.audition(true);
        Ok(())
    }

    pub fn voice_trial(&self) -> Option<&VoiceTrial> {
        let v = self.create.preview.as_ref()?.voice.as_ref()?;
        (self.voice()?.id == v.source && self.span() == v.span).then_some(v)
    }

    pub fn trial_levels(&self) -> Vec<(String, f64)> {
        self.voice_trial()
            .map(|v| {
                v.effects
                    .iter()
                    .map(|e| (e.mode.clone(), e.amount))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn toggle_fx(&mut self, mode: &str) -> Result<()> {
        let mut levels = self.trial_levels();
        if let Some(i) = levels.iter().position(|(name, _)| name == mode) {
            levels.remove(i);
        } else if is_layer(mode) {
            levels.push((mode.into(), 0.45));
        } else {
            levels.retain(|(name, _)| is_layer(name));
            levels.insert(0, (mode.into(), 1.));
        }
        if levels.is_empty() {
            self.discard_preview();
            return Ok(());
        }
        self.try_levels(levels)
    }

    pub fn set_fx_level(&mut self, mode: &str, value: f64) -> Result<()> {
        let p = self.create.preview.as_mut().context("Choisis un effet.")?;
        let trial = p.voice.as_mut().context("Choisis un effet vocal.")?;
        let fx = trial
            .effects
            .iter_mut()
            .find(|e| e.mode == mode)
            .context("Effet absent.")?;
        let base = p
            .project
            .track(trial.source)
            .context("Piste absente.")?
            .volume_db;
        fx.amount = value.clamp(0.01, 1.);
        fx.apply_level(trial.source, base, &mut p.tx.ops, |op| {
            // The slot and the track belong to this exact private project.
            let _ = op.apply(&mut p.project);
            if p.active {
                self.engine.send(Cmd::Light(op));
            }
        });
        let restart = !p.active || !self.engine.is_playing();
        self.clear_level_match();
        if restart {
            self.audition(true);
        }
        Ok(())
    }

    pub fn chat_fx(&mut self, mode: &str) -> Result<()> {
        let sc = self.chat_scope();
        let ids = self.chat_voices();
        ensure!(!ids.is_empty(), "Sélectionne une voix.");
        let saved = (self.selected, self.create.focus);
        let span = sc.range.unwrap_or((0., self.doc.project.duration()));
        self.create.focus = Some(span);
        let result = (|| {
            if ids.len() == 1 {
                self.selected = Some(ids[0]);
                return self.voice_fx(mode);
            }
            let mut ops = vec![];
            for id in &ids {
                self.selected = Some(*id);
                let t = self.voice().context("Voix manquante")?;
                for fx in mode.split('+') {
                    let (_, mut changes, slots) = self.voice_ops(fx)?;
                    let layer = changes.iter().find_map(|op| {
                        if let Op::AddTrack { track, .. } = op {
                            Some(track.id)
                        } else {
                            None
                        }
                    });
                    TrialEffect {
                        mode: fx.into(),
                        amount: self.create.intensity,
                        layer,
                        slots,
                    }
                    .apply_level(*id, t.volume_db, &mut changes, |_| {});
                    ops.extend(changes);
                }
            }
            self.preview(&format!("{} voix · {}", ids.len(), mode), ops, span)
        })();
        (self.selected, self.create.focus) = saved;
        result
    }
    pub fn voice_fx(&mut self, mode: &str) -> Result<()> {
        self.try_levels(
            mode.split('+')
                .map(|fx| (fx.to_owned(), self.create.intensity))
                .collect(),
        )
    }

    pub fn try_levels(&mut self, levels: Vec<(String, f64)>) -> Result<()> {
        let t = self.voice().context("Enregistre ou importe ta voix.")?;
        let (a, z) = self.span();
        let mut trial = VoiceTrial {
            source: t.id,
            span: (a, z),
            effects: vec![],
        };
        let mut labels = Vec::new();
        let mut ops = Vec::new();
        let mut tail = 0.;
        let mut primary = false;
        let mut target = None;
        for (fx, amount) in levels.into_iter().take(5) {
            if trial.effects.iter().any(|e| e.mode == fx) {
                continue;
            }
            let (label, mut changes, slots) = self.voice_ops(&fx)?;
            let layer = changes.iter().find_map(|op| match op {
                Op::AddTrack { track, .. } => Some(track.id),
                _ => None,
            });
            if is_layer(&fx) {
                tail = 1.5;
            } else {
                ensure!(
                    !primary,
                    "Choisis un seul traitement principal pour cette voix."
                );
                primary = true;
                target = layer;
            }
            let effect = TrialEffect {
                mode: fx,
                amount: amount.clamp(0.01, 1.),
                layer,
                slots,
            };
            effect.apply_level(t.id, t.volume_db, &mut changes, |_| {});
            trial.effects.push(effect);
            labels.push(label);
            ops.extend(changes);
        }
        self.preview(&labels.join(" + "), ops, (a, (z + tail).min(a + 60.)))?;
        self.create.recipe = trial
            .effects
            .iter()
            .map(|e| e.mode.as_str())
            .collect::<Vec<_>>()
            .join("+");
        self.create.voice_tab = 0;
        if let Some(p) = &mut self.create.preview {
            p.target_after_keep = target;
            p.voice = Some(trial);
        }
        Ok(())
    }

    fn voice_ops(&self, mode: &str) -> Result<(&'static str, Vec<Op>, Vec<EffectSlot>)> {
        self.build_voice_ops(mode, None)
    }
    pub fn rack_trial(&self) -> Option<&RackTrial> {
        let p = self.create.preview.as_ref()?;
        self.create.rack.as_ref().filter(|r| r.tx == p.tx.id)
    }
    pub fn set_rack_level(&mut self, step: usize, param: &str, value: f64) -> Result<()> {
        let p = self.create.preview.as_mut().context("Relance l’essai")?;
        let rack = self
            .create
            .rack
            .as_mut()
            .filter(|r| r.tx == p.tx.id)
            .context("Essai terminé")?;
        let settings = rack.chain[step]
            .as_object_mut()
            .and_then(|o| o.values_mut().next())
            .context("Effet absent")?;
        let ids = rack.ids.iter().map(|row| row[step]).collect::<Vec<_>>();
        let mut updates = vec![];
        for op in &mut p.tx.ops {
            let (id, chain) = match op {
                Op::SetChain {
                    target: Target::Track(id),
                    chain,
                } => (*id, chain),
                Op::AddTrack { track, .. } => (track.id, &mut track.effects),
                _ => continue,
            };
            for slot in chain.iter_mut().filter(|s| ids.contains(&s.id)) {
                let spec = studio_core::effects::param_spec(&slot.kind, param)
                    .context("Réglage indisponible")?;
                let value = spec.clamp(value);
                updates.push(Op::SetParam {
                    target: Target::Track(id),
                    slot: slot.id,
                    param: param.into(),
                    value,
                });
                slot.params.insert(param.into(), value);
                settings[param] = serde_json::json!(value);
            }
        }
        for op in updates {
            op.apply(&mut p.project)?;
            if p.active {
                self.engine.send(Cmd::Light(op));
            }
        }
        let restart = !p.active || !self.engine.is_playing();
        self.clear_level_match();
        if restart {
            self.audition(true);
        }
        Ok(())
    }
    pub fn try_rack(&mut self, id: &str, chain: &serde_json::Value) -> Result<()> {
        let chain = if chain.is_null() {
            crate::bank::chain(id)?
        } else {
            chain.clone()
        };
        let p = &self.doc.project;
        let slots = crate::bank::slots(&chain, p.key, p.minor)?;
        let name = slots
            .iter()
            .map(|x| studio_core::effects::display_name(&x.kind))
            .collect::<Vec<_>>()
            .join(" + ");
        let mut ops = vec![];
        let ids = self
            .dialogue
            .scope
            .as_ref()
            .map(|sc| sc.ids.clone())
            .filter(|ids| !ids.is_empty())
            .unwrap_or_else(|| self.voice().map(|t| vec![t.id]).unwrap_or_default());
        ensure!(!ids.is_empty(), "Sélectionne la piste à traiter.");
        let mut trial_ids = vec![];
        for id in ids {
            let mut chain = slots.clone();
            for effect in &mut chain {
                effect.id = new_id();
            }
            trial_ids.push(chain.iter().map(|x| x.id).collect());
            let (_, changes, _) = self.build_voice_ops("rack", Some((id, chain)))?;
            ops.extend(changes);
        }
        self.preview(&name, ops, self.span())?;
        self.create.rack = Some(RackTrial {
            tx: self.create.preview.as_ref().unwrap().tx.id,
            chain,
            ids: trial_ids,
        });
        self.note(format!("En écoute · {name}"));
        Ok(())
    }
    fn build_voice_ops(
        &self,
        mode: &str,
        custom: Option<(Id, Vec<EffectSlot>)>,
    ) -> Result<(&'static str, Vec<Op>, Vec<EffectSlot>)> {
        use EffectKind::*;
        let p = &self.doc.project;
        let t = match custom.as_ref() {
            Some((id, _)) => p.track(*id).context("Piste absente")?,
            None => self.voice().context("Enregistre ou importe ta voix.")?,
        };
        let (a, z) = self.span();
        let mut clips: Vec<_> = t
            .clips
            .iter()
            .filter(|c| !c.muted)
            .filter_map(|c| slice(c, a, z))
            .collect();
        ensure!(!clips.is_empty(), "Il n’y a pas de voix à cet endroit.");
        // Build once at full intensity so dragging the slider never repeats analysis.
        let tune = |speed, amount| {
            EffectSlot::new(Autotune)
                .with("amount", amount)
                .with("speed", speed)
                .with("key", p.key.unwrap_or(0) as f64)
                .with(
                    "scale",
                    if p.key.is_none() {
                        2.
                    } else if p.minor {
                        1.
                    } else {
                        0.
                    },
                )
        };
        let send = is_layer(mode);
        let mut chain = match mode {
            "rack" => custom.context("Chaîne absente")?.1,
            "harmony" => {
                vec![tune(0.82, 0.84).with("harmony", if p.key.is_some() { 2. } else { 3. })]
            }
            "double" => {
                vec![EffectSlot::new(Doubler).with("mix", 1.).with("width", 1.)]
            }
            "delay" => {
                vec![EffectSlot::new(Delay)
                    .with("mix", 1.)
                    .with("feedback", 0.57)]
            }
            "space" => {
                vec![EffectSlot::new(Reverb).with("mix", 1.).with("size", 0.95)]
            }
            "natural" => vec![tune(0.34, 0.8)],
            "tune" => vec![tune(0.99, 1.)],
            "melody" => vec![
                tune(0.76, 1.),
                EffectSlot::new(Delay).with("mix", 0.2),
                EffectSlot::new(Reverb).with("mix", 0.24),
            ],
            "match" => {
                let r = studio_analysis::analyze(&self.sample()?, true);
                let v = studio_analysis::analyze(
                    &raw(p, &self.assets.store, t.id, (a, z.min(a + 20.))),
                    true,
                );
                let recipe = studio_analysis::reference::match_reference(&v, &r);
                let mut eq = EffectSlot::new(Eq);
                for (name, value) in recipe.eq {
                    eq = eq.with(&name, value);
                }
                let mut slots = vec![eq];
                if let Some(s) = recipe.autotune_speed {
                    slots.push(tune(s, recipe.autotune_amount.unwrap_or(0.7)))
                }
                if let Some(w) = recipe.doubler_mix {
                    slots.push(EffectSlot::new(Doubler).with("mix", w))
                }
                slots.push(
                    EffectSlot::new(Reverb)
                        .with("mix", recipe.reverb_mix.unwrap_or(0.1))
                        .with("size", recipe.reverb_size.unwrap_or(0.4)),
                );
                slots
            }
            "clean" => studio_ai::engineer::vocal_chain(
                None,
                studio_ai::engineer::VocalStyle::Clean,
                t.kind,
                p.key,
                p.minor,
            ),
            _ => bail!("Effet indisponible."),
        };
        let label = match mode {
            "rack" => "Voix traitée",
            "harmony" => "Harmonie",
            "delay" => "Écho",
            "double" => "Voix doublée",
            "space" => "Espace",
            "match" => "Couleur de l’exemple",
            "natural" => "Justesse naturelle",
            "tune" => "Autotune marqué",
            "melody" => "Voix mélodique",
            _ => "Voix propre",
        };
        // A new vocal style must keep the manually edited targets.
        if !send {
            if let (Some(old), Some(new)) = (
                t.effects
                    .iter()
                    .find(|f| f.kind == Autotune && !f.pitch_curve.is_empty()),
                chain
                    .iter_mut()
                    .find(|f| f.kind == Autotune && f.param("harmony") == 0.),
            ) {
                new.pitch_curve = old.pitch_curve.clone();
                new.pitch_lanes = old.pitch_lanes.clone();
            }
        }
        let slots = chain.clone();
        let mut ops = vec![];
        if !send && t.clips.iter().all(|c| c.start >= a && c.end() <= z) {
            let mut old = t.effects.clone();
            if chain.iter().any(|e| e.kind == Autotune) {
                old.retain(|e| e.kind != Autotune)
            }
            old.append(&mut chain);
            ops.push(Op::SetChain {
                target: Target::Track(t.id),
                chain: old,
            });
        } else {
            let mut layer = Track::new(
                label,
                if mode == "rack" {
                    t.kind
                } else {
                    TrackKind::Adlib
                },
            );
            layer.pan = t.pan;
            layer.solo = t.solo;
            layer.volume_db = t.volume_db;
            if !send {
                ops = crate::edit::make_room(p, t.id, a, z, 0);
                for fx in &t.effects {
                    if fx.kind == Autotune && chain.iter().any(|e| e.kind == Autotune) {
                        continue;
                    }
                    let mut fx = fx.clone();
                    fx.id = new_id();
                    layer.effects.push(fx);
                }
            }
            layer.effects.append(&mut chain);
            layer.clips.append(&mut clips);
            ops.push(Op::AddTrack {
                track: layer,
                index: p.track_index(t.id).unwrap_or(0) + 1,
            });
        }
        Ok((label, ops, slots))
    }

    pub fn lock_phrase(&mut self, clear: bool) -> Result<()> {
        let id = self.voice().context("Choisis une voix.")?.id;
        self.discard_preview();
        if clear {
            self.create.locked.retain(|(track, _, _)| *track != id);
            self.note("Toute cette voix peut être recalée.");
        } else {
            let (a, b) = self.span();
            ensure!(b - a > 0.01, "Choisis un passage.");
            let lock = (id, a, b);
            if !self.create.locked.contains(&lock) {
                self.create.locked.push(lock)
            }
            self.note(format!("De {a:.2} à {b:.2} s, le recalage gardera ton placement. Choisis maintenant la zone à corriger."));
        }
        Ok(())
    }

    pub fn mark_beat(&mut self) -> Result<()> {
        let mut ops = Vec::new();
        let at = self.engine.position();
        for marker in self
            .doc
            .project
            .markers
            .iter()
            .filter(|m| m.name == "Premier temps")
        {
            ops.push(Op::RemoveMarker { id: marker.id });
        }
        ops.push(Op::AddMarker {
            marker: Marker {
                id: new_id(),
                name: "Premier temps".into(),
                time: at,
            },
        });
        self.commit_ops("Placer le premier temps", ops);
        self.note(format!(
            "Le recalage suivra la pulsation à partir de {at:.2} s."
        ));
        Ok(())
    }

    pub fn timing(&mut self, guide: bool) -> Result<()> {
        self.align_phrase(guide, false)
    }

    pub fn align_phrase(&mut self, guide: bool, together: bool) -> Result<()> {
        let id = self.voice().context("Sélectionne ta voix.")?.id;
        let p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let r = self.span();
        ensure!(
            r.1 - r.0 < 600.,
            "Choisis un passage de moins de dix minutes."
        );
        let guide = if guide {
            let c = &p
                .takes
                .iter()
                .find(|(_, c)| Some(c.id) == self.create.guide)
                .context("Épingle une prise guide.")?
                .1;
            let mut t = Track::new("Guide", TrackKind::Vocal);
            t.clips.push(c.clone());
            Some(t)
        } else {
            None
        };
        let strength = self.create.intensity;
        let mut locks: Vec<_> = self
            .create
            .locked
            .iter()
            .filter(|(track, _, _)| *track == id)
            .map(|&(_, a, b)| (a.max(r.0), b.min(r.1)))
            .filter(|(a, b)| b > a)
            .collect();
        locks.sort_by(|x, y| x.0.total_cmp(&y.0));
        self.begin("Je compare les départs de phrases…", move || {
            let mut q = p.clone();
            let voice = raw(&p, &assets, id, r);
            let times = rhythm::attacks(&voice);
            ensure!(!times.is_empty(), "Aucune attaque détectée sur cette voix.");
            let g = guide.map(|t| {
                let gid = t.id;
                q.tracks.push(t);
                rhythm::attacks(&raw(&q, &assets, gid, r))
            });
            let beat = 60. / p.bpm.clamp(30., 240.);
            let phase = p
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Instrumental && !t.mute)
                .max_by_key(|t| t.name.contains("Batterie"))
                .map_or(-r.0, |t| {
                    let a = rhythm::attacks(&raw(&p, &assets, t.id, r));
                    if a.len() < 4 {
                        -r.0
                    } else {
                        rhythm::phase(&a, beat)
                    }
                });
            let phase = p
                .markers
                .iter()
                .find(|m| m.name == "Premier temps")
                .map_or(phase, |m| m.time - r.0);
            // Warp each unlocked island independently. Keep the original media
            // (including its clip gain and offsets) under the locked phrases.
            let mut start = r.0;
            let mut n = 0;
            let mut parts = Vec::new();
            for (end, resume) in locks.into_iter().chain([(r.1, r.1)]) {
                if end - start > 0.15 {
                    let offset = start - r.0;
                    let local = |v: &[f64]| {
                        v.iter()
                            .map(|t| t - offset)
                            .filter(|t| *t >= 0. && *t < end - start)
                            .collect::<Vec<_>>()
                    };
                    let guide = g.as_deref().map(local);
                    let points = rhythm::anchors(
                        &local(&times),
                        end - start,
                        beat,
                        phase - offset,
                        guide.as_deref(),
                        strength,
                    );
                    let mut points = points;
                    if together && points.len() >= 3 {
                        // Shift every attack by the same amount, stretching only
                        // the space before the first and after the last.
                        let last = points.len() - 2;
                        let delta = (points[1].1 - points[1].0)
                            .clamp(-0.4 * points[1].0, 0.4 * (end - start - points[last].0));
                        for (x, y) in &mut points[1..=last] {
                            *y = *x + delta;
                        }
                    }
                    let edits = points.iter().filter(|(x, y)| (x - y).abs() > 0.008).count();
                    if edits > 0 {
                        n += edits;
                        parts.push((
                            start,
                            rhythm::warp(&voice.slice(offset, end - start), &points),
                        ));
                    }
                }
                start = start.max(resume);
            }
            ensure!(n > 0, "Aucun décalage net. Ta prise reste telle quelle.");
            Ok(Output::Timing(id, r, parts, n))
        })
    }
}
