//! Offline, deterministic synthesizer. Durations and starts are in beats.
#[path = "trumpet.rs"]
mod trumpet;
use crate::AudioBuffer;
use std::f32::consts::TAU;
#[derive(Clone, Copy, PartialEq)]
pub enum Sound {
    Keys,
    Bass,
    Kick,
    Snare,
    Hat,
    Lead,
    Trumpet,
}
#[derive(Clone, Copy)]
pub struct Note {
    pub beat: f64,
    pub length: f64,
    pub pitch: u8,
    pub velocity: f32,
    pub sound: Sound,
}
pub fn synth(sr: u32, bpm: f64, beats: f64, notes: &[Note]) -> AudioBuffer {
    let seconds = 60. / bpm.clamp(30., 240.);
    let mut b = AudioBuffer::new(sr, 2, (sr as f64 * seconds * beats).round() as usize);
    let mut noise = 1234567u32;
    for n in notes {
        let start = (sr as f64 * seconds * n.beat).round() as usize;
        let len = ((sr as f64 * seconds * n.length) as usize).min(b.frames().saturating_sub(start));
        if n.sound == Sound::Trumpet {
            trumpet::play(&mut b, n, start, len);
            continue;
        }
        let f = crate::pitch::midi_to_freq(n.pitch as f32);
        let pan = if n.sound == Sound::Keys {
            (n.pitch % 7) as f32 / 12. - 0.25
        } else {
            0.
        };
        for i in 0..len {
            let t = i as f32 / sr as f32;
            let x = t * f * TAU;
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let white = noise as i32 as f32 / i32::MAX as f32;
            let sample = match n.sound {
                Sound::Bass => {
                    (x.sin() + 0.18 * (2. * x).sin() + 0.07 * (3. * x).sin()) * (-1.9 * t).exp()
                }
                Sound::Keys => {
                    (x.sin()
                        + 0.36 * (x * 2.002).sin()
                        + 0.15 * (x * 3.998).sin() * (-5. * t).exp())
                        * (-2.6 * t).exp()
                }
                Sound::Kick => {
                    ((48. * t + 2.7 * (1. - (-39. * t).exp())) * TAU).sin() * (-10. * t).exp()
                }
                Sound::Snare => (white + 0.35 * (t * 188. * TAU).sin()) * (-23. * t).exp(),
                Sound::Hat => white * (-65. * t).exp(),
                Sound::Trumpet => unreachable!(),
                Sound::Lead => (x.sin() + 0.21 * (x * 2.004).sin()) * (-1.4 * t).exp(),
            };
            let v = sample
                * n.velocity.clamp(0., 0.85)
                * (t * 360.).min(1.)
                * ((len - i) as f32 / (sr as f32 * 0.018)).min(1.);
            b.channels[0][start + i] += v * (1. - pan);
            b.channels[1][start + i] += v * (1. + pan);
        }
    }
    for c in &mut b.channels {
        for s in c {
            *s = s.tanh()
        }
    }
    b
}

/// Three independently editable parts. Steps override the kick pattern.
pub fn score(
    bars: usize,
    key: u8,
    minor: bool,
    variant: usize,
    steps: u16,
) -> Vec<(&'static str, Vec<Note>)> {
    use Sound::*;
    let (mut piano, mut bass, mut drums) = (vec![], vec![], vec![]);
    let scale = if minor {
        [0, 2, 3, 5, 7, 8, 10]
    } else {
        [0, 2, 4, 5, 7, 9, 11]
    };
    let pitch = |d: usize| 48 + key % 12 + scale[d % 7] + (d / 7) as u8 * 12;
    let progression = [[0, 5, 2, 6], [0, 3, 5, 4], [0, 4, 5, 3], [0, 6, 5, 6]][variant % 4];
    for bar in 0..bars {
        let begin = bar as f64 * 4.;
        let root = progression[bar % 4];
        let note = |offset, length, pitch, velocity, sound| Note {
            beat: begin + offset,
            length,
            pitch,
            velocity,
            sound,
        };
        for (i, d) in [0, 2, 4, 6].iter().enumerate() {
            let t = if variant % 2 == 0 {
                i as f64 * 0.027
            } else {
                i as f64 * 0.5
            };
            piano.push(note(t, 3.8 - t, pitch(root + d), 0.105, Keys));
            piano.push(note(
                2.5 + t * 0.28,
                0.83,
                pitch(root + d) + 12,
                0.038,
                Keys,
            ));
        }
        for i in 0..16 {
            let t = i as f64 / 4.;
            if steps & (1 << i) != 0 {
                bass.push(note(t, 0.96, pitch(root) - 12, 0.22, Bass));
                drums.push(note(t, 0.65, 36, 0.48, Kick));
            }
            if i == 4 || i == 12 {
                drums.push(note(t, 0.38, 38, 0.23, Snare))
            }
            if i % 2 == 0 || variant == 3 {
                drums.push(note(
                    t + if i % 4 == 2 { 0.032 } else { 0. },
                    0.12,
                    42,
                    if i % 4 == 2 { 0.085 } else { 0.046 },
                    Hat,
                ))
            }
        }
    }
    vec![("Piano", piano), ("Basse", bass), ("Batterie", drums)]
}
/// Monophonic sketch, one robust pitch vote per half beat. Unvoiced
/// windows remain rests so that pauses do not turn into held notes.
pub fn humming(b: &AudioBuffer, bpm: f64) -> Vec<Option<u8>> {
    let step = 30. / bpm.clamp(30., 240.);
    let n = (b.duration() / step).ceil().min(64.) as usize;
    let mut bins = vec![Vec::new(); n];
    let hop = (b.sample_rate / 100).max(1);
    for (time, hz) in crate::pitch::track(&b.channels[0], b.sample_rate, hop as usize) {
        let i = ((time as f64 + 0.015) / step) as usize;
        if i < n && hz > 0. {
            bins[i].push(crate::pitch::freq_to_midi(hz));
        }
    }
    bins.into_iter()
        .map(|mut bin| {
            if bin.len() < (step * 22.).ceil() as usize {
                return None;
            }
            bin.sort_by(f32::total_cmp);
            Some(bin[bin.len() / 2].round().clamp(24., 96.) as u8)
        })
        .collect()
}

/// Monophonic transcription. Keep absolute onsets, rests and durations
/// instead of snapping the voice to a fixed eighth-note grid.
pub fn transcribe(b: &AudioBuffer, sound: Sound) -> Vec<Note> {
    let sr = b.sample_rate;
    let mono = b.mono();
    let hop = (sr / 100).max(1) as usize;
    let frames = crate::pitch::track(&mono, sr, hop);
    let energy: Vec<f32> = frames
        .iter()
        .map(|(t, _)| {
            let i = (*t * sr as f32) as usize;
            let w = &mono[i.saturating_sub(hop)..(i + hop).min(mono.len())];
            (w.iter().map(|x| x * x).sum::<f32>() / w.len().max(1) as f32).sqrt()
        })
        .collect();
    let peak = energy.iter().copied().fold(0., f32::max).max(0.0001);
    // Least-cost path through semitones and silence. A short bend, breath
    // or octave error must not trigger a new attack on every YIN frame.
    const N: usize = 98;
    let mut cost = [0f32; N];
    let mut path = Vec::new();
    for ((_, hz), level) in frames.iter().zip(&energy) {
        let voiced = *hz > 0. && *level > peak * 0.035;
        let midi = crate::pitch::freq_to_midi(hz.max(1.));
        let mut prev = [0u8; N];
        let mut next = [f32::INFINITY; N];
        let best = (30..N)
            .min_by(|&a, &b| cost[a].total_cmp(&cost[b]))
            .unwrap();
        for k in std::iter::once(0).chain(30..N) {
            let mut from = k;
            let mut c = cost[k];
            for (j, penalty) in [(best, if k == 0 { 3. } else { 7.5 }), (0, 3.)] {
                if cost[j] + penalty < c {
                    from = j;
                    c = cost[j] + penalty;
                }
            }
            prev[k] = from as u8;
            next[k] = c + match (k, voiced) {
                (0, false) => 0.,
                (0, true) => 2.,
                (_, false) => 1.4,
                _ => (midi - k as f32).powi(2).min(3.),
            };
        }
        cost = next;
        path.push(prev);
    }
    let mut k = (0..N).min_by(|&a, &b| cost[a].total_cmp(&cost[b])).unwrap();
    let mut pitches = vec![0; frames.len()];
    for i in (0..frames.len()).rev() {
        pitches[i] = k as u8;
        k = path[i][k] as usize;
    }
    let mut notes = Vec::new();
    let mut i = 0;
    while i < pitches.len() {
        let pitch = pitches[i];
        let a = i;
        i += 1;
        while i < pitches.len() && pitches[i] == pitch {
            i += 1;
        }
        if pitch == 0 || i - a < 6 {
            continue;
        }
        let beat = if a == 0 { 0. } else { frames[a].0 as f64 };
        let end = frames.get(i).map_or(b.duration(), |f| f.0 as f64);
        let strength = energy[a..i].iter().sum::<f32>() / ((i - a) as f32 * peak);
        notes.push(Note {
            beat,
            length: end - beat,
            pitch,
            velocity: 0.21 + 0.25 * strength.sqrt(),
            sound,
        });
    }
    notes
}
pub fn follow_voice(b: &AudioBuffer, sound: Sound) -> Option<(AudioBuffer, usize)> {
    let notes = transcribe(b, sound);
    if notes.is_empty() {
        return None;
    }
    Some((synth(b.sample_rate, 60., b.duration(), &notes), notes.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn humming_keeps_notes_and_breaths() {
        let mut b = AudioBuffer::new(16000, 1, 12000);
        for i in 0..4000 {
            b.channels[0][i] = (TAU * 220. * i as f32 / 16000.).sin() * 0.3;
            b.channels[0][i + 8000] = (TAU * 440. * i as f32 / 16000.).sin() * 0.3;
        }
        assert_eq!(humming(&b, 120.), vec![Some(57), None, Some(69)]);
        let (brass, n) = follow_voice(&b, Sound::Trumpet).unwrap();
        assert_eq!(n, 2);
        assert_eq!(brass.frames(), b.frames());
        assert!(brass.channels[0][1000..3000].iter().any(|v| v.abs() > 0.01));
        assert!(brass.channels[0][6000..7000]
            .iter()
            .all(|v| v.abs() < 0.001));
        assert!(follow_voice(&AudioBuffer::new(16000, 1, 16000), Sound::Trumpet).is_none());
    }
    #[test]
    fn vibrato_is_not_a_sequence_of_new_attacks() {
        let mut b = AudioBuffer::new(16000, 1, 32000);
        let mut phase = 0.;
        for (i, x) in b.channels[0].iter_mut().enumerate() {
            let bend = 0.65 * (TAU * 5.5 * i as f32 / 16000.).sin();
            phase += TAU * crate::pitch::midi_to_freq((if i < 16000 { 60. } else { 62. }) + bend)
                / 16000.;
            *x = 0.25 * phase.sin();
        }
        let notes = transcribe(&b, Sound::Trumpet);
        assert_eq!(notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), [60, 62]);
        assert!((notes[1].beat - 1.).abs() < 0.07);
    }
    #[test]
    fn parts_loop_and_sound() {
        for (_, notes) in score(4, 9, true, 0, 0x4141) {
            let b = synth(8000, 120., 16., &notes);
            assert_eq!(b.frames(), 64000);
            assert!(b.channels[0].iter().any(|x| x.abs() > 0.03));
        }
    }
}
