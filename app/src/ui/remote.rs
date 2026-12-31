//! The interface by hand, for an agent: reads what is on screen (any
//! window, dialog, menu or panel) and plays real pointer and keyboard
//! events, through the very functions the system's events go through.
//! Nothing is out of reach and nothing needs declaring: a widget added
//! tomorrow is already there.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{bail, ensure, Context, Result};
use awra::prelude::*;
use serde_json::{json, Value};

use super::{files, Ui, Widget, S};

/// Awra's input entry points (bui/kit/include/BUI_kit.h), linked in with
/// the toolkit: what its Win32, Wayland and Cocoa backends call.
mod kit {
    use std::ffi::{c_char, c_float, c_int, c_void};
    extern "C" {
        pub fn awra_ctx(w: *const c_void) -> *mut c_void;
        pub fn awra_scale() -> c_float;
        pub fn BK_press(ctx: *mut c_void, x: c_int, y: c_int, mods: c_int) -> c_int;
        pub fn BK_release(ctx: *mut c_void, x: c_int, y: c_int, mods: c_int) -> c_int;
        pub fn BK_motion(ctx: *mut c_void, x: c_int, y: c_int, mods: c_int) -> c_int;
        pub fn BK_scroll(ctx: *mut c_void, x: c_int, y: c_int, dx: c_float, dy: c_float, mods: c_int) -> c_int;
        pub fn BK_key(ctx: *mut c_void, text: *const c_char, keysym: *const c_char, mods: c_int) -> c_int;
        pub fn BK_key_release(ctx: *mut c_void, keysym: *const c_char, mods: c_int) -> c_int;
        pub fn BK_context_menu(ctx: *mut c_void, x: c_int, y: c_int, mods: c_int) -> c_int;
        pub fn BK_button(ctx: *mut c_void, x: c_int, y: c_int, button: c_int, release: c_int, mods: c_int) -> c_int;
        pub fn BK_drop(ctx: *mut c_void, kind: c_int, x: c_int, y: c_int, uris: *const c_char) -> c_int;
        pub fn BK_popup_count(ctx: *mut c_void) -> c_int;
        pub fn BK_popup(ctx: *mut c_void, i: c_int) -> *mut c_void;
        pub fn BK_close_popups(ctx: *mut c_void);
    }
}

const SHIFT: i32 = 1;
const CTRL: i32 = 2;
const ALT: i32 = 4;
const PAGE: usize = 150;

/// A widget given to an agent; found again by what it says when its panel
/// was rebuilt.
struct Seen {
    widget: awra::WeakRef<Widget>,
    print: String,
}

struct Hold {
    window: awra::Window,
    x: f64,
    y: f64,
    button: i32,
    mods: i32,
}

#[derive(Default)]
struct Memory {
    next: u64,
    seen: HashMap<u64, Seen>,
    ids: HashMap<usize, u64>,
    held: Option<Hold>,
}

thread_local! {
    static MEMORY: RefCell<Memory> = RefCell::default();
}

/// What is written on a widget.
fn caption(w: &Widget) -> String {
    if let Some(l) = w.downcast_ref::<awra::Label>() {
        return l.text();
    }
    w.children().iter().filter(|c| c.is_visible()).map(caption).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        s.chars().take(n).collect::<String>() + "…"
    } else {
        s.to_string()
    }
}

/// (kind, value) of a control; None for what only holds others.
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
        return Some(("slider", json!((t.value() * 1000.).round() / 1000.)));
    }
    if let Some(t) = w.downcast_ref::<awra::SpinButton>() {
        return Some(("number", json!(t.value())));
    }
    if let Some(t) = w.downcast_ref::<awra::Dropdown>() {
        return Some(("list", json!(t.selected_text())));
    }
    if let Some(t) = w.downcast_ref::<awra::SegmentedControl>() {
        return Some(("tabs", json!(t.selected())));
    }
    if w.is::<awra::Button>() {
        return Some(("button", Value::Null));
    }
    if let Some(t) = w.downcast_ref::<awra::PasswordEntry>() {
        // said, never shown
        return Some(("secret", json!(if t.text().is_empty() { "vide" } else { "rempli" })));
    }
    if let Some(t) = w.downcast_ref::<awra::Entry>() {
        return Some(("text", json!(cut(&t.text(), 400))));
    }
    if let Some(t) = w.downcast_ref::<awra::TextView>() {
        return Some(("text", json!(cut(&t.text(), 400))));
    }
    if w.is::<awra::DrawingArea>() && w.width() > 8 && w.height() > 8 {
        return Some(("canvas", Value::Null));
    }
    None
}

fn tooltip(w: &Widget) -> String {
    w.tooltip_text().unwrap_or_default()
}

struct Item {
    widget: Widget,
    kind: &'static str,
    name: String,
    hint: String,
    near: String,
    value: Value,
    enabled: bool,
}

impl Item {
    fn print(&self) -> String {
        format!("{}\u{1}{}\u{1}{}", self.kind, self.name, self.hint)
    }
}

/// Every control and text under a widget, in reading order.
fn collect(w: &Widget, near: &mut String, enabled: bool, out: &mut Vec<Item>) {
    if !w.is_visible() || !w.is_mapped() {
        return;
    }
    let enabled = enabled && w.is_sensitive();
    if let Some(l) = w.downcast_ref::<awra::Label>() {
        let text = l.text();
        if !text.trim().is_empty() {
            *near = cut(&text, 60);
            out.push(Item { widget: w.clone(), kind: "label", name: cut(&text, 400), hint: tooltip(w), near: String::new(), value: Value::Null, enabled });
        }
        return;
    }
    if let Some((kind, value)) = describe(w) {
        let mut name = caption(w);
        if name.is_empty() {
            if let Some(b) = w.downcast_ref::<awra::Button>() {
                name = b.label().filter(|x| !x.is_empty()).or_else(|| b.icon_name()).unwrap_or_default();
            }
        }
        if matches!(kind, "text" | "secret" | "list") {
            name.clear();
        }
        out.push(Item { widget: w.clone(), kind, name: cut(&name, 200), hint: tooltip(w), near: near.clone(), value, enabled });
        return;
    }
    for child in w.children() {
        collect(&child, near, enabled, out);
    }
}

fn ptr(w: &Widget) -> *mut std::ffi::c_void {
    w.as_ptr() as *mut _
}

fn ctx(w: &awra::Window) -> *mut std::ffi::c_void {
    unsafe { kit::awra_ctx(ptr(w.as_ref())) }
}

/// The menus and popovers open over a window, the last opened last.
fn popups(w: &awra::Window) -> Vec<Widget> {
    let c = ctx(w);
    if c.is_null() {
        return vec![];
    }
    let n = unsafe { kit::BK_popup_count(c) };
    (0..n).filter_map(|i| unsafe { Widget::from_none_opt(kit::BK_popup(c, i) as *mut _) }).collect()
}

fn remember(w: &Widget, print: String) -> u64 {
    MEMORY.with(|m| {
        let mut m = m.borrow_mut();
        let key = ptr(w) as usize;
        if let Some(id) = m.ids.get(&key).copied() {
            // the same address may be another widget by now
            if m.seen.get(&id).is_some_and(|s| s.widget.upgrade().is_some_and(|x| x == *w)) {
                m.seen.get_mut(&id).unwrap().print = print;
                return id;
            }
        }
        if m.seen.len() > 20_000 {
            m.seen.retain(|_, s| s.widget.upgrade().is_some());
            let alive: Vec<u64> = m.seen.keys().copied().collect();
            m.ids.retain(|_, id| alive.contains(id));
        }
        m.next += 1;
        let id = m.next;
        m.ids.insert(key, id);
        m.seen.insert(id, Seen { widget: w.downgrade(), print });
        id
    })
}

fn row(i: &Item) -> Value {
    let id = remember(&i.widget, i.print());
    let mut v = json!({"ref": id, "kind": i.kind});
    if !i.name.is_empty() {
        v["name"] = json!(i.name);
    }
    if !i.value.is_null() {
        v["value"] = i.value.clone();
    }
    if let Some(c) = super::choices(&i.widget) {
        v["choices"] = json!(c);
    }
    if !i.hint.is_empty() && i.hint != i.name {
        v["hint"] = json!(i.hint);
    }
    if !i.near.is_empty() && i.near != i.name {
        v["near"] = json!(i.near);
    }
    if !i.enabled {
        v["disabled"] = json!(true);
    }
    if let Some((x, y)) = i.widget.window_position() {
        v["rect"] = json!([x.round(), y.round(), i.widget.width(), i.widget.height()]);
    }
    v
}

fn mods_of(v: &Value) -> Result<i32> {
    let mut m = 0;
    for part in v["mods"].as_str().unwrap_or("").to_lowercase().split(['+', ' ', ',']).filter(|p| !p.is_empty()) {
        m |= modifier(part).with_context(|| format!("touche « {part} » inconnue : ctrl, shift, alt"))?;
    }
    Ok(m)
}

fn modifier(name: &str) -> Option<i32> {
    Some(match name {
        "ctrl" | "control" | "cmd" => CTRL,
        "shift" | "maj" => SHIFT,
        "alt" => ALT,
        _ => return None,
    })
}

/// "ctrl+shift+z" → (text typed, key name, modifiers).
pub fn parse_keys(keys: &str) -> Result<(String, String, i32)> {
    let keys = keys.trim();
    ensure!(!keys.is_empty(), "keys attendu");
    let mut mods = 0;
    let mut rest = keys;
    while let Some((a, b)) = rest.split_once('+') {
        let Some(m) = modifier(&a.trim().to_lowercase()) else { break };
        mods |= m;
        rest = b;
    }
    let key = rest.trim();
    let named = match key.to_lowercase().as_str() {
        "enter" | "return" | "entrée" | "entree" => "Return",
        "escape" | "esc" | "échap" | "echap" => "Escape",
        "tab" => "Tab",
        "space" | "espace" | "" => "space",
        "delete" | "del" | "suppr" => "Delete",
        "backspace" => "BackSpace",
        "left" | "gauche" => "Left",
        "right" | "droite" => "Right",
        "up" | "haut" => "Up",
        "down" | "bas" => "Down",
        "home" | "début" | "debut" => "Home",
        "end" | "fin" => "End",
        "pageup" | "page_up" => "Page_Up",
        "pagedown" | "page_down" => "Page_Down",
        "insert" => "Insert",
        "," | "comma" => "comma",
        "." | "period" => "period",
        "-" | "minus" => "minus",
        "+" | "plus" => "plus",
        "=" | "equal" => "equal",
        "/" | "slash" => "slash",
        _ => "",
    };
    if !named.is_empty() {
        let text = match named {
            "space" => " ",
            "comma" => ",",
            "period" => ".",
            "minus" => "-",
            "plus" => "+",
            "equal" => "=",
            "slash" => "/",
            _ => "",
        };
        return Ok((if mods & (CTRL | ALT) == 0 { text.into() } else { String::new() }, named.into(), mods));
    }
    if key.len() <= 3 && key.starts_with(['f', 'F']) && key[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) {
        return Ok((String::new(), key.to_uppercase(), mods));
    }
    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { bail!("touche « {key} » inconnue") };
    if c.is_uppercase() && mods & (CTRL | ALT) == 0 {
        mods |= SHIFT;
    }
    let sym = if mods & (CTRL | ALT) != 0 { c.to_lowercase().to_string() } else { c.to_string() };
    let typed = if mods & SHIFT != 0 { c.to_uppercase().to_string() } else { c.to_string() };
    Ok((if mods & (CTRL | ALT) == 0 { typed } else { String::new() }, sym, mods))
}

fn cstr(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn file_uri(p: &std::path::Path) -> String {
    let mut out = String::from("file://");
    let path = p.display().to_string().replace('\\', "/");
    if !path.starts_with('/') {
        out.push('/');
    }
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn paths_of(v: &Value) -> Result<Option<Vec<PathBuf>>> {
    let Some(list) = v.get("files").filter(|f| !f.is_null()) else { return Ok(None) };
    if let Some(one) = list.as_str() {
        return Ok(Some(vec![one.into()]));
    }
    Ok(Some(list.as_array().context("files : liste de chemins")?.iter().filter_map(Value::as_str).map(PathBuf::from).collect()))
}

/// Where a gesture lands.
struct Spot {
    window: awra::Window,
    widget: Option<Widget>,
    x: f64,
    y: f64,
}

/// The shortcuts of the main window (see Ui::shortcuts).
const SHORTCUTS: [(&str, &str); 25] = [
    ("space", "lecture / retour au point de départ"),
    ("shift+space", "pause sur place"),
    ("r", "enregistrer / arrêter la prise"),
    ("Home", "début du morceau"),
    ("End", "fin du morceau"),
    ("Left / Right", "un temps en arrière / en avant"),
    ("shift+Left / shift+Right", "une mesure en arrière / en avant"),
    ("s", "couper à la tête de lecture"),
    ("m", "muet sur la piste sélectionnée"),
    ("Delete", "supprimer le clip sélectionné"),
    ("ctrl+d", "dupliquer le clip"),
    ("ctrl+c", "copier"),
    ("ctrl+x", "couper le clip"),
    ("ctrl+v", "coller"),
    ("ctrl+z", "annuler"),
    ("ctrl+shift+z", "rétablir"),
    ("ctrl+y", "rétablir"),
    ("ctrl+0", "voir tout le morceau"),
    ("ctrl+n", "nouveau projet"),
    ("ctrl+o", "ouvrir"),
    ("ctrl+s", "enregistrer"),
    ("ctrl+i", "importer de l'audio"),
    ("ctrl+,", "réglages"),
    ("ctrl+e", "personnaliser l'interface"),
    ("Escape", "fermer, retirer l'essai ou la sélection"),
];

impl Ui {
    fn windows(&self) -> Vec<awra::Window> {
        let mut all = vec![self.window.clone()];
        all.extend(awra::Window::toplevels().into_iter().filter(|w| *w != self.window && w.is_shown()));
        all
    }

    /// The window named by `window`, else the last dialog opened, else the
    /// main one.
    fn target_window(&self, v: &Value) -> Result<awra::Window> {
        let all = self.windows();
        if let Some(i) = v["window"].as_u64() {
            return all.get(i as usize).cloned().with_context(|| format!("fenêtre {i} absente ({} ouverte(s))", all.len()));
        }
        if v["panel"].as_str().is_some_and(|p| p != "popup") {
            return Ok(self.window.clone());
        }
        Ok(all.last().unwrap().clone())
    }

    /// What is on screen in a window, the open menus first.
    fn scan(&self, v: &Value) -> Result<Vec<Item>> {
        let mut roots = vec![];
        if let Some(id) = v["ref"].as_u64() {
            roots.push(self.resolve(id)?);
        } else {
            let w = self.target_window(v)?;
            let menus = popups(&w);
            match v["panel"].as_str() {
                Some("popup") => {
                    ensure!(!menus.is_empty(), "aucun menu ouvert");
                    roots.extend(menus.into_iter().rev());
                }
                Some("header") => roots.push(self.header.header.clone().upcast()),
                Some(id) => {
                    let known: Vec<String> = self.dock.panel_ids().into_iter().map(|p| p.0).collect();
                    ensure!(known.iter().any(|k| k == id), "panneau « {id} » inconnu : {}", known.join(", "));
                    ensure!(self.dock.is_shown(id), "panneau « {id} » masqué : set_layout action=show panel={id}");
                    roots.push(self.dock.panel_widget(id).context("panneau absent")?);
                }
                None => {
                    roots.extend(menus.into_iter().rev());
                    if w == self.window {
                        roots.push(self.header.header.clone().upcast());
                    }
                    roots.push(w.clone().upcast());
                }
            }
        }
        let mut out: Vec<Item> = vec![];
        for r in &roots {
            let mut part = vec![];
            collect(r, &mut String::new(), true, &mut part);
            for i in part {
                if !out.iter().any(|o| o.widget == i.widget) {
                    out.push(i);
                }
            }
        }
        Ok(out)
    }

    fn resolve(&self, id: u64) -> Result<Widget> {
        let (alive, print) = MEMORY.with(|m| {
            let m = m.borrow();
            let s = m.seen.get(&id)?;
            Some((s.widget.upgrade().filter(|w| w.is_mapped()), s.print.clone()))
        }).with_context(|| format!("ref {id} inconnu : relis avec ui read"))?;
        if let Some(w) = alive {
            return Ok(w);
        }
        // rebuilt since: the only one that says the same
        let mut same = vec![];
        for (i, _) in self.windows().iter().enumerate() {
            same.extend(self.scan(&json!({"window": i}))?.into_iter().filter(|x| x.print() == print).map(|x| x.widget));
        }
        ensure!(same.len() == 1, "ref {id} n'est plus à l'écran : relis avec ui read");
        let w = same.remove(0);
        MEMORY.with(|m| {
            let mut m = m.borrow_mut();
            m.ids.insert(ptr(&w) as usize, id);
            m.seen.insert(id, Seen { widget: w.downgrade(), print });
        });
        Ok(w)
    }

    fn find_text(&self, v: &Value, text: &str) -> Result<Widget> {
        let q = text.to_lowercase();
        let items = self.scan(&json!({"window": v["window"], "panel": v["panel"]}))?;
        let pick = |f: &dyn Fn(&Item) -> bool| items.iter().find(|i| f(i)).map(|i| i.widget.clone());
        pick(&|i| i.kind != "label" && i.enabled && i.name.to_lowercase() == q)
            .or_else(|| pick(&|i| i.kind != "label" && i.enabled && i.name.to_lowercase().contains(&q)))
            .or_else(|| pick(&|i| i.kind != "label" && i.enabled && i.hint.to_lowercase().contains(&q)))
            // a tab, written inside its bar
            .or_else(|| pick(&|i| i.kind == "tabs" && i.enabled && super::choices(&i.widget).is_some_and(|c| choice(&c, &q).is_some())))
            .or_else(|| pick(&|i| i.name.to_lowercase().contains(&q)))
            .with_context(|| format!("« {text} » introuvable à l'écran"))
    }

    /// The place `v` designates: ref (x, y inside it), text, or x, y of the
    /// window.
    fn spot(&self, v: &Value) -> Result<Spot> {
        let at = |k: &str| v[k].as_f64();
        let widget = match (v["ref"].as_u64(), v["text"].as_str()) {
            (Some(id), _) => Some(self.resolve(id)?),
            // `type` gives its words in text
            (None, Some(t)) if v["command"] != "type" && at("x").is_none() => Some(self.find_text(v, t)?),
            _ => None,
        };
        if let Some(w) = widget {
            let window = w.root().or_else(|| self.windows().into_iter().find(|x| popups(x).iter().any(|p| *p == w || w.is_ancestor(p)))).context("élément sans fenêtre")?;
            let (px, py) = w.window_position().context("élément masqué")?;
            let (x, y) = (at("x").unwrap_or(w.width() as f64 / 2.), at("y").unwrap_or(w.height() as f64 / 2.));
            return Ok(Spot { window, x: px + x, y: py + y, widget: Some(w) });
        }
        // a panel's own space
        if let (Some(id), Some(x), Some(y)) = (v["panel"].as_str(), at("x"), at("y")) {
            let w = self.dock.panel_widget(id).context("panneau absent")?;
            let (px, py) = w.window_position().context("panneau masqué")?;
            return Ok(Spot { window: self.window.clone(), x: px + x, y: py + y, widget: Some(w) });
        }
        let (x, y) = at("x").zip(at("y")).context("ref, text, ou x et y attendus")?;
        Ok(Spot { window: self.target_window(v)?, widget: None, x, y })
    }

    /// A window under a modal dialog gets nothing.
    fn free(&self, w: &awra::Window) -> Result<()> {
        if let Some(d) = self.windows().iter().rev().find(|d| *d != w && d.is_modal()) {
            if !w.is_modal() {
                bail!("le dialogue « {} » est ouvert : réponds-y d'abord (ui read, sans window)", d.title().unwrap_or_default());
            }
        }
        Ok(())
    }

    /// Brings a widget into the visible part of what scrolls around it.
    fn reveal(&self, w: &Widget) -> bool {
        let mut moved = false;
        let mut up = w.parent();
        while let Some(p) = up {
            if let Some(sw) = p.downcast_ref::<awra::ScrolledWindow>() {
                if let (Some((x, y)), Some((sx, sy))) = (w.window_position(), p.window_position()) {
                    let (dy, h) = (y - sy, p.height() as f64);
                    let (dx, l) = (x - sx, p.width() as f64);
                    let (wh, ww) = (w.height() as f64, w.width() as f64);
                    let before = (sw.vvalue(), sw.hvalue());
                    // taller than the view: its middle is what gets clicked
                    if dy < 0. || dy + wh > h {
                        sw.set_vvalue((before.0 + dy + wh / 2. - h / 2.).max(0.));
                    }
                    if dx < 0. || dx + ww > l {
                        sw.set_hvalue((before.1 + dx + ww / 2. - l / 2.).max(0.));
                    }
                    moved |= (sw.vvalue() - before.0).abs() + (sw.hvalue() - before.1).abs() > 0.5;
                }
            }
            up = p.parent();
        }
        moved
    }

    /// A click elsewhere first closes the open menu, as for anyone; the
    /// agent means its target.
    fn clear_way(&self, spot: &Spot) {
        let menus = popups(&spot.window);
        if menus.is_empty() {
            return;
        }
        let inside = menus.iter().any(|p| {
            p.window_position().is_some_and(|(x, y)| spot.x >= x && spot.y >= y && spot.x < x + p.width() as f64 && spot.y < y + p.height() as f64)
        });
        if !inside {
            unsafe { kit::BK_close_popups(ctx(&spot.window)) };
        }
    }

    pub(crate) fn remote(&self, s: &S, v: &Value) -> Result<Value> {
        let raster = |n: f64| (n * unsafe { kit::awra_scale() } as f64).round() as i32;
        let command = v["command"].as_str().context("command attendue")?;
        if !matches!(command, "windows" | "read" | "screenshot" | "clipboard" | "shortcuts" | "_after" | "_at" | "_reveal") {
            files::agent_gesture(if command == "drop" || command == "files" { None } else { paths_of(v)? });
        }
        match command {
            "windows" => Ok(json!({
                "windows": self.windows().iter().enumerate().map(|(i, w)| json!({
                    "window": i, "title": w.title(), "size": [w.width(), w.height()], "modal": w.is_modal(), "maximized": w.is_maximized(),
                    "menus": popups(w).iter().map(|p| cut(&caption(p), 300)).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "panels_shown": self.dock.panel_ids().into_iter().filter(|p| self.dock.is_shown(&p.0)).map(|p| p.0).collect::<Vec<_>>(),
                "panels_hidden": self.dock.panel_ids().into_iter().filter(|p| !self.dock.is_shown(&p.0)).map(|p| p.0).collect::<Vec<_>>(),
                "file_chooser": files::pending(),
            })),
            "shortcuts" => Ok(SHORTCUTS.iter().map(|(k, d)| json!({"keys": k, "does": d})).collect()),
            "read" => {
                let mut items = self.scan(v)?;
                if let Some(q) = v["query"].as_str() {
                    let q = q.to_lowercase();
                    items.retain(|i| [&i.name, &i.hint, &i.near].iter().any(|t| t.to_lowercase().contains(&q)) || i.value.to_string().to_lowercase().contains(&q));
                }
                let offset = v["offset"].as_u64().unwrap_or(0) as usize;
                let n = if v["all"] == true { usize::MAX } else { PAGE };
                let total = items.len();
                let rows: Vec<Value> = items.iter().skip(offset).take(n).map(row).collect();
                let mut r = json!({"total": total, "items": rows});
                if total > offset.saturating_add(n) {
                    r["next_offset"] = json!(offset + n);
                }
                if let Some(f) = files::pending() {
                    r["file_chooser"] = f;
                }
                Ok(r)
            }
            "_after" => {
                let mut r = json!({"ok": true});
                let all = self.windows();
                let menus: Vec<String> = all.iter().flat_map(popups).map(|p| cut(&caption(&p), 200)).filter(|c| !c.is_empty()).collect();
                if !menus.is_empty() {
                    r["menu_open"] = json!(menus);
                }
                if all.len() > 1 {
                    r["dialogs"] = all.iter().skip(1).map(|w| json!(w.title())).collect();
                }
                if let Some(f) = files::pending() {
                    r["file_chooser"] = f;
                }
                if let Ok(st) = s.try_borrow() {
                    if let Some(w) = st.working() {
                        r["working"] = json!(w);
                    }
                    if !st.create.status.is_empty() {
                        r["status"] = json!(st.create.status);
                    }
                    if let Some(m) = st.messages.back() {
                        r["last_message"] = json!(m);
                    }
                }
                Ok(r)
            }
            "_reveal" => {
                if v["ref"].is_null() && v["text"].is_null() {
                    return Ok(json!({"moved": false}));
                }
                let moved = self.spot(v)?.widget.is_some_and(|w| self.reveal(&w));
                Ok(json!({"moved": moved}))
            }
            "_at" => {
                let p = self.spot(v)?;
                Ok(json!({"x": p.x, "y": p.y}))
            }
            "_down" => {
                let p = self.spot(v)?;
                self.free(&p.window)?;
                if let Some(w) = &p.widget {
                    ensure!(w.is_sensitive(), "cet élément est désactivé");
                }
                self.clear_way(&p);
                if let (Some(t), Some(w)) = (v["text"].as_str(), &p.widget) {
                    if w.is::<awra::SegmentedControl>() {
                        set_value(w, &json!(t))?;
                        return Ok(json!({"x": p.x, "y": p.y}));
                    }
                }
                let mods = mods_of(v)?;
                let button = match v["button"].as_str().unwrap_or("left") {
                    "right" => 3,
                    "middle" => 2,
                    _ => 1,
                };
                let (c, x, y) = (ctx(&p.window), raster(p.x), raster(p.y));
                MEMORY.with(|m| m.borrow_mut().held = Some(Hold { window: p.window.clone(), x: p.x, y: p.y, button, mods }));
                unsafe {
                    kit::BK_motion(c, x, y, mods);
                    match button {
                        3 => kit::BK_context_menu(c, x, y, mods),
                        2 => kit::BK_button(c, x, y, 2, 0, mods),
                        _ => kit::BK_press(c, x, y, mods | 8),
                    }
                };
                Ok(json!({"x": p.x, "y": p.y}))
            }
            // A gesture is played in one go: the real pointer, or Windows
            // saying it left, must not slip in the middle.
            "_click" => {
                let mut at = json!({});
                for _ in 0..v["count"].as_u64().unwrap_or(1).clamp(1, 3) {
                    let mut e = v.clone();
                    e["command"] = json!("_down");
                    at = self.remote(s, &e)?;
                    self.remote(s, &json!({"command": "_up"}))?;
                }
                Ok(at)
            }
            "_drag" => {
                let mut e = v.clone();
                e["command"] = json!("_down");
                let at = self.remote(s, &e)?;
                let point = |p: &Value| (p["x"].as_f64().unwrap_or(0.), p["y"].as_f64().unwrap_or(0.));
                let mut from = point(&at);
                for to in v["way"].as_array().into_iter().flatten().map(point) {
                    for i in 1..=8 {
                        let k = i as f64 / 8.;
                        self.remote(s, &json!({"command": "_move", "x": from.0 + (to.0 - from.0) * k, "y": from.1 + (to.1 - from.1) * k}))?;
                    }
                    from = to;
                }
                self.remote(s, &json!({"command": "_up"}))
            }
            "_move" => {
                let (x, y) = v["x"].as_f64().zip(v["y"].as_f64()).context("x, y")?;
                let Some((w, bits)) = MEMORY.with(|m| {
                    m.borrow_mut().held.as_mut().map(|h| {
                        (h.x, h.y) = (x, y);
                        (h.window.clone(), h.mods | [8, 16, 32][h.button as usize - 1])
                    })
                }) else {
                    bail!("aucun bouton enfoncé")
                };
                unsafe { kit::BK_motion(ctx(&w), raster(x), raster(y), bits) };
                Ok(json!({}))
            }
            "_up" => {
                if let Some(h) = MEMORY.with(|m| m.borrow_mut().held.take()) {
                    let (c, x, y) = (ctx(&h.window), raster(h.x), raster(h.y));
                    if !c.is_null() {
                        unsafe {
                            match h.button {
                                1 => kit::BK_release(c, x, y, h.mods),
                                b => kit::BK_button(c, x, y, b, 1, h.mods),
                            }
                        };
                    }
                }
                Ok(json!({}))
            }
            "hover" => {
                let p = self.spot(v)?;
                unsafe { kit::BK_motion(ctx(&p.window), raster(p.x), raster(p.y), mods_of(v)?) };
                Ok(json!({"tooltip": p.widget.map(|w| tooltip(&w)).filter(|t| !t.is_empty())}))
            }
            "scroll" => {
                let p = self.spot(v)?;
                self.free(&p.window)?;
                let (dx, dy) = (v["dx"].as_f64().unwrap_or(0.), v["dy"].as_f64().unwrap_or(0.));
                ensure!(dx != 0. || dy != 0., "dx ou dy attendu (crans)");
                let mods = mods_of(v)?;
                let c = ctx(&p.window);
                unsafe {
                    kit::BK_motion(c, raster(p.x), raster(p.y), mods);
                    // the kit counts up as positive
                    kit::BK_scroll(c, raster(p.x), raster(p.y), dx as f32, -dy as f32, mods);
                }
                Ok(json!({}))
            }
            "key" => {
                let w = self.target_window(v)?;
                self.free(&w)?;
                let (text, sym, mods) = parse_keys(v["keys"].as_str().context("keys attendu")?)?;
                let (text, sym) = (cstr(&text), cstr(&sym));
                let used = unsafe {
                    let used = kit::BK_key(ctx(&w), text.as_ptr(), sym.as_ptr(), mods);
                    kit::BK_key_release(ctx(&w), sym.as_ptr(), mods);
                    used
                };
                Ok(json!({"handled": used != 0}))
            }
            "type" => {
                let text = v["text"].as_str().context("text attendu")?;
                let window = if v["ref"].is_u64() {
                    let p = self.spot(v)?;
                    let w = p.widget.unwrap();
                    ensure!(w.grab_focus() || focus_inside(&w), "ce champ ne prend pas le clavier");
                    p.window
                } else {
                    self.target_window(v)?
                };
                self.free(&window)?;
                for ch in text.chars() {
                    let (t, sym) = match ch {
                        '\n' => (String::new(), "Return".to_string()),
                        '\t' => (String::new(), "Tab".to_string()),
                        ' ' => (" ".to_string(), "space".to_string()),
                        c => (c.to_string(), c.to_string()),
                    };
                    let (t, sym) = (cstr(&t), cstr(&sym));
                    unsafe {
                        kit::BK_key(ctx(&window), t.as_ptr(), sym.as_ptr(), 0);
                        kit::BK_key_release(ctx(&window), sym.as_ptr(), 0);
                    }
                }
                Ok(json!({"typed": text.chars().count()}))
            }
            "set" => {
                let p = self.spot(&json!({"command": "set", "ref": v["ref"], "text": v["text"], "window": v["window"], "panel": v["panel"]}))?;
                self.free(&p.window)?;
                let w = p.widget.context("ref attendu")?;
                ensure!(w.is_sensitive(), "cet élément est désactivé");
                set_value(&w, &v["value"])?;
                Ok(json!({"value": describe(&w).map(|d| d.1)}))
            }
            "drop" => {
                let list = paths_of(v)?.filter(|f| !f.is_empty()).context("files attendu")?;
                for f in &list {
                    ensure!(f.exists(), "{} n'existe pas", f.display());
                }
                let p = if v["ref"].is_null() && v["x"].is_null() && v["text"].is_null() {
                    let w = &self.window;
                    Spot { window: w.clone(), widget: None, x: w.width() as f64 / 2., y: w.height() as f64 / 2. }
                } else {
                    self.spot(v)?
                };
                self.free(&p.window)?;
                let uris = cstr(&list.iter().map(|f| file_uri(f)).collect::<Vec<_>>().join("\r\n"));
                let (c, x, y) = (ctx(&p.window), raster(p.x), raster(p.y));
                let taken = unsafe {
                    kit::BK_drop(c, 0, x, y, uris.as_ptr());
                    kit::BK_drop(c, 1, x, y, uris.as_ptr());
                    kit::BK_drop(c, 3, x, y, uris.as_ptr())
                };
                ensure!(taken != 0, "rien ici n'accepte de fichiers");
                Ok(json!({"dropped": list.len()}))
            }
            "files" => {
                let list = paths_of(v)?.context("files attendu ([] pour annuler)")?;
                ensure!(files::answer(list), "aucun sélecteur de fichiers en attente");
                Ok(json!({}))
            }
            "clipboard" => {
                let w: Widget = self.window.clone().upcast();
                if let Some(t) = v["text"].as_str() {
                    w.set_clipboard_text(t);
                    return Ok(json!({"copied": t.chars().count()}));
                }
                Ok(json!({"text": w.clipboard_text()}))
            }
            "window" => {
                let w = self.target_window(v)?;
                match v["state"].as_str() {
                    Some("maximize") => w.maximize(),
                    Some("minimize") => w.minimize(),
                    Some("fullscreen") => w.fullscreen(),
                    Some("restore") => {
                        w.unfullscreen();
                        w.unmaximize();
                    }
                    Some("close") => {
                        // answered before the window goes
                        awra::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || w.close());
                        return Ok(json!({"closing": true}));
                    }
                    Some("front") => w.present(),
                    Some(other) => bail!("state « {other} » : maximize, minimize, fullscreen, restore, close ou front"),
                    None => {}
                }
                if let Some((a, b)) = v["width"].as_i64().zip(v["height"].as_i64()) {
                    w.set_default_size(a.clamp(300, 16000) as i32, b.clamp(200, 16000) as i32);
                }
                Ok(json!({"size": [w.width(), w.height()], "maximized": w.is_maximized(), "fullscreen": w.is_fullscreen()}))
            }
            "screenshot" => {
                let file = match v["file"].as_str() {
                    Some(f) => PathBuf::from(f),
                    None => std::env::temp_dir().join("AwraStudio-captures").join(format!("studio-{:x}.png", studio_core::model::new_id())),
                };
                if let Some(d) = file.parent() {
                    std::fs::create_dir_all(d)?;
                }
                let widget = if let Some(id) = v["ref"].as_u64() {
                    Some(self.resolve(id)?)
                } else {
                    match v["panel"].as_str() {
                        Some("popup") => Some(popups(&self.target_window(v)?).pop().context("aucun menu ouvert")?),
                        Some("header") => Some(self.header.header.clone().upcast()),
                        Some(id) => {
                            ensure!(self.dock.is_shown(id), "panneau « {id} » masqué");
                            Some(self.dock.panel_widget(id).context("panneau absent")?)
                        }
                        None => None,
                    }
                };
                let size = match &widget {
                    Some(w) => {
                        let t = awra::widget_snapshot(w).context("capture impossible")?;
                        t.save_to_png(&file).map_err(|e| anyhow::anyhow!("{e}"))?;
                        [w.width(), w.height()]
                    }
                    None => {
                        let w = self.target_window(v)?;
                        picture(&w, &file)?;
                        [w.width(), w.height()]
                    }
                };
                let mut r = json!({"screenshot": file, "size": size});
                let cut = widget.is_none() && self.target_window(v).is_ok_and(|w| {
                    popups(&w).iter().any(|p| p.window_position().is_some_and(|(x, y)| {
                        x < 0. || y < 0. || x + p.width() as f64 > w.width() as f64 || y + p.height() as f64 > w.height() as f64
                    }))
                });
                if cut {
                    r["note"] = json!("un menu dépasse de la fenêtre : screenshot panel=popup le montre entier");
                }
                Ok(r)
            }
            other => bail!("commande « {other} » inconnue : {}", studio_ai::tools::UI_COMMANDS.join(", ")),
        }
    }
}

/// A window as seen: its glass over a plain background, its menus on top.
fn picture(w: &awra::Window, file: &std::path::Path) -> Result<()> {
    ensure!(w.snapshot_png(&file.to_string_lossy()), "capture impossible (fenêtre réduite ?)");
    let pixels = |t: &awra::Texture| {
        let (a, b) = (t.width().max(0) as usize, t.height().max(0) as usize);
        let mut p = vec![0u8; a * b * 4];
        t.download(&mut p, a * 4).then_some((a, b, p))
    };
    let Some((wide, high, mut out)) = awra::Texture::from_filename(file).ok().and_then(|t| pixels(&t)) else { return Ok(()) };
    let back = if awra::StyleManager::default().is_dark() { 32u32 } else { 243 };
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + back * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    let scale = unsafe { kit::awra_scale() } as f64;
    for menu in popups(w) {
        let (Some((x, y)), Some((mw, mh, top))) = (menu.window_position(), awra::widget_snapshot(&menu).and_then(|t| pixels(&t))) else { continue };
        let (x, y) = ((x * scale) as i64, (y * scale) as i64);
        for (row, line) in top.chunks_exact(mw * 4).take(mh).enumerate() {
            for (col, s) in line.chunks_exact(4).enumerate() {
                let (px, py) = (x + col as i64, y + row as i64);
                if px < 0 || py < 0 || px >= wide as i64 || py >= high as i64 {
                    continue;
                }
                let at = (py as usize * wide + px as usize) * 4;
                let a = s[3] as u32;
                for k in 0..3 {
                    out[at + k] = ((s[k] as u32 * a + out[at + k] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
    let t = awra::Texture::from_rgba(wide as i32, high as i32, &out, wide * 4).context("capture impossible")?;
    t.save_to_png(file).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Focuses the field inside a composed one.
fn focus_inside(w: &Widget) -> bool {
    w.children().iter().any(|c| c.grab_focus() || focus_inside(c))
}

/// The choice said by its words: exact, else containing them.
fn choice(names: &[String], q: &str) -> Option<usize> {
    let q = q.trim().to_lowercase();
    names.iter().position(|n| n.to_lowercase() == q).or_else(|| names.iter().position(|n| !q.is_empty() && n.to_lowercase().contains(&q)))
}

fn index(w: &Widget, v: &Value) -> Result<u32> {
    if let Some(i) = v.as_u64() {
        return Ok(i as u32);
    }
    let q = v.as_str().context("value : un des choix, ou son numéro à partir de 0")?;
    let names = super::choices(w).unwrap_or_default();
    choice(&names, q).map(|i| i as u32).or_else(|| q.parse().ok()).with_context(|| format!("choix absent : {}", names.join(" | ")))
}

/// Writes a value as the control's own handlers expect it.
fn set_value(w: &Widget, v: &Value) -> Result<()> {
    let on = || v.as_bool().or_else(|| v.as_str().and_then(|s| match s { "true" | "on" | "oui" => Some(true), "false" | "off" | "non" => Some(false), _ => None })).context("value : true ou false");
    let num = || v.as_f64().or_else(|| v.as_str().and_then(|s| s.replace(',', ".").parse().ok())).context("value : un nombre");
    let text = || v.as_str().map(String::from).or_else(|| (!v.is_null()).then(|| v.to_string())).context("value : un texte");
    if let Some(t) = w.downcast_ref::<awra::ToggleButton>() {
        t.set_active(on()?)
    } else if let Some(t) = w.downcast_ref::<awra::CheckButton>() {
        t.set_active(on()?)
    } else if let Some(t) = w.downcast_ref::<awra::Switch>() {
        t.set_active(on()?)
    } else if let Some(t) = w.downcast_ref::<awra::Slider>() {
        let x = num()?;
        t.set_value(x);
        // kept within its own bounds, which only show once passed
        let got = t.value();
        // some panels only write the song when the hand lets go
        w.emit_raw(&awra::signal_args(awra::sig::RELEASED));
        ensure!((got - x).abs() <= x.abs() * 0.05 + 1., "limité à {got}");
    } else if let Some(t) = w.downcast_ref::<awra::SpinButton>() {
        t.set_value(num()?)
    } else if let Some(t) = w.downcast_ref::<awra::Dropdown>() {
        let i = index(w, v)?;
        t.set_selected(i);
        ensure!(t.selected() == i, "choix absent");
    } else if let Some(t) = w.downcast_ref::<awra::SegmentedControl>() {
        let i = index(w, v)?;
        t.set_selected(i);
        ensure!(t.selected() == i, "onglet absent");
    } else if let Some(t) = w.downcast_ref::<awra::PasswordEntry>() {
        t.set_text(&text()?)
    } else if let Some(t) = w.downcast_ref::<awra::Entry>() {
        t.set_text(&text()?)
    } else if let Some(t) = w.downcast_ref::<awra::TextView>() {
        t.set_text(&text()?)
    } else {
        bail!("cet élément n'a pas de valeur : utilise click ou drag")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys() {
        assert_eq!(parse_keys("ctrl+shift+z").unwrap(), ("".into(), "z".into(), CTRL | SHIFT));
        assert_eq!(parse_keys("space").unwrap(), (" ".into(), "space".into(), 0));
        assert_eq!(parse_keys("ctrl+,").unwrap(), ("".into(), "comma".into(), CTRL));
        assert_eq!(parse_keys("R").unwrap(), ("R".into(), "R".into(), SHIFT));
        assert_eq!(parse_keys("F11").unwrap().1, "F11");
        assert_eq!(parse_keys("+").unwrap().1, "plus");
        assert!(parse_keys("ctrl+machin").is_err());
    }
    #[test]
    fn uris() {
        assert_eq!(file_uri(std::path::Path::new("C:/a b/é.wav")), "file:///C:/a%20b/%C3%A9.wav");
    }
}
