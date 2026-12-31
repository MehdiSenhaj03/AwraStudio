//! The Agent panel: open or close the door to AI agents, how to connect
//! one, and what they did, undoable line by line.

use std::cell::RefCell;
use std::rc::Rc;

use awra::prelude::*;
use awra::{ButtonAppearance, Orientation, Typography, Widget};

use super::{button, label, updating, Panel, S};
use crate::control::cli;
use crate::studio::Studio;

pub struct AgentPanel {
    root: awra::Box,
    access: awra::Switch,
    state: awra::Label,
    connect: awra::Box,
    list: awra::Box,
    signature: RefCell<String>,
    s: S,
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

fn muted(text: &str) -> awra::Label {
    let l = label(text, Typography::Muted);
    l.set_wrap(true);
    l
}

/// The ways in: (who, what it does, the text to copy).
pub fn ways(st: &Studio) -> Vec<(&'static str, &'static str, String)> {
    let exe = cli::exe();
    let mut all = vec![
        ("Claude Code", "À coller une fois dans un terminal, puis demande ce que tu veux à Claude", format!("claude mcp add --scope user awra-studio -- \"{exe}\" mcp")),
        ("Codex", "À coller une fois dans un terminal", format!("codex mcp add awra-studio -- \"{exe}\" mcp")),
        (
            "Claude Desktop, Cursor, autres (MCP)",
            "À ajouter dans leur fichier de configuration MCP",
            serde_json::to_string_pretty(&serde_json::json!({"mcpServers": {"awra-studio": {"command": exe, "args": ["mcp"]}}})).unwrap_or_default(),
        ),
        (
            "N'importe quel agent avec un terminal",
            "À coller dans la conversation avec l'agent",
            format!("Pilote mon studio de musique Awra Studio. Lis d'abord son mode d'emploi avec cette commande, puis suis-le : & \"{exe}\" ctl guide"),
        ),
    ];
    if let Some(a) = &st.agent {
        all.push(("Adresse MCP locale (HTTP)", "Pour un client qui se connecte par adresse. Le jeton donne accès à tout le studio : garde-le pour toi", format!("{}\nAuthorization: Bearer {}", a.url(), a.token)));
    }
    all
}

/// One row per way in, with its copy button.
pub fn ways_box(st: &Studio) -> awra::Box {
    let col = awra::Box::new(Orientation::Vertical, 8);
    for (who, what, text) in ways(st) {
        let row = awra::Box::new(Orientation::Horizontal, 8);
        let words = awra::Box::new(Orientation::Vertical, 1);
        words.set_hexpand(true);
        let name = label(who, Typography::Label);
        name.set_wrap(true);
        words.append(&name);
        words.append(&muted(what));
        row.append(&words);
        let copy = button("Copier", None, ButtonAppearance::Secondary);
        copy.set_valign(awra::Align::Center);
        copy.set_tooltip_text(Some(&format!("Copier pour {who}")));
        copy.connect_clicked(move |b| {
            b.set_clipboard_text(&text);
            b.set_label("Copié");
        });
        row.append(&copy);
        col.append(&row);
    }
    col
}

impl AgentPanel {
    pub fn new(s: &S) -> Rc<AgentPanel> {
        let root = awra::Box::new(Orientation::Vertical, 10);
        root.set_margins(12, 14, 12, 14);
        let top = awra::Box::new(Orientation::Horizontal, 8);
        let t = label("Agent IA", Typography::Title3);
        t.set_hexpand(true);
        top.append(&t);
        let access = awra::Switch::new();
        access.set_valign(awra::Align::Center);
        access.set_tooltip_text(Some("Laisser les agents IA piloter le studio"));
        top.append(&access);
        root.append(&top);
        let state = muted("");
        root.append(&state);

        let content = awra::Box::new(Orientation::Vertical, 12);
        let connect = awra::Box::new(Orientation::Vertical, 8);
        content.append(&connect);
        let list = awra::Box::new(Orientation::Vertical, 4);
        content.append(&list);
        root.append(&super::scrolled(&content));

        let c = s.clone();
        access.connect_active_notify(move |w| {
            if !updating() {
                let on = w.is_active();
                let mut st = c.borrow_mut();
                if st.settings.agent_access != on {
                    st.set_agent_access(on);
                }
            }
        });
        Rc::new(AgentPanel { root, access, state, connect, list, signature: RefCell::default(), s: s.clone() })
    }
}

fn ago(t: f64) -> String {
    let d = (now() - t).max(0.);
    match d {
        d if d < 60. => "à l'instant".into(),
        d if d < 3600. => format!("il y a {:.0} min", (d / 60.).floor()),
        _ => format!("il y a {:.0} h", (d / 3600.).floor()),
    }
}

impl Panel for AgentPanel {
    fn widget(&self) -> Widget {
        self.root.clone().upcast::<Widget>()
    }

    fn refresh(&self, s: &Studio) {
        self.access.set_active(s.settings.agent_access);
        let last = s.activity.last();
        self.state.set_text(&match (&s.agent, last) {
            (None, _) if !s.agent_error.is_empty() => s.agent_error.clone(),
            (None, _) => "Accès coupé : aucun agent ne peut se connecter.".into(),
            (_, Some(a)) => format!("{} · {}", a.client, ago(a.time)),
            _ => "Prêt. Connecte l'IA de ton choix : elle peut tout faire dans le studio, en direct, et tout s'annule.".into(),
        });
        let undone: usize = s.activity.iter().map(|a| a.undone.len()).sum();
        let sig = format!("{}:{}:{}:{:?}:{undone}", s.agent.is_some(), s.activity.len(), last.map_or(0, |a| a.times), last.map(|a| a.time.to_bits()));
        if *self.signature.borrow() == sig {
            return;
        }
        *self.signature.borrow_mut() = sig;

        self.connect.remove_all();
        if s.agent.is_some() {
            let ways = ways_box(s);
            ways.set_visible(s.activity.is_empty());
            if !s.activity.is_empty() {
                let more = button("Connecter une IA", Some("list-add-symbolic"), ButtonAppearance::Ghost);
                more.set_halign(awra::Align::Start);
                let w = ways.clone();
                more.connect_clicked(move |_| w.set_visible(!w.is_visible()));
                self.connect.append(&more);
            }
            self.connect.append(&ways);
        }

        self.list.remove_all();
        if !s.activity.is_empty() {
            self.list.append(&label("Ce que les agents ont fait", Typography::Eyebrow));
        }
        for a in s.activity.iter().rev().take(80) {
            let row = awra::Box::new(Orientation::Horizontal, 6);
            let words = awra::Box::new(Orientation::Vertical, 0);
            words.set_hexpand(true);
            let title = if a.actions.is_empty() { a.summary.clone() } else { a.actions.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(", ") };
            let l = label(&if a.times > 1 { format!("{title} × {}", a.times) } else { title }, if a.actions.is_empty() { Typography::Muted } else { Typography::Label });
            l.set_ellipsize(awra::pango::EllipsizeMode::End);
            l.set_tooltip_text(Some(&format!("{} · {} · {}", a.client, a.summary, ago(a.time))));
            words.append(&l);
            if let Some(e) = &a.error {
                words.append(&muted(&format!("Refusé : {e}")));
            }
            row.append(&words);
            let left: Vec<_> = a.actions.iter().map(|x| x.0).filter(|id| !a.undone.contains(id)).collect();
            if !a.actions.is_empty() && left.is_empty() {
                row.append(&muted("annulé"));
            } else if !left.is_empty() {
                let undo = button("", Some("edit-undo-symbolic"), ButtonAppearance::Ghost);
                undo.set_tooltip_text(Some("Annuler cette action"));
                let c = self.s.clone();
                undo.connect_clicked(move |_| {
                    let mut st = c.borrow_mut();
                    let mut ok = true;
                    for id in left.iter().rev() {
                        ok &= st.undo_transaction(*id);
                    }
                    if !ok {
                        st.toasts.push("Impossible : des changements plus récents en dépendent".into());
                    }
                });
                row.append(&undo);
            }
            self.list.append(&row);
        }
    }
}
