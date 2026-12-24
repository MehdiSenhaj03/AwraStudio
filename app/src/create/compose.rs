//! Scores and rendered stems from the assistant share the same private
//! audition. Time in a score is relative to the selected passage.
use super::*;
use backing::{Note, Sound};
use serde_json::Value;

fn render_score(
    v: &Value,
    sr: u32,
    bpm: f64,
    limit: Option<f64>,
) -> Result<Vec<(String, AudioBuffer, usize)>> {
    let parts = v["parts"]
        .as_array()
        .context("Indique les pistes à jouer.")?;
    ensure!(
        (1..=12).contains(&parts.len()),
        "Compose entre une et douze pistes par essai."
    );
    let seconds = 60. / bpm;
    let beats = v["beats"].as_f64().context("Durée en temps manquante.")?;
    ensure!(
        beats > 0. && beats * seconds <= 300.,
        "Durée de partition invalide (5 min maximum)."
    );
    let duration = limit.unwrap_or(beats * seconds).min(beats * seconds);
    ensure!(
        duration * parts.len() as f64 <= 720.,
        "Réduis la durée ou le nombre de pistes."
    );
    let mut out = vec![];
    let mut work = 0.;
    for p in parts {
        let instrument = p["instrument"].as_str().context("Instrument manquant")?;
        let sound = match instrument {
            "trumpet" => Sound::Trumpet,
            "piano" => Sound::Keys,
            "bass" => Sound::Bass,
            "kick" => Sound::Kick,
            "snare" => Sound::Snare,
            "hat" => Sound::Hat,
            "lead" => Sound::Lead,
            _ => Sound::Lead,
        };
        let name = p["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(instrument);
        let events = p["notes"].as_array().context("Notes manquantes")?;
        ensure!(
            (1..=2048).contains(&events.len()),
            "Nombre de notes invalide."
        );
        let cycle = p
            .get("repeat_beats")
            .map(|v| v.as_f64().unwrap_or(0.))
            .unwrap_or(beats);
        ensure!(cycle >= 0.125 && cycle <= beats, "Durée de motif invalide.");
        let mut notes = vec![];
        for event in events {
            let row = event.as_array().context("Note invalide")?;
            ensure!(row.len() == 4, "Chaque note doit avoir quatre valeurs.");
            let at = row[0].as_f64().context("Position de note manquante")?;
            let len = row[1].as_f64().context("Durée de note manquante")?;
            let key = row[2].as_u64().context("Hauteur MIDI manquante")?;
            let vel = row[3].as_f64().context("Intensité manquante")?;
            ensure!(
                at >= 0. && at < cycle && len > 0. && key <= 127 && vel > 0. && vel <= 1.,
                "Note invalide sur {name}."
            );
            let mut t = at * seconds;
            while t < duration - 0.00001 {
                let length = (len * seconds).min(duration - t);
                work += length;
                ensure!(
                    work <= 1800. && notes.len() < 16384,
                    "Partition trop dense."
                );
                notes.push(Note {
                    beat: t,
                    length,
                    pitch: key as u8,
                    velocity: (vel * 0.52) as f32,
                    sound,
                });
                t += cycle * seconds;
            }
        }
        ensure!(!notes.is_empty(), "Aucune note de {name} dans la zone.");
        let audio = crate::bank::render(instrument, &p["params"], sr, duration, &notes)?;
        out.push((name.into(), audio, notes.len()));
    }
    Ok(out)
}

impl Studio {
    pub fn assistant_audio(&mut self, action: &str, v: &Value) -> Result<()> {
        ensure!(
            self.recording.is_none(),
            "Termine la prise avant la préécoute."
        );
        let span = self.chat_scope().range;
        let start = v
            .get("start")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| span.map_or(0., |r| r.0));
        ensure!(
            start >= 0.
                && start <= self.doc.project.duration().max(0.) + 0.001
                && span.is_none_or(|(a, z)| start >= a && start < z),
            "Départ hors de la zone sélectionnée."
        );
        let limit = span.map(|(_, z)| z - start);
        let sr = self.doc.project.sample_rate;
        let bpm = self.doc.project.bpm;
        let compose = action == "compose_audio";
        let spec = v.clone();
        self.begin(
            if compose {
                "Je joue la partition du chat…"
            } else {
                "Je prépare les fichiers audio…"
            },
            move || {
                let layers = if compose {
                    render_score(&spec, sr, bpm, limit)?
                } else {
                    let mut tracks = vec![];
                    let files = spec["paths"]
                        .as_array()
                        .context("Indique les fichiers audio à écouter.")?;
                    ensure!(
                        (1..=12).contains(&files.len()),
                        "Choisis entre un et douze fichiers."
                    );
                    let mut duration = 0.;
                    for file in files {
                        let p = PathBuf::from(file.as_str().context("Chemin invalide")?);
                        ensure!(
                            p.is_absolute() && p.is_file() && studio_dsp::io::is_audio_file(&p),
                            "Fichier audio introuvable ou non pris en charge."
                        );
                        let b = studio_dsp::io::load(&p, sr)?;
                        let audio = if let Some(sec) = limit {
                            b.slice(0., sec.min(b.duration()))
                        } else {
                            b
                        };
                        duration += audio.duration();
                        ensure!(
                            duration <= 1800. && audio.frames() > 0,
                            "Fichiers vides ou trop longs."
                        );
                        tracks.push((
                            p.file_stem()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                            audio,
                            0,
                        ));
                    }
                    tracks
                };
                Ok(Output::Layers(start, layers))
            },
        )?;
        self.create.job.as_mut().unwrap().chat = Some("Studio");
        Ok(())
    }
}
