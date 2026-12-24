//! Concert-pitch multisamples, VSCO 2 Community Edition (CC0).
//! See trumpet/SOURCE.md. PCM16LE mono at 32 kHz.
use crate::backing::Note;
use crate::AudioBuffer;
const BANK: &[(u8, f32, &[u8])] = &[
    (53, 0.017, include_bytes!("trumpet/F2.pcm")),
    (57, 0.0102, include_bytes!("trumpet/A2.pcm")),
    (60, 0.0158, include_bytes!("trumpet/C3.pcm")),
    (63, 0.021, include_bytes!("trumpet/Ds3.pcm")),
    (65, 0.0404, include_bytes!("trumpet/F3.pcm")),
    (67, 0.032, include_bytes!("trumpet/G3.pcm")),
    (70, 0.0303, include_bytes!("trumpet/As3.pcm")),
    (74, 0.0546, include_bytes!("trumpet/D4.pcm")),
    (77, 0.0457, include_bytes!("trumpet/F4.pcm")),
    (81, 0.0506, include_bytes!("trumpet/A4.pcm")),
    (84, 0.0536, include_bytes!("trumpet/C5.pcm")),
];
fn sample(data: &[u8], pos: f64) -> f32 {
    let i = pos as usize;
    let read = |i: usize| i16::from_le_bytes([data[2 * i], data[2 * i + 1]]) as f32 / 32768.;
    read(i) + (read(i + 1) - read(i)) * pos.fract() as f32
}
pub fn play(b: &mut AudioBuffer, n: &Note, start: usize, len: usize) {
    let &(root, rms, data) = BANK.iter().min_by_key(|s| s.0.abs_diff(n.pitch)).unwrap();
    let rate = 32000. / b.sample_rate as f64 * 2f64.powf((n.pitch as f64 - root as f64) / 12.);
    let gain = 0.235 * n.velocity / rms;
    let tail = (b.sample_rate as usize * 55 / 1000).min(b.frames().saturating_sub(start + len));
    for i in 0..len + tail {
        let mut pos = i as f64 * rate;
        // Crossfade into the sustained region for notes longer than the sample.
        if pos >= 80000. {
            pos = 35200. + (pos - 80000.) % 44800.;
        }
        let mut y = sample(data, pos);
        if pos >= 76800. {
            let mix = ((pos - 76800.) / 3200.) as f32;
            y = y * (1. - mix) + sample(data, pos - 44800.) * mix;
        }
        let fade_in = (i as f32 / (0.004 * b.sample_rate as f32)).min(1.);
        let fade_out =
            ((len + tail - i) as f32 / (tail.max(1) as f32 + 0.009 * b.sample_rate as f32)).min(1.);
        let v = y * gain * fade_in * fade_out;
        b.channels[0][start + i] += v;
        b.channels[1][start + i] += v;
    }
}
