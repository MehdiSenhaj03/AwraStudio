//! Draw the requested MIDI pitch independently of the correction envelope.
use super::*;
use crate::create::pitch::Editor;

const LEFT: f64 = 52.;
const TOP: f64 = 38.;
const FOOT: f64 = 44.;
#[derive(Clone, Copy)]
enum Drag {
    Point(usize, f64, f64),
    Segment(f64),
}

fn changed(s: &mut Studio) -> Result<()> {
    s.ui_revision += 1;
    s.update_pitch()
}
fn erase(ed: &mut Editor, i: usize) {
    ed.checkpoint();
    ed.lane.targets.remove(i);
    ed.target_key = None;
}
pub(super) fn show(c: &Col, s: &S, e: &Editor, slot: &RefCell<Option<awra::DrawingArea>>) {
    let (a, b) = e.view;
    let mut notes: Vec<_> = e
        .regions
        .iter()
        .filter(|n| n.end >= a && n.start <= b)
        .map(|r| r.note)
        .collect();
    if notes.is_empty() {
        notes.push(e.regions[e.selected].note);
    }
    notes.sort_unstable();
    let mut lo = notes[notes.len() / 20] as f64 - 3.;
    let mut hi = notes[notes.len() * 19 / 20] as f64 + 3.;
    for k in e.lane.targets.iter().filter(|k| k.time >= a && k.time <= b) {
        lo = lo.min(k.value - 1.);
        hi = hi.max(k.value + 1.);
    }
    let pad = ((12. - (hi - lo)) / 2.).max(0.);
    lo = (lo - pad).floor().max(0.);
    hi = (hi + pad).ceil().min(127.);
    let weak = Rc::downgrade(s);
    let area = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
        let Some(state) = weak.upgrade() else { return };
        let Ok(st) = state.try_borrow() else { return };
        let Some(ed) = st.pitch_editor() else { return };
        let (a, b) = ed.view;
        let (w, h) = (w as f64, h as f64);
        if w < 200. || h < 120. {
            return;
        }
        let width = w - LEFT - 14.;
        let step = (h - TOP - FOOT) / (hi - lo);
        let x = |t: f64| LEFT + (t - a) / (b - a) * width;
        let y = |n: f64| TOP + (hi - n) * step;
        let fg = awra::StyleManager::default()
            .color("foreground")
            .unwrap_or(RGBA::new(1., 1., 1., 1.));
        let sung = RGBA::new(0.99, 0.64, 0.28, 1.);
        let aim = RGBA::new(0.32, 0.72, 1., 1.);
        let dim = fg.with_alpha(0.62);
        cv.round_rect(0., 0., w, h, 10., Some(&fg.with_alpha(0.04)), 0., None);
        cv.text(12., 6., "●  Chant", Label, &sung);
        cv.text(102., 6., "●  Note cible", Label, &aim);
        if w > 610. {
            cv.text(
                245.,
                6.,
                "Glisse un point pour changer la note · Clique pour en ajouter un",
                Label,
                &dim,
            );
        }
        for n in lo as u8..=hi as u8 {
            let py = y(n as f64);
            let black = matches!(n % 12, 1 | 3 | 6 | 8 | 10);
            if black {
                cv.fill_rect(LEFT, py - step / 2., width, step, &fg.with_alpha(0.038));
            }
            cv.line(
                LEFT,
                py,
                w - 14.,
                py,
                1.,
                &fg.with_alpha(if n % 12 == 0 { 0.20 } else { 0.07 }),
            );
            if step >= 15. || n % 12 == 0 || (step >= 8. && !black && n % 12 != 5 && n % 12 != 11) {
                cv.text(
                    9.,
                    py - 8.,
                    &name(n),
                    Label,
                    if n % 12 == 0 { &fg } else { &dim },
                );
            }
        }
        let count = (width / 120.).clamp(2., 10.) as usize;
        for i in 0..=count {
            let t = a + (b - a) * i as f64 / count as f64;
            cv.line(x(t), TOP - 7., x(t), h - 20., 1., &fg.with_alpha(0.13));
            cv.text(
                (x(t) - 20.).min(w - 62.),
                h - 18.,
                &format!("{t:.2} s"),
                Label,
                &dim,
            );
        }
        if let Some((l, r)) = ed.range.filter(|(l, r)| *l < b && *r > a) {
            cv.fill_rect(
                x(l.max(a)),
                TOP - 7.,
                x(r.min(b)) - x(l.max(a)),
                h - TOP - 13.,
                &aim.with_alpha(0.12),
            );
        }
        for pair in ed.points.windows(2) {
            let [(t, m), (u, n)] = [pair[0], pair[1]];
            if t < a || u > b || u - t > 0.022 || (m - n).abs() > 3. {
                continue;
            }
            if [m, n].iter().all(|v| (lo..=hi).contains(&(*v as f64))) {
                cv.line(x(t), y(m as f64), x(u), y(n as f64), 1.8, &sung);
            }
        }
        let mut prev = None;
        for j in 0..width as usize {
            let t = a + (b - a) * j as f64 / width;
            let px = LEFT + j as f64;
            if j % 2 == 0 {
                let i =
                    ((t - ed.span.0) / (ed.span.1 - ed.span.0) * ed.peaks.len() as f64) as usize;
                let v = ed.peaks.get(i).copied().unwrap_or_default() as f64 * 7.;
                cv.line(px, h - 28. - v, px, h - 27. + v, 1., &dim);
            }
            let i = ed.regions.partition_point(|r| r.end <= t);
            let region = ed.regions.get(i).filter(|r| r.start <= t);
            let target =
                region.map_or_else(|| ed.lane.gap_target(t), |r| ed.lane.target(t, r.start));
            let Some(note) = target
                .or_else(|| region.map(|r| r.note as f64))
                .filter(|n| (lo..=hi).contains(n))
            else {
                prev = None;
                continue;
            };
            let py = y(note);
            if let Some(last) = prev {
                cv.line(
                    px - 1.,
                    last,
                    px,
                    py,
                    2.4,
                    &aim.with_alpha(if target.is_some() { 1. } else { 0.55 }),
                );
            }
            prev = Some(py);
        }
        let t = st.engine.position();
        if t >= a && t <= b {
            cv.line(x(t), TOP - 8., x(t), h - 20., 1., &dim);
        }
        for (i, k) in ed.lane.targets.iter().enumerate() {
            if k.time < a || k.time > b || k.value < lo || k.value > hi {
                continue;
            }
            let (px, py) = (x(k.time), y(k.value));
            if ed.target_key == Some(i) {
                cv.circle(px, py, 10., &aim.with_alpha(0.3));
                cv.text(
                    (px + 10.).min(w - 53.),
                    py - 9.,
                    &name(k.value as u8),
                    Label,
                    &fg,
                );
            }
            let radius = if ed.target_key == Some(i) { 6. } else { 4.5 };
            cv.circle(px, py, radius, &fg);
            cv.circle(px, py, radius - 1.3, &aim);
        }
    });
    area.set_content_size(260, 290);
    area.set_hexpand(true);
    let widget: &Widget = area.as_ref();
    navigation_events(widget, s, LEFT, 14.);
    widget.set_cursor_from_name(Some("crosshair"));
    let drag = Rc::new(Cell::new(None));
    for signal in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
        let weak = Rc::downgrade(s);
        let drag = drag.clone();
        widget.connect_raw(signal, move |w, event| {
            let Some(state) = weak.upgrade() else { return };
            let Ok(mut st) = state.try_borrow_mut() else {
                return;
            };
            let Some(ed) = st.create.pitch.as_mut() else {
                return;
            };
            let (a, b) = ed.view;
            let width = (w.width() as f64 - LEFT - 14.).max(1.);
            let step = (w.height() as f64 - TOP - FOOT).max(1.) / (hi - lo);
            let t = a + ((event.x() - LEFT) / width).clamp(0., 1.) * (b - a);
            let midi = (hi - (event.y() - TOP) / step).clamp(lo, hi);
            if signal == sig::PRESSED {
                if event.x() < LEFT || event.y() < TOP - 8. {
                    return;
                }
                let hit = ed
                    .lane
                    .targets
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| k.time >= a && k.time <= b)
                    .map(|(i, k)| {
                        (
                            i,
                            ((k.time - t) * width / (b - a)).hypot((k.value - midi) * step),
                        )
                    })
                    .filter(|(_, d)| *d < 10.)
                    .min_by(|x, y| x.1.total_cmp(&y.1))
                    .map(|(i, _)| i);
                if event.button() == 3 {
                    if let Some(i) = hit {
                        erase(ed, i);
                        st.run_create(changed);
                    }
                    return;
                }
                if event.button() != 1 {
                    return;
                }
                if event.mods().bits() & 1 != 0 || event.y() > w.height() as f64 - FOOT + 9. {
                    ed.range = None;
                    ed.cursor = t;
                    drag.set(Some(Drag::Segment(t)));
                } else {
                    ed.checkpoint();
                    let i = hit.unwrap_or_else(|| ed.add_target(t, midi.round()));
                    ed.target_key = Some(i);
                    ed.cursor = ed.lane.targets[i].time;
                    drag.set(Some(Drag::Point(
                        i,
                        ed.cursor - t,
                        ed.lane.targets[i].value - midi,
                    )));
                }
            } else if let Some(d) = drag.get() {
                if signal == sig::MOTION {
                    match d {
                        Drag::Point(i, dt, dn) => {
                            let keys = &mut ed.lane.targets;
                            if i >= keys.len() {
                                return;
                            }
                            let left = if i == 0 { a } else { a.max(keys[i - 1].time) };
                            let right = keys.get(i + 1).map_or(b, |k| b.min(k.time));
                            if left <= right {
                                keys[i].time = (t + dt).clamp(left, right);
                            }
                            keys[i].value = (midi + dn).round().clamp(0., 127.);
                            ed.cursor = keys[i].time;
                        }
                        Drag::Segment(from) => {
                            ed.range =
                                ((from - t).abs() > 0.03).then_some((from.min(t), from.max(t)));
                        }
                    }
                } else {
                    drag.set(None);
                    if matches!(d, Drag::Segment(_)) {
                        let pos = ed.range.map_or(t, |r| r.0);
                        st.engine.seek(pos);
                    }
                    st.run_create(changed);
                }
            }
            w.queue_draw();
        });
    }
    slot.replace(Some(area.clone()));
    c.append(&area);
    let r = row();
    if let Some(i) = e.target_key.filter(|i| *i < e.lane.targets.len()) {
        let k = &e.lane.targets[i];
        r.append(&label(
            &format!("{} · {:.2} s", name(k.value as u8), k.time),
            Title3,
        ));
        for (caption, delta) in [("− 1", -1.), ("+ 1", 1.)] {
            action(&r, s, caption, false, move |s| {
                let ed = s.create.pitch.as_mut().unwrap();
                ed.checkpoint();
                let key = &mut ed.lane.targets[i];
                key.value = (key.value + delta).clamp(0., 127.);
                changed(s)
            });
        }
        if i + 1 < e.lane.targets.len() {
            let shapes = [
                PitchShape::Hold,
                PitchShape::Linear,
                PitchShape::Smooth,
                PitchShape::In,
                PitchShape::Out,
            ];
            let d = awra::Dropdown::from_strings(&[
                "Palier",
                "Linéaire",
                "Lisse",
                "Accélération",
                "Décélération",
            ]);
            d.set_selected(shapes.iter().position(|p| *p == k.shape).unwrap_or(2) as u32);
            let state = s.clone();
            d.connect_selected_notify(move |d| {
                if updating() {
                    return;
                }
                let Ok(mut st) = state.try_borrow_mut() else {
                    return;
                };
                if let Some(ed) = st.create.pitch.as_mut() {
                    ed.checkpoint();
                    ed.lane.targets[i].shape = shapes[d.selected() as usize];
                }
                st.run_create(changed);
            });
            r.append(&label("Vers la suite", Muted));
            r.append(&d);
        }
        tool(
            &r,
            s,
            "",
            "user-trash-symbolic",
            "Supprimer le point",
            Secondary,
            move |s| {
                erase(s.create.pitch.as_mut().unwrap(), i);
                changed(s)
            },
        );
    } else {
        text(&r, "Glisse sur la forme d’onde pour boucler un mot.");
    }
    space(&r);
    if e.range.is_some() {
        action(&r, s, "Tout écouter", false, |s| {
            s.create.pitch.as_mut().unwrap().range = None;
            changed(s)
        });
    }
    tool(
        &r,
        s,
        "",
        "edit-undo-symbolic",
        "Annuler la retouche (Ctrl+Z)",
        Secondary,
        |s| s.step_pitch(false),
    );
    if e.range.is_none() && (!e.lane.voiced_only || e.lane.targets.is_empty()) {
        action(&r, s, "Points automatiques", false, |s| {
            let ed = s.create.pitch.as_mut().unwrap();
            ed.checkpoint();
            ed.lane.targets = crate::create::pitch::detected_targets(&ed.regions);
            ed.lane.voiced_only = true;
            ed.target_key = None;
            changed(s)
        });
    }
    if e.range.is_none() {
        action(&r, s, "Réinitialiser", false, |s| {
            let ed = s.create.pitch.as_mut().unwrap();
            ed.checkpoint();
            ed.lane.targets = ed.initial.targets.clone();
            ed.lane.voiced_only = ed.initial.voiced_only;
            ed.target_key = None;
            changed(s)
        });
    }
    c.append(&r);
}
