//! An editable interval over a waveform, composed of a canvas and two native
//! keyboard-accessible sliders. All times are in seconds. No audio dependency.
//! SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    gdk::RGBA, prelude::*, sig, Box as Column, DrawingArea, Label, Orientation, Slider,
    StyleManager, Widget,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Start,
    End,
    Body(f64, f64),
}
fn adjust((a, b): (f64, f64), duration: f64, h: Handle, x: f64) -> (f64, f64) {
    let gap = duration.min(0.02);
    match h {
        Handle::Start => (x.clamp(0., (b - gap).max(0.)), b),
        Handle::End => (a, x.clamp((a + gap).min(duration), duration)),
        Handle::Body(dx, len) => {
            let l = (x - dx).clamp(0., (duration - len).max(0.));
            (l, (l + len).min(duration))
        }
    }
}

/// A reusable pair of bounds. Drag a handle, move the interval, or use
/// Tab and the arrow keys to edit either bound. The parent owns playback.
pub struct WaveRange {
    root: Column,
    range: Rc<Cell<(f64, f64)>>,
}
impl WaveRange {
    pub fn widget(&self) -> &Column {
        &self.root
    }
    pub fn range(&self) -> (f64, f64) {
        self.range.get()
    }
    pub fn new(
        duration: f64,
        initial: (f64, f64),
        peaks: Vec<f32>,
        names: [&str; 2],
        changed: impl Fn(f64, f64) + 'static,
    ) -> Self {
        let d = if duration.is_finite() {
            duration.max(0.)
        } else {
            0.
        };
        let a = initial.0.max(0.).min((d - 0.02).max(0.));
        let b = initial.1.max(a + 0.02).min(d);
        let bounds = Rc::new(Cell::new((a, b)));
        let range = bounds.clone();
        let area = DrawingArea::with_canvas(move |_, c, w, h| {
            let w = w as f64;
            let h = h as f64;
            if d <= 0. || w < 12. {
                return;
            }
            let style = StyleManager::default();
            let accent = style
                .color("accent")
                .unwrap_or(RGBA::new(0.4, 0.5, 0.9, 1.));
            let fg = style.color("foreground").unwrap_or(accent.clone());
            let (a, b) = range.get();
            let x = |t: f64| 6. + (w - 12.) * t / d;
            c.fill_rect(x(a), 0., x(b) - x(a), h, &accent.with_alpha(0.17));
            if !peaks.is_empty() {
                for i in (6..w as usize - 6).step_by(3) {
                    let t = (i as f64 - 6.) / (w - 12.);
                    let peak = peaks[(t * peaks.len() as f64) as usize].abs().min(1.) as f64;
                    let col = if a <= d * t && d * t <= b {
                        accent.clone()
                    } else {
                        fg.with_alpha(0.36)
                    };
                    let s = (h * 0.9 * peak).max(2.);
                    c.round_rect(i as f64, (h - s) * 0.5, 2., s, 1., Some(&col), 0., None);
                }
            }
            for t in [a, b] {
                c.fill_rect(x(t) - 1., 0., 2., h, &accent);
                c.round_rect(
                    x(t) - 5.,
                    h / 2. - 12.,
                    10.,
                    24.,
                    4.,
                    Some(&accent),
                    0.,
                    None,
                );
            }
        });
        area.set_content_size(140, 72);
        area.set_size_request(140, 66);
        area.set_hexpand(true);
        let root = Column::new(Orientation::Vertical, 4);
        root.set_size_request(180, 130);
        root.append(&area);
        let controls = Rc::new(names.map(|name| {
            let row = Column::new(Orientation::Horizontal, 8);
            let title = Label::new(Some(name));
            title.set_width_chars(7);
            row.append(&title);
            let slider = Slider::with_range(Orientation::Horizontal, 0., d.max(0.001), 0.01);
            slider.set_tooltip_text(Some(name));
            slider.set_draw_value(false);
            slider.set_hexpand(true);
            row.append(&slider);
            let label = Label::new(None);
            label.set_width_chars(10);
            label.set_tabular_digits(true);
            row.append(&label);
            root.append(&row);
            (slider, label)
        }));
        root.set_sensitive(d > 0.);
        let busy = Cell::new(false);
        let weak = controls
            .each_ref()
            .map(|(slider, label)| (slider.downgrade(), label.downgrade()));
        let r = bounds.clone();
        let update = Rc::new(move |h: Handle, x: f64| {
            if busy.replace(true) {
                return;
            }
            let old = r.get();
            let (a, b) = adjust(old, d, h, x);
            r.set((a, b));
            for ((sl, label), t) in weak.iter().zip([a, b]) {
                if let (Some(sl), Some(label)) = (sl.upgrade(), label.upgrade()) {
                    sl.set_value(t);
                    label.set_text(&format!("{:02}:{:05.2}", (t / 60.) as u32, t % 60.));
                }
            }
            busy.set(false);
            if old != (a, b) {
                changed(a, b)
            }
        });
        update(Handle::Start, a);
        for ((sl, _), h) in controls.iter().zip([Handle::Start, Handle::End]) {
            let f = update.clone();
            let ar = area.clone();
            sl.connect_value_changed(move |v| {
                f(h, v.value());
                ar.queue_draw();
            });
        }
        let drag = Rc::new(Cell::new(None));
        let widget: &Widget = area.as_ref();
        for signal in [sig::PRESSED, sig::MOTION, sig::RELEASED] {
            let r = bounds.clone();
            let set = update.clone();
            let drag = drag.clone();
            widget.connect_raw(signal, move |w, e| {
                if signal == sig::RELEASED {
                    drag.set(None);
                    return;
                }
                let width = (w.width() as f64 - 12.).max(1.);
                let x = ((e.x() - 6.) / width).clamp(0., 1.) * d;
                let (a, b) = r.get();
                if signal == sig::PRESSED {
                    let h = if x > a + 10. * d / width && x < b - 10. * d / width {
                        Handle::Body(x - a, b - a)
                    } else if (x - a).abs() < (x - b).abs() {
                        Handle::Start
                    } else {
                        Handle::End
                    };
                    drag.set(Some(h));
                }
                if let Some(h) = drag.get() {
                    set(h, x);
                    w.queue_draw();
                }
            });
        }
        Self {
            root,
            range: bounds,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_cannot_cross_or_escape() {
        assert_eq!(adjust((1., 2.), 5., Handle::Start, 4.), (1.98, 2.));
        assert_eq!(adjust((1., 2.), 5., Handle::Body(0.5, 1.), 9.), (4., 5.));
        assert_eq!(adjust((0., 0.), 0., Handle::End, 4.), (0., 0.));
    }
}
