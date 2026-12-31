use super::*;
use studio_dsp::pitch::{freq_to_midi, nearest_in_scale, track};
pub struct Editor {
    pub id: Id,
    slot_id: Id,
    source: Vec<Clip>,
    pub(super) source_fx: Option<EffectSlot>,
    pub target_mode: bool,
    pub target_key: Option<usize>,

    pub span: (f64, f64),
    pub points: Vec<(f64, f32)>,
    pub peaks: Vec<f32>,
    pub regions: Vec<PitchRegion>,
    pub selected: usize,
    pub cursor: f64,
    pub original: Vec<PitchRegion>,
    detected: Vec<PitchRegion>,
    pub view: (f64, f64),
    pub lane: PitchLane,
    pub initial: PitchLane,
    pub key: Option<usize>,
    pub range: Option<(f64, f64)>,
    pub solo: bool,
    pub bypass: bool,
    pub notes_mode: bool,
    history: Retouches,
}

// Keep the pre-gesture state until the next action. Simply selecting a point
// must neither create an undo step nor invalidate redo.
struct Snapshot {
    lane: PitchLane,
    regions: Vec<PitchRegion>,
    selected: usize,
    key: Option<usize>,
    target_key: Option<usize>,
}
#[derive(Default)]
struct Retouches {
    pending: Option<Snapshot>,
    past: Vec<Snapshot>,
    future: Vec<Snapshot>,
}
fn outside(regions: &[PitchRegion], (a, b): (f64, f64)) -> Vec<PitchRegion> {
    let mut out = vec![];
    for r in regions {
        if r.start < a {
            out.push(PitchRegion {
                end: r.end.min(a),
                ..r.clone()
            });
        }
        if r.end > b {
            out.push(PitchRegion {
                start: r.start.max(b),
                ..r.clone()
            });
        }
    }
    out
}
// At a shared boundary the previous end precedes the next start.
// PitchLane::sample chooses the right-hand key at exactly that instant.
fn pair(r: &PitchRegion) -> [PitchKey; 2] {
    [
        PitchKey {
            time: r.start,
            value: r.note as f64,
            shape: PitchShape::Linear,
        },
        PitchKey {
            time: r.end,
            value: r.note as f64,
            shape: PitchShape::Hold,
        },
    ]
}
pub fn detected_targets(regions: &[PitchRegion]) -> Vec<PitchKey> {
    regions
        .iter()
        .filter(|r| r.end > r.start)
        .flat_map(pair)
        .collect()
}
pub fn set_block_anchor(lane: &mut PitchLane, r: &PitchRegion) {
    for (side, key) in pair(r).into_iter().enumerate() {
        let lo = lane.targets.partition_point(|k| k.time < key.time);
        let hi = lane.targets.partition_point(|k| k.time <= key.time);
        if hi > lo {
            lane.targets[if side == 0 { hi - 1 } else { lo }].value = key.value;
        } else {
            lane.targets.insert(lo, key)
        }
    }
}
pub fn split_keys(lane: &mut PitchLane, at: f64, start: f64) {
    if !lane.voiced_only {
        return;
    }
    let Some(value) = lane.target(at, start) else {
        return;
    };
    let i = lane.targets.partition_point(|k| k.time < at);
    if i == 0 || lane.targets.get(i).is_some_and(|k| k.time == at) {
        return;
    }
    let shape = lane.targets[i - 1].shape;
    lane.targets.splice(
        i..i,
        [
            PitchKey {
                time: at,
                value,
                shape: PitchShape::Hold,
            },
            PitchKey {
                time: at,
                value,
                shape,
            },
        ],
    );
}
// Exact cubic subdivision keeps both sides of the selection unchanged.
fn cut(keys: &mut Vec<PitchKey>, t: f64) {
    let i = keys.partition_point(|k| k.time < t);
    if i == 0 || i == keys.len() || keys[i].time == t {
        return;
    }
    let (l, r) = (&keys[i - 1], &keys[i]);
    let (x, y) = (l.value, r.value);
    let u = (t - l.time) / (r.time - l.time);
    let mix = |a: f64, b: f64| a + (b - a) * u;
    let (left, value, right) = match l.shape {
        PitchShape::Hold => (PitchShape::Hold, x, PitchShape::Hold),
        PitchShape::Linear => (PitchShape::Linear, mix(x, y), PitchShape::Linear),
        shape => {
            let (p, q) = match shape {
                PitchShape::In => (x, x + (y - x) / 3.),
                PitchShape::Out => (y - (y - x) / 3., y),
                PitchShape::Bezier(p, q) => (p, q),
                _ => (x, y),
            };
            let (a, b, c) = (mix(x, p), mix(p, q), mix(q, y));
            let (d, e) = (mix(a, b), mix(b, c));
            (
                PitchShape::Bezier(a, d),
                mix(d, e),
                PitchShape::Bezier(e, c),
            )
        }
    };
    keys[i - 1].shape = left;
    keys.insert(
        i,
        PitchKey {
            time: t,
            value,
            shape: right,
        },
    );
}
fn replace_interval(keys: &mut Vec<PitchKey>, a: f64, b: f64, inside: Vec<PitchKey>) {
    cut(keys, a);
    cut(keys, b);
    let mut left = keys.partition_point(|k| k.time < a);
    if left > 0 && keys.get(left).is_some_and(|k| k.time == a) {
        left += 1;
    }
    let mut right = keys.partition_point(|k| k.time <= b);
    if right < keys.len() && right > 0 && keys[right - 1].time == b {
        right -= 1;
    }
    keys.splice(left..right, inside);
}
impl Editor {
    pub fn reset_range(&mut self, (a, b): (f64, f64), part: &str) -> Result<()> {
        ensure!(
            a >= self.span.0 && b <= self.span.1 && b > a,
            "Sélection hors passage"
        );
        ensure!(
            matches!(part, "notes" | "intensity" | "all"),
            "Choisis notes, intensity ou all"
        );
        let restored: Vec<_> = self
            .detected
            .iter()
            .filter(|r| r.start < b && r.end > a)
            .map(|r| PitchRegion {
                start: r.start.max(a),
                end: r.end.min(b),
                ..r.clone()
            })
            .collect();
        ensure!(
            part == "intensity" || !restored.is_empty(),
            "Aucune note détectée dans la sélection."
        );
        self.checkpoint();
        if part != "intensity" {
            let mut regions = outside(&self.regions, (a, b));
            regions.extend(restored.clone());
            regions.sort_by(|x, y| x.start.total_cmp(&y.start));
            self.regions = regions;
            self.selected = self
                .regions
                .partition_point(|r| r.end <= a)
                .min(self.regions.len() - 1);
            replace_interval(&mut self.lane.targets, a, b, detected_targets(&restored));
            self.target_key = None;
        }
        if part != "notes" {
            let keys = &mut self.lane.keys;
            if !keys.is_empty() {
                if keys[0].time >= a && a>self.span.0 {
                    keys.insert(
                        0,
                        PitchKey {
                            time: self.span.0,
                            value: keys[0].value,
                            shape: PitchShape::Hold,
                        },
                    );
                }
                if keys.last().unwrap().time <= b && b<self.span.1 {
                    keys.push(PitchKey {
                        time: self.span.1,
                        value: keys.last().unwrap().value,
                        shape: PitchShape::Hold,
                    });
                }
                replace_interval(
                    keys,
                    a,
                    b,
                    [a, b]
                        .map(|time| PitchKey {
                            time,
                            value: 1.,
                            shape: PitchShape::Hold,
                        })
                        .to_vec(),
                );
            }
            self.lane.set_section(a, b, -1.);
            self.key = None;
        }
        Ok(())
    }

    pub fn add_target(&mut self, t: f64, n: f64) -> usize {
        let keys = &mut self.lane.targets;
        let i = keys.partition_point(|k| k.time < t);
        let idx = if let Some(j) = [i, i.saturating_sub(1)]
            .into_iter()
            .find(|&j| keys.get(j).is_some_and(|k| (k.time - t).abs() < 0.001))
        {
            keys[j].value = n;
            j
        } else {
            keys.insert(
                i,
                PitchKey {
                    time: t,
                    value: n,
                    shape: PitchShape::Smooth,
                },
            );
            i
        };
        self.target_key = Some(idx);
        self.cursor = t;
        idx
    }
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lane: self.lane.clone(),
            regions: self.regions.clone(),
            selected: self.selected,
            key: self.key,
            target_key: self.target_key,
        }
    }
    fn changed(&self) -> bool {
        self.history
            .pending
            .as_ref()
            .is_some_and(|p| p.lane != self.lane || p.regions != self.regions)
    }
    pub fn can_step(&self, redo: bool) -> bool {
        if redo {
            !self.history.future.is_empty() && !self.changed()
        } else {
            !self.history.past.is_empty() || self.changed()
        }
    }
    pub(super) fn clear_history(&mut self) {
        self.history = Default::default();
    }
    fn finish_edit(&mut self) {
        let changed = self.changed();
        if let Some(before) = self.history.pending.take().filter(|_| changed) {
            self.history.future.clear();
            if self.history.past.len() >= 80 {
                self.history.past.remove(0);
            }
            self.history.past.push(before);
        }
    }
    pub fn checkpoint(&mut self) {
        self.finish_edit();
        self.history.pending = Some(self.snapshot());
    }
    fn step(&mut self, redo: bool) -> bool {
        self.finish_edit();
        let now = self.snapshot();
        let h = &mut self.history;
        let (from, to) = if redo {
            (&mut h.future, &mut h.past)
        } else {
            (&mut h.past, &mut h.future)
        };
        let Some(prev) = from.pop() else { return false };
        to.push(now);
        self.lane = prev.lane;
        self.regions = prev.regions;
        self.selected = prev.selected;
        self.key = prev.key;
        self.target_key = prev.target_key;
        true
    }
    pub fn insert(&mut self, t: f64, value: f64) -> usize {
        let i = self.lane.keys.partition_point(|k| k.time < t);
        if let Some(j) = [i, i.saturating_sub(1)].into_iter().find(|&j| {
            self.lane
                .keys
                .get(j)
                .is_some_and(|k| (k.time - t).abs() < 0.001)
        }) {
            return j;
        }
        self.lane.keys.insert(
            i,
            PitchKey {
                time: t,
                value,
                shape: PitchShape::Smooth,
            },
        );
        i
    }
    pub fn playback(&self) -> (f64, f64) {
        self.range.unwrap_or(self.span)
    }

    pub fn set_block_note(&mut self, i: usize, note: u8) {
        self.regions[i].note = note;
        if self.lane.voiced_only {
            set_block_anchor(&mut self.lane, &self.regions[i]);
            self.target_key = None;
        }
    }
    pub fn split(&mut self) -> Result<()> {
        let i = self.selected;
        let r = self.regions[i].clone();
        ensure!(
            r.end - r.start >= 0.06,
            "Note trop courte pour être coupée."
        );
        let at = if self.cursor >= r.start + 0.03 && self.cursor <= r.end - 0.03 {
            self.cursor
        } else {
            (r.start + r.end) / 2.
        };
        self.regions[i].end = at;
        self.regions.insert(i + 1, PitchRegion { start: at, ..r });
        self.selected += 1;
        split_keys(&mut self.lane, at, self.regions[i].start);
        self.target_key = None;
        Ok(())
    }
    pub fn navigate(&mut self, anchor: f64, factor: f64, shift: f64) {
        self.view = navigate(self.span, self.view, anchor, factor, shift);
    }
}
fn navigate(
    span: (f64, f64),
    view: (f64, f64),
    anchor: f64,
    factor: f64,
    shift: f64,
) -> (f64, f64) {
    let before = view.1 - view.0;
    let len = (before * factor).max(0.08).min(span.1 - span.0);
    let start = (view.0 + (before - len) * anchor.clamp(0., 1.) + before * shift)
        .max(span.0)
        .min((span.1 - len).max(span.0));
    (start, (start + len).min(span.1))
}

#[cfg(test)]
mod viewport_tests {
    use super::*;
    #[test]
    fn cursor_anchor_and_bounds() {
        let span = (15., 25.);
        let view = navigate(span, span, 0.25, 0.5, 0.);
        assert_eq!(view, (16.25, 21.25));
        assert_eq!(navigate(span, view, 0., 1., -2.), (15., 20.));
        assert_eq!(navigate(span, view, 0., 1., 3.), (20., 25.));
        assert_eq!(navigate(span, view, 0.8, 5., 0.), span);
        let close = navigate(span, view, 0.5, 0.0001, 0.);
        assert!((close.1 - close.0 - 0.08).abs() < 1e-8);
    }
}
impl Studio {
    pub fn pitch_history_active(&self) -> bool {
        self.create.page == Page::Voice
            && self.create.voice_tab == 4
            && self
                .pitch_editor()
                .is_some_and(|ed| ed.can_step(false) || ed.can_step(true))
    }
    pub fn step_pitch(&mut self, redo: bool) -> Result<()> {
        if let Some(ed) = self.create.pitch.as_mut() {
            if ed.step(redo) {
                self.ui_revision += 1;
                self.update_pitch()?;
            }
        }
        Ok(())
    }
    pub fn pitch_editor(&self) -> Option<&Editor> {
        let ed = self.create.pitch.as_ref()?;
        self.pitch_compatible(ed).then_some(ed)
    }
    pub fn pitch_compatible(&self, ed: &Editor) -> bool {
        let Some(source) = self.doc.project.track(ed.id) else {
            return false;
        };
        let fx = source
            .effects
            .iter()
            .find(|f| f.enabled && f.kind == EffectKind::Autotune && f.param("harmony") == 0.);
        source.clips == ed.source && fx == ed.source_fx.as_ref()
    }
    pub(crate) fn install_editor(&mut self, editor: Editor) {
        if let Some(old) = self.create.pitch.replace(editor) {
            self.create.pitch_drafts.push(old);
        }
    }
    pub fn open_pitch(&mut self) -> Result<()> {
        self.open_pitch_for(self.voice().context("Choisis une voix")?.id, self.span())
    }
    pub fn open_pitch_for(&mut self, id: Id, span: (f64, f64)) -> Result<()> {
        if self
            .create
            .preview
            .as_ref()
            .is_some_and(|p| p.tx.label == "Courbe de justesse")
            && self
                .pitch_editor()
                .is_none_or(|ed| span != ed.span || id != ed.id)
        {
            self.discard_preview();
        }
        let t = self.doc.project.track(id).context("Piste absente")?;
        ensure!(t.clips.iter().any(|c| !c.muted && c.start<span.1 && c.end()>span.0),
            "Aucune prise sur ce passage. Enregistre ou importe une voix.");
        if self
            .pitch_editor()
            .is_some_and(|e| e.id == id && e.span == span)
        {
            return Ok(());
        }
        let source = t.clips.clone();
        let effect = t
            .effects
            .iter()
            .find(|f| f.enabled && f.kind == EffectKind::Autotune && f.param("harmony") == 0.)
            .cloned();
        if let Some(i) = self.create.pitch_drafts.iter().rposition(|d| {
            d.id == id && d.span == span && d.source == source && d.source_fx == effect
        }) {
            let editor = self.create.pitch_drafts.remove(i);
            self.install_editor(editor);
            self.note("Brouillon retrouvé.");
            return Ok(());
        }
        ensure!(
            span.1 > span.0 && span.1 - span.0 <= 300.,
            "Choisis un passage de cinq minutes maximum."
        );
        let p = self.doc.project.clone();
        let assets = self.assets.store.clone();
        self.begin("Je relève les notes de ta voix…", move || {
            let b = raw(&p, &assets, id, span);
            let mono = b.mono();
            let peak = b.peak().max(0.00001);
            let peaks = mono
                .chunks(mono.len().div_ceil(2400).max(1))
                .map(|s| s.iter().fold(0f32, |m, v| m.max(v.abs())) / peak)
                .collect();
            let points: Vec<_> = track(&mono, b.sample_rate, (b.sample_rate / 100) as usize)
                .into_iter()
                .filter(|(_, f)| *f > 0.)
                .map(|(t, f)| (span.0 + t as f64, freq_to_midi(f)))
                .collect();
            let key = effect
                .as_ref()
                .map_or(p.key.unwrap_or(0), |e| e.param("key") as u8);
            let scale = effect
                .as_ref()
                .map_or(if p.key.is_none() { 2 } else { p.minor as usize }, |e| {
                    e.param("scale") as usize
                });
            let scale = studio_core::effects::scale_notes(scale);
            let saved = effect
                .as_ref()
                .map(|f| f.pitch_lanes.as_slice())
                .unwrap_or_default();
            let speed = effect
                .as_ref()
                .map_or(38., |e| 1. + 250. * (1. - e.param("speed")).powi(2));
            let amount = 1.;
            let mut lane = PitchLane {
                span,
                strength: effect
                    .as_ref()
                    .filter(|e| e.pitch_curve.is_empty() && e.param("amount")>0.)
                    .map_or(if effect.as_ref().is_some_and(|e|!e.pitch_curve.is_empty()) { 1. } else { 0.8 }, |e| {
                        e.param("amount")
                    }),
                speed_ms: speed,
                keys: vec![],
                targets: vec![],
                voiced_only: false,
                sections: vec![],
            };
            if let Some(prev) = saved
                .iter()
                .rev()
                .find(|l| l.span.0 < span.1 && l.span.1 > span.0)
            {
                if prev.span.0 <= span.0 && prev.span.1 >= span.1 {
                    lane = prev.clone();
                    lane.span = span;
                } else {
                    // A wider selection can span several independent edits.
                    lane.speed_ms = prev.speed_ms;
                    lane.voiced_only = prev.voiced_only;
                    for old in saved {
                        lane.targets.extend(
                            old.targets
                                .iter()
                                .filter(|k| {
                                    k.time >= old.span.0.max(span.0)
                                        && k.time <= old.span.1.min(span.1)
                                })
                                .cloned(),
                        );
                    }
                    lane.targets.sort_by(|a, b| a.time.total_cmp(&b.time));
                    for i in 0..=((span.1 - span.0) * 50.).ceil() as usize {
                        let time = (span.0 + i as f64 / 50.).min(span.1);
                        let value = saved
                            .iter()
                            .rev()
                            .find(|l| time >= l.span.0 && time <= l.span.1)
                            .map_or(1., |l| l.intensity(time));
                        let n = lane.keys.len();
                        if n >= 2
                            && (lane.keys[n - 2].value - value).abs() < 0.00001
                            && (lane.keys[n - 1].value - value).abs() < 0.00001
                        {
                            lane.keys[n - 1].time = time;
                            continue;
                        }
                        lane.keys.push(PitchKey {
                            time,
                            value,
                            shape: PitchShape::Linear,
                        });
                    }
                }
            }
            let mut regions: Vec<PitchRegion> = vec![];
            for &(t, m) in &points {
                let note = nearest_in_scale(m, key, scale).round() as u8;
                let start = (t - 0.005).max(span.0);
                let end = (t + 0.005).min(span.1);
                if let Some(last) = regions.last_mut() {
                    if start - last.end < 0.025
                        && (last.note == note || (last.note as f32 - m).abs() < 0.65)
                    {
                        last.end = end;
                        continue;
                    }
                    last.end = last.end.min(start);
                }
                regions.push(PitchRegion {
                    start,
                    end,
                    note,
                    amount,
                });
            }
            regions.retain(|r| r.end - r.start >= 0.04);
            // Join fragments on either side of a short vibrato excursion.
            let mut merged: Vec<PitchRegion> = Vec::new();
            for region in regions {
                if let Some(prev) = merged.last_mut() {
                    if region.note == prev.note && region.start - prev.end < 0.045 {
                        prev.end = region.end;
                        continue;
                    }
                }
                merged.push(region);
            }
            let detected = merged.clone();
            let mut regions = merged;
            if let Some(f) = effect.clone() {
                for r in f
                    .pitch_curve
                    .into_iter()
                    .filter(|r| r.start < span.1 && r.end > span.0)
                {
                    let r = PitchRegion {
                        start: r.start.max(span.0),
                        end: r.end.min(span.1),
                        ..r
                    };
                    regions = outside(&regions, (r.start, r.end));
                    regions.push(r);
                }
            }
            regions.sort_by(|x, y| x.start.total_cmp(&y.start));
            ensure!(
                !regions.is_empty(),
                "Aucune note stable. Choisis un passage chanté seul."
            );
            // A saved empty list may be deliberate. Never recreate deleted anchors.
            if !lane.voiced_only && lane.targets.is_empty() {
                lane.voiced_only = true;
                lane.targets = detected_targets(&regions);
            } else if lane.voiced_only {
                // A wider selection also includes untouched notes outside the saved edit.
                for r in &regions {
                    if !saved
                        .iter()
                        .any(|old| old.span.0 <= r.start && r.start < old.span.1)
                        && lane
                            .targets
                            .iter()
                            .all(|k| (k.time - r.start).abs() >= 0.001)
                    {
                        let i = lane.targets.partition_point(|k| k.time <= r.start);
                        lane.targets.splice(i..i, pair(r));
                    }
                }
            }
            let cursor = regions[0].start;
            Ok(Output::Pitch(Editor {
                id,
                slot_id: new_id(),
                source,
                source_fx: effect,
                target_mode: true,
                target_key: None,
                history: Default::default(),
                span,
                points,
                peaks,
                detected,
                original: regions.clone(),
                regions,
                selected: 0,
                cursor,
                view: span,
                initial: lane.clone(),
                lane,
                key: None,
                range: None,
                solo: false,
                bypass: false,
                notes_mode: false,
            }))
        })
    }
    pub fn seek_pitch(&mut self, t: f64) -> Result<()> {
        ensure!(self.recording.is_none(), "Termine la prise");
        let ed = self.pitch_editor().context("Pas de voix")?;
        ensure!((ed.span.0..=ed.span.1).contains(&t), "Hors passage");
        let (a, b) = ed.playback();
        let pos = t.clamp(a, (b - 0.0001).max(a));
        self.create.pitch.as_mut().unwrap().cursor = pos;
        self.seek(pos);
        Ok(())
    }
    pub fn try_pitch(&mut self) -> Result<()> {
        self.stage_pitch()?;
        if self.engine.is_playing() {
            self.engine.stop();
        }
        let (a, b) = self.create.preview.as_ref().unwrap().span;
        self.listen_loop(Some((a, b)));
        if !(a..b).contains(&self.engine.position()) {
            self.engine.seek(a);
        }
        self.engine.play();
        self.ui_revision += 1;
        Ok(())
    }
    pub fn update_pitch(&mut self) -> Result<()> {
        if self
            .create
            .preview
            .as_ref()
            .is_some_and(|p| p.tx.label == "Courbe de justesse")
        {
            self.stage_pitch()?;
            let span = self.create.preview.as_ref().unwrap().span;
            self.listen_loop(Some(span));
            if self.engine.is_playing() && !(span.0..span.1).contains(&self.engine.position()) {
                self.engine.seek(span.0);
            }
        }
        Ok(())
    }
    pub fn stage_pitch(&mut self) -> Result<()> {
        ensure!(
            self.recording.is_none() && self.create.count.is_none(),
            "Termine la prise."
        );
        let editor = self.pitch_editor().context("Relance l’analyse")?;
        let mut chain = self.doc.project.track(editor.id).unwrap().effects.clone();
        let i = chain
            .iter()
            .position(|f| f.enabled && f.kind == EffectKind::Autotune && f.param("harmony") == 0.)
            .unwrap_or_else(|| {
                chain.insert(
                    0,
                    EffectSlot::new(EffectKind::Autotune)
                        .with("amount", 0.)
                        .with("speed", 0.9),
                );
                chain[0].id = editor.slot_id;
                0
            });
        let f = &mut chain[i];
        f.enabled = true;
        let mut curve = outside(&f.pitch_curve, editor.span);
        curve.extend(editor.regions.clone());
        curve.sort_by(|a, b| a.start.total_cmp(&b.start));
        f.pitch_curve = curve;
        let (a, b) = editor.span;
        let mut lanes = Vec::new();
        for old in &f.pitch_lanes {
            if old.span.0 < a {
                lanes.push(PitchLane {
                    span: (old.span.0, old.span.1.min(a)),
                    ..old.clone()
                });
            }
            if old.span.1 > b {
                lanes.push(PitchLane {
                    span: (old.span.0.max(b), old.span.1),
                    ..old.clone()
                });
            }
        }
        lanes.push(editor.lane.clone());
        f.pitch_lanes = lanes;
        let tx = Transaction::new(
            "Courbe de justesse",
            Actor::User,
            vec![Op::SetChain {
                target: Target::Track(editor.id),
                chain,
            }],
        );
        let mut project = self.doc.project.clone();
        tx.apply(&mut project)?;
        let span = editor.playback();
        self.release_staged(Some(&project));
        self.create.preview = Some(Preview {
            voice: None,
            target_after_keep: None,
            phone: false,
            difference: None,
            revision: self.doc.revision,
            active: true,
            project,
            tx,
            span,
        });
        self.rebuild_graph();
        Ok(())
    }
}
