//! Discover real studio controls and dispatch their ordinary UI handlers.
//! No window/desktop automation. Account, consent and chat surfaces stay private.
use super::{Ui, Widget, S};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};

fn caption(w: &Widget) -> String {
    if let Some(l) = w.downcast_ref::<awra::Label>() {
        return l.text();
    }
    w.children()
        .iter()
        .map(caption)
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
fn describe(w: &Widget) -> Option<(&'static str, Value)> {
    if let Some(t) = w.downcast_ref::<awra::ToggleButton>() {
        return Some(("toggle", json!(t.is_active())));
    }
    if let Some(t) = w.downcast_ref::<awra::CheckButton>() {
        return Some(("toggle", json!(t.is_active())));
    }
    if let Some(t) = w.downcast_ref::<awra::Switch>() {
        return Some(("toggle", json!(t.is_active())));
    }
    if let Some(t) = w.downcast_ref::<awra::Slider>() {
        return Some(("number", json!(t.value())));
    }
    if let Some(t) = w.downcast_ref::<awra::SpinButton>() {
        return Some(("number", json!(t.value())));
    }
    if let Some(t) = w.downcast_ref::<awra::Dropdown>() {
        return Some(("select", json!([t.selected(), t.selected_text()])));
    }
    if let Some(t) = w.downcast_ref::<awra::SegmentedControl>() {
        return Some((
            "select",
            json!([t.selected(), w.rust_data::<Vec<String>>("studio-options")]),
        ));
    }
    if w.is::<awra::Button>() {
        return Some(("click", Value::Null));
    }
    if let Some(t) = w.downcast_ref::<awra::Entry>() {
        return Some((
            "text",
            json!(t.text().chars().take(240).collect::<String>()),
        ));
    }
    if let Some(t) = w.downcast_ref::<awra::TextView>() {
        return Some((
            "text",
            json!(t.text().chars().take(240).collect::<String>()),
        ));
    }
    if w.is::<awra::DrawingArea>() && w.width() > 8 && w.height() > 8 {
        return Some(("canvas", json!([w.width(), w.height()])));
    }
    None
}
fn collect(w: &Widget, context: &mut String, enabled: bool, out: &mut Vec<(Widget, Value)>) {
    if !w.is_visible() {
        return;
    }
    let enabled = enabled && w.is_sensitive();
    if let Some(l) = w.downcast_ref::<awra::Label>() {
        *context = l.text().chars().take(90).collect();
        return;
    }
    if let Some((kind, value)) = describe(w) {
        let mut name = caption(w);
        if let Some(b) = w.downcast_ref::<awra::Button>() {
            if name.is_empty() {
                name = b
                    .label()
                    .filter(|x| !x.is_empty())
                    .or_else(|| b.icon_name())
                    .unwrap_or_default()
            }
        }
        let hint = w.tooltip_text().unwrap_or_default();
        let manual = w.rust_data::<bool>("manual-confirm").unwrap_or(false);
        out.push((w.clone(),json!({"kind":kind,"name":name.chars().take(100).collect::<String>(),"hint":hint,"near":context,"value":value,"enabled":enabled&&!manual,"manual":manual})));
        return;
    }
    for child in w.children() {
        collect(&child, context, enabled, out)
    }
}

fn dispatch(w: &Widget, r: &Value) -> Result<()> {
    let v = &r["value"];
    if let Some(t) = w.downcast_ref::<awra::ToggleButton>() {
        if t.is_active() != v.as_bool().context("Booléen attendu")? {
            t.set_active(v.as_bool().unwrap())
        }
    } else if let Some(t) = w.downcast_ref::<awra::CheckButton>() {
        t.set_active(v.as_bool().context("Booléen attendu")?)
    } else if let Some(t) = w.downcast_ref::<awra::Switch>() {
        t.set_active(v.as_bool().context("Booléen attendu")?)
    } else if let Some(t) = w.downcast_ref::<awra::Slider>() {
        t.set_value(v.as_f64().context("Nombre attendu")?);
        w.emit_raw(&awra::signal_args(awra::sig::RELEASED));
    } else if let Some(t) = w.downcast_ref::<awra::SpinButton>() {
        t.set_value(v.as_f64().context("Nombre attendu")?)
    } else if let Some(t) = w.downcast_ref::<awra::Dropdown>() {
        let i = v.as_u64().filter(|&x| x < 65536).context("Index attendu")? as u32;
        t.set_selected(i);
        ensure!(t.selected() == i, "Choix absent")
    } else if let Some(t) = w.downcast_ref::<awra::SegmentedControl>() {
        let i = v.as_u64().filter(|&x| x < 256).context("Index attendu")? as u32;
        if let Some(names) = w.rust_data::<Vec<String>>("studio-options") {
            ensure!((i as usize) < names.len(), "Choix absent")
        }
        t.set_selected(i);
        ensure!(t.selected() == i, "Choix absent")
    } else if let Some(t) = w.downcast_ref::<awra::Button>() {
        t.emit_clicked()
    } else if let Some(t) = w.downcast_ref::<awra::Entry>() {
        t.set_text(v.as_str().context("Texte attendu")?)
    } else if let Some(t) = w.downcast_ref::<awra::TextView>() {
        t.set_text(v.as_str().context("Texte attendu")?)
    } else if w.is::<awra::DrawingArea>() {
        let coord = |key: &str, size: i32| {
            v[key]
                .as_f64()
                .filter(|x| *x >= 0. && *x < size as f64)
                .context("Coordonnée hors zone")
        };
        let x = coord("x", w.width())?;
        let y = coord("y", w.height())?;
        let drag = v.get("to_x").is_some();
        let (end_x, end_y) = if drag {
            (coord("to_x", w.width())?, coord("to_y", w.height())?)
        } else {
            (x, y)
        };
        for (sig, x, y) in [
            (awra::sig::PRESSED, x, y),
            (awra::sig::MOTION, end_x, end_y),
            (awra::sig::RELEASED, end_x, end_y),
        ] {
            if !drag && sig == awra::sig::MOTION {
                continue;
            }
            let mut event = awra::signal_args(sig);
            event.x = x;
            event.y = y;
            event.button = if v["right"] == true { 3 } else { 1 };
            event.n_press = if v["double"] == true { 2 } else { 1 };
            w.emit_raw(&event);
        }
    } else {
        bail!("Commande indisponible")
    }
    Ok(())
}
impl Ui {
    pub(crate) fn controls(&self, s: &S, r: &Value) -> Result<Value> {
        let panels = self
            .panel_names
            .iter()
            .filter(|p| !matches!(p.as_str(), "assistant" | "session"))
            .collect::<Vec<_>>();
        let Some(panel) = r["panel"].as_str() else {
            return Ok(json!({"panels":panels,"layout":self.info()}));
        };
        ensure!(
            panels.iter().any(|p| p.as_str() == panel),
            "Panneau inconnu ou privé"
        );
        let i = self.panel_names.iter().position(|p| p == panel).unwrap();
        let mut items = Vec::new();
        collect(
            &self.panels[i].widget(),
            &mut String::new(),
            true,
            &mut items,
        );
        let st = s.borrow();
        let scoped = st
            .dialogue
            .scope
            .as_ref()
            .is_some_and(|sc| sc.range.is_some());
        let mut h = DefaultHasher::new();
        if panel == "create" {
            if let Some(ed) = st.pitch_editor() {
                (
                    ed.id,
                    ed.view.0.to_bits(),
                    ed.view.1.to_bits(),
                    ed.selected,
                    ed.key,
                    ed.target_key,
                )
                    .hash(&mut h);
            }
        }
        (
            panel,
            st.doc.project.id,
            st.doc.revision,
            st.selected,
            st.selected_clip,
            format!("{:?}", st.create.page),
            st.create.voice_tab,
            st.create.music_tab,
        )
            .hash(&mut h);
        for (_, info) in &items {
            info["kind"].to_string().hash(&mut h);
            info["name"].to_string().hash(&mut h);
            info["hint"].to_string().hash(&mut h);
            info["value"].to_string().hash(&mut h);
        }
        let version = format!("{:x}", h.finish());
        drop(st);
        if let Some(id) = r.get("id") {
            ensure!(
                !scoped,
                "Passage protégé. Utilise pitch_editor ou audition pour la sélection."
            );
            ensure!(
                r["version"] == version,
                "Interface modifiée. Relis le panneau."
            );
            let (w, info) = items
                .get(id.as_u64().context("id numérique attendu")? as usize)
                .context("Commande absente")?;
            ensure!(
                info["enabled"] == true,
                "Commande désactivée ou confirmation manuelle"
            );
            dispatch(w, r)?;
            let st = s.borrow();
            return Ok(
                json!({"dispatched":info["name"],"after":describe(w).map(|p|p.1),"status":st.create.status,"working":st.create.job.as_ref().map(|j|&j.label),"revision":st.doc.revision}),
            );
        }
        let offset = r["offset"].as_u64().unwrap_or(0) as usize;
        Ok(
            json!({"panel":panel,"version":version,"selection_only":scoped,"total":items.len(),"items":items.into_iter().enumerate().skip(offset).take(32).map(|(i,(_,mut d))|{d["id"]=json!(i);d}).collect::<Vec<_>>()}),
        )
    }
}

impl Ui {
    pub(crate) fn check_controls(&self, s: &S) {
        let mut report = json!({});
        let panels = self.controls(s, &json!({})).unwrap();
        for p in panels["panels"].as_array().unwrap() {
            let info = self.controls(s, &json!({"panel":p})).unwrap();
            report[p.as_str().unwrap()] = info;
        }
        let create = &report["create"];
        assert_eq!(report["timeline"]["items"][0]["kind"], "canvas");
        if let Some(ruler) = create["items"].as_array().unwrap().iter().find(|i| {
            i["hint"]
                .as_str()
                .unwrap_or("")
                .contains("déplacer la lecture")
        }) {
            let x = ruler["value"][0].as_f64().unwrap() * 0.5;
            self.controls(s,&json!({"panel":"create","id":ruler["id"],"version":create["version"],"value":{"x":65,"y":12,"to_x":x,"to_y":12}})).unwrap();
            let st = s.borrow();
            let ed = st.pitch_editor().unwrap();
            assert!((ed.cursor - (ed.view.0 + ed.view.1) * 0.5).abs() < 0.3);
            assert_eq!(ed.lane.targets.len(), 5);
            assert!((st.engine.position() - ed.cursor).abs() < 0.001);
        } else {
            panic!("Règle absente");
        }
        let button = create["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == "Chanter");
        if let Some(b) = button {
            let r = self.controls(
                s,
                &json!({"panel":"create","id":b["id"],"version":create["version"]}),
            );
            assert!(r.is_ok());
            assert_eq!(s.borrow().create.page, crate::create::Page::Sing);
            report["click"] = json!([format!("{r:?}"), format!("{:?}", s.borrow().create.page)]);
        }
        for name in [
            "Chanter",
            "Instru",
            "Ma voix",
            "Exemple",
            "Structure",
            "Finir",
        ] {
            self.frame(s);
            self.window.render_offscreen(true);
            let page = self.controls(s, &json!({"panel":"create"})).unwrap();
            let button = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["name"] == name)
                .unwrap();
            self.controls(
                s,
                &json!({"panel":"create","id":button["id"],"version":page["version"]}),
            )
            .unwrap();
            self.frame(s);
            self.window.render_offscreen(true);
            report["pages"][name] =
                self.controls(s, &json!({"panel":"create"})).unwrap()["total"].clone();
        }
        std::fs::write("target/control-audit.json", report.to_string()).unwrap();
    }
}
