use super::*;

impl Studio {
    pub fn generate(&mut self, follow: bool) -> Result<()> {
        let p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let id = if follow {
            Some(
                self.voice()
                    .context("Chante une mélodie pour la guider.")?
                    .id,
            )
        } else {
            None
        };
        let span = self.span();
        let v = self.create.variant;
        self.create.variant += 1;
        let steps = self.create.steps;
        let words = self.create.brief.to_lowercase();
        self.begin(
            "Je prépare le piano, la basse et le rythme…",
            move || {
                let analysis = id.map(|t| {
                    studio_analysis::analyze(
                        &raw(&p, &assets, t, (span.0, span.1.min(span.0 + 25.))),
                        false,
                    )
                });
                let (key, mut minor) = analysis
                    .as_ref()
                    .and_then(|a| a.key)
                    .unwrap_or((p.key.unwrap_or(9), p.key.is_none() || p.minor));
                if words.contains("joyeu") || words.contains("majeur") {
                    minor = false
                }
                if words.contains("triste") || words.contains("mineur") {
                    minor = true
                }
                let bpm = words
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|s| s.parse::<u16>().ok())
                    .find(|n| (48..=200).contains(n))
                    .map(f64::from)
                    .or_else(|| analysis.as_ref().and_then(|a| a.tempo_bpm.map(f64::from)))
                    .unwrap_or(p.bpm)
                    .clamp(48., 200.);
                let bars = ((p.duration() * bpm / 240.).ceil() as usize).clamp(8, 64);
                let mut tracks = vec![];
                for (name, mut notes) in backing::score(bars, key, minor, v, steps) {
                    if (name == "Batterie" && words.contains("sans batterie"))
                        || (name == "Basse" && words.contains("sans basse"))
                    {
                        continue;
                    }
                    if name == "Batterie" && words.contains("refrain") {
                        notes.retain(|n| n.beat >= 16.)
                    }
                    tracks.push((
                        name.into(),
                        backing::synth(p.sample_rate, bpm, bars as f64 * 4., &notes),
                    ));
                }
                Ok(Output::Audio(tracks, Some((bpm, key, minor))))
            },
        )
    }

    pub(super) fn backing_preview(
        &mut self,
        tracks: Vec<(String, AudioBuffer)>,
        meta: Option<(f64, u8, bool)>,
    ) -> Result<()> {
        let mut ops = vec![];
        let mut z = 0f64;
        if let Some((bpm, k, m)) = meta {
            for field in [
                ProjectField::Bpm(bpm),
                ProjectField::Key(Some(k)),
                ProjectField::Minor(m),
            ] {
                ops.push(Op::SetProject { field })
            }
        }
        for t in self
            .doc
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Instrumental && !t.mute)
        {
            ops.push(Op::SetTrack {
                id: t.id,
                field: TrackField::Mute(true),
            });
        }
        for (i, (name, b)) in tracks.into_iter().enumerate() {
            z = z.max(b.duration());
            let info = self.cache_audio(&name, b)?;
            let mut t = Track::new(&name, TrackKind::Instrumental);
            t.color = ["#de9d43", "#54bea6", "#a58ce4"][i % 3].into();
            t.clips.push(audio_clip(&info, 0.));
            ops.push(Op::AddAsset { asset: info });
            ops.push(Op::AddTrack { track: t, index: i });
        }
        self.preview("Nouvelle instru", ops, (0., z))?;
        self.note("Écoute avec ta voix. L’ancienne instru reste disponible.");
        Ok(())
    }

    pub fn tap_tempo(&mut self) {
        let t = awra::now_ms();
        let taps = &mut self.create.tap;
        if taps.last().is_some_and(|last| t - last > 2000.) {
            taps.clear();
        }
        taps.push(t);
        if taps.len() > 8 {
            taps.remove(0);
        }
        if taps.len() > 1 {
            let bpm = (60000. * (taps.len() - 1) as f64 / (t - taps[0]))
                .round()
                .clamp(30., 240.);
            self.commit_ops(
                "Tempo tapé",
                vec![Op::SetProject {
                    field: ProjectField::Bpm(bpm),
                }],
            );
            self.note(format!("{bpm} BPM"));
        } else {
            self.note("Tape encore en rythme.")
        }
    }

    pub fn midi(&mut self, path: PathBuf) -> Result<()> {
        let sr = self.doc.project.sample_rate;
        let bpm = self.doc.project.bpm;
        let instrument = self.create.sounds[0].clone();
        self.begin("Lecture des notes MIDI…", move || {
            use midly::{MidiMessage::*, Smf, Timing, TrackEventKind};
            let data = std::fs::read(path)?;
            let midi = Smf::parse(&data)?;
            let Timing::Metrical(ppq) = midi.header.timing else {
                bail!("Le MIDI doit utiliser une pulsation musicale.")
            };
            let mut notes = vec![];
            let mut end = 0f64;
            for track in midi.tracks {
                let mut active = std::collections::BTreeMap::new();
                let mut ticks = 0u64;
                for ev in track {
                    ticks += ev.delta.as_int() as u64;
                    let beat = ticks as f64 / ppq.as_int().max(1) as f64;
                    if let TrackEventKind::Midi { channel, message } = ev.kind {
                        match message {
                            NoteOn { key, vel } if vel.as_int() > 0 => {
                                active.insert((channel, key), (beat, vel.as_int()));
                            }
                            NoteOff { key, .. } | NoteOn { key, .. } => {
                                if let Some((start, v)) = active.remove(&(channel, key)) {
                                    let sound = if channel.as_int() == 9 {
                                        match key.as_int() {
                                            35 | 36 => backing::Sound::Kick,
                                            38 | 40 => backing::Sound::Snare,
                                            _ => backing::Sound::Hat,
                                        }
                                    } else {
                                        backing::Sound::Keys
                                    };
                                    notes.push(backing::Note {
                                        beat: start,
                                        length: (beat - start).clamp(0.12, 12.),
                                        velocity: v as f32 / 540.,
                                        pitch: key.as_int(),
                                        sound,
                                    });
                                    end = end.max(beat);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            ensure!(
                !notes.is_empty() && end <= 1000. && notes.len() <= 50000,
                "MIDI vide ou trop long."
            );
            for n in &mut notes {
                n.beat *= 60. / bpm;
                n.length *= 60. / bpm;
            }
            let audio = crate::bank::render(
                &instrument,
                &serde_json::Value::Null,
                sr,
                (end + 0.25) * 60. / bpm,
                &notes,
            )?;
            Ok(Output::Melody(
                if instrument == "gs:0:0" {
                    "Piano MIDI"
                } else {
                    "Instrument MIDI"
                },
                audio,
                vec![],
            ))
        })
    }

    pub fn hum(&mut self) -> Result<()> {
        let id = self.voice().context("Chante ou importe ta mélodie.")?.id;
        let p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        let (a, z) = self.span();
        self.begin("Je relève les notes de ta voix…", move || {
            let b = raw(
                &p,
                &assets,
                id,
                (a, z.min(a + 32. * 60. / p.bpm.clamp(30., 240.))),
            );
            Ok(Output::Humming(a, backing::humming(&b, p.bpm)))
        })
    }
    pub fn add_note(&mut self, n: Option<u8>) -> Result<()> {
        if let Some(index) = self
            .create
            .note_edit
            .take()
            .filter(|i| *i < self.create.melody.len())
        {
            self.create.melody[index] = n;
        } else {
            ensure!(self.create.melody.len() < 64, "La phrase est complète.");
            self.create.melody.push(n);
        }
        self.ui_revision += 1;
        if let Some(pitch) = n {
            self.engine.send(Cmd::Cue(pitch));
        }
        Ok(())
    }

    pub fn melody(&mut self) -> Result<()> {
        let melody = self.create.melody.clone();
        ensure!(melody.iter().any(Option::is_some), "Choisis des notes.");
        let sr = self.doc.project.sample_rate;
        let bpm = self.doc.project.bpm;
        let beats = self
            .doc
            .project
            .loop_region
            .map_or(melody.len() as f64 / 2., |(a, z)| (z - a) * bpm / 60.)
            .clamp(0.5, 256.);
        let instrument = self.create.sounds[0].clone();
        self.begin("Je joue la mélodie…", move || {
            let notes: Vec<_> = melody
                .iter()
                .cycle()
                .take((beats * 2.).ceil() as usize)
                .enumerate()
                .filter_map(|(i, n)| {
                    n.map(|pitch| backing::Note {
                        beat: i as f64 * 30. / bpm,
                        length: 29.4 / bpm,
                        pitch,
                        velocity: 0.18,
                        sound: backing::Sound::Lead,
                    })
                })
                .collect();
            Ok(Output::Melody(
                "Mélodie",
                crate::bank::render(
                    &instrument,
                    &serde_json::Value::Null,
                    sr,
                    beats * 60. / bpm,
                    &notes,
                )?,
                melody,
            ))
        })
    }
}
