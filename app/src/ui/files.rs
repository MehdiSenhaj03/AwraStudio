//! File choosers. A person gets the system's; an agent, which cannot see
//! that window, answers with paths instead (ui command `files`).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Open,
    OpenMany,
    Folder,
    Save,
}

pub struct Pick {
    pub kind: Kind,
    pub title: &'static str,
    /// (name, extensions); None: every file.
    pub filter: Option<(&'static str, Vec<String>)>,
    /// The name proposed when saving.
    pub name: String,
}

impl Pick {
    pub fn new(kind: Kind, title: &'static str) -> Pick {
        Pick { kind, title, filter: None, name: String::new() }
    }
    pub fn audio(mut self) -> Pick {
        self.filter = Some(("Audio", studio_dsp::io::AUDIO_EXTENSIONS.iter().map(|e| e.to_string()).collect()));
        self
    }
    pub fn only(mut self, name: &'static str, ext: &str) -> Pick {
        self.filter = Some((name, vec![ext.into()]));
        self
    }
    pub fn named(mut self, name: String) -> Pick {
        self.name = name;
        self
    }
}

type Done = Box<dyn FnOnce(Vec<PathBuf>)>;

thread_local! {
    /// Until when what happens comes from an agent's gesture (ms).
    static AGENT: Cell<f64> = const { Cell::new(0.) };
    static SUPPLIED: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<(Value, Done)>> = const { RefCell::new(None) };
}

/// An agent's gesture is about to be played; `files` answers the chooser
/// it may open.
pub fn agent_gesture(files: Option<Vec<PathBuf>>) {
    AGENT.with(|a| a.set(awra::now_ms() + 400.));
    if files.is_some() {
        SUPPLIED.with(|s| *s.borrow_mut() = files);
    }
}

/// The chooser waiting for an agent's answer.
pub fn pending() -> Option<Value> {
    PENDING.with(|p| p.borrow().as_ref().map(|x| x.0.clone()))
}

/// Answers it (no path: cancelled).
pub fn answer(paths: Vec<PathBuf>) -> bool {
    let Some((_, done)) = PENDING.with(|p| p.borrow_mut().take()) else { return false };
    if !paths.is_empty() {
        done(paths);
    }
    true
}

pub fn pick(window: &awra::Window, p: Pick, done: impl FnOnce(Vec<PathBuf>) + 'static) {
    if awra::now_ms() < AGENT.with(|a| a.get()) {
        match SUPPLIED.with(|s| s.borrow_mut().take()) {
            // the click that asked may still be using the studio
            Some(paths) if !paths.is_empty() => {
                awra::glib::timeout_add_local_once(Duration::from_millis(1), move || done(paths));
            }
            Some(_) => {}
            None => {
                let what = json!({"title": p.title, "kind": format!("{:?}", p.kind).to_lowercase(),
                    "extensions": p.filter.map(|f| f.1), "name": p.name, "answer": "ui files {files:[…]}"});
                PENDING.with(|x| *x.borrow_mut() = Some((what, Box::new(done))));
            }
        }
        return;
    }
    let mut b = awra::FileDialog::builder().title(p.title);
    if let Some((name, exts)) = &p.filter {
        let f = awra::FileFilter::new();
        f.set_name(Some(name));
        for e in exts {
            f.add_suffix(e);
        }
        b = b.filter(&f);
    }
    if !p.name.is_empty() {
        b = b.initial_name(&p.name);
    }
    let d = b.build();
    match p.kind {
        Kind::OpenMany => d.open_multiple(Some(window), None, move |r| {
            let paths: Vec<PathBuf> = r.iter().flatten().filter_map(|f| f.path()).collect();
            if !paths.is_empty() {
                done(paths);
            }
        }),
        kind => {
            let one = move |path: Option<PathBuf>| {
                if let Some(path) = path {
                    done(vec![path]);
                }
            };
            match kind {
                Kind::Folder => d.select_folder(Some(window), None, move |r| one(r.ok().and_then(|f| f.path()))),
                Kind::Save => d.save(Some(window), None, move |r| one(r.ok().and_then(|f| f.path()))),
                _ => d.open(Some(window), None, move |r| one(r.ok().and_then(|f| f.path()))),
            }
        }
    }
}
