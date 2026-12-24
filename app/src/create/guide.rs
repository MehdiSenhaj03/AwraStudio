use super::*;
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    pub sources: Vec<String>,
    pub range: (f64, f64),
    pub bpm: f64,
    pub instrument: String,
    pub count: usize,
    pub midi: Vec<u8>,
}
impl Guide {
    pub fn label(&self) -> String {
        format!(
            "{} · {} notes · {:.1}–{:.1} s · {} BPM",
            self.sources.join(" + "),
            self.count,
            self.range.0,
            self.range.1,
            (self.bpm * 10.).round() / 10.
        )
    }
    pub fn build(
        scores: &[(String, Vec<backing::Note>)],
        range: (f64, f64),
        bpm: f64,
        instrument: &str,
    ) -> Result<Self> {
        let mut smf = Smf::new(Header::new(Format::Parallel, Timing::Metrical(480.into())));
        let ticks = |s: f64| (s * bpm * 8.).round() as u32;
        let mut count = 0;
        for (i, (_, notes)) in scores.iter().enumerate() {
            let mut track = vec![];
            let mut event = |delta: u32, kind| {
                track.push(TrackEvent {
                    delta: delta.into(),
                    kind,
                })
            };
            if i == 0 {
                event(
                    0,
                    TrackEventKind::Meta(MetaMessage::Tempo(
                        ((60_000_000. / bpm).round() as u32).into(),
                    )),
                )
            }
            let channel = ((i % 15 + usize::from(i % 15 >= 9)) as u8).into();
            let mut last = 0;
            for n in notes {
                let start = ticks(n.beat).max(last);
                let end = ticks(n.beat + n.length).max(start + 1);
                let key = n.pitch.into();
                let vel = ((n.velocity * 235.).round().clamp(1., 127.) as u8).into();
                event(
                    start - last,
                    TrackEventKind::Midi {
                        channel,
                        message: MidiMessage::NoteOn { key, vel },
                    },
                );
                event(
                    end - start,
                    TrackEventKind::Midi {
                        channel,
                        message: MidiMessage::NoteOff { key, vel: 0.into() },
                    },
                );
                last = end;
                count += 1;
            }
            event(
                ticks(range.1 - range.0).saturating_sub(last),
                TrackEventKind::Meta(MetaMessage::EndOfTrack),
            );
            smf.tracks.push(track);
        }
        let mut midi = vec![];
        smf.write_std(&mut midi)?;
        ensure!(count > 0, "Aucune note stable dans cette sélection.");
        Ok(Self {
            sources: scores.iter().map(|(n, _)| n.clone()).collect(),
            midi,
            count,
            instrument: instrument.into(),
            range,
            bpm,
        })
    }
}
impl Studio {
    pub fn plan_suno(
        &mut self,
        description: String,
        source: &str,
        scope: chat::Scope,
    ) -> Result<()> {
        ensure!(scope.route != 1, "Suno est désactivé pour cette demande.");
        ensure!(
            !description.trim().is_empty(),
            "Rédige une description musicale pour Suno."
        );
        ensure!(self.create.job.is_none(), "Un calcul est en cours.");
        let previous = self.dialogue.current().melody.clone();
        match source {
            "previous" => {
                let guide = previous
                    .context("Aucun relevé précédent. Choisis selection pour relever les voix.")?;
                if let Some((a, z)) = scope.range {
                    ensure!(guide.range.0>=a-0.001&&guide.range.1<=z+0.001,"Le relevé précédent est hors de la zone active. Sélectionne à nouveau le passage.");
                }
                self.prepare_suno(description)?;
                let t = self.dialogue.current_mut();
                t.range = Some(guide.range);
                t.attachment = Some(guide);
            }
            "selection" => {
                let saved = self.dialogue.scope.replace(scope);
                let result = self.transcribe_chat("guide", Some(description));
                self.dialogue.scope = saved;
                result?;
            }
            "none" => {
                self.prepare_suno(description)?;
                self.dialogue.current_mut().range = scope.range;
            }
            _ => bail!("Source MIDI inconnue."),
        }
        Ok(())
    }
}
