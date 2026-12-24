//! Offline speech/voice timing. Map source attacks to destinations, preserve pitch
//! by aligning overlapping waveform grains, never resample the performance.
use crate::AudioBuffer;

pub fn attacks(b: &AudioBuffer) -> Vec<f64> {
    let hop = (b.sample_rate as usize / 200).max(1);
    let e: Vec<f32> = b.channels[0]
        .chunks(hop)
        .map(|w| (w.iter().map(|x| x * x).sum::<f32>() / w.len() as f32).sqrt())
        .collect();
    let gate = e.iter().copied().fold(0., f32::max) * 0.065;
    let mut list = Vec::new();
    let mut floor = 0f32;
    for (i, &v) in e.iter().enumerate() {
        let t = (i * hop) as f64 / b.sample_rate as f64;
        if v > gate.max(0.002)
            && v > floor * 1.95
            && list.last().is_none_or(|last| t - last > 0.105)
        {
            list.push(t);
        }
        floor = floor * 0.84 + v * 0.16;
    }
    list
}

/// Estimate pulse phase from repeated attacks, ignoring a sparse intro.
pub fn phase(times: &[f64], beat: f64) -> f64 {
    let bins = 64;
    let mut votes = [0f64; 64];
    for t in times {
        let k = ((t / beat).rem_euclid(1.) * bins as f64).round() as usize;
        for i in 0..7 {
            votes[(k + bins + i - 3) % bins] += [1., 2., 3., 4., 3., 2., 1.][i];
        }
    }
    votes
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .filter(|(_, v)| **v > 0.)
        .map_or(0., |(k, _)| beat * k as f64 / bins as f64)
}

fn nearest(list: &[f64], t: f64) -> Option<f64> {
    let i = list.partition_point(|x| *x < t);
    list[i.saturating_sub(1)..(i + 1).min(list.len())]
        .iter()
        .copied()
        .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
}

pub fn anchors(
    times: &[f64],
    len: f64,
    beat: f64,
    origin: f64,
    guide: Option<&[f64]>,
    strength: f64,
) -> Vec<(f64, f64)> {
    let mut map = vec![(0., 0.)];
    let step = beat / 2.;
    let grid = |x: f64| origin + ((x - origin) / step).round() * step;
    let triplets = times
        .iter()
        .filter(|&&t| {
            let tri = beat / 3.;
            let d = (t - origin) / tri;
            (d - d.round()).abs() < 0.11 && (grid(t) - t).abs() > beat * 0.10
        })
        .count();
    let step = if triplets >= 2 && triplets * 3 >= times.len() {
        beat / 3.
    } else {
        step
    };
    for &x in times {
        let y = match guide {
            Some(g) => match nearest(g, x) {
                Some(y) if (y - x).abs() < beat * 0.48 => y,
                _ => continue,
            },
            None => origin + ((x - origin) / step).round() * step,
        };
        let delta = (y - x) * strength.clamp(0., 1.);
        let (px, py) = *map.last().unwrap();
        if x - px < 0.064 || len - x < 0.055 {
            continue;
        }
        let dy = (x + delta - py).clamp((x - px) * 0.6, (x - px) * 1.5);
        let target = (py + dy).min(len - (len - x) * 0.6);
        if target > py + 0.045 {
            map.push((x, target));
        }
    }
    map.push((len, len));
    map
}

/// One set of offsets for all channels, chosen by normalized cross-correlation.
pub fn warp(input: &AudioBuffer, points: &[(f64, f64)]) -> AudioBuffer {
    let sr = input.sample_rate as f64;
    let n = input.frames();
    let hop = (sr * 0.018).round().max(8.) as usize;
    if n < 3 * hop || points.len() < 2 || points.iter().all(|(x, y)| (x - y).abs() < 0.001) {
        return input.clone();
    }
    let mut out = input.clone();
    let search = (sr * 0.006) as usize;
    for dst in (hop..=n - 2 * hop).step_by(hop) {
        let t = dst as f64 / sr;
        let j = points
            .partition_point(|q| q.1 < t)
            .clamp(1, points.len() - 1);
        let ((x, y), (xx, yy)) = (points[j - 1], points[j]);
        let wanted = ((x + (xx - x) * (t - y) / (yy - y).max(1e-6)) * sr).round() as usize;
        let max_start = n - 2 * hop;
        let wanted = wanted.min(max_start);
        let mut best = wanted;
        let mut score = f64::NEG_INFINITY;
        let stride = (input.sample_rate / 12000).max(1) as usize;
        for src in
            (wanted.saturating_sub(search)..=(wanted + search).min(max_start)).step_by(stride)
        {
            let mut dot = 0.;
            let mut energy = 1e-12;
            let mut norm = 1e-12;
            for k in (0..hop).step_by(stride) {
                let a = out.channels[0][dst + k] as f64;
                let b = input.channels[0][src + k] as f64;
                dot += a * b;
                energy += b * b;
                norm += a * a;
            }
            let s = dot / (energy * norm).sqrt()
                - 0.08 * src.abs_diff(wanted) as f64 / search.max(1) as f64;
            if s > score {
                score = s;
                best = src;
            }
        }
        for (c, o) in input.channels.iter().zip(&mut out.channels) {
            for k in 0..hop {
                let w = 0.5 - 0.5 * (std::f32::consts::PI * k as f32 / hop as f32).cos();
                o[dst + k] += (c[best + k] - o[dst + k]) * w;
            }
            o[dst + hop..dst + 2 * hop].copy_from_slice(&c[best + hop..best + 2 * hop]);
        }
    }
    // Return to the untouched tail without a discontinuity.
    for (o, c) in out.channels.iter_mut().zip(&input.channels) {
        for k in 0..2 * hop {
            let i = n - 1 - k;
            o[i] = c[i] + (o[i] - c[i]) * k as f32 / (2 * hop) as f32;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_keeps_duration_and_moves_vowels() {
        let mut b = AudioBuffer::new(12000, 1, 24000);
        for t in [0.34, 0.84, 1.34] {
            for i in 0..1650 {
                b.channels[0][(t * 12000.) as usize + i] = (i as f32 * 0.115).sin() * 0.5;
            }
        }
        let a = attacks(&b);
        assert_eq!(a.len(), 3);
        let map = anchors(&a, 2., 0.5, 0., Some(&[0.26, 0.76, 1.26]), 1.);
        let r = warp(&b, &map);
        assert_eq!(r.frames(), b.frames());
        assert!((attacks(&r)[1] - 0.76).abs() < 0.035);
        assert_eq!(warp(&b, &anchors(&a, 2., 0.5, 0., None, 0.)), b);
    }
}
