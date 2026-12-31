//! Guided studio. All edits use Studio's normal undo and collaboration paths.
use super::files::{self, Kind, Pick};
use super::{button, fmt_time, label, updating, Panel, S};
use crate::{
    create::Page,
    services::SunoTask,
    studio::{Studio, UiAction},
    vendor::WaveRange,
};
use anyhow::Result;
use awra::{prelude::*, Box as Col, ButtonAppearance::*, Orientation::*, Typography::*, Widget};
use std::{cell::RefCell, rc::Rc};
use studio_core::{model::*, ops::*};

pub struct CreatePanel {
    root: awra::ScrolledWindow,
    body: Col,
    shell: Col,
    bar: Col,
    layout: std::cell::Cell<u8>,
    loop_meter: RefCell<Option<awra::DrawingArea>>,
    clock: RefCell<Option<awra::Label>>,
    player: RefCell<Option<awra::Button>>,
    pitch_playing: std::cell::Cell<bool>,
    ruler_area: RefCell<Option<awra::DrawingArea>>,
    curve_area: RefCell<Option<awra::DrawingArea>>,
    voice_meter: RefCell<Option<awra::LevelMeter>>,
    s: S,
    w: awra::Window,
    last: Rc<RefCell<String>>,
    shown: std::cell::Cell<(Page, Option<Id>, bool)>,
}
mod curve;
fn panel_key(st: &Studio) -> String {
    format!(
        "{}:{}:{}:{:?}:{}:{}:{:?}:{:?}:{:?}",
        st.doc.project.id,
        st.doc.revision,
        st.ui_revision,
        st.create.page,
        st.assets.store.len(),
        st.export_busy,
        st.selected,
        st.selected_clip,
        (st.recording,st.create.voice_tab==4 && st.engine.is_playing())
    )
}

fn card(parent: &Col) -> Col {
    let box_ = awra::Card::new();
    let content = Col::new(Vertical, 4);
    box_.set_hexpand(true);
    box_.set_child(Some(&content));
    parent.append(&box_);
    content
}
fn row() -> Col {
    Col::new(Horizontal, 8)
}
fn text(c: &Col, msg: &str) {
    let l = label(msg, Muted);
    l.set_wrap(true);
    c.append(&l)
}
fn title(c: &Col, msg: &str) {
    c.append(&label(msg, Title2));
}
fn space(c: &Col) {
    let gap = row();
    gap.set_hexpand(true);
    c.append(&gap);
}
fn tool(
    c: &Col,
    s: &S,
    name: &str,
    icon: &str,
    hint: &str,
    appearance: awra::ButtonAppearance,
    go: impl Fn(&mut Studio) -> Result<()> + 'static,
) {
    let b = button(name, Some(icon), appearance);
    b.set_tooltip_text(Some(hint));
    let state = s.clone();
    b.connect_clicked(move |_| {
        if let Ok(mut st) = state.try_borrow_mut() {
            st.run_create(|st| go(st));
        }
    });
    c.append(&b);
}
fn action(
    c: &Col,
    s: &S,
    name: &str,
    primary: bool,
    go: impl Fn(&mut Studio) -> Result<()> + 'static,
) {
    let icon = match name {
        "Appliquer" | "Garder" => Some("object-select-symbolic"),
        "Annuler" | "Fermer" | "Retour au morceau" => Some("window-close-symbolic"),
        "En boucle" => Some("media-playlist-repeat-song-symbolic"),
        "A · Original" | "B · Essai" | "Écouter l’extrait" => {
            Some("media-playback-start-symbolic")
        }
        "Taper le tempo" => Some("awra-studio-metronome-symbolic"),
        "Créer ici" | "Suivre ma mélodie" => Some("awra-studio-lyrics-symbolic"),
        _ => None,
    };
    let b = button(name, icon, if primary { Primary } else { Secondary });
    let state = s.clone();
    b.connect_clicked(move |_| {
        if let Ok(mut st) = state.try_borrow_mut() {
            st.run_create(|st| go(st));
        }
    });
    c.append(&b);
}
fn open_song(url: &str) -> bool {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                window: isize,
                action: *const u16,
                file: *const u16,
                args: *const u16,
                dir: *const u16,
                show: i32,
            ) -> isize;
        }
        let wide: Vec<_> = url.encode_utf16().chain([0]).collect();
        let null = std::ptr::null();
        // Only a fixed https origin and a validated song identifier enter here.
        unsafe { ShellExecuteW(0, null, wide.as_ptr(), null, null, 1) > 32 }
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        })
        .arg(url)
        .spawn()
        .is_ok()
    }
}
fn version_row(
    s: &S,
    st: &Studio,
    id: &str,
    name: &str,
    index: usize,
) -> Col {
    let col = Col::new(Vertical, 3);
    let head = Col::new(Horizontal, 4);
    let playing = st.create.listening.as_ref().filter(|(k, _)| k == id);
    let title = label(&format!("{} · {}", index + 1, name), awra::Typography::Label);
    title.set_ellipsize(awra::pango::EllipsizeMode::End);
    title.set_hexpand(true);
    title.set_tooltip_text(Some(name));
    head.append(&title);
    if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        let link = button("Écouter sur Suno", None, Primary);
        link.set_tooltip_text(Some(
            "Ouvrir cette version dans ton navigateur sans crédit de téléchargement",
        ));
        let url = format!("https://suno.com/song/{id}");
        let c = s.clone();
        link.connect_clicked(move |b| {
            let mut st = c.borrow_mut();
            st.stop_sample();
            if st.engine.is_playing() && st.recording.is_none() {
                st.engine.stop();
            }
            if !open_song(&url) {
                b.set_clipboard_text(&url);
                b.set_label("Lien copié");
            }
        });
        head.append(&link);
    }
    col.append(&head);
    let row = Col::new(Horizontal, 4);
    for (mix, caption) in [(false, "Solo"), (true, "Avec le morceau")] {
        let active = playing.is_some_and(|(_, m)| *m == mix);
        let b = button(
            if active { "Arrêter" } else { caption },
            None,
            if active {
                Primary
            } else {
                Secondary
            },
        );
        b.set_hexpand(true);
        b.set_sensitive(st.create.job.is_none() && st.recording.is_none());
        let (c, key) = (s.clone(), id.to_owned());
        b.connect_clicked(move |_| c.borrow_mut().run_create(|st| st.listen_suno(&key, mix)));
        row.append(&b);
    }
    let import = button("Importer", None, Secondary);
    import.set_tooltip_text(Some(
        "Préparer cet import. Une confirmation sera demandée si Suno exige un crédit.",
    ));
    let (c, key) = (s.clone(), id.to_owned());
    import.connect_clicked(move |_| {
        c.borrow_mut().run_create(|st| {
            st.stop_sample();
            let task = crate::services::SunoTask::Download(key.clone(), false);
            st.send_suno(Some(task))
        })
    });
    row.append(&import);
    col.append(&row);
    col
}
fn nav(c: &Col, s: &S, page: Page, active: bool, name: &str) {
    let (icon, hint) = match page {
        Page::Sing => (
            "awra-studio-mic-symbolic",
            "Enregistrer, boucler et comparer les prises",
        ),
        Page::Music => (
            "awra-studio-lyrics-symbolic",
            "Instruments, rythmes, Suno et mélodies",
        ),
        Page::Voice => (
            "awra-studio-mixer-symbolic",
            "Effets, rythme et courbe AutoTune",
        ),
        Page::Example => (
            "awra-studio-wave-symbolic",
            "Utiliser un extrait de référence",
        ),
        Page::Arrange => (
            "awra-studio-layout-symbolic",
            "Organiser les parties du morceau",
        ),
        Page::Finish => ("awra-studio-export-symbolic", "Mix final et export"),
    };
    let tab = Col::new(Vertical, 2);
    tab.set_halign(awra::Align::Center);
    tool(&tab, s, name, icon, hint, Ghost, move |s| {
        s.change_page(page);
        Ok(())
    });
    let stripe = awra::DrawingArea::with_canvas(move |_, cv, w, _| {
        if active {
            let ink = awra::StyleManager::default()
                .color("accent")
                .unwrap_or(awra::gdk::RGBA::new(0.5, 0.4, 0.9, 1.));
            cv.round_rect(3., 0., (w - 6).max(1) as f64, 3., 1.5, Some(&ink), 0., None);
        }
    });
    stripe.set_content_size(1, 3);
    stripe.set_hexpand(true);
    tab.append(&stripe);
    c.append(&tab);
}
fn sections(
    c: &Col,
    s: &S,
    names: &[&str],
    selected: usize,
    go: impl Fn(&mut Studio, usize) -> Result<()> + 'static,
) {
    let tabs = super::segmented(names);
    tabs.set_selected(selected as u32);
    let state = s.clone();
    tabs.connect_changed(move |_, i| {
        if !updating() {
            if let Ok(mut st) = state.try_borrow_mut() {
                st.run_create(|s| {
                    s.ui_revision += 1;
                    go(s, i as usize)
                });
            }
        }
    });
    c.append(&tabs);
}
fn level(
    c: &Col,
    s: &S,
    name: &str,
    v: f64,
    min: f64,
    max: f64,
    step: f64,
    set: impl Fn(&mut Studio, f64) + 'static,
) {
    let r = row();
    let t = label(name, Body);
    if !name.is_empty() {
        r.append(&t);
    }
    r.set_hexpand(true);
    let knob = awra::Slider::with_range(Horizontal, min, max, step);
    knob.set_draw_value(false);
    knob.set_hexpand(true);
    knob.set_value(v);
    let val = label(&format!("{v:.0} %"), Label);
    val.set_width_chars(6);
    r.append(&knob);
    r.append(&val);
    let s = s.clone();
    knob.connect_value_changed(move |k| {
        if !updating() {
            let v = k.value();
            val.set_text(&format!("{v:.0} %"));
            if let Ok(mut st) = s.try_borrow_mut() {
                set(&mut st, v)
            }
        }
    });
    c.append(&r)
}
fn input(c: &Col, s: &S, st: &Studio, music: bool) {
    let e = awra::Entry::new();
    e.set_hexpand(true);
    e.set_placeholder_text(Some(if music {
        "Piano mélancolique, 92 BPM, batterie au refrain…"
    } else {
        "Ex. Je veux le doublage au fond, très discret…"
    }));
    e.set_text(if music {
        &st.create.brief
    } else {
        &st.create.action
    });
    let s = s.clone();
    e.connect_changed(move |e| {
        if !updating() {
            if let Ok(mut st) = s.try_borrow_mut() {
                if music {
                    st.create.brief = e.text().to_string()
                } else {
                    st.create.action = e.text().to_string()
                }
            }
        }
    });
    c.append(&e)
}
impl CreatePanel {
    fn breakpoint(&self) -> u8 {
        // A dock child can be allocated its minimum width even when the slot clips it.
        let slot = self
            .shell
            .parent()
            .map_or(self.shell.width(), |p| p.width());
        match slot {
            1..=569 => 3,
            570..=749 => 2,
            750..=849 => 1,
            _ => 0,
        }
    }
    pub fn new(s: &S, w: &awra::Window) -> Rc<Self> {
        let body = Col::new(Vertical, 7);
        body.set_margins(10, 16, 16, 16);
        let root = super::scrolled(&body);
        let shell = Col::new(Vertical, 0);
        let bar = Col::new(Horizontal, 4);
        bar.set_homogeneous(true);
        bar.set_margins(8, 12, 0, 12);
        root.set_vexpand(true);
        shell.append(&bar);
        shell.append(&awra::Separator::new(Horizontal));
        shell.append(&root);
        Rc::new(Self {
            shell,
            bar,
            layout: Default::default(),
            loop_meter: Default::default(),
            clock: Default::default(),
            player: Default::default(),
            body,
            pitch_playing: Default::default(),
            ruler_area: RefCell::new(None),
            curve_area: RefCell::new(None),
            voice_meter: RefCell::new(None),
            root,
            s: s.clone(),
            w: w.clone(),
            last: Rc::new(RefCell::new(String::new())),
            shown: std::cell::Cell::new((Page::Sing, None, false)),
        })
    }
    fn file(&self, c: &Col, name: &str, kind: &'static str) {
        let b = button(name, Some("folder-open-symbolic"), Secondary);
        let w = self.w.clone();
        let state = self.s.clone();
        b.connect_clicked(move |_| {
            let state = state.clone();
            files::pick(&w, Pick::new(Kind::Open, "Choisir un fichier"), move |mut paths| {
                let p = paths.remove(0);
                let mut s = state.borrow_mut();
                match kind {
                    "ref" => {
                        s.discard_preview();
                        s.create.ref_id = None;
                        s.create.ref_view = None;
                        s.add_reference(&p);
                    }
                    "sound" => s.run_create(|s| {
                        s.begin("Import du son…", move || {
                            Ok(crate::create::Output::ImportedSound(crate::bank::import(&p)?))
                        })
                    }),
                    "midi" => s.run_create(|s| s.midi(p)),
                    _ => {
                        let id = s.new_track(if kind == "voice" {
                            TrackKind::Vocal
                        } else {
                            TrackKind::Instrumental
                        });
                        s.import_files(&[p], Some(id), 0.);
                    }
                }
            });
        });
        c.append(&b)
    }
    fn welcome(&self, c: &Col, st: &Studio) {
        c.set_valign(awra::Align::Center);
        c.set_halign(awra::Align::Center);
        let s = &self.s;
        let art = awra::DrawingArea::with_canvas(|_, canvas, w, h| {
            let accent = awra::StyleManager::default()
                .color("accent")
                .unwrap_or(awra::gdk::RGBA::new(0.52, 0.42, 0.94, 1.));
            for i in 0..79 {
                let u = i as f64 / 78.;
                let x = u * (w as f64 - 6.);
                let y = 5.
                    + (h as f64 - 8.)
                        * (u * std::f64::consts::PI).sin().powi(2)
                        * (0.18 + 0.82 * ((u * 21.).sin() * (u * 49.).cos()).abs());
                canvas.round_rect(
                    x,
                    (h as f64 - y) / 2.,
                    4.,
                    y,
                    2.,
                    Some(&accent.with_alpha(0.28 + 0.7 * (u * 3.14).sin() as f32)),
                    0.,
                    None,
                );
            }
        });
        art.set_content_size(530, 104);
        c.append(&art);
        if let Some(path) = st.create.drop_files.first() {
            title(
                c,
                &format!(
                    "Comment utiliser {} ?",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
            );
            let r = row();
            for (caption, role) in [
                ("Mon instru", 0),
                ("Ma voix", 1),
                ("Un exemple", 2),
                ("Annuler", 3),
            ] {
                action(&r, s, caption, role == 0, move |s| {
                    if let Some(path) = s.create.drop_files.pop() {
                        match role {
                            0 => s.import_files(&[path], None, 0.),
                            1 => {
                                let id = s.new_track(TrackKind::Vocal);
                                s.import_files(&[path], Some(id), 0.);
                            }
                            2 => {
                                s.add_reference(&path);
                                s.change_page(Page::Example);
                            }
                            _ => {}
                        }
                        s.ui_revision += 1;
                    }
                    Ok(())
                });
            }
            c.append(&r);
            return;
        }
        let h = label("Par quoi veux-tu commencer ?", Title1);
        h.set_xalign(0.5);
        c.append(&h);
        let sub = label(
            "Chante une idée, pose ta voix sur une instru ou compose la tienne.",
            Muted,
        );
        sub.set_xalign(0.5);
        c.append(&sub);
        let r = row();
        r.set_halign(awra::Align::Center);
        r.set_margin_top(12);
        action(
            &r,
            s,
            if st.create.count.is_some() {
                "Annuler le décompte"
            } else {
                "Chanter maintenant"
            },
            true,
            |s| {
                s.sing_now();
                Ok(())
            },
        );
        action(&r, s, "Ajouter une instru", false, |s| {
            s.ui_actions.push(UiAction::ImportDialog);
            Ok(())
        });
        action(&r, s, "Créer une instru", false, |s| {
            s.change_page(Page::Music);
            Ok(())
        });
        c.append(&r);
        let r = row();
        r.set_halign(awra::Align::Center);
        self.file(&r, "Importer ma voix", "voice");
        action(&r, s, "Essayer la démo", false, |s| {
            s.ui_actions.push(UiAction::Demo);
            Ok(())
        });
        c.append(&r);
        if let Some((_, n)) = st.create.count {
            title(c, &format!("Prépare-toi…  {}", n + 1))
        }
        if !st.settings.recent.is_empty() {
            c.set_spacing(12);
            c.append(&label("REPRENDRE UN MORCEAU", Eyebrow));
            for path in st.settings.recent.iter().take(3) {
                let p = std::path::PathBuf::from(path);
                let name = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                action(c, s, &name, false, move |s| {
                    s.set_document(studio_core::Document::open(&p)?);
                    Ok(())
                });
            }
        }
    }
    fn range(&self, c: &Col, st: &Studio, reference: bool) {
        let project = &st.doc.project;
        let dur = if reference {
            st.reference()
                .and_then(|r| project.assets.get(&r.asset))
                .map_or(0., |i| i.duration)
        } else {
            project.duration()
        };
        if dur <= 0. {
            return;
        }
        let span = if reference {
            st.create
                .ref_view
                .or(st.reference().and_then(|r| r.range))
                .unwrap_or((0., dur.min(8.)))
        } else {
            st.span()
        };
        let track = st
            .voice()
            .filter(|t| !t.clips.is_empty())
            .or_else(|| project.tracks.first());
        let mut peaks = vec![0f32; 1100];
        for (i, v) in peaks.iter_mut().enumerate() {
            let a = i as f64 * dur / 1100.;
            let d = dur / 1100.;
            let src = if reference {
                st.reference().map(|r| (&r.asset, a))
            } else {
                track
                    .and_then(|t| {
                        t.clips
                            .iter()
                            .find(|c| a >= c.start && a < c.end() && !c.muted)
                    })
                    .map(|c| (&c.asset, a - c.start + c.offset))
            };
            if let Some((id, t)) = src {
                if let Some(p) = st.assets.peaks.get(id) {
                    let (m, n) = p.range(t, t + d);
                    *v = m.abs().max(n.abs()).sqrt()
                }
            }
        }
        let s = self.s.clone();
        let wave = WaveRange::new(dur, span, peaks, ["Début", "Fin"], move |a, b| {
            if let Ok(mut st) = s.try_borrow_mut() {
                if reference {
                    st.create.ref_view = Some((a, b))
                } else {
                    st.create.focus = Some((a, b))
                }
            }
        });
        c.append(wave.widget());
        let r = row();
        let s = &self.s;
        if reference {
            action(&r, s, "Écouter l’extrait", false, |s| s.play_example());
            action(&r, s, "Mémoriser l’extrait", false, move |s| {
                let (a, b) = wave.range();
                s.discard_preview();
                s.set_example(a, b)
            });
        } else {
            action(&r, s, "En boucle", false, move |s| {
                let r = wave.range();
                s.discard_preview();
                s.set_loop(Some(r));
                s.engine.play();
                Ok(())
            });
            action(&r, s, "Tout le morceau", false, |s| {
                s.discard_preview();
                s.set_loop(None);
                Ok(())
            });
            if st.create.page != Page::Sing {
                action(&r, s, "4 mesures ici", false, |s| {
                    s.quick_loop(Some(4));
                    Ok(())
                });
            }
        }
        c.append(&r);
        if !reference && !project.tracks.is_empty() {
            let r = row();
            action(&r, s, "Début ici", false, |s| {
                let a = s.engine.position();
                let end = s.span().1;
                let z = if end > a + 0.05 {
                    end
                } else {
                    s.doc.project.duration()
                };
                if z <= a + 0.05 {
                    anyhow::bail!("Place le curseur avant la fin du morceau.")
                }
                s.create.focus = Some((a, z));
                s.ui_revision += 1;
                Ok(())
            });
            action(&r, s, "Fin ici", false, |s| {
                let a = s.span().0;
                let z = s.engine.position();
                if z <= a + 0.05 {
                    anyhow::bail!("Place la fin après le début du passage.")
                }
                s.create.focus = Some((a, z));
                s.ui_revision += 1;
                Ok(())
            });
            if st.voice().is_some() && st.recording.is_none() {
                action(&r, s, "Rechanter ce passage", false, |s| {
                    let span = s.span();
                    s.discard_preview();
                    s.set_loop(Some(span));
                    s.change_page(Page::Sing);
                    s.sing_now();
                    Ok(())
                });
            }
            c.append(&r);
        }
    }
    fn volumes(&self, c: &Col, st: &Studio) {
        let s = &self.s;
        let cards = Col::new(
            if self.layout.get() >= 2 {
                Vertical
            } else {
                Horizontal
            },
            8,
        );
        cards.set_homogeneous(true);
        let mix = card(&cards);
        let voice = st.volume_track();
        let name = voice.map_or("Prochaine prise", |v| v.name.as_str());
        let heading = row();
        heading.append(&awra::Image::from_icon_name("awra-studio-mic-symbolic"));
        heading.append(&label("VOIX DU MORCEAU", Eyebrow));
        let track = label(name, Muted);
        track.set_ellipsize(awra::pango::EllipsizeMode::End);
        track.set_hexpand(true);
        heading.append(&track);
        let meter = awra::LevelMeter::new(Horizontal);
        meter.as_ref().set_valign(awra::Align::Center);
        meter.as_ref().set_tooltip_text(Some(
            "Niveau de la voix • si le voyant passe au rouge, baisse le volume.",
        ));
        heading.append(&meter);
        self.voice_meter.replace(Some(meter));
        heading.set_size_request(-1, 34);
        mix.append(&heading);
        let enabled = st.create.preview.as_ref().is_none_or(|p| {
            p.voice
                .as_ref()
                .is_some_and(|v| Some(v.source) == voice.map(|t| t.id))
        });
        let last = self.last.clone();
        let gain = super::audio::gain_slider(
            s,
            voice.map_or(st.create.next_voice_db, |v| v.volume_db),
            -48.,
            move |st, v| {
                // Changing the volume commits an undoable edit. Preserve mouse
                // capture on this fader while the document revision advances.
                let before = panel_key(st);
                let revision = st.ui_revision;
                let track = st.volume_track().map(|t| t.id);
                st.run_create(|s| s.set_voice_level(v));
                if st.ui_revision == revision && track.is_some() && *last.borrow() == before {
                    *last.borrow_mut() = panel_key(st);
                }
            },
        );
        gain.set_sensitive(enabled);
        mix.append(&gain);
        text(
            &mix,
            if !enabled {
                "Termine l’essai pour régler le volume de la piste."
            } else if voice.is_some_and(|t| t.mute) {
                "Piste muette. Clique sur M dans la piste pour l’entendre."
            } else {
                "Prise, lecture et export · Évite le rouge."
            },
        );
        let phones = card(&cards);
        let r = row();
        r.append(&awra::Image::from_icon_name("awra-studio-phones-symbolic"));
        let name = label(if self.layout.get() == 1 { "" } else { "CASQUE" }, Eyebrow);
        name.set_hexpand(true);
        r.append(&name);
        let heard = st.monitor_target().is_some();
        action(
            &r,
            s,
            if heard { "Couper" } else { "M’entendre" },
            heard,
            |s| {
                s.toggle_hearing();
                Ok(())
            },
        );
        let mode =
            crate::ui::dropdown(&["Voix brute", "Effets rapides", "Tous les effets"]);
        mode.set_selected(st.settings.monitor_mode.min(2) as u32);
        let state = s.clone();
        mode.connect_selected_notify(move |d| {
            if !updating() {
                if let Ok(mut st) = state.try_borrow_mut() {
                    st.settings.monitor_mode = d.selected().min(2) as u8;
                    st.engine
                        .send(studio_engine::Cmd::MonitorMode(st.settings.monitor_mode));
                    st.settings.save();
                }
            }
        });
        r.append(&mode);
        self.latency(&r);
        phones.append(&r);
        phones.append(&super::audio::gain_slider(
            s,
            st.settings.monitor_gain_db,
            -48.,
            |st, v| st.set_monitor_gain(v),
        ));
        if let Some(t) = st.monitor_target().and_then(|id| st.doc.project.track(id)) {
            text(
                &phones,
                &format!(
                    "Retour actif · {}. Ce réglage ne change pas l’export.",
                    t.name
                ),
            );
        } else {
            text(&phones, "Retour coupé. Mets un casque avant de l’activer.");
        }
        c.append(&cards);
    }

    fn sing(&self, c: &Col, st: &Studio) {
        let s = &self.s;
        let compact = self.layout.get() != 0;
        let r = row();
        let recording = st.recording.is_some();
        let pending = st.create.count.is_some();
        if self.layout.get() == 0 {
            r.append(&label("PRISE DE VOIX", Eyebrow));
        }
        let caption = if let Some((_, n)) = st.create.count {
            format!("Annuler · {}", n + 1)
        } else if recording {
            "Terminer".into()
        } else {
            "Enregistrer".into()
        };
        tool(
            &r,
            s,
            &caption,
            if recording || pending {
                "awra-studio-stop-symbolic"
            } else {
                "awra-studio-record-symbolic"
            },
            "Enregistrer sur la piste de voix",
            if recording || pending {
                Destructive
            } else {
                Primary
            },
            |s| {
                s.sing_now();
                Ok(())
            },
        );
        let clock = label(&fmt_time(st.engine.position()), Title3);
        clock.set_width_chars(8);
        r.append(&clock);
        self.clock.replace(Some(clock));
        if recording || pending {
            if recording && st.doc.project.loop_region.is_some() {
                tool(
                    &r,
                    s,
                    "Marquer ce tour",
                    "awra-studio-star-symbolic",
                    "Repérer cette prise",
                    Secondary,
                    |s| {
                        s.star_take();
                        Ok(())
                    },
                );
                if !compact {
                    text(&r, "Chaque tour est conservé.");
                }
            }
            c.append(&r);
            self.volumes(c, st);
            return;
        }
        let play = button("", Some("media-playback-start-symbolic"), Secondary);
        play.set_tooltip_text(Some("Espace · Lecture / retour au point de départ   ·   Maj + Espace · Pause sur place"));
        let state = s.clone();
        play.connect_clicked(move |_| {
            let st = state.borrow();
            if st.engine.is_playing() {
                st.engine.stop_and_return();
            } else {
                let (a, b) = st.span();
                if !(a..b).contains(&st.engine.position()) {
                    st.engine.seek(a);
                }
                st.engine.play()
            }
        });
        r.append(&play);
        self.player.replace(Some(play));
        tool(
            &r,
            s,
            if compact { "" } else { "2ᵉ voix" },
            "awra-studio-people-symbolic",
            "Enregistrer une deuxième voix",
            Secondary,
            |s| {
                s.new_track(TrackKind::Adlib);
                s.sing_now();
                Ok(())
            },
        );
        space(&r);
        if self.layout.get() != 3 {
            r.append(&label("IMPORTER", Eyebrow));
        }
        self.file(&r, "Voix", "voice");
        tool(
            &r,
            s,
            "Instru",
            "folder-open-symbolic",
            "Ajouter une instrumentale",
            Secondary,
            |s| {
                s.ui_actions.push(UiAction::ImportDialog);
                Ok(())
            },
        );
        c.append(&r);
        self.volumes(c, st);
        let wide = self.layout.get() == 0 && !st.create.precise_loop;
        let deck = Col::new(if wide { Horizontal } else { Vertical }, 8);
        deck.set_homogeneous(wide);
        let loops = card(&deck);
        let h = row();
        h.append(&awra::Image::from_icon_name(
            "media-playlist-repeat-song-symbolic",
        ));
        h.append(&label("BOUCLE", Eyebrow));
        space(&h);
        if let Some((a, b)) = st.doc.project.loop_region {
            h.append(&label(&format!("{} – {}", fmt_time(a), fmt_time(b)), Label));
            tool(
                &h,
                s,
                "Couper",
                "window-close-symbolic",
                "Désactiver la boucle",
                Secondary,
                |s| {
                    s.quick_loop(None);
                    Ok(())
                },
            );
        } else {
            h.append(&label("Désactivée", Muted));
        }
        loops.append(&h);
        text(
            &loops,
            "Glisse sur la règle ou choisis le nombre de mesures au curseur.",
        );
        let choices = Col::new(Horizontal, 4);
        for n in [1, 2, 3, 4, 8] {
            let active = st.doc.project.loop_region.is_some_and(|(a, b)| {
                ((b - a) / st.doc.project.beat() / 4. - n as f64).abs() < 0.001
            });
            action(&choices, s, &n.to_string(), active, move |s| {
                s.quick_loop(Some(n));
                Ok(())
            });
        }
        if self.layout.get() == 2 {
            choices.append(&label("mesures", Muted));
        }
        space(&choices);
        tool(
            &choices,
            s,
            "Ajuster",
            "awra-studio-mixer-symbolic",
            "Régler le début et la fin à la main",
            if st.create.precise_loop {
                Primary
            } else {
                Secondary
            },
            |s| {
                s.create.precise_loop = !s.create.precise_loop;
                s.ui_revision += 1;
                Ok(())
            },
        );
        loops.append(&choices);
        if let Some((a, b)) = st.doc.project.loop_region.filter(|(a, b)| b > a) {
            let beats = (b - a) / st.doc.project.beat();
            let state = s.clone();
            let meter = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
                let Ok(st) = state.try_borrow() else { return };
                let x = ((st.engine.position() - a) / (b - a)).clamp(0., 1.) * w as f64;
                let ink = awra::StyleManager::default()
                    .color("accent")
                    .unwrap_or(awra::gdk::RGBA::new(0.5, 0.4, 0.9, 1.));
                let stride = if beats * 5. > w as f64 { 4. } else { 1. };
                let n = (beats / stride).min((w as f64 / 4.).max(1.));
                let step = w as f64 / n;
                for i in 0..n.ceil() as usize {
                    let left = i as f64 * step;
                    let width = step.min(w as f64 - left);
                    let height = if stride > 1. || i % 4 == 0 {
                        h as f64 - 6.
                    } else {
                        h as f64 * 0.5
                    };
                    let top = (h as f64 - height) / 2.;
                    cv.round_rect(
                        left,
                        top,
                        (width - 2.).max(1.),
                        height,
                        2.,
                        Some(&ink.with_alpha(if left < x { 0.95 } else { 0.32 })),
                        0.,
                        None,
                    );
                }
                cv.fill_rect(x, 1., 2., h as f64 - 2., &ink);
            });
            meter.set_content_size(90, 30);
            meter.set_hexpand(true);
            meter.set_cursor_from_name(Some("pointer"));
            meter.set_tooltip_text(Some("Clique pour écouter à cet endroit de la boucle"));
            let state = s.clone();
            let area: &Widget = meter.as_ref();
            area.connect_raw(awra::sig::PRESSED, move |widget, args| {
                if args.button() != 1 {
                    return;
                }
                if let Ok(mut st) = state.try_borrow_mut() {
                    let ratio = (args.x() / widget.width().max(1) as f64).clamp(0., 0.99999);
                    st.seek(a + (b - a) * ratio);
                    st.engine.play();
                }
            });
            loops.append(&meter);
            self.loop_meter.replace(Some(meter));
        }
        let r = row();
        if let Some(span) = st.loop_clip().or(st.create.focus) {
            tool(
                &r,
                s,
                "Boucler la sélection",
                "media-playlist-repeat-song-symbolic",
                "Utiliser les limites exactes de la sélection",
                Secondary,
                move |s| {
                    s.discard_preview();
                    s.set_loop(Some(span));
                    Ok(())
                },
            );
        } else {
            text(&r, "Un tour enregistré = une prise.");
        }
        loops.append(&r);
        if st.create.precise_loop {
            self.range(&loops, st, false);
        }
        let voice = st.voice().map(|t| t.id);
        let all: Vec<_> = st
            .doc
            .project
            .takes
            .iter()
            .filter(|(t, _)| Some(*t) == voice)
            .collect();
        let takes = card(&deck);
        let h = row();
        h.append(&awra::Image::from_icon_name("awra-studio-wave-symbolic"));
        h.append(&label(&format!("MES PRISES  ·  {}", all.len()), Eyebrow));
        space(&h);
        if !all.is_empty() {
            h.append(&label("Passage    Guide", Muted));
        }
        takes.append(&h);
        if all.is_empty() {
            text(&takes,"Enregistre ta voix pour retrouver chaque essai ici. Tu pourras écouter et garder seulement les passages que tu préfères.");
        }
        for (i, (_, clip)) in all.into_iter().enumerate().rev() {
            let id = clip.id;
            let selected = st.create.selected_take == Some(id)
                && st
                    .create
                    .preview
                    .as_ref()
                    .is_some_and(|p| p.tx.label == "Montage de prises" && p.active);
            let line = row();
            tool(
                &line,
                s,
                &format!("Prise {}", i + 1),
                "media-playback-start-symbolic",
                &format!("Écouter dans le morceau · {}", clip.name),
                if selected { Primary } else { Secondary },
                move |s| s.use_take(id, false),
            );
            if let Some(pk) = st.assets.peaks.get(&clip.asset) {
                let samples: Vec<_> = (0..180)
                    .map(|j| {
                        let dt = clip.length / 180.;
                        let x = clip.offset + j as f64 * dt;
                        let (a, b) = pk.range(x, x + dt);
                        a.abs().max(b.abs()).sqrt().min(1.) as f64
                    })
                    .collect();
                let wave = awra::DrawingArea::with_canvas(move |_, cv, w, h| {
                    let ink = awra::StyleManager::default()
                        .color("accent")
                        .unwrap_or(awra::gdk::RGBA::new(0.5, 0.4, 0.9, 1.))
                        .with_alpha(if selected { 1. } else { 0.72 });
                    let mid = h as f64 / 2.;
                    for x in (0..w).step_by(3) {
                        let a = (mid * samples[x as usize * 180 / w as usize]).max(0.8);
                        cv.round_rect(x as f64, mid - a, 2., 2. * a, 1., Some(&ink), 0., None);
                    }
                });
                wave.set_content_size(45, 28);
                wave.set_hexpand(true);
                line.append(&wave);
            } else {
                space(&line);
            }
            line.append(&label(&fmt_time(clip.length), Muted));
            tool(
                &line,
                s,
                "",
                "awra-studio-cut-symbolic",
                "Essayer seulement le passage sélectionné",
                Secondary,
                move |s| s.use_take(id, true),
            );
            let guide = st.create.guide == Some(id);
            tool(
                &line,
                s,
                "",
                "awra-studio-star-symbolic",
                "Choisir ou retirer le guide du recalage",
                if guide { Primary } else { Secondary },
                move |s| {
                    s.create.guide = (!guide).then_some(id);
                    s.note(if guide {
                        "Guide retiré."
                    } else {
                        "Guide choisi pour le recalage."
                    });
                    Ok(())
                },
            );
            takes.append(&line);
        }
        c.append(&deck);
    }
    fn latency(&self, r: &Col) {
        tool(
            r,
            &self.s,
            "",
            "awra-studio-metronome-symbolic",
            "Estimer et compenser le retard du casque",
            Secondary,
            |s| {
                let ms = s
                    .engine
                    .monitor_latency_ms(0)
                    .ok_or_else(|| anyhow::anyhow!("Choisis d’abord un micro."))?;
                anyhow::ensure!(ms > 0., "Attends que le micro soit prêt.");
                s.remember_latency(ms);
                s.settings.save();
                s.note(format!(
                    "Compensation estimée · {ms:.0} ms. Ajustable dans les réglages audio."
                ));
                Ok(())
            },
        );
    }
    fn sound_picker(&self, c: &Col, st: &Studio, fx: bool) {
        let items = crate::bank::library(fx);
        let index = fx as usize;
        let mut groups = Vec::new();
        for x in &items {
            let g = x["group"].as_str().unwrap();
            if !groups.contains(&g) {
                groups.push(g)
            }
        }
        let current = items
            .iter()
            .find(|x| x["id"] == st.create.sounds[index])
            .unwrap_or(&items[0]);
        let group = current["group"].as_str().unwrap();
        let card = card(c);
        card.append(&label(
            if fx {
                "Bibliothèque vocale"
            } else {
                "Bibliothèque d’instruments"
            },
            Title3,
        ));
        let r = row();
        let choices = items
            .iter()
            .filter(|x| x["group"] == group)
            .collect::<Vec<_>>();
        for family in [true, false] {
            let (names, ids): (Vec<_>, Vec<_>) = if family {
                groups
                    .iter()
                    .map(|g| {
                        (
                            *g,
                            items.iter().find(|x| x["group"] == *g).unwrap()["id"]
                                .as_str()
                                .unwrap()
                                .to_string(),
                        )
                    })
                    .unzip()
            } else {
                choices
                    .iter()
                    .map(|x| {
                        (
                            x["name"].as_str().unwrap(),
                            x["id"].as_str().unwrap().to_string(),
                        )
                    })
                    .unzip()
            };
            let d = crate::ui::dropdown(&names);
            d.set_selected(
                if family {
                    groups.iter().position(|g| *g == group)
                } else {
                    ids.iter().position(|id| *id == st.create.sounds[index])
                }
                .unwrap_or(0) as u32,
            );
            let state = self.s.clone();
            d.connect_selected_notify(move |l| {
                if !updating() {
                    if let (Ok(mut s), Some(id)) =
                        (state.try_borrow_mut(), ids.get(l.selected() as usize))
                    {
                        s.stop_sample();
                        s.create.sounds[index] = id.clone();
                        s.ui_revision += 1;
                    }
                }
            });
            d.set_hexpand(true);
            r.append(&d);
        }
        card.append(&r);
        let r = row();
        let id = current["id"].as_str().unwrap().to_owned();
        if fx {
            action(&r, &self.s, "Essayer sur ma voix", true, move |s| {
                s.try_rack(&id, &serde_json::Value::Null)
            });
            let names = crate::bank::chain(&st.create.sounds[1])
                .and_then(|v| crate::bank::slots(&v, None, false))
                .map(|slots| {
                    slots
                        .iter()
                        .map(|x| studio_core::effects::display_name(&x.kind))
                        .collect::<Vec<_>>()
                        .join(" → ")
                })
                .unwrap_or_default();
            text(&card, &names);
        } else {
            let name = current["name"].as_str().unwrap().to_owned();
            let demo = id.clone();
            let drums = group == "Batteries";
            if st.create.listening.is_some() {
                action(&r, &self.s, "Arrêter", false, |s| {
                    s.stop_sample();
                    Ok(())
                });
            } else {
                action(&r, &self.s, "Écouter", false, move |s| {
                    let sr = s.doc.project.sample_rate;
                    let id = demo.clone();
                    let name = name.clone();
                    s.begin("Préparation du son…", move || {
                        let b = crate::bank::render(
                            &id,
                            &serde_json::Value::Null,
                            sr,
                            3.,
                            &crate::bank::demo_notes(drums),
                        )?;
                        Ok(crate::create::Output::SoundDemo(format!("demo:{name}"), b))
                    })
                });
            }
            let source = current["source"].as_str().unwrap_or(&id);
            if !source.starts_with("vst:") && !drums {
                let styles = row();
                styles.append(&label("Mon chant", Muted));
                for (title, params) in [
                    ("Doux", serde_json::json!({"cutoff":1250,"drive":1.5})),
                    ("Brillant", serde_json::json!({"cutoff":15000,"drive":4})),
                    (
                        "Octave basse",
                        serde_json::json!({"transpose":-12,"cutoff":3500}),
                    ),
                ] {
                    let id = id.clone();
                    action(&styles, &self.s, title, false, move |s| {
                        s.perform(&id, None, params.clone())
                    });
                }
                card.append(&styles);
            }
            action(&r, &self.s, "Rejouer mon chant", true, move |s| {
                s.play_notes(&id)
            });
            self.file(&r, "Jouer un MIDI", "midi");
            self.file(&r, "+ Audio ou SF2", "sound");
        }
        card.append(&r);
        if fx {
            if let Some(trial) = st.rack_trial() {
                let slots =
                    crate::bank::slots(&trial.chain, st.doc.project.key, st.doc.project.minor)
                        .unwrap_or_default();
                card.append(&label("Ajuster l’essai en cours", Title3));
                for (i, slot) in slots.iter().enumerate() {
                    use studio_core::effects::EffectKind::*;
                    let controls: &[(&str, &str)] = match slot.kind {
                        Autotune => &[
                            ("Correction", "amount"),
                            ("Vitesse", "speed"),
                            ("Naturel", "humanize"),
                        ],
                        Doubler => &[("Doublage", "mix")],
                        Reverb => &[("Réverb", "mix")],
                        Delay => &[("Écho", "mix")],
                        Saturation => &[("Saturation", "mix")],
                        Denoise => &[("Nettoyage", "amount")],
                        _ => &[],
                    };
                    for &(name, param) in controls {
                        level(
                            &card,
                            &self.s,
                            name,
                            slot.param(param) * 100.,
                            0.,
                            100.,
                            1.,
                            move |s, v| s.run_create(|s| s.set_rack_level(i, param, v / 100.)),
                        );
                    }
                }
                let save = row();
                let entry = awra::Entry::new();
                entry.set_placeholder_text(Some("Nom du son · même nom pour remplacer"));
                entry.set_hexpand(true);
                save.append(&entry);
                action(&save, &self.s, "Mémoriser", false, move |s| {
                    let chain = s
                        .rack_trial()
                        .ok_or_else(|| anyhow::anyhow!("Essai terminé"))?
                        .chain
                        .clone();
                    let sound = crate::bank::tool(
                        &serde_json::json!({"action":"save_sound","kind":"effect","name":entry.text().to_string(),"chain":chain}),
                    )?;
                    s.create.sounds[1] = sound["id"].as_str().unwrap().into();
                    s.note("Chaîne enregistrée dans Mes sons.");
                    Ok(())
                });
                card.append(&save);
            }
        }
        text(
            &card,
            if fx {
                "L’essai remplace la préécoute en cours. Appliquer garde la chaîne sur le passage."
            } else {
                "Écoute une démo ou utilise les notes de ta voix. Demande à GPT de personnaliser et mémoriser le son."
            },
        );
    }
    fn music(&self, c: &Col, st: &Studio) {
        let s = &self.s;
        let tools = row();
        tools.append(&label("OUTILS", Eyebrow));
        sections(
            &tools,
            s,
            &["Sons", "Composer", "Suno", "Mélodie"],
            st.create.music_tab,
            |s, i| {
                s.create.music_tab = i;
                Ok(())
            },
        );
        c.append(&tools);
        if st.create.music_tab == 0 {
            return self.sound_picker(c, st, false);
        }
        let panel = card(c);
        let c = &panel;
        if st.create.music_tab == 1 {
            title(c, "Imagine ton instru");
            input(c, s, st, true);
            let r = row();
            action(&r, s, "Créer ici", true, |s| s.generate(false));
            action(&r, s, "Suivre ma mélodie", false, |s| s.generate(true));

            action(&r, s, "Taper le tempo", false, |s| {
                s.tap_tempo();
                Ok(())
            });
            c.append(&r);
            text(c,"Piano, basse et batterie sur des pistes séparées. Tape un tempo ou écris « 90 BPM, sans basse ». Change la grosse caisse ci-dessous.");
            for half in 0..2 {
                let r = row();
                for i in half * 8..half * 8 + 8 {
                    let bit = 1 << i;
                    action(
                        &r,
                        s,
                        if i % 4 == 0 {
                            ["1", "2", "3", "4"][i / 4]
                        } else {
                            "·"
                        },
                        st.create.steps & bit != 0,
                        move |s| {
                            s.create.steps ^= bit;
                            s.ui_revision += 1;
                            Ok(())
                        },
                    )
                }
                c.append(&r);
            }
            return;
        }
        if st.create.music_tab == 2 {
            title(c, "Créer avec Suno");
            input(c, s, st, true);
            if st.voice().is_some_and(|t| !t.clips.is_empty()) {
                action(
                    c,
                    s,
                    "GPT · imaginer une instru pour ma voix",
                    false,
                    |s| s.describe_instrumental(),
                );
                text(c,"Envoie à OpenAI 25 s maximum de ta voix, le tempo et tes idées. Tu peux modifier le texte proposé avant de générer.");
            }
            if let Some(prompt) = &st.work.prompt {
                let col = card(c);
                col.append(&label("Proposition prête à envoyer", Label));
                text(&col, prompt);
                if let Some(g) = &st.work.attachment {
                    text(&col, &format!("Avec ta mélodie · {}", g.label()));
                }
                let r = row();
                action(&r, s, "Envoyer à Suno · crédits", true, |s| s.send_suno(None));
                action(&r, s, "Modifier le texte", false, |s| {
                    s.create.brief = s.work.prompt.clone().unwrap_or_default();
                    s.cancel_suno();
                    Ok(())
                });
                action(&r, s, "Annuler", false, |s| {
                    s.cancel_suno();
                    Ok(())
                });
                col.append(&r);
            }
            if st.voice().is_some_and(|t| !t.clips.is_empty()) {
                action(c, s, "Suivre la mélodie de ma voix", false, |s| {
                    let scope = s.live_scope();
                    s.plan_suno(s.create.brief.clone(), "selection", scope)
                });
                text(c, "Relève les notes de ta voix et les joint à la demande : l’instru suit ta mélodie.");
            }
            text(c,"Connexion dans ton navigateur via Node.js. Générer envoie la description et utilise tes crédits Suno. Aucun audio du projet n’est envoyé.");
            let r = row();
            action(&r, s, "Ma bibliothèque", false, |s| {
                s.suno(SunoTask::Library(None))
            });
            action(
                &r,
                s,
                if st.create.suno_source.is_some() {
                    "Créer une variation · crédits"
                } else {
                    "Générer avec Suno · crédits"
                },
                false,
                |s| s.generate_suno(),
            );
            c.append(&r);
            if let Some((_, title)) = &st.create.suno_source {
                text(c,&format!("Variation de « {title} ». Décris la transformation souhaitée en haut du panneau."));
                action(c, s, "Repartir de zéro", false, |s| {
                    s.create.suno_source = None;
                    s.note("Nouvelle instru sans titre de référence.");
                    Ok(())
                });
            }
            if let Some(request) = crate::services::pending_request() {
                action(
                    c,
                    s,
                    "Récupérer la dernière description Suno",
                    false,
                    move |s| {
                        s.create.pending = Some(request.clone());
                        s.create.brief = request.description.clone();
                        s.create.suno_source = request.reference.clone();
                        s.note("Regarde d’abord ta bibliothèque. Réessayer réutilisera l’identifiant de la demande.");
                        Ok(())
                    },
                );
            }
            if let Some(id) = st.create.credit.clone() {
                let title = st
                    .create
                    .results
                    .iter()
                    .find(|(song, _)| song == &id)
                    .map_or(id.as_str(), |(_, name)| name.as_str());
                text(c, &format!("Télécharger « {title} » ?"));
                action(
                    c,
                    s,
                    "Utiliser 1 crédit pour télécharger ce titre",
                    true,
                    move |s| {
                        s.create.credit = None;
                        s.suno(SunoTask::Download(id.clone(), true))
                    },
                );
            }
            for (i, (id, name)) in st.create.results.iter().enumerate() {
                c.append(&version_row(s, st, id, name, i));
                let r = row();
                let source = (id.clone(), name.clone());
                action(
                    &r,
                    s,
                    "Partir de ce titre",
                    st.create.suno_source.as_ref() == Some(&source),
                    move |s| {
                        s.create.suno_source = Some(source.clone());
                        s.note(format!(
                            "Variation de « {} » · indique ce que tu veux changer.",
                            source.1
                        ));
                        Ok(())
                    },
                );
                c.append(&r);
            }
            if let Some(cursor) = st.create.next_page.clone() {
                action(c, s, "Titres suivants", false, move |s| {
                    s.suno(SunoTask::Library(Some(cursor.clone())))
                });
            }
            return;
        }
        title(c, "Jouer une mélodie");
        if st.voice().is_some_and(|t| !t.clips.is_empty()) {
            action(c, s, "Rejouer les notes que je chante", false, |s| s.hum());
        }
        for t in st
            .doc
            .project
            .tracks
            .iter()
            .filter(|t| !t.melody.is_empty() && !t.mute)
        {
            let id = t.id;
            action(
                c,
                s,
                &format!("Modifier les notes · {}", t.name),
                false,
                move |s| {
                    let t = s
                        .doc
                        .project
                        .track(id)
                        .ok_or_else(|| anyhow::anyhow!("Piste absente."))?;
                    s.create.melody = t.melody.clone();
                    s.create.note_edit = None;
                    s.create.melody_start = t.clips.first().map(|c| c.start);
                    s.create.melody_source = Some(id);
                    s.note("Choisis un pas puis une nouvelle note. La première version restera sur une piste muette.");
                    Ok(())
                },
            );
        }
        text(
            c,
            "Compose pas à pas dans la gamme du morceau. Chaque note dure un demi-temps.",
        );
        let p = &st.doc.project;
        let scale =
            studio_core::effects::scale_notes(if p.minor || p.key.is_none() { 1 } else { 0 });
        let r = row();
        for i in 0..8 {
            let note = 60 + p.key.unwrap_or(9) + if i == 7 { 12 } else { scale[i] };
            action(&r, s, NOTE_NAMES_FR[note as usize % 12], false, move |s| {
                s.add_note(Some(note))
            });
        }
        c.append(&r);
        if !st.create.melody.is_empty() {
            text(
                c,
                "Pour corriger une note, clique dessus puis choisis sa remplaçante sur le clavier.",
            );
            for (j, chunk) in st.create.melody.chunks(8).enumerate() {
                let r = row();
                for (i, &note) in chunk.iter().enumerate() {
                    let index = j * 8 + i;
                    let caption = note.map_or("—".to_string(), |k| {
                        format!("{}{}", NOTE_NAMES_FR[k as usize % 12], k as i16 / 12 - 1)
                    });
                    action(
                        &r,
                        s,
                        &caption,
                        st.create.note_edit == Some(index),
                        move |s| {
                            if let Some(pitch) = note {
                                s.engine.send(studio_engine::Cmd::Cue(pitch));
                            }
                            s.create.note_edit =
                                (s.create.note_edit != Some(index)).then_some(index);
                            s.ui_revision += 1;
                            Ok(())
                        },
                    );
                }
                c.append(&r);
            }
        }
        let r = row();
        action(&r, s, "Silence", false, |s| s.add_note(None));
        action(&r, s, "Effacer la dernière note", false, |s| {
            s.create.melody.pop();
            s.create.note_edit = None;
            if s.create.melody.is_empty() {
                s.create.melody_start = None;
                s.create.melody_source = None;
            }
            s.ui_revision += 1;
            Ok(())
        });
        action(&r, s, "Ajouter la mélodie", true, |s| s.melody());
        if !st.create.melody.is_empty() {
            action(&r, s, "Tout effacer", false, |s| {
                s.create.melody.clear();
                s.create.note_edit = None;
                s.create.melody_start = None;
                s.create.melody_source = None;
                s.ui_revision += 1;
                Ok(())
            });
        }
        c.append(&r);
    }

    fn effects(&self, c: &Col, st: &Studio, example: bool) {
        let s = &self.s;
        let levels = st.trial_levels();
        if !example {
            text(c,"Clique pour écouter en boucle. Reclique pour retirer un effet. « Appliquer » garde tout l’essai sur le passage choisi.");
        }
        let cards = Col::new(
            if self.layout.get() >= 2 {
                Vertical
            } else {
                Horizontal
            },
            8,
        );
        cards.set_homogeneous(true);
        let style = card(&cards);
        let extras = card(&cards);
        style.append(&label("Style de voix  ·  un seul à la fois", Title3));
        extras.append(&label("Effets  ·  cumulables", Title3));
        let effect = |parent: &Col, mode: &'static str, caption: &str, desc: &str| {
            let r = row();
            let current = levels.iter().find(|(k, _)| k == mode);
            let name = if current.is_some() {
                format!("✓  {caption}")
            } else {
                format!("+  {caption}")
            };
            let b = button(
                &name,
                None,
                if current.is_some() {
                    Primary
                } else {
                    Secondary
                },
            );
            b.set_size_request(118, -1);
            b.set_tooltip_text(Some(desc));
            let state = s.clone();
            b.connect_clicked(move |_| {
                if let Ok(mut st) = state.try_borrow_mut() {
                    st.run_create(|s| s.toggle_fx(mode));
                }
            });
            r.append(&b);
            if let Some((_, amount)) = current.filter(|_| mode != "clean") {
                level(&r, s, "", amount * 100., 1., 100., 1., move |s, v| {
                    s.run_create(|s| s.set_fx_level(mode, v / 100.))
                });
            } else {
                let hint = label(desc, Muted);
                hint.set_hexpand(true);
                hint.set_wrap(true);
                r.append(&hint);
            }
            parent.append(&r);
        };
        if example || levels.iter().any(|(key, _)| key == "match") {
            effect(
                &style,
                "match",
                "Exemple",
                "Reprend la couleur de l’extrait.",
            );
        }
        if !example {
            effect(&style, "natural", "Naturel", "Corrige doucement les notes.");
            effect(
                &style,
                "melody",
                "Mélodique",
                "Ajoute justesse, écho et réverb.",
            );
            effect(&style, "tune", "Autotune", "Accroche vite les notes.");
            effect(
                &style,
                "clean",
                "Nettoyer",
                "Équilibre la voix · réglage fixe.",
            );
        }
        effect(
            &extras,
            "double",
            "Doubler",
            "Épaissit la voix avec une copie.",
        );
        effect(
            &extras,
            "harmony",
            "Harmonie",
            "Ajoute une voix plus aiguë.",
        );
        effect(&extras, "delay", "Écho", "Répète la fin des mots.");
        effect(&extras, "space", "Réverb", "Donne de la profondeur.");
        c.append(&cards);
        let r = row();
        let save = !levels.is_empty() && !levels.iter().any(|(key, _)| key == "match");
        if save {
            action(&r, s, "★ Mémoriser ces réglages", false, |s| {
                s.settings.favorite_levels = s.trial_levels();
                s.settings.favorite_sound = None;
                s.settings.save();
                s.note("Réglages mémorisés.");
                Ok(())
            });
        }
        let favorite = &st.settings.favorite_levels;
        if !favorite.is_empty() {
            action(&r, s, "Essayer mon favori", false, |s| {
                s.try_levels(s.settings.favorite_levels.clone())
            });
        } else if let Some((name, v)) = st.settings.favorite_sound.clone() {
            action(&r, s, "Essayer mon favori", false, move |s| {
                s.create.intensity = v;
                s.voice_fx(&name)
            });
        }
        if save || !favorite.is_empty() || st.settings.favorite_sound.is_some() {
            c.append(&r);
        }
    }

    fn voice(&self, c: &Col, st: &Studio, example: bool) {
        let s = &self.s;
        if example {
            let r = row();
            self.file(&r, "Ajouter un exemple", "ref");
            if !st.doc.project.references.is_empty() {
                let refs = &st.doc.project.references;
                let ids: Vec<_> = refs.iter().map(|r| r.id).collect();
                let list = crate::ui::dropdown(
                    &refs.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
                );
                list.set_selected(
                    ids.iter()
                        .position(|&id| Some(id) == st.reference().map(|r| r.id))
                        .unwrap_or(0) as u32,
                );
                let state = s.clone();
                list.connect_selected_notify(move |l| {
                    if !updating() {
                        if let Ok(mut s) = state.try_borrow_mut() {
                            s.discard_preview();
                            s.create.ref_id = ids.get(l.selected() as usize).copied();
                            s.create.ref_view = None;
                            s.ui_revision += 1;
                        }
                    }
                });
                r.append(&list);
            }
            c.append(&r);
            if st.reference().is_none() {
                text(c,"Choisis un son, puis isole les secondes qui t’intéressent. Il restera hors du mix.");
                return;
            }
            self.range(c, st, true);
        }
        if let Some(t) = st.voice() {
            let (a, b) = st.span();
            let r = row();
            if !example {
                if self.layout.get() == 0 {
                    r.append(&label("OUTILS", Eyebrow));
                }
                sections(
                    &r,
                    s,
                    &[
                        "Effets",
                        "Passage",
                        "Rythme",
                        "Écoute GPT",
                        "AutoTune",
                        "Banque",
                    ],
                    st.create.voice_tab,
                    |s, i| {
                        if i != 4
                            && s.create
                                .preview
                                .as_ref()
                                .is_some_and(|p| p.tx.label == "Courbe de justesse")
                        {
                            s.discard_preview();
                        }
                        s.create.voice_tab = i;
                        if i == 4 {
                            s.open_pitch()?;
                        }
                        Ok(())
                    },
                );
            }
            let scope = label(
                &format!("{}  ·  {} → {}", t.name, fmt_time(a), fmt_time(b)),
                Muted,
            );
            scope.set_hexpand(true);
            scope.set_ellipsize(awra::pango::EllipsizeMode::End);
            if example || st.create.voice_tab != 4 {
                r.append(&scope);
            }
            c.append(&r);
        } else {
            text(c, "Ajoute une voix à travailler.");
            self.file(c, "Importer ma voix", "voice");
            return;
        }
        if !example && st.create.voice_tab == 0 {
            self.volumes(c, st);
        }
        if !example && st.create.voice_tab == 5 {
            return self.sound_picker(c, st, true);
        }
        if !example && st.create.voice_tab == 4 {
            curve::show(c, s, st, &self.curve_area, &self.ruler_area);
            return;
        }
        if example || st.create.voice_tab == 0 {
            self.effects(c, st, example);
            if !example {
                return;
            }
        }
        if example || st.create.voice_tab == 1 {
            if !example {
                text(
                    c,
                    "Choisis la partie de ta voix à modifier, puis reviens dans Effets ou Rythme.",
                );
            }
            if st.create.words_track == st.voice().map(|t| t.id) {
                for (line, words) in st.create.words.chunks(4).enumerate() {
                    let r = row();
                    for (j, (word, a, z)) in words.iter().enumerate() {
                        let i = line * 4 + j;
                        action(
                            &r,
                            s,
                            word,
                            st.create.focus.is_some_and(|(x, y)| *a >= x && *z <= y),
                            move |s| s.select_word(i),
                        );
                    }
                    c.append(&r);
                }
            }
            if !example {
                self.range(c, st, false);
                return;
            }
        }
        if !example && st.create.voice_tab == 2 {
            text(
                c,
                "Choisis la force du recalage, puis lance l’essai pour entendre le résultat.",
            );
            level(
                c,
                s,
                "Recalage",
                st.create.intensity * 100.,
                1.,
                100.,
                1.,
                |s, v| s.create.intensity = v / 100.,
            );
            let r = row();
            action(&r, s, "Me recaler", true, |s| s.timing(false));
            if st.create.guide.is_some() {
                action(&r, s, "Suivre ma prise guide", false, |s| s.timing(true));
            }
            c.append(&r);
            let r = row();
            action(&r, s, "Protéger ce passage du recalage", false, |s| {
                s.lock_phrase(false)
            });
            let count = st
                .create
                .locked
                .iter()
                .filter(|(id, _, _)| Some(*id) == st.voice().map(|t| t.id))
                .count();
            if count > 0 {
                action(&r, s, &format!("Déverrouiller ({count})"), false, |s| {
                    s.lock_phrase(true)
                });
            }
            c.append(&r);
            let timing = row();
            action(&timing, s, "Recaler la phrase d’un bloc", false, |s| {
                s.align_phrase(false, true)
            });
            action(&timing, s, "Le rythme démarre ici", false, |s| {
                s.mark_beat()
            });
            c.append(&timing);
            return;
        }
        if example {
            c.append(&label("PASSAGE DE MA VOIX", Eyebrow));
            self.range(c, st, false);
        }
        c.append(&label("ÉCOUTE AVEC GPT", Eyebrow));
        input(c, s, st, false);
        text(
            c,
            if example {
                "Envoie à OpenAI jusqu’à 25 s de ta voix et 25 s de l’exemple sélectionné, avec ta consigne. Clé API nécessaire."
            } else {
                "Envoie à OpenAI jusqu’à 25 s de ta voix sélectionnée et ta consigne. Clé API nécessaire."
            },
        );
        let r = row();
        action(&r, s, "Faire écouter à GPT", true, move |s| {
            s.ask_audio(example)
        });
        action(&r, s, "Repérer les mots avec GPT", false, |s| s.words());
        action(&r, s, "Dicter à GPT · 15 s", false, |s| s.dictate());
        c.append(&r);
    }
    fn arrange(&self, c: &Col, st: &Studio) {
        let s = &self.s;
        let parent = c;
        let sections = card(parent);
        let c = &sections;
        title(c, "Repères du morceau");
        let r = row();
        action(&r, s, "Repérer les parties", true, |s| s.find_sections());
        c.append(&r);
        let r = row();
        r.append(&label("Ajouter ici", Muted));
        for name in ["Intro", "Couplet", "Refrain", "Pont"] {
            action(&r, s, name, false, move |s| {
                s.commit_ops(
                    "Nommer ce passage",
                    vec![Op::AddMarker {
                        marker: Marker {
                            id: new_id(),
                            name: name.into(),
                            time: s.engine.position(),
                        },
                    }],
                );
                Ok(())
            })
        }
        c.append(&r);
        let mut markers = st.doc.project.markers.clone();
        markers.sort_by(|a, b| a.time.total_cmp(&b.time));
        for chunk in markers.chunks(4) {
            let r = row();
            for m in chunk {
                let a = m.time;
                let b = markers
                    .iter()
                    .find(|m| m.time > a)
                    .map_or(st.doc.project.duration(), |m| m.time);
                action(
                    &r,
                    s,
                    &format!("{} · {}", m.name, fmt_time(a)),
                    false,
                    move |s| {
                        if b > a {
                            s.set_loop(Some((a, b)));
                            s.engine.play()
                        }
                        Ok(())
                    },
                );
            }
            c.append(&r);
        }
        let edit = card(parent);
        let c = &edit;
        title(c, "Modifier le passage");
        let r = row();
        action(&r, s, "Répéter le passage", false, |s| s.arrange(false));
        action(&r, s, "Retirer le passage", false, |s| s.arrange(true));
        action(&r, s, "Déplacer au curseur", false, |s| {
            s.move_section(s.engine.position())
        });
        c.append(&r);
        self.range(c, st, false);
    }
    fn finish(&self, c: &Col, st: &Studio) {
        let s = &self.s;
        let parent = c;
        let mix = card(parent);
        let c = &mix;
        title(c, "Écoute la version finale");
        let r = row();
        action(&r, s, "Mixer et finaliser", true, |s| {
            s.finish_mix("propre")
        });
        action(&r, s, "Écouter du début", false, |s| {
            if let Some(p) = s.create.preview.as_ref() {
                s.engine.seek(p.span.0);
            } else {
                s.set_loop(None);
                s.seek(0.);
            }
            s.engine.play();
            Ok(())
        });
        action(
            &r,
            s,
            "Écoute téléphone",
            st.create.preview.as_ref().is_some_and(|p| p.phone),
            |s| s.phone(),
        );
        c.append(&r);
        let files = card(parent);
        let c = &files;
        title(c, "Exporter");
        text(c,"Le fichier léger utilise FFmpeg. Le WAV conserve la qualité du projet. Les pistes séparées partent toutes du même instant.");
        let r = row();
        for (caption, ext) in [
            ("Envoyer · MP3", "mp3"),
            ("Haute qualité · WAV", "wav"),
            ("Pistes séparées", "stems"),
        ] {
            let b = button(caption, Some("awra-studio-export-symbolic"), Secondary);
            b.set_sensitive(!st.export_busy && st.create.preview.is_none() && st.engineer.is_none());
            let state = s.clone();
            let w = self.w.clone();
            b.connect_clicked(move |_| {
                let name = super::header::sanitize(&state.borrow().doc.project.name);
                let state = state.clone();
                if ext == "stems" {
                    files::pick(&w, Pick::new(Kind::Folder, "Exporter"), move |paths| state.borrow_mut().export_stems(paths[0].clone()));
                } else {
                    files::pick(&w, Pick::new(Kind::Save, "Exporter").named(format!("{name}.{ext}")), move |mut paths| {
                        let mut p = paths.remove(0);
                        p.set_extension(ext);
                        state.borrow_mut().export(p, studio_dsp::io::WavFormat::Pcm24)
                    });
                }
            });
            r.append(&b);
        }
        c.append(&r);
        if st.export_busy {
            text(c, "Export en cours…")
        }
        if let Some((path, lufs, tp)) = &st.last_export {
            let file = path.clone();
            action(c, s, "Réécouter le fichier exporté", false, move |s| {
                s.play_export(file.clone())
            });
            text(
                c,
                &format!("{}  ·  {:.1} LUFS  ·  {:.1} dBTP", path.display(), lufs, tp),
            );
        }
        let r = row();
        action(&r, s, "Avis de GPT sur le mix", false, |s| s.ask_mix_audio(String::new()));
        action(&r, s, "Garder une version", false, |s| s.version());
        action(&r, s, "Inviter quelqu’un", false, |s| {
            s.layout_requests
                .push(studio_ai::host::LayoutCommand::Preset {
                    name: "session".into(),
                });
            Ok(())
        });
        c.append(&r);
    }
}
impl Panel for CreatePanel {
    fn widget(&self) -> Widget {
        self.shell.clone().upcast::<Widget>()
    }
    fn tick(&self, st: &Studio) {
        let player_changed=self.pitch_playing.replace(st.engine.is_playing())!=st.engine.is_playing();
        if (self.shell.width() > 0 && self.layout.get() != self.breakpoint())
            || (player_changed && st.create.page==Page::Voice && st.create.voice_tab==4) {
            self.refresh(st);
        }
        if let Some(area) = self.ruler_area.borrow().as_ref() {area.queue_draw();}
        if let Some(area) = self.curve_area.borrow().as_ref() {
            area.queue_draw();
        }
        if let Some(meter) = self.loop_meter.borrow().as_ref() {
            meter.queue_draw();
        }
        if let Some(clock) = self.clock.borrow().as_ref() {
            clock.set_text(&fmt_time(st.engine.position()));
        }
        if let Some(play) = self.player.borrow().as_ref() {
            play.set_icon_name(if st.engine.is_playing() {
                "awra-studio-stop-symbolic"
            } else {
                "media-playback-start-symbolic"
            });
        }
        let meters = self.voice_meter.borrow();
        let Some(meter) = meters.as_ref() else { return };
        let Some(m) = st.engine.shared.meters.try_lock() else {
            return;
        };
        let target = st
            .create
            .preview
            .as_ref()
            .filter(|p| p.active)
            .and_then(|p| p.target_after_keep)
            .or_else(|| st.volume_track().map(|t| t.id));
        let (_, l, r) = m
            .tracks
            .iter()
            .find(|t| Some(t.0) == target)
            .filter(|_| st.engine.is_playing() || st.monitor_target().is_some())
            .copied()
            .unwrap_or_default();
        meter.set_levels(l, r);
    }

    fn refresh(&self, st: &Studio) {
        let a = &st.create;
        let key = panel_key(st);
        let layout = self.breakpoint();
        if self.layout.replace(layout) == layout && *self.last.borrow() == key {
            return;
        }
        *self.last.borrow_mut() = key;
        self.ruler_area.replace(None);
        self.curve_area.replace(None);
        let visible = (
            a.page,
            a.preview.as_ref().map(|p| p.tx.id),
            a.job.is_some() || st.recording.is_some(),
        );
        if self.shown.replace(visible) != visible {
            self.root.set_vvalue(0.);
        }
        let c = &self.body;
        let s = &self.s;
        self.voice_meter.replace(None);
        self.loop_meter.replace(None);
        self.clock.replace(None);
        self.player.replace(None);
        super::clear(&self.bar);
        self.bar.set_visible(false);
        super::clear(c);
        c.set_halign(awra::Align::Fill);
        c.set_valign(awra::Align::Start);
        let empty = st.doc.project.tracks.is_empty();
        if a.unsaved_take.is_some() {
            text(c, &a.status);
            action(c, s, "Réessayer d’enregistrer ma prise", true, |s| {
                s.retry_take();
                Ok(())
            });
            return;
        }
        if a.dictating {
            title(c, "Dicte ta consigne");
            text(c,"Le micro enregistre uniquement ta demande. Envoi à GPT à l’arrêt ou après 15 secondes.");
            action(c, s, "Arrêter et transcrire", true, |s| s.dictate());
            action(c, s, "Annuler sans envoyer", false, |s| {
                s.create.dictating = false;
                s.engine.stop_recording();
                s.note("Dictée annulée.");
                Ok(())
            });
            return;
        }
        if empty && a.page == Page::Sing && a.preview.is_none() && a.job.is_none() {
            self.welcome(c, st);
            if !a.status.is_empty() {
                text(c, &a.status)
            }
            return;
        }
        self.bar.set_visible(true);
        let r = &self.bar;
        for (p, name) in [
            (Page::Sing, "Chanter"),
            (Page::Music, "Instru"),
            (Page::Voice, "Ma voix"),
            (Page::Example, "Exemple"),
            (Page::Arrange, "Structure"),
            (Page::Finish, "Finir"),
        ] {
            nav(r, s, p, a.page == p, if layout == 3 { "" } else { name })
        }

        if st.recording.is_some() || a.count.is_some() {
            self.sing(c, st);
            return;
        }
        if let Some(j) = &a.job {
            let r = row();
            text(&r, &j.label);
            action(&r, s, "Ne plus attendre", false, |s| {
                s.create.job = None;
                s.note("Attente arrêtée. Un calcul distant peut continuer.");
                Ok(())
            });
            c.append(&r);
        }
        if let Some(p) = a.preview.as_ref().filter(|p| {
            !(a.page == Page::Voice && a.voice_tab == 4 && p.tx.label == "Courbe de justesse")
        }) {
            let r = row();
            if !p.tx.ops.is_empty() {
                action(&r, s, "A · Original", !p.active, |s| {
                    s.audition(false);
                    Ok(())
                });
                action(&r, s, "B · Essai", p.active, |s| {
                    s.audition(true);
                    Ok(())
                });
                action(&r, s, "Appliquer", true, |s| s.keep());
                action(&r, s, "Volume égal", p.difference.is_some(), |s| {
                    s.match_level()
                });
            }
            action(
                &r,
                s,
                if p.tx.ops.is_empty() {
                    "Retour au morceau"
                } else {
                    "Annuler"
                },
                false,
                |s| {
                    s.discard_preview();
                    Ok(())
                },
            );
            c.append(&r);
        }
        if !a.status.is_empty()
            && a.job.is_none()
            && !a.preview.as_ref().is_some_and(|p| {
                p.voice.is_some()
                    && p.tx.label == a.status
                    && a.page == Page::Voice
                    && a.voice_tab == 0
            })
        {
            text(c, &a.status)
        }
        match a.page {
            Page::Sing => self.sing(c, st),
            Page::Music => self.music(c, st),
            Page::Voice => self.voice(c, st, false),
            Page::Example => self.voice(c, st, true),
            Page::Arrange => self.arrange(c, st),
            Page::Finish => self.finish(c, st),
        }
    }
}
