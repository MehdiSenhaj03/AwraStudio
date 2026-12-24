//! Planar audio buffers, waveform peaks, resampling.

use std::f64::consts::PI;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    /// One Vec per channel, all the same length.
    pub channels: Vec<Vec<f32>>,
}

impl AudioBuffer {
    pub fn new(sample_rate: u32, channels: usize, frames: usize) -> AudioBuffer {
        AudioBuffer { sample_rate, channels: vec![vec![0.0; frames]; channels.max(1)] }
    }
    pub fn from_mono(sample_rate: u32, data: Vec<f32>) -> AudioBuffer {
        AudioBuffer { sample_rate, channels: vec![data] }
    }
    pub fn from_stereo(sample_rate: u32, l: Vec<f32>, r: Vec<f32>) -> AudioBuffer {
        AudioBuffer { sample_rate, channels: vec![l, r] }
    }
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.sample_rate.max(1) as f64
    }
    /// Left and right (a mono buffer gives its channel twice).
    pub fn lr(&self) -> (&[f32], &[f32]) {
        let l = &self.channels[0];
        let r = self.channels.get(1).unwrap_or(l);
        (l, r)
    }
    /// The channels averaged.
    pub fn mono(&self) -> Vec<f32> {
        let n = self.channels.len() as f32;
        (0..self.frames()).map(|i| self.channels.iter().map(|c| c[i]).sum::<f32>() / n).collect()
    }
    pub fn peak(&self) -> f32 {
        self.channels.iter().flat_map(|c| c.iter()).fold(0.0f32, |m, &s| m.max(s.abs()))
    }
    /// A slice of time (s) as a new buffer.
    pub fn slice(&self, start: f64, length: f64) -> AudioBuffer {
        let a = ((start * self.sample_rate as f64) as usize).min(self.frames());
        let b = (((start + length) * self.sample_rate as f64) as usize).min(self.frames());
        AudioBuffer { sample_rate: self.sample_rate, channels: self.channels.iter().map(|c| c[a..b].to_vec()).collect() }
    }
    pub fn into_sample_rate(self, rate: u32) -> AudioBuffer {
        if self.sample_rate == rate { self } else { self.resampled(rate) }
    }
    pub fn resampled(&self, rate: u32) -> AudioBuffer {
        if rate == self.sample_rate {
            return self.clone();
        }
        AudioBuffer {
            sample_rate: rate,
            channels: self.channels.iter().map(|c| resample(c, self.sample_rate, rate)).collect(),
        }
    }
    /// Waveform overview: (min, max) of each block of `block` frames, mono.
    pub fn peaks(&self, block: usize) -> Vec<(f32, f32)> {
        let block = block.max(1);
        let n = self.frames().div_ceil(block);
        let mut out = Vec::with_capacity(n);
        for b in 0..n {
            let a = b * block;
            let e = (a + block).min(self.frames());
            let mut mn = 0.0f32;
            let mut mx = 0.0f32;
            for c in &self.channels {
                for &s in &c[a..e] {
                    mn = mn.min(s);
                    mx = mx.max(s);
                }
            }
            out.push((mn, mx));
        }
        out
    }
}

/// A multi-resolution waveform overview for drawing at any zoom.
#[derive(Clone, Debug, Default)]
pub struct Peaks {
    pub sample_rate: u32,
    /// Level i holds (min, max) per 2^(i+6) frames.
    pub levels: Vec<Vec<(f32, f32)>>,
}

impl Peaks {
    pub fn of(buf: &AudioBuffer) -> Peaks {
        let mut levels = vec![buf.peaks(64)];
        while levels.last().unwrap().len() > 64 {
            let prev = levels.last().unwrap();
            let next: Vec<(f32, f32)> = prev
                .chunks(2)
                .map(|c| c.iter().fold((0.0f32, 0.0f32), |(a, b), &(mn, mx)| (a.min(mn), b.max(mx))))
                .collect();
            levels.push(next);
        }
        Peaks { sample_rate: buf.sample_rate, levels }
    }
    /// (min, max) over a time range (s).
    pub fn range(&self, t0: f64, t1: f64) -> (f32, f32) {
        if self.levels.is_empty() || t1 <= t0 {
            return (0.0, 0.0);
        }
        let frames = (t1 - t0) * self.sample_rate as f64;
        if frames < 64.0 {
            // closer than one block: between the two nearest blocks, so a
            // zoomed-in waveform has no steps at block edges
            let data = &self.levels[0];
            let c = ((t0 + t1) * 0.5 * self.sample_rate as f64 / 64.0 - 0.5).max(0.0);
            let i = c.floor() as usize;
            if i >= data.len() {
                return (0.0, 0.0);
            }
            let f = (c - i as f64) as f32;
            let (a, b) = (data[i], data[(i + 1).min(data.len() - 1)]);
            return (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
        }
        // the coarsest level with at least one block per range
        let mut lvl = 0;
        while lvl + 1 < self.levels.len() && (64u64 << (lvl + 1)) as f64 <= frames {
            lvl += 1;
        }
        let per = (64u64 << lvl) as f64;
        let data = &self.levels[lvl];
        let a = ((t0 * self.sample_rate as f64) / per).floor().max(0.0) as usize;
        let b = (((t1 * self.sample_rate as f64) / per).ceil() as usize).min(data.len());
        if a >= b {
            return (0.0, 0.0);
        }
        data[a..b].iter().fold((0.0f32, 0.0f32), |(x, y), &(mn, mx)| (x.min(mn), y.max(mx)))
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Windowed-sinc resampling (Blackman window, 32 zero crossings).
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = to as f64 / from as f64;
    let out_len = ((input.len() as f64) * ratio).round() as usize;
    let cutoff = ratio.min(1.0) * 0.95;
    let half = 32.0 / cutoff;
    // The fractional position repeats after to/gcd(from,to) samples.
    // 44.1 -> 48 kHz needs just 160 different Blackman-windowed kernels.
    let (mut gcd, mut rem) = (from, to);
    while rem != 0 {
        (gcd, rem) = (rem, gcd % rem);
    }
    let period = (to / gcd) as usize;
    let stride = (from / gcd) as usize;
    let mut out = Vec::with_capacity(out_len);
    let coefficient = |x: f64| {
        let w = 0.42 + 0.5 * (PI * x / half).cos() + 0.08 * (2.0 * PI * x / half).cos();
        cutoff * sinc(cutoff * x) * w
    };
    // Use direct evaluation for very short inputs, unusual sample rates and
    // partial windows at either edge. No padding or delay is introduced.
    let direct = |i: usize| {
        let center = i as f64 / ratio;
        let a = (center - half).ceil().max(0.0) as usize;
        let b = ((center + half).floor() as usize).min(input.len() - 1);
        let mut acc = 0.0;
        let mut norm = 0.0;
        for (j, &s) in input.iter().enumerate().take(b + 1).skip(a) {
            let k = coefficient(j as f64 - center);
            acc += s as f64 * k;
            norm += k;
        }
        if norm.abs() > 1e-9 { (acc / norm) as f32 } else { 0.0 }
    };
    if period == 0 || period > out_len / 2 || period as f64 * (2.0 * half + 1.0) > 262144.0 {
        return (0..out_len).map(direct).collect();
    }
    let kernels: Vec<_> = (0..period).map(|i| {
        let center = i as f64 / ratio;
        let first = (center - half).ceil() as isize;
        let last = (center + half).floor() as isize;
        let mut weights: Vec<_> = (first..=last).map(|j| coefficient(j as f64 - center)).collect();
        let norm: f64 = weights.iter().sum();
        for w in &mut weights {
            *w /= norm;
        }
        (first, weights)
    }).collect();
    for block in (0..out_len).step_by(period) {
        let base = (block / period * stride) as isize;
        for (offset, weights) in kernels.iter().take(out_len - block) {
            let a = base + offset;
            if a < 0 || a as usize + weights.len() > input.len() {
                out.push(direct(out.len()));
                continue;
            }
            let samples = &input[a as usize..a as usize + weights.len()];
            let mut sum = [0.0; 4];
            for (s, w) in samples.chunks_exact(4).zip(weights.chunks_exact(4)) {
                for k in 0..4 {
                    sum[k] += s[k] as f64 * w[k];
                }
            }
            let mut acc = sum.iter().sum::<f64>();
            for j in (weights.len() / 4 * 4)..weights.len() {
                acc += samples[j] as f64 * weights[j];
            }
            out.push(acc as f32);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polyphase_matches_direct_filter_including_edges() {
        for (from,to) in [(44100,48000),(48000,44100),(96000,48000),(16000,48000),(48000,16000),(8000,44100),(44117,48000)] {
            let x: Vec<_> = (0..2309).map(|i| ((i * 43 % 509) as f32 / 254.0) - 1.0).collect();
            let y = resample(&x, from, to);
            let ratio = to as f64 / from as f64;
            let cutoff = ratio.min(1.0) * 0.95;
            let half = 32.0 / cutoff;
            assert_eq!(y.len(), (x.len() as f64 * ratio).round() as usize);
            for (i, &got) in y.iter().enumerate() {
                let center = i as f64 / ratio;
                let mut sum = 0.;
                let mut norm = 0.;
                let a = (center - half).ceil().max(0.) as usize;
                let b = ((center + half).floor() as usize).min(x.len() - 1);
                for j in a..=b {
                    let d = j as f64 - center;
                    let k = cutoff * sinc(cutoff*d) * (0.42 + 0.5*(PI*d/half).cos() + 0.08*(2.*PI*d/half).cos());
                    sum += x[j] as f64*k;
                    norm += k;
                }
                assert!((got - (sum/norm) as f32).abs() < 1e-6, "{from} -> {to} at {i}");
            }
        }
    }

    #[test]
    fn resample_keeps_tone() {
        let sr = 44100;
        let f = 1000.0;
        let x: Vec<f32> = (0..sr).map(|i| (2.0 * PI * f * i as f64 / sr as f64).sin() as f32 * 0.5).collect();
        let y = resample(&x, sr, 48000);
        assert!((y.len() as i64 - 48000).abs() <= 1);
        // amplitude preserved in the middle
        let mid = &y[10000..40000];
        let pk = mid.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((pk - 0.5).abs() < 0.03, "peak {pk}");
    }

    #[test]
    fn peaks_ranges() {
        let mut b = AudioBuffer::new(48000, 1, 48000);
        b.channels[0][24000] = 0.9;
        let p = Peaks::of(&b);
        assert_eq!(p.range(0.0, 1.0).1, 0.9);
        assert_eq!(p.range(0.0, 0.4).1, 0.0);
    }

    #[test]
    fn zoomed_in_peaks_have_no_steps() {
        // a steady tone: every pixel column, however narrow, as tall as
        // its neighbours (no notches at block edges)
        let sr = 48000;
        let x: Vec<f32> = (0..sr).map(|i| (i as f32 * 0.3).sin() * 0.5).collect();
        let p = Peaks::of(&AudioBuffer::from_mono(sr as u32, x));
        let px = 1.0 / 2000.0; // 24 samples a column
        let cols: Vec<f32> = (0..400).map(|i| p.range(0.2 + i as f64 * px, 0.2 + (i + 1) as f64 * px).1).collect();
        let (lo, hi) = cols.iter().fold((f32::MAX, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi - lo < 0.02, "{lo}..{hi}");
    }
}
