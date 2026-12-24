use super::*;
use crate::create::pitch::Editor;
use studio_core::model::PitchShape;
fn changed(st: &mut Studio) -> Result<()> {
    st.ui_revision += 1;
    st.update_pitch()
}
pub(super) fn player(c: &Col, s: &S, st: &Studio, e: &Editor) {
    let r = row();
    let active = st
        .create
        .preview
        .as_ref()
        .is_some_and(|p| p.tx.label == "Courbe de justesse");
    let playing = active && st.engine.is_playing();
    action(
        &r,
        s,
        if playing {
            "■  Arrêter"
        } else {
            "▶  Écouter"
        },
        true,
        move |s| {
            if active && s.engine.is_playing() {
                s.engine.stop_and_return();
                s.ui_revision += 1;
                Ok(())
            } else {
                s.try_pitch()
            }
        },
    );
    if playing {
        tool(
            &r,
            s,
            "",
            "media-playback-pause-symbolic",
            "Pause sur place · Maj + Espace",
            Secondary,
            |s| {
                s.pause_here();
                Ok(())
            },
        );
    }
    for (name, solo) in [("Solo", true), ("Projet", false)] {
        action(&r, s, name, solo == e.solo, move |s| {
            s.create.pitch.as_mut().unwrap().solo = solo;
            changed(s)
        });
    }
    action(
        &r,
        s,
        if e.bypass {
            "Correction OFF"
        } else {
            "Correction ON"
        },
        !e.bypass,
        |s| {
            let ed = s.create.pitch.as_mut().unwrap();
            ed.bypass = !ed.bypass;
            changed(s)
        },
    );
    let spacer = label("", Muted);
    spacer.set_hexpand(true);
    r.append(&spacer);
    action(&r, s, "Appliquer", true, |s| {
        s.stage_pitch()?;
        s.keep()
    });
    c.append(&r);
}
#[derive(Clone, Copy)]
enum Drag {
    Key(usize),
    Range(f64),
    Handle(usize, bool),
}
pub(super) fn control(
    r: &Col,
    s: &S,
    title: &str,
    val: f64,
    ms: bool,
    set: impl Fn(&mut Editor, f64) + 'static,
) {
    let rail = row();
    rail.set_hexpand(true);
    rail.append(&label(title, Label));
    let knob = awra::Slider::with_range(
        Horizontal,
        if ms { 1. } else { 0. },
        if ms { 250. } else { 100. },
        1.,
    );
    knob.set_hexpand(true);
    knob.set_draw_value(false);
    knob.set_value(val);
    let unit = if ms { "ms" } else { "%" };
    let read = label(&format!("{val:.0} {unit}"), Label);
    read.set_width_chars(6);
    rail.append(&knob);
    rail.append(&read);
    r.append(&rail);
    let state = s.clone();
    let first = Rc::new(Cell::new(true));
    let released = first.clone();
    let widget: &Widget = knob.as_ref();
    widget.connect_raw(sig::RELEASED, move |_, _| released.set(true));
    knob.connect_value_changed(move |k| {
        if updating() {
            return;
        }
        if let Ok(mut st) = state.try_borrow_mut() {
            let v = k.value();
            read.set_text(&format!("{v:.0} {unit}"));
            if let Some(ed) = st.create.pitch.as_mut() {
                if first.replace(false) {
                    ed.checkpoint();
                }
                set(ed, v);
            }
            st.run_create(|s| s.update_pitch());
        }
    });
}
pub(super) fn globals(c: &Col, s: &S, e: &Editor) {
    let r = row();
    control(
        &r,
        s,
        "Intensité globale",
        100. * e.lane.strength,
        false,
        |ed, v| ed.lane.strength = v / 100.,
    );
    control(
        &r,
        s,
        "Temps de correction",
        e.lane.speed_ms,
        true,
        |ed, v| ed.lane.speed_ms = v,
    );
    c.append(&r);
}
pub(super) fn show(c: &Col, s: &S, e: &Editor, slot: &RefCell<Option<awra::DrawingArea>>) {
    let weak = Rc::downgrade(s);
    let area = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
        let Some(state) = weak.upgrade() else { return };
        let Ok(st) = state.try_borrow() else { return };
        let Some(e) = st.pitch_editor() else { return };
        let (w, h) = (w as f64, h as f64);
        if w < 150. || h < 185. {
            return;
        }
        let (a, b) = e.view;
        let x = |t: f64| 48. + (w - 60.) * (t - a) / (b - a);
        let time = |px: f64| a + (px - 48.) * (b - a) / (w - 60.);
        let fg = awra::StyleManager::default()
            .color("foreground")
            .unwrap_or(RGBA::new(1., 1., 1., 1.));
        let blue = RGBA::new(0.24, 0.66, 1., 1.);
        let amber = RGBA::new(0.98, 0.64, 0.27, 1.);
        let violet = RGBA::new(0.63, 0.47, 1., 1.);
        let dim = fg.with_alpha(0.55);
        let top = h * 0.49;
        let base = h - 53.;
        let y = |v: f64| base - (base - top) * v;
        cv.round_rect(0., 0., w, h, 10., Some(&fg.with_alpha(0.035)), 0., None);
        cv.text(12., 5., "●  Chant", Label, &amber);
        cv.text(
            94.,
            5.,
            if e.bypass {
                "●  Désactivée"
            } else {
                "●  Correction estimée"
            },
            Label,
            &blue,
        );
        if w > 800. {
            cv.text(
                w * 0.38,
                5.,
                "Ctrl + molette pour zoomer · Molette pour défiler",
                Label,
                &dim,
            );
        }
        if w > 440. {
            cv.text(w - 174., 5., "Clique pour un point", Label, &violet);
        }
        for i in 0..=4 {
            let t = a + (b - a) * i as f64 / 4.;
            cv.line(x(t), 26., x(t), h - 19., 1., &fg.with_alpha(0.08));
            cv.text(
                (x(t) - 19.).min(w - 56.),
                h - 18.,
                &format!("{t:.2} s"),
                Label,
                &dim,
            );
        }
        for v in [0., 0.5, 1.] {
            cv.line(48., y(v), w - 12., y(v), 1., &fg.with_alpha(0.14));
            cv.text(6., y(v) - 8., &format!("{:.0}%", 100. * v), Label, &dim);
        }
        let mut low = 128.;
        let mut high = 0.;
        for r in &e.regions {
            if r.start <= b && r.end >= a {
                low = f64::min(low, r.note as f64);
                high = f64::max(high, r.note as f64);
            }
        }
        for &(t, m) in &e.points {
            if t >= a && t <= b {
                low = low.min(m as f64);
                high = high.max(m as f64);
            }
        }
        let pitch_y = |m: f64| 30. + (high + 1. - m) / (high - low + 2.).max(3.) * (top - 54.);
        let mut prev: Option<(f64, f64, f64)> = None;
        let mut shift = 0.;
        for &(t, m) in &e.points {
            if t < a || t > b {
                continue;
            }
            let i = e.regions.partition_point(|r| r.end <= t);
            let v = e.regions.get(i).filter(|r| r.start <= t).map_or(0., |r| {
                (e.lane.target(t, r.start).unwrap_or(r.note as f64) - m as f64).clamp(-12., 12.)
                    * r.amount
                    * e.lane.intensity(t)
            });
            let v = if e.bypass { 0. } else { v };
            let py = pitch_y(m as f64);
            if py < 23. || py > top - 12. {
                prev = None;
                continue;
            }
            if let Some((u, p, q)) = prev {
                if t - u < 0.021 {
                    shift += (v - shift) * (1. - f64::exp(-(t - u) * 1000. / e.lane.speed_ms));
                    cv.line(x(u), p, x(t), py, 1.8, &amber.with_alpha(0.85));
                    cv.line(
                        x(u),
                        q,
                        x(t),
                        pitch_y(m as f64 + shift).clamp(23., top - 12.),
                        2.3,
                        &blue,
                    );
                } else {
                    shift = 0.;
                }
            } else {
                shift = 0.;
            }
            prev = Some((t, py, pitch_y(m as f64 + shift).clamp(23., top - 12.)));
        }
        for i in 48..(w - 12.) as usize {
            let px = i as f64;
            let t = time(px);
            let u = time(px + 1.);
            let v = e.lane.value(t);
            cv.line(
                px,
                base,
                px,
                y(e.lane.intensity(t)),
                1.,
                &violet.with_alpha(0.13),
            );
            cv.line(px, y(v), px + 1., y(e.lane.value(u)), 2.3, &violet);
            if i % 2 == 0 {
                let idx = ((t - e.span.0) / (e.span.1 - e.span.0) * e.peaks.len() as f64) as usize;
                let amp = e.peaks.get(idx).copied().unwrap_or(0.) as f64 * 12.;
                cv.line(px, h - 34. - amp, px, h - 33. + amp, 1.4, &dim);
            }
        }
        for &(l, r, v) in &e.lane.sections {
            if r > a && l < b {
                cv.fill_rect(
                    x(l.max(a)),
                    base - 3.,
                    x(r.min(b)) - x(l.max(a)),
                    3.,
                    &amber.with_alpha((1. - v * 0.6) as f32),
                );
            }
        }
        if let Some((l, r)) = e.range {
            let left = x(l.max(a));
            let right = x(r.min(b));
            if left < right {
                cv.fill_rect(left, 24., right - left, h - 43., &blue.with_alpha(0.13));
                for px in [left, right] {
                    cv.line(px, 25., px, h - 20., 1.5, &blue);
                }
            }
        }
        for (i, k) in e.lane.keys.iter().enumerate() {
            if k.time < a || k.time > b {
                continue;
            }
            let selected = e.key == Some(i);
            let col = if selected { &amber } else { &violet };
            let px = x(k.time);
            let py = y(k.value);
            if selected {
                if let (PitchShape::Bezier(v1, v2), Some(end)) = (k.shape, e.lane.keys.get(i + 1)) {
                    let dx = (x(end.time) - px) / 3.;
                    for (x0, y0, x1, y1) in [
                        (px, py, px + dx, y(v1)),
                        (x(end.time), y(end.value), px + 2. * dx, y(v2)),
                    ] {
                        cv.line(x0, y0, x1, y1, 1.3, &amber);
                        cv.round_rect(x1 - 4., y1 - 4., 8., 8., 4., Some(&amber), 0., None);
                    }
                }
            }
            cv.round_rect(px - 5., py - 5., 10., 10., 5., Some(col), 1.5, Some(&fg));
        }
        let t = st.engine.position();
        if t >= a && t <= b {
            cv.line(x(t), 24., x(t), h - 18., 1.4, &fg.with_alpha(0.84));
        }
    });
    area.set_content_size(260, 244);
    area.set_size_request(260, 244);
    area.set_hexpand(true);
    let widget: &Widget = area.as_ref();
    navigation_events(widget, s, 48., 12.);
    let drag = Rc::new(Cell::new(None));
    for sigid in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
        let drag = drag.clone();
        let weak = Rc::downgrade(s);
        widget.connect_raw(sigid, move |w, event| {
            let Some(state) = weak.upgrade() else { return };
            let Ok(mut st) = state.try_borrow_mut() else {
                return;
            };
            let Some(ed) = st.create.pitch.as_mut() else {
                return;
            };
            let (a, b) = ed.view;
            let width = (w.width() as f64 - 60.).max(1.);
            let h = w.height() as f64;
            let t = a + ((event.x() - 48.) / width).clamp(0., 1.) * (b - a);
            let v = ((h - 53. - event.y()) / (h * 0.51 - 53.).max(1.)).clamp(0., 1.);
            let near = |time: f64, val: f64| {
                ((time - t) * width / (b - a)).hypot((val - v) * (h * 0.51 - 53.)) < 10.
            };
            if sigid == sig::PRESSED {
                if event.button() != 1 {
                    return;
                }
                ed.cursor = t;
                if event.y() > h - 44. || event.y() < h * 0.49 - 10. {
                    drag.set(Some(Drag::Range(t)));
                    ed.range = None;
                    ed.key = None;
                } else {
                    ed.checkpoint();
                    let mut handle = None;
                    if let Some(i) = ed.key {
                        if let (Some(k), Some(end)) = (ed.lane.keys.get(i), ed.lane.keys.get(i + 1))
                        {
                            if let PitchShape::Bezier(p, q) = k.shape {
                                let d = (end.time - k.time) / 3.;
                                if near(k.time + d, p) {
                                    handle = Some(Drag::Handle(i, false))
                                } else if near(k.time + 2. * d, q) {
                                    handle = Some(Drag::Handle(i, true))
                                }
                            }
                        }
                    }
                    if handle.is_some() {
                        drag.set(handle)
                    } else {
                        if ed.lane.keys.is_empty() {
                            if t - ed.span.0 > 0.01 {
                                ed.insert(ed.span.0, 1.);
                            }
                            if ed.span.1 - t > 0.01 {
                                ed.insert(ed.span.1, 1.);
                            }
                        }
                        let i = ed
                            .lane
                            .keys
                            .iter()
                            .position(|k| near(k.time, k.value))
                            .unwrap_or_else(|| ed.insert(t, v));
                        ed.key = Some(i);
                        drag.set(Some(Drag::Key(i)));
                    }
                }
            } else if let Some(mode) = drag.get() {
                if sigid == sig::MOTION {
                    match mode {
                        Drag::Range(start) => {
                            ed.range =
                                ((t - start).abs() > 0.03).then_some((start.min(t), start.max(t)));
                        }
                        Drag::Handle(i, right) => {
                            let Some(k) = ed.lane.keys.get_mut(i) else {
                                return;
                            };
                            if let PitchShape::Bezier(ref mut p, ref mut q) = k.shape {
                                if right {
                                    *q = v
                                } else {
                                    *p = v
                                }
                            }
                        }
                        Drag::Key(i) => {
                            let keys = &mut ed.lane.keys;
                            if i >= keys.len() {
                                return;
                            }
                            let lo = if i == 0 { a } else { keys[i - 1].time + 0.001 };
                            let hi = keys.get(i + 1).map_or(b, |k| k.time - 0.001);
                            keys[i].time = t.max(lo).min(hi);
                            keys[i].value = v;
                            ed.cursor = keys[i].time;
                        }
                    }
                } else {
                    drag.set(None);
                    if matches!(mode, Drag::Range(_))
                        && ed.range.is_none()
                        && event.y() < h * 0.49 - 10.
                    {
                        ed.checkpoint();
                        let value = ed.lane.value(t);
                        if ed.lane.keys.is_empty() {
                            ed.insert(ed.span.0, 1.);
                            ed.insert(ed.span.1, 1.);
                        }
                        ed.key = Some(ed.insert(t, value));
                    }
                    let seek = matches!(mode, Drag::Range(_)).then(|| ed.range.map_or(t, |r| r.0));
                    st.run_create(changed);
                    if let Some(pos) = seek {
                        st.engine.seek(pos);
                    }
                }
            }
            w.queue_draw();
        });
    }
    slot.replace(Some(area.clone()));
    c.append(&area);
    let r = row();
    if let Some(i) = e.key {
        let k = &e.lane.keys[i];
        r.append(&label(&format!("{:.2} s", k.time), Label));
        control(&r, s, "Point", k.value * 100., false, move |ed, v| {
            ed.lane.keys[i].value = v / 100.
        });
        if let Some(next) = e.lane.keys.get(i + 1) {
            let shapes = [
                PitchShape::Linear,
                PitchShape::Smooth,
                PitchShape::In,
                PitchShape::Out,
                PitchShape::Hold,
                PitchShape::Bezier(k.value, next.value),
            ];
            let d = awra::Dropdown::from_strings(&[
                "Linéaire",
                "Lisse",
                "Accélération",
                "Décélération",
                "Palier",
                "Bézier",
            ]);
            d.set_selected(shapes.iter().position(|p| *p == k.shape).unwrap_or(5) as u32);
            let state = s.clone();
            d.connect_selected_notify(move |d| {
                if updating() {
                    return;
                }
                if let Ok(mut st) = state.try_borrow_mut() {
                    if let Some(ed) = st.create.pitch.as_mut() {
                        if let Some(shape) = shapes.get(d.selected() as usize) {
                            ed.checkpoint();
                            ed.lane.keys[i].shape = *shape;
                        }
                    }
                    st.run_create(changed);
                }
            });
            r.append(&label("Vers le suivant", Muted));
            r.append(&d);
        }
        action(&r, s, "Supprimer", false, move |s| {
            let ed = s.create.pitch.as_mut().unwrap();
            ed.checkpoint();
            ed.lane.keys.remove(i);
            ed.key = None;
            changed(s)
        });
    } else if let Some((l, h)) = e.range {
        let v = e
            .lane
            .sections
            .iter()
            .find(|r| r.0 <= l && r.1 >= h)
            .map_or(e.lane.strength, |r| r.2);
        control(
            &r,
            s,
            &format!("Segment · {l:.2} – {h:.2} s"),
            100. * v,
            false,
            move |ed, v| ed.lane.set_section(l, h, v / 100.),
        );
    } else {
        text(&r,"Clique dans la grille pour ajouter un point. Glisse sur la voix pour boucler un segment.");
    }
    if e.range.is_some() {
        action(&r, s, "Tout le passage", false, |s| {
            let e = s.create.pitch.as_mut().unwrap();
            e.range = None;
            e.key = None;
            changed(s)
        });
    }
    c.append(&r);
    let r = row();
    action(&r, s, "Annuler la retouche", false, |s| s.step_pitch(false));
    if e.range.is_none() {
        action(&r, s, "Réinitialiser", false, |s| {
            let ed = s.create.pitch.as_mut().unwrap();
            ed.checkpoint();
            let targets = std::mem::take(&mut ed.lane.targets);
            let voiced_only = ed.lane.voiced_only;
            ed.lane = ed.initial.clone();
            ed.lane.voiced_only = voiced_only;
            ed.lane.targets = targets;
            ed.key = None;
            ed.range = None;
            changed(s)
        });
    }
    action(&r, s, "Fermer l’essai", false, |s| {
        s.discard_preview();

        s.create.voice_tab = 0;
        s.ui_revision += 1;
        Ok(())
    });
    c.append(&r);
}
