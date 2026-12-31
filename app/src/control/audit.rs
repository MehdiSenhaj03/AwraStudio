//! `--check-controls`: an agent's day in a studio that has no screen. Every
//! gesture goes the whole way, from the tool to the song and back.

use std::rc::Rc;

use serde_json::{json, Value};

use crate::aihost::ProxyHost;
use crate::ui::{Ui, S};

/// Runs a tool from another thread while the interface lives.
fn tool(ui: &Rc<Ui>, s: &S, name: &'static str, args: Value) -> Result<Value, String> {
    let mut host = ProxyHost::new(s.borrow().req_tx.clone());
    let worker = std::thread::spawn(move || crate::studio::call_tool(&mut host, name, args));
    while !worker.is_finished() {
        awra::pump();
        ui.frame(s);
        ui.window.render_offscreen(true);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    worker.join().unwrap()
}

pub fn run(ui: &Rc<Ui>, s: &S) {
    let go = |args: Value| tool(ui, s, "ui", args.clone()).unwrap_or_else(|e| panic!("ui {args} : {e}"));
    let rows = |v: &Value| v["items"].as_array().unwrap().clone();
    let find = |v: &Value, f: &dyn Fn(&Value) -> bool| rows(v).into_iter().find(|i| f(i));
    let mut report = json!({});

    // every panel shows and reads
    let panels: Vec<String> = ui.dock.panel_ids().into_iter().map(|p| p.0).collect();
    for p in &panels {
        tool(ui, s, "set_layout", json!({"action": "only", "panels": [p]})).unwrap();
        ui.frame(s);
        let r = go(json!({"command": "read", "panel": p, "all": true}));
        assert!(r["total"].as_u64().unwrap() > 0, "{p} reads nothing");
        report["panels"][p] = r["items"].clone();
    }
    tool(ui, s, "set_layout", json!({"action": "set", "layout": "h(0.7,v(0.5,timeline,create),effects)"})).unwrap();

    // the pages of Create, by clicking their names
    for name in ["Instru", "Ma voix", "Exemple", "Structure", "Finir", "Chanter"] {
        go(json!({"command": "click", "text": name, "panel": "create"}));
        report["pages"][name] = go(json!({"command": "read", "panel": "create"}))["total"].clone();
    }
    assert_eq!(s.borrow().create.page, crate::create::Page::Sing);

    // a menu: opened, read, used
    let header = go(json!({"command": "read", "panel": "header"}));
    let file = find(&header, &|i| i["hint"] == "Projet").expect("menu Projet");
    let r = go(json!({"command": "click", "ref": file["ref"]}));
    assert!(r["menu_open"][0].as_str().unwrap().contains("Ouvrir un projet"), "{r}");
    let wav = std::env::temp_dir().join(format!("awra-audit-{}.wav", std::process::id()));
    let tone = studio_dsp::AudioBuffer::from_mono(48000, (0..48000).map(|i| (i as f32 * 0.03).sin() * 0.2).collect());
    studio_dsp::io::write_wav(&wav, &tone, studio_dsp::io::WavFormat::Pcm16).unwrap();
    let before = s.borrow().doc.project.tracks.len();
    // its file chooser is answered with a path
    let r = go(json!({"command": "click", "text": "Importer de l'audio…", "panel": "popup"}));
    assert_eq!(r["file_chooser"]["kind"], "openmany", "{r}");
    go(json!({"command": "files", "files": [wav]}));
    tool(ui, s, "wait", json!({"seconds": 20})).unwrap();
    assert_eq!(s.borrow().doc.project.tracks.len(), before + 1, "imported through the menu");
    go(json!({"command": "key", "keys": "ctrl+z"}));
    assert_eq!(s.borrow().doc.project.tracks.len(), before, "undone with the keyboard");
    // dropped from a file manager
    go(json!({"command": "drop", "files": [wav]}));
    tool(ui, s, "wait", json!({"seconds": 20})).unwrap();
    assert_eq!(s.borrow().doc.project.tracks.len(), before + 1, "dropped on the window");
    go(json!({"command": "key", "keys": "ctrl+z"}));
    let _ = std::fs::remove_file(&wav);

    // a clip dragged along the timeline
    tool(ui, s, "app_action", json!({"action": "zoom_to_fit"})).unwrap();
    let (track, clip, start) = {
        let st = s.borrow();
        let t = st.doc.project.tracks.iter().rposition(|t| !t.clips.is_empty()).unwrap();
        let c = &st.doc.project.tracks[t].clips[0];
        (t, c.id, c.start)
    };
    let zoom = s.borrow().zoom;
    let canvas = find(&go(json!({"command": "read", "panel": "timeline"})), &|i| i["kind"] == "canvas").expect("timeline");
    let (x, y) = crate::ui::timeline::clip_spot(&s.borrow(), track, clip);
    go(json!({"command": "drag", "ref": canvas["ref"], "x": x, "y": y, "to": {"dx": 3. * zoom, "dy": 0}}));
    let moved = s.borrow().doc.project.tracks[track].clip(clip).unwrap().start;
    assert!((moved - start - 3.).abs() < 0.8, "moved from {start} to {moved}");
    tool(ui, s, "app_action", json!({"action": "undo"})).unwrap();
    let nowhere = tool(ui, s, "ui", json!({"command": "drag", "ref": canvas["ref"], "x": x, "y": y}));
    assert!(nowhere.is_err(), "a drag needs a destination");
    // right click: its menu
    let r = go(json!({"command": "click", "ref": canvas["ref"], "x": x, "y": y, "button": "right"}));
    assert!(r["menu_open"].is_array(), "clip menu: {r}");
    go(json!({"command": "key", "keys": "Escape"}));

    // the settings dialog, a field typed on the keyboard, cancelled
    tool(ui, s, "app_action", json!({"action": "open_settings", "tab": 2})).unwrap();
    ui.frame(s);
    let r = go(json!({"command": "read"}));
    let name = s.borrow().settings.user_name.clone();
    let entry = find(&r, &|i| i["kind"] == "text" && i["value"] == name.as_str()).expect("user name field");
    go(json!({"command": "set", "ref": entry["ref"], "value": "Agent"}));
    go(json!({"command": "type", "ref": entry["ref"], "text": " é1"}));
    let r = go(json!({"command": "read"}));
    let typed = find(&r, &|i| i["ref"] == entry["ref"]).unwrap()["value"].as_str().unwrap().to_string();
    assert!(typed.contains("Agent") && typed.contains("é1"), "{typed}");
    let main = tool(ui, s, "ui", json!({"command": "click", "window": 0, "text": "Finir"}));
    report["behind_a_dialog"] = json!(format!("{main:?}"));
    let r = go(json!({"command": "click", "text": "Annuler"}));
    assert!(r.get("dialogs").is_none(), "dialog closed: {r}");
    assert_eq!(s.borrow().settings.user_name, name);

    // seen
    let shot = go(json!({"command": "screenshot", "panel": "timeline"}));
    assert!(std::fs::metadata(shot["screenshot"].as_str().unwrap()).unwrap().len() > 1000);
    let _ = std::fs::remove_file(shot["screenshot"].as_str().unwrap());
    report["ok"] = json!(true);
    let _ = std::fs::create_dir_all("target");
    std::fs::write("target/control-audit.json", serde_json::to_string_pretty(&report).unwrap()).unwrap();
    println!("contrôle complet : {} panneaux, menus, dialogue, clavier, glisser-déposer", panels.len());
}
