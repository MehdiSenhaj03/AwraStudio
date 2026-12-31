use super::*;
mod automation;
mod targets;
use awra::{gdk::RGBA, sig};
use std::cell::Cell;
fn name(n: u8) -> String {
    format!(
        "{}{}",
        studio_core::effects::KEYS[(n % 12) as usize],
        n as i32 / 12 - 1
    )
}
fn invalidate(s: &mut Studio) {
    if s.create
        .preview
        .as_ref()
        .is_some_and(|p| p.tx.label == "Courbe de justesse")
    {
        s.discard_preview();
    }
}
pub(super) fn show(
    c: &Col,
    s: &S,
    st: &Studio,
    area: &RefCell<Option<awra::DrawingArea>>,
    ruler_slot: &RefCell<Option<awra::DrawingArea>>,
) {
    let drafts = st
        .create
        .pitch_drafts
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, ed)| st.pitch_compatible(ed))
        .collect::<Vec<_>>();
    if !drafts.is_empty() {
        let mut names = vec![format!("Reprendre un brouillon ({})", drafts.len())];
        let mut ids = Vec::new();
        for (i, d) in drafts {
            let track = st.doc.project.track(d.id).unwrap();
            names.push(format!(
                "{} · {:.2} – {:.2} s",
                track.name, d.span.0, d.span.1
            ));
            ids.push(i);
        }
        let menu =
            crate::ui::dropdown(&names.iter().map(String::as_str).collect::<Vec<_>>());
        menu.set_halign(awra::Align::Start);
        let state = s.clone();
        menu.connect_selected_notify(move |d| {
            if updating() || d.selected() == 0 {
                return;
            }
            let Some(&i) = ids.get(d.selected() as usize - 1) else {
                return;
            };
            let Ok(mut st) = state.try_borrow_mut() else {
                return;
            };
            if !st
                .create
                .pitch_drafts
                .get(i)
                .is_some_and(|e| st.pitch_compatible(e))
            {
                return;
            }
            invalidate(&mut st);
            let draft = st.create.pitch_drafts.remove(i);
            st.install_editor(draft);
            st.note("Brouillon retrouvé.");
        });
        c.append(&menu);
    }
    if st.pitch_editor().is_none() && st.voice().is_some_and(|t|t.clips.is_empty()) {
        text(c,"Piste vide · Enregistre ou importe une voix pour modifier ses notes.");
        return;
    }
    let Some(ed) = st.pitch_editor() else {
        if st.create.job.is_none() {
            if st.create.pitch.is_some() {
                text(c,"La prise ou sa correction a changé. Le brouillon reste disponible si tu annules cette modification.");
            }
            action(c, s, "Analyser ce passage", true, |s| s.open_pitch())
        }
        return;
    };
    let head = row();
    sections(
        &head,
        s,
        &["Notes cibles", "Intensité", "Blocs de notes"],
        if ed.target_mode {
            0
        } else if ed.notes_mode {
            2
        } else {
            1
        },
        |s, i| {
            if let Some(ed) = s.create.pitch.as_mut() {
                ed.target_mode = i == 0;
                ed.notes_mode = i == 2;
            }
            Ok(())
        },
    );
    let track = st.doc.project.track(ed.id).unwrap();
    let scope = label(
        &format!("{} · {:.2} – {:.2} s", track.name, ed.span.0, ed.span.1),
        Muted,
    );
    scope.set_hexpand(true);
    scope.set_ellipsize(awra::pango::EllipsizeMode::End);
    head.append(&scope);
    c.append(&head);
    if st.voice().is_none_or(|t| t.id != ed.id) || st.span() != ed.span {
        let bar = row();
        text(&bar, "Le brouillon reste sur la prise ci-dessus.");
        action(&bar, s, "Ouvrir la sélection", false, |s| {
            invalidate(s);
            s.open_pitch()
        });
        c.append(&bar);
    }
    automation::player(c, s, st, ed);
    navigator(c, s, ed);
    if !ed.notes_mode {
        automation::globals(c, s, ed);
    }
    let margins = if ed.target_mode {
        (52., 14.)
    } else if ed.notes_mode {
        (42., 6.)
    } else {
        (48., 12.)
    };
    if let Some((a, b)) = ed.range {
        let bar = row();
        text(&bar, &format!("{a:.2} – {b:.2} s"));
        for (caption, part) in [
            ("Réinitialiser la sélection", "all"),
            ("Notes seules", "notes"),
            ("Intensité seule", "intensity"),
        ] {
            action(&bar, s, caption, part == "all", move |s| {
                let ed = s.create.pitch.as_mut().unwrap();
                ed.reset_range((a, b), part)?;
                s.ui_revision += 1;
                s.update_pitch()
            });
        }
        action(&bar, s, "Désélectionner", false, |s| {
            s.create.pitch.as_mut().unwrap().range = None;
            s.ui_revision += 1;
            s.update_pitch()
        });
        c.append(&bar);
    } else {
        text(
            c,
            "Maj + glisser sur la règle pour sélectionner et réinitialiser un passage.",
        );
    }
    ruler(c, s, ruler_slot, margins);
    if ed.target_mode {
        targets::show(c, s, ed, area);
        return;
    }
    if !ed.notes_mode {
        automation::show(c, s, ed, area);
        return;
    }
    let r = row();
    let sel = ed.selected;
    let picked = &ed.regions[sel];
    text(&r, "Hauteur");
    action(&r, s, "Couper ici", false, |s| {
        invalidate(s);
        if let Some(ed) = s.create.pitch.as_mut() {
            ed.checkpoint();
            ed.split()?;
        }
        s.ui_revision += 1;
        Ok(())
    });
    action(&r, s, "Tout à 0 %", false, |s| {
        invalidate(s);
        if let Some(ed) = s.create.pitch.as_mut() {
            ed.checkpoint();
            for x in &mut ed.regions {
                x.amount = 0.;
            }
        }
        s.ui_revision += 1;
        Ok(())
    });
    if ed.range.is_none() {
        action(&r, s, "Réinitialiser", false, |s| {
            invalidate(s);
            if let Some(ed) = s.create.pitch.as_mut() {
                ed.checkpoint();
                ed.regions = ed.original.clone();
                ed.selected = 0;
                ed.view = ed.span;
                ed.cursor = ed.regions[0].start;
            }
            s.ui_revision += 1;
            Ok(())
        });
    }
    c.append(&r);
    let (a, b) = ed.view;
    let (start, end) = ed.span;

    let notes = ed.regions.clone();
    let peaks = ed.peaks.clone();
    let state = Rc::downgrade(s);
    let lo = notes
        .iter()
        .filter(|r| r.end > a && r.start < b)
        .map(|r| r.note)
        .min()
        .unwrap_or(60) as f64
        - 2.;
    let hi = (notes
        .iter()
        .filter(|r| r.end > a && r.start < b)
        .map(|r| r.note)
        .max()
        .unwrap_or(60) as f64
        + 2.)
        .max(lo + 8.);
    let drag = Rc::new(Cell::new(None::<(usize, f64, u8, u8, f64)>));
    let active = drag.clone();
    let strength = Rc::new(Cell::new(picked.amount));
    let live = strength.clone();
    let slot = area;
    let area = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
        let Some(state) = state.upgrade() else { return };
        let Ok(st) = state.try_borrow() else { return };
        let Some(ed) = st.pitch_editor() else { return };
        let (a, b) = ed.view;
        let points = &ed.points;
        let w = w as f64;
        let h = h as f64;
        if w < 60. || h < 80. {
            return;
        }
        let x = |t: f64| 42. + (w - 48.) * (t - a) / (b - a);
        let dy = (h - 62.) / (hi - lo);
        let y = |k: f64| 12. + (hi - k) * dy;
        let fg = awra::StyleManager::default()
            .color("foreground")
            .unwrap_or(RGBA::new(1., 1., 1., 1.));
        let purple = RGBA::new(0.55, 0.38, 1., 1.);
        let teal = RGBA::new(0.21, 0.83, 0.74, 1.);
        let gold = RGBA::new(1., 0.74, 0.28, 1.);
        for k in lo as u8..=hi as u8 {
            let row = y(k as f64);
            cv.line(42., row, w - 6., row, 1., &fg.with_alpha(0.09));
            if dy > 15. || k % 2 == 0 && dy > 8. || k % 12 == 0 {
                cv.text(2., row - 8., &name(k), Label, &fg.with_alpha(0.75));
            }
        }
        for i in 0..=4 {
            let t = a + (b - a) * i as f64 / 4.;
            cv.line(x(t), 5., x(t), h - 20., 1., &fg.with_alpha(0.14));
            cv.text(
                (x(t) - 18.).min(w - 58.),
                h - 18.,
                &format!("{t:.2} s"),
                Label,
                &fg,
            );
        }
        for i in (42..w as usize - 6).step_by(2) {
            let t = a + (b - a) * (i as f64 - 42.) / (w - 48.);
            let peak = peaks
                .get(((t - start) / (end - start) * peaks.len() as f64) as usize)
                .copied()
                .unwrap_or(0.);
            let size = peak as f64 * 12.;
            cv.line(
                i as f64,
                h - 34. - size,
                i as f64,
                h - 33. + size,
                1.5,
                &fg.with_alpha(0.42),
            );
        }
        for (i, n) in notes.iter().enumerate() {
            if n.end <= a || n.start >= b {
                continue;
            }
            let chosen = active.get().map_or(sel, |d| d.0) == i;
            let note = active.get().filter(|d| d.0 == i).map_or(n.note, |d| d.3);
            let col = if chosen { &gold } else { &purple };
            let height = (dy * 0.78).clamp(4., 22.);
            let left = x(n.start.max(a));
            let width = (x(n.end.min(b)) - left - 1.).max(2.);
            let top = y(note as f64) - height / 2.;
            cv.round_rect(
                left,
                top,
                width,
                height,
                3.,
                Some(&col.with_alpha(
                    (0.16 + 0.65 * if i == sel { live.get() } else { n.amount }) as f32,
                )),
                1.,
                Some(col),
            );
            if width > 38. && height > 14. {
                cv.text(left + 4., top + height / 2. - 8., &name(note), Label, &fg);
            }
        }
        for pair in points.windows(2) {
            let [(t, m), (u, n)] = [pair[0], pair[1]];
            if t >= a
                && u <= b
                && u - t < 0.018
                && (m - n).abs() < 3.
                && m as f64 >= lo
                && m as f64 <= hi
                && n as f64 >= lo
                && n as f64 <= hi
            {
                cv.line(x(t), y(m as f64), x(u), y(n as f64), 1.8, &teal);
            }
        }
        let t = active.get().map_or(st.engine.position(), |d| d.4);
        if t >= a && t <= b {
            cv.line(x(t), 2., x(t), h - 20., 1., &gold);
        }
    });
    area.set_content_size(260, 240);
    area.set_size_request(260, 240);
    area.set_hexpand(true);
    let widget: &Widget = area.as_ref();
    slot.replace(Some(area.clone()));
    navigation_events(widget, s, 42., 6.);
    for signal in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
        let drag = drag.clone();
        let state = s.clone();
        widget.connect_raw(signal, move |w, e| {
            if signal == sig::PRESSED {
                if e.button() != 1 {
                    return;
                }
                let Ok(st) = state.try_borrow() else { return };
                let Some(ed) = st.pitch_editor() else { return };
                let t =
                    a + (b - a) * ((e.x() - 42.) / (w.width() as f64 - 48.).max(1.)).clamp(0., 1.);
                if let Some((i, r)) = ed
                    .regions
                    .iter()
                    .enumerate()
                    .find(|(_, r)| r.start <= t && r.end >= t)
                {
                    drag.set(Some((i, e.y(), r.note, r.note, t)));
                }
            } else if let Some((i, origin, old, current, t)) = drag.get() {
                if signal == sig::MOTION {
                    let dy = (w.height() as f64 - 62.).max(1.) / (hi - lo);
                    let key = (old as f64 + ((origin - e.y()) / dy).round()).clamp(24., 96.) as u8;
                    drag.set(Some((i, origin, old, key, t)));
                } else {
                    drag.set(None);
                    if let Ok(mut st) = state.try_borrow_mut() {
                        if let Some(ed) = st.create.pitch.as_mut().filter(|ed| i < ed.regions.len())
                        {
                            ed.selected = i;
                            ed.cursor = t;
                            if old != current {
                                ed.checkpoint();
                                ed.set_block_note(i, current);
                            }
                        }
                        if old != current {
                            st.run_create(|s| s.update_pitch());
                        }
                        st.ui_revision += 1;
                    }
                }
            }
            w.queue_draw();
        });
    }
    c.append(&area);
    let r = row();
    for (title, delta) in [("− 1", -1), ("+ 1", 1)] {
        action(&r, s, title, false, move |s| {
            if let Some(ed) = s.create.pitch.as_mut() {
                ed.checkpoint();
                let note = (ed.regions[ed.selected].note as i32 + delta).clamp(24, 96) as u8;
                ed.set_block_note(ed.selected, note);
            }
            s.ui_revision += 1;
            s.update_pitch()
        });
    }
    automation::control(
        &r,
        s,
        &format!(
            "{} · {:.2}–{:.2} s · Intensité",
            name(picked.note),
            picked.start,
            picked.end
        ),
        picked.amount * 100.,
        false,
        move |ed, v| {
            strength.set(v / 100.);
            area.queue_draw();
            ed.regions[ed.selected].amount = v / 100.;
        },
    );
    c.append(&r);
    text(c,"Vert · voix chantée     Violet · notes visées     Jaune · sélection. Glisse une note vers le haut ou le bas. Clique dans une note puis coupe-la pour corriger un seul mot.");
}

fn navigation_events(widget: &Widget, s: &S, left: f64, right: f64) {
    if left > 0. {
        widget.set_tooltip_text(Some(
            "Ctrl + molette pour zoomer ici · Molette pour défiler dans le temps",
        ));
    }
    let weak = Rc::downgrade(s);
    widget.connect_raw(sig::SCROLL, move |w, e| {
        let Some(state) = weak.upgrade() else { return };
        let Ok(mut st) = state.try_borrow_mut() else {
            return;
        };
        let Some(ed) = st.create.pitch.as_mut() else {
            return;
        };
        let anchor = ((w.pointer_position().map_or(e.x(), |p| p.0) - left)
            / (w.width() as f64 - left - right).max(1.))
        .clamp(0., 1.);
        let horizontal = e.dx().abs() > e.dy().abs();
        let delta = if horizontal { e.dx() } else { e.dy() };
        let pan = horizontal || e.mods().bits() & 2 == 0;
        let before = ed.view;
        if pan && before == ed.span {
            return;
        }
        if pan {
            ed.navigate(anchor, 1., delta * 0.14);
        } else {
            ed.navigate(anchor, 1.28_f64.powf(delta.clamp(-4., 4.)), 0.);
        }
        e.stop();
        if ed.view == before {
            return;
        }
        st.ui_revision += 1;
        w.queue_draw();
    });
}

fn navigator(c: &Col, s: &S, ed: &crate::create::pitch::Editor) {
    let bar = Col::new(Horizontal, 5);
    for (name, factor) in [("−", 2.), ("+", 0.5)] {
        action(&bar, s, name, false, move |s| {
            if let Some(ed) = s.create.pitch.as_mut() {
                let anchor = (ed.cursor - ed.view.0) / (ed.view.1 - ed.view.0);
                ed.navigate(
                    if (0.0..=1.).contains(&anchor) {
                        anchor
                    } else {
                        0.5
                    },
                    factor,
                    0.,
                );
                s.ui_revision += 1;
            }
            Ok(())
        });
    }
    let zoom = (ed.span.1 - ed.span.0) / (ed.view.1 - ed.view.0);
    bar.append(&label(&format!("×{zoom:.1}"), Label));
    let state = Rc::downgrade(s);
    let nav = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
        let Some(state) = state.upgrade() else { return };
        let Ok(st) = state.try_borrow() else { return };
        let Some(ed) = st.pitch_editor() else { return };
        let (w, h) = (w as f64, h as f64);
        if w < 2. || h < 4. {
            return;
        }
        let x = |t: f64| w * (t - ed.span.0) / (ed.span.1 - ed.span.0);
        let ink = awra::StyleManager::default()
            .color("accent")
            .unwrap_or(RGBA::new(0.55, 0.44, 1., 1.));
        let fg = awra::StyleManager::default()
            .color("foreground")
            .unwrap_or(RGBA::new(1., 1., 1., 1.));
        cv.round_rect(0., 0., w, h, 6., Some(&fg.with_alpha(0.05)), 0., None);
        for i in (0..w as usize).step_by(2) {
            let j = (i as f64 / w * ed.peaks.len() as f64) as usize;
            let peak = ed.peaks.get(j).copied().unwrap_or_default() as f64 * (h - 5.) / 2.;
            cv.line(
                i as f64,
                h / 2. - peak,
                i as f64,
                h / 2. + peak + 0.8,
                1.,
                &fg.with_alpha(0.45),
            );
        }
        let a = x(ed.view.0);
        let b = x(ed.view.1);
        cv.round_rect(
            a,
            1.,
            (b - a).max(3.),
            h - 2.,
            4.,
            Some(&ink.with_alpha(0.25)),
            1.6,
            Some(&ink),
        );
        let t = x(ed.cursor);
        cv.line(t, 1., t, h - 1., 1.5, &fg);
    });
    nav.set_content_size(72, 30);
    nav.set_hexpand(true);
    nav.set_cursor_from_name(Some("grab"));
    nav.set_tooltip_text(Some("Vue d’ensemble · Glisse le cadre violet ou clique pour te déplacer. Double-clic pour tout voir."));
    let widget: &Widget = nav.as_ref();
    navigation_events(widget, s, 0., 0.);
    let grab = Rc::new(Cell::new(None::<f64>));
    for signal in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
        let grip = grab.clone();
        let weak = Rc::downgrade(s);
        widget.connect_raw(signal, move |w, e| {
            let Some(state) = weak.upgrade() else { return };
            let Ok(mut st) = state.try_borrow_mut() else {
                return;
            };
            let Some(ed) = st.create.pitch.as_mut() else {
                return;
            };
            let f = (e.x() / w.width().max(1) as f64).clamp(0., 1.);
            let t = ed.span.0 + f * (ed.span.1 - ed.span.0);
            let len = ed.view.1 - ed.view.0;
            if signal == sig::PRESSED {
                if e.button() != 1 {
                    return;
                }
                if e.n_press() >= 2 {
                    ed.view = ed.span;
                    grip.set(None);
                    st.ui_revision += 1;
                    return;
                }
                if ed.view == ed.span {
                    ed.navigate(f, 0.5, 0.);
                }
                let offset = if (ed.view.0..=ed.view.1).contains(&t) {
                    t - ed.view.0
                } else {
                    (ed.view.1 - ed.view.0) / 2.
                };
                grip.set(Some(offset));
            }
            if let Some(offset) = grip.get() {
                ed.navigate(0., 1., (t - offset - ed.view.0) / len);
                w.queue_draw();
                if signal == sig::RELEASED {
                    grip.set(None);
                    st.ui_revision += 1;
                }
            }
        });
    }
    bar.append(&nav);
    if ed.range.is_some() {
        action(&bar, s, "Cadrer", false, |s| {
            if let Some(ed) = s.create.pitch.as_mut() {
                if let Some((a, b)) = ed.range {
                    let margin = ((b - a) * 0.1).max(0.04);
                    ed.view = ((a - margin).max(ed.span.0), (b + margin).min(ed.span.1));
                    s.ui_revision += 1;
                }
            }
            Ok(())
        });
    }
    action(&bar, s, "Tout voir", false, |s| {
        if let Some(ed) = s.create.pitch.as_mut() {
            ed.view = ed.span;
            s.ui_revision += 1;
        }
        Ok(())
    });
    c.append(&bar);
}

fn ruler(c: &Col, s: &S, slot: &RefCell<Option<awra::DrawingArea>>, (left, right): (f64, f64)) {
    let weak = Rc::downgrade(s);
    let area = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
        let Some(state) = weak.upgrade() else { return };
        let Ok(st) = state.try_borrow() else { return };
        let Some(e) = st.pitch_editor() else { return };
        let (a, b) = e.view;
        let (w, h) = (w as f64, h as f64);
        let width = w - left - right;
        if width < 100. {
            return;
        }
        let x = |t: f64| left + (t - a) * width / (b - a);
        let fg = awra::StyleManager::default()
            .color("foreground")
            .unwrap_or(RGBA::new(1., 1., 1., 1.));
        let ink = RGBA::new(0.55, 0.42, 1., 1.);
        cv.round_rect(0., 0., w, h, 6., Some(&fg.with_alpha(0.055)), 0., None);
        cv.text(7., 6., "▶", Label, &ink);
        if let Some((l, r)) = e.range {
            if l < b && r > a {
                cv.fill_rect(
                    x(l.max(a)),
                    0.,
                    x(r.min(b)) - x(l.max(a)),
                    h,
                    &ink.with_alpha(0.18),
                );
            }
        }
        let step = [
            0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 15., 30., 60., 120., 300.,
        ]
        .into_iter()
        .find(|t| t * width / (b - a) >= 88.)
        .unwrap_or(300.);
        let stamp = |t: f64| {
            let n = (t * 100.).round() as u64;
            format!("{:02}:{:02}.{:02}", n / 6000, n / 100 % 60, n % 100)
        };
        let pos = st.engine.position();
        let px = x(pos);
        for i in (a * 4. / step).ceil() as i64..=(b * 4. / step).floor() as i64 {
            let t = i as f64 * step / 4.;
            let u = x(t);
            let major = i % 4 == 0;
            cv.line(
                u,
                h - if major { 9. } else { 4. },
                u,
                h,
                1.,
                &fg.with_alpha(0.34),
            );
            if major && u < w - 35. && (!(a..=b).contains(&pos) || (u - px).abs() > 81.) {
                cv.text(u - 30., 2., &stamp(t), Label, &fg.with_alpha(0.76));
            }
        }
        if (a..=b).contains(&pos) {
            let tx = (px - 36.).clamp(0., w - 74.);
            cv.round_rect(tx, 1., 74., 20., 5., Some(&ink), 0., None);
            cv.text(tx + 6., 2., &stamp(pos), Label, &RGBA::new(1., 1., 1., 1.));
            cv.line(px, 16., px, h, 2., &ink);
            cv.circle(px, h - 4., 4., &ink);
        }
    });
    area.set_content_size(260, 30);
    area.set_hexpand(true);
    let w: &Widget = area.as_ref();
    navigation_events(w, s, left, right);
    w.set_cursor_from_name(Some("ew-resize"));
    w.set_tooltip_text(Some(
        "Clique ou glisse pour déplacer la lecture · Maj + glisser pour sélectionner · Ctrl + molette pour zoomer",
    ));
    let origin = Rc::new(Cell::new(None::<f64>));
    let down = Rc::new(Cell::new(false));
    for signal in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
        let origin = origin.clone();
        let drag = down.clone();
        let weak = Rc::downgrade(s);
        w.connect_raw(signal, move |w, event| {
            if signal == sig::PRESSED {
                drag.set(event.button() == 1)
            }
            if !drag.get() {
                return;
            }
            if signal == sig::RELEASED {
                drag.set(false)
            }
            let Some(state) = weak.upgrade() else { return };
            let Ok(mut st) = state.try_borrow_mut() else {
                return;
            };
            let Some(ed) = st.pitch_editor() else { return };
            let (a, b) = ed.view;
            let t = a
                + (b - a)
                    * ((event.x() - left) / (w.width() as f64 - left - right).max(1.))
                        .clamp(0., 1.);
            if signal == sig::PRESSED {
                origin.set((event.mods().bits() & 1 != 0).then_some(t));
            }
            if let Some(from) = origin.get() {
                let e = st.create.pitch.as_mut().unwrap();
                e.range = ((from - t).abs() >= 0.01).then_some((from.min(t), from.max(t)));
                if signal == sig::RELEASED {
                    origin.set(None);
                    st.ui_revision += 1;
                    st.run_create(|s| s.update_pitch());
                }
            } else {
                let _ = st.seek_pitch(t);
            }
            w.queue_draw();
        });
    }
    slot.replace(Some(area.clone()));
    c.append(&area);
}
