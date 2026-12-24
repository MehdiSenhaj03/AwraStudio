//! The AI sound engineer: talk to it, it acts; every action can be undone.

use std::rc::Rc;

use awra::prelude::*;
use awra::{ButtonAppearance, Orientation, Typography, Widget};

use super::{button, label, Panel, S};
use crate::studio::Studio;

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
pub(super) fn version_row(
    s: &S,
    st: &Studio,
    id: &str,
    name: &str,
    index: usize,
    chat: bool,
) -> awra::Box {
    let col = awra::Box::new(Orientation::Vertical, 3);
    let head = awra::Box::new(Orientation::Horizontal, 4);
    let playing = st.create.listening.as_ref().filter(|(k, _)| k == id);
    let title = label(&format!("{} · {}", index + 1, name), Typography::Label);
    title.set_ellipsize(awra::pango::EllipsizeMode::End);
    title.set_hexpand(true);
    title.set_tooltip_text(Some(name));
    head.append(&title);
    if id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        let link = button("Écouter sur Suno", None, ButtonAppearance::Primary);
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
    let row = awra::Box::new(Orientation::Horizontal, 4);
    for (mix, caption) in [(false, "Solo"), (true, "Avec le morceau")] {
        let active = playing.is_some_and(|(_, m)| *m == mix);
        let b = button(
            if active { "Arrêter" } else { caption },
            None,
            if active {
                ButtonAppearance::Primary
            } else {
                ButtonAppearance::Secondary
            },
        );
        b.set_hexpand(true);
        b.set_sensitive(st.create.job.is_none() && st.recording.is_none());
        let (c, key) = (s.clone(), id.to_owned());
        b.connect_clicked(move |_| c.borrow_mut().run_create(|st| st.listen_suno(&key, mix)));
        row.append(&b);
    }
    let import = button("Importer", None, ButtonAppearance::Secondary);
    import.set_tooltip_text(Some(
        "Préparer cet import. Une confirmation sera demandée si Suno exige un crédit.",
    ));
    let (c, key) = (s.clone(), id.to_owned());
    import.connect_clicked(move |_| {
        c.borrow_mut().run_create(|st| {
            st.stop_sample();
            let task = crate::services::SunoTask::Download(key.clone(), false);
            if chat {
                st.chat_suno(Some(task))
            } else {
                st.suno(task)
            }
        })
    });
    row.append(&import);
    col.append(&row);
    col
}

#[derive(serde::Deserialize)]
struct CodexModel {
    slug: String,
    #[serde(default)]
    default_reasoning_level: String,
    #[serde(default)]
    supported_reasoning_levels: Vec<Effort>,
    #[serde(default)]
    visibility: String,
}
#[derive(serde::Deserialize)]
struct Effort {
    effort: String,
}
struct ModelPicker {
    row: awra::Box,
    model: awra::Dropdown,
    effort: awra::Dropdown,
    models: Rc<std::cell::RefCell<Vec<CodexModel>>>,
    loaded: std::cell::RefCell<Option<(u64, u64, (String, String))>>,
}
impl ModelPicker {
    fn new(s: &S) -> Self {
        let row = awra::Box::new(Orientation::Horizontal, 5);
        let model = awra::Dropdown::from_strings(&["Auto · Codex"]);
        let effort = awra::Dropdown::from_strings(&["Auto"]);
        model.set_hexpand(true);
        model.set_tooltip_text(Some("Modèle du prochain message · mémorisé par compte"));
        effort.set_tooltip_text(Some("Effort de raisonnement. Un effort élevé peut prendre plus de temps. L’écoute audio est séparée."));
        row.append(&model);
        row.append(&label("Thinking", Typography::Muted));
        row.append(&effort);
        let models = Rc::new(std::cell::RefCell::new(Vec::<CodexModel>::new()));
        for (is_model, d) in [(true, &model), (false, &effort)] {
            let state = s.clone();
            let list = models.clone();
            d.connect_selected_notify(move |d| {
                if super::updating() {
                    return;
                }
                let Ok(mut st) = state.try_borrow_mut() else {
                    return;
                };
                let p = &mut st.settings.chatgpt;
                let i = p.index();
                let choice = &mut p.items[i].choice;
                let idx = (d.selected() as usize).checked_sub(1);
                let items = list.borrow();
                if is_model {
                    let slug = idx
                        .and_then(|n| items.get(n))
                        .map(|m| m.slug.clone())
                        .unwrap_or_default();
                    if slug == choice.0 {
                        return;
                    }
                    *choice = (slug, String::new());
                } else {
                    choice.1 = items
                        .iter()
                        .find(|m| m.slug == choice.0)
                        .and_then(|m| idx.and_then(|n| m.supported_reasoning_levels.get(n)))
                        .map(|e| e.effort.clone())
                        .unwrap_or_default();
                }
                st.settings.save();
                st.ui_revision += 1;
            });
        }
        Self {
            row,
            model,
            effort,
            models,
            loaded: Default::default(),
        }
    }
    fn sync(&self, s: &Studio) {
        let enabled = s.settings.ai.kind == studio_ai::ProviderKind::CodexCli
            && s.settings.ai.command.trim().is_empty();
        self.row.set_visible(enabled);
        if !enabled {
            return;
        }
        let p = &s.settings.chatgpt;
        let choice = &p.items[p.index()].choice;
        let key = (p.active, s.profile_revision, choice.clone());
        if self.loaded.borrow().as_ref() == Some(&key) {
            return;
        }
        self.loaded.replace(Some(key));
        let home = p
            .home()
            .or_else(|| std::env::var_os("CODEX_HOME").map(Into::into))
            .or_else(|| dirs::home_dir().map(|d| d.join(".codex")));
        let mut models: Vec<CodexModel> = home
            .and_then(|d| std::fs::read(d.join("models_cache.json")).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|mut v| serde_json::from_value(v["models"].take()).ok())
            .unwrap_or_default();
        models.retain(|m| m.visibility == "list" && m.slug.starts_with("gpt-"));
        if models.is_empty() {
            models.push(CodexModel {
                slug: "gpt-6.3-astra".into(),
                visibility: "list".into(),
                default_reasoning_level: String::new(),
                supported_reasoning_levels: ["low", "medium", "high", "xhigh"]
                    .into_iter()
                    .map(|e| Effort { effort: e.into() })
                    .collect(),
            });
        }
        if !choice.0.is_empty() && !models.iter().any(|m| m.slug == choice.0) {
            models.push(CodexModel {
                slug: choice.0.clone(),
                visibility: String::new(),
                default_reasoning_level: String::new(),
                supported_reasoning_levels: vec![],
            });
        }
        let mut names = vec!["Auto · Codex"];
        names.extend(models.iter().map(|m| m.slug.as_str()));
        let index = models.iter().position(|m| m.slug == choice.0);
        let current = index.map(|i| &models[i]);
        let default = current
            .map(|m| m.default_reasoning_level.as_str())
            .unwrap_or("");
        let auto = if default.is_empty() {
            "Auto".to_string()
        } else {
            format!("Auto ({default})")
        };
        let mut levels = vec![auto.as_str()];
        if let Some(m) = current {
            levels.extend(
                m.supported_reasoning_levels
                    .iter()
                    .map(|e| e.effort.as_str()),
            );
        }
        if !choice.1.is_empty() && !levels.contains(&choice.1.as_str()) {
            levels.push(&choice.1);
        }
        super::while_updating(|| {
            self.model.set_strings(&names);
            self.model.set_selected(index.map_or(0, |i| i as u32 + 1));
            self.effort.set_strings(&levels);
            self.effort
                .set_selected(levels.iter().position(|e| *e == choice.1).unwrap_or(0) as u32);
            self.effort.set_sensitive(levels.len() > 1);
        });
        self.models.replace(models);
    }
}
pub struct AssistantPanel {
    picker: ModelPicker,
    root: awra::Box,
    provider: awra::Label,
    entry: awra::Entry,
    threads: awra::Dropdown,
    tabs: awra::Box,
    route: awra::Dropdown,
    library: awra::Button,
    scope: awra::Label,
    range: awra::Dropdown,
    modes: awra::SegmentedControl,
    actions: awra::Box,
    state: std::cell::RefCell<String>,
    revision: std::cell::Cell<u64>,
    profiles: awra::Dropdown,
    profile_state: std::cell::RefCell<Option<crate::profiles::Profiles>>,
    identity: awra::Label,
    lookup: std::cell::RefCell<Option<std::sync::mpsc::Receiver<Option<String>>>>,
    checked: std::cell::Cell<Option<u64>>,
    list: awra::Box,
    scroller: awra::ScrolledWindow,
    busy_row: awra::Revealer,
    busy: awra::TypingIndicator,
    /// Entries shown, and undone actions counted, at the last refresh.
    shown: std::cell::Cell<usize>,
    undone: std::cell::Cell<usize>,
    report: awra::Label,
    send: awra::Button,
    retry: awra::Button,
    since: std::cell::Cell<Option<std::time::Instant>>,
    chips: Vec<awra::Button>,
    listen: awra::Button,
    mix: awra::Button,
    compare: awra::Button,
    s: S,
}

const SUGGESTIONS: [(&str, &str); 9] = [
    ("Créer une instru", "Crée une instru"),
    ("Me recaler", "Recale ma voix"),
    ("Doubler", "Double ma voix"),
    ("Voix propre", "Rends ma voix plus propre"),
    ("Autotune", "Mets-moi un autotune bien calibré"),
    (
        "Voix → trompette",
        "Rejoue les notes de ma voix à la trompette",
    ),
    (
        "Mixer les voix",
        "Mixe nos voix pour qu'elles se complètent bien",
    ),
    ("Variantes A/B", "Propose plusieurs variantes de mix"),
    ("Finaliser", "Finalise le son"),
];

impl AssistantPanel {
    pub fn new(s: &S, window: &awra::Window) -> Rc<AssistantPanel> {
        let root = awra::Box::new(Orientation::Vertical, 5);
        root.set_margins(6, 12, 10, 12);
        let top = awra::Box::new(Orientation::Horizontal, 6);
        let icon = awra::Image::from_icon_name("awra-studio-ai-symbolic");
        let provider = label("", Typography::Label);
        provider.set_hexpand(true);
        provider.set_ellipsize(awra::pango::EllipsizeMode::End);
        let settings = button(
            "",
            Some("preferences-system-symbolic"),
            ButtonAppearance::Ghost,
        );
        settings.set_tooltip_text(Some("Choisir le modèle : ChatGPT, Claude, local…"));
        top.append(&icon);
        top.append(&provider);
        let profiles = awra::Dropdown::from_strings(&["Principal"]);
        profiles.set_tooltip_text(Some(
            "Le prochain message partagera le contexte récent du fil et du morceau avec ce compte.",
        ));
        let (state, parent) = (s.clone(), window.clone());
        profiles.connect_selected_notify(move |d| {
            if super::updating() {
                return;
            }
            let mut st = state.borrow_mut();
            let mut p = st.settings.chatgpt.clone();
            let Some(selected) = p.items.get(d.selected() as usize) else {
                super::while_updating(|| d.set_selected(p.index() as u32));
                drop(st);
                super::settings_dialog::open_tab(&state, &parent, 1);
                return;
            };
            p.active = selected.id;
            let msg = format!(
                "Prochain message avec {} · même conversation",
                p.items[p.index()].name
            );
            st.select_profile(studio_ai::ProviderKind::CodexCli, p);
            st.toasts.push(msg);
            st.settings.save();
        });
        top.append(&profiles);
        top.append(&settings);
        root.append(&top);
        let identity = label("", Typography::Muted);
        identity.set_ellipsize(awra::pango::EllipsizeMode::Middle);
        identity.set_selectable(true);
        root.append(&identity);
        let picker = ModelPicker::new(s);
        let options = awra::Box::new(Orientation::Vertical, 6);
        options.append(&label("RÉGLAGES DU CHAT", Typography::Eyebrow));
        options.append(&picker.row);
        let entry = awra::Entry::new();
        let c = s.clone();
        entry.connect_changed(move |e| {
            if !super::updating() {
                if let Ok(mut st) = c.try_borrow_mut() {
                    st.dialogue.current_mut().draft = e.text().to_string();
                }
            }
        });
        let tabs = awra::Box::new(Orientation::Horizontal, 4);
        let threads = awra::Dropdown::from_strings(&["Conversation 1"]);
        threads.set_hexpand(true);
        let (c, e) = (s.clone(), entry.clone());
        threads.connect_selected_notify(move |d| {
            if super::updating() {
                return;
            }
            let mut st = c.borrow_mut();
            let i = d.selected() as usize;
            if i < st.dialogue.threads.len() && i != st.dialogue.active {
                st.switch_thread(i, e.text().to_string(), false)
            }
        });
        tabs.append(&threads);
        for (caption, tip, close) in [
            ("", "Nouvelle conversation", false),
            ("×", "Fermer et effacer cette conversation", true),
        ] {
            let b = button(
                caption,
                if close {
                    None
                } else {
                    Some("list-add-symbolic")
                },
                ButtonAppearance::Secondary,
            );
            b.set_tooltip_text(Some(tip));
            let (c, e) = (s.clone(), entry.clone());
            let confirm = Rc::new(std::cell::Cell::new(None));
            b.connect_clicked(move |b| {
                let mut st = c.borrow_mut();
                if close && confirm.take() != Some(st.dialogue.revision) {
                    confirm.set(Some(st.dialogue.revision));
                    b.set_label("Effacer ?");
                    let reset = b.clone();
                    let confirm = confirm.clone();
                    awra::glib::timeout_add_local_once(
                        std::time::Duration::from_secs(3),
                        move || {
                            confirm.set(None);
                            reset.set_label("×");
                        },
                    );
                    return;
                }
                if close {
                    b.set_label("×");
                }
                let i = if close {
                    st.dialogue.active.saturating_sub(1)
                } else {
                    st.dialogue.threads.len()
                };
                st.switch_thread(i, e.text().to_string(), close)
            });
            tabs.append(&b);
        }
        root.append(&awra::Separator::new(Orientation::Horizontal));
        root.append(&tabs);
        let context = awra::Box::new(Orientation::Horizontal, 5);
        context.append(&awra::Image::from_icon_name("awra-studio-wave-symbolic"));
        context.append(&label("CONTEXTE", Typography::Eyebrow));
        let row = awra::Box::new(Orientation::Horizontal, 4);
        let route = awra::Dropdown::from_strings(&["Suno · Auto", "Sans Suno", "Avec Suno"]);
        let c = s.clone();
        route.connect_selected_notify(move |d| {
            if !super::updating() {
                let mut st = c.borrow_mut();
                st.dialogue.route = d.selected();
                st.ui_revision += 1;
            }
        });
        route.set_tooltip_text(Some(
            "Auto laisse l’assistant choisir. Toute dépense Suno reste à confirmer.",
        ));
        let library = button(
            "",
            Some("folder-open-symbolic"),
            ButtonAppearance::Secondary,
        );
        library.set_tooltip_text(Some("Retrouver et écouter mes versions Suno"));
        let c = s.clone();
        library.connect_clicked(move |_| {
            let mut st = c.borrow_mut();
            if st.ai_busy.is_some() || st.create.job.is_some() {
                return;
            }
            let range = st.live_scope().range;
            st.run_create(|st| {
                st.chat_suno(Some(crate::services::SunoTask::Library(None)))?;
                let t = st.dialogue.current_mut();
                t.range = range;
                t.prompt = None;
                t.results.clear();
                t.cursor = None;
                Ok(())
            });
        });
        let range = awra::Dropdown::from_strings(&["Suivre la zone", "Tout le morceau"]);
        range.set_hexpand(true);
        range.set_tooltip_text(Some("Portée des demandes du chat. La boucle de lecture ne change pas. Sans zone, le chat travaille sur le morceau entier."));
        let c = s.clone();
        range.connect_selected_notify(move |d| {
            if !super::updating() {
                let mut st = c.borrow_mut();
                st.dialogue.whole = d.selected() == 1;
                st.ui_revision += 1;
            }
        });
        row.append(&range);
        row.append(&route);
        row.append(&library);
        let layout = button(
            "Déplacer le chat",
            Some("awra-studio-layout-symbolic"),
            ButtonAppearance::Secondary,
        );
        layout.set_tooltip_text(Some("Alterner entre chat à droite et chat en bas"));
        let c = s.clone();
        layout.connect_clicked(move |_| {
            let mut st = c.borrow_mut();
            let right = st.settings.layout.starts_with("h(");
            st.layout_requests
                .push(studio_ai::host::LayoutCommand::Preset {
                    name: if right { "compact" } else { "create" }.into(),
                });
        });
        let optrow = awra::Box::new(Orientation::Horizontal, 4);
        optrow.append(&layout);
        options.append(&optrow);
        root.append(&row);
        let scope = label("", Typography::Muted);
        scope.set_ellipsize(awra::pango::EllipsizeMode::End);
        scope.set_hexpand(true);
        context.append(&scope);
        root.append(&context);
        root.append(&awra::Separator::new(Orientation::Horizontal));

        let list = awra::Box::new(Orientation::Vertical, 10);
        list.set_margin_end(6);
        let content = awra::Box::new(Orientation::Vertical, 6);
        let scroller = super::scrolled(&content);
        root.append(&scroller);

        let busy = awra::TypingIndicator::new();
        busy.set_halign(awra::Align::Start);
        let busy_row = awra::Revealer::new();
        busy_row.set_transition_type(awra::RevealerTransitionType::SlideUp);
        busy_row.set_transition_duration(awra::motion_duration(
            &awra::StyleManager::default(),
            awra::MotionPreset::Fast,
        ));
        busy_row.set_child(Some(&busy));
        root.append(&busy_row);
        let feedback = awra::Box::new(Orientation::Horizontal, 6);
        let report = label("", Typography::Label);
        report.set_wrap(true);
        report.set_hexpand(true);
        feedback.append(&report);
        let retry = button("Réessayer", None, ButtonAppearance::Secondary);
        let state = s.clone();
        retry.connect_clicked(move |_| {
            let mut st = state.borrow_mut();
            if let Some(request) = st.ai_retry.clone() {
                st.ask_ai(&request);
            }
        });
        feedback.append(&retry);
        root.append(&feedback);
        let actions = awra::Box::new(Orientation::Vertical, 4);
        content.append(&list);
        content.append(&actions);

        let modes = awra::SegmentedControl::new();
        for name in ["Chat", "Idées", "Audio", "Options"] {
            modes.append(name);
        }
        modes.set_halign(awra::Align::Center);
        modes.set_selected(0);
        root.append(&awra::Separator::new(Orientation::Horizontal));
        root.append(&modes);
        let chips = awra::FlowBox::new();
        chips.set_selection_mode(awra::SelectionMode::None);
        chips.set_min_children_per_line(2);
        chips.set_max_children_per_line(3);
        chips.set_homogeneous(true);
        chips.set_row_spacing(0);
        chips.set_column_spacing(6);
        let mut suggestions = Vec::new();
        for (short, sgt) in SUGGESTIONS {
            // two per line even in a narrow panel: the label shortens
            let b = awra::Button::new();
            let l = awra::Label::new(Some(short));
            l.set_ellipsize(awra::pango::EllipsizeMode::End);
            b.set_child(Some(&l));
            b.set_appearance(ButtonAppearance::Secondary);
            b.set_tooltip_text(Some(sgt));
            let field = entry.clone();
            let chat = modes.clone();
            b.connect_clicked(move |_| {
                let draft = field.text();
                field.set_text(&if draft.trim().is_empty() {
                    sgt.into()
                } else {
                    format!("{draft} {sgt}")
                });
                chat.set_selected(0);
                field.grab_focus();
            });
            chips.append(&b);
            suggestions.push(b);
        }
        let ideas = awra::Box::new(Orientation::Vertical, 4);
        ideas.append(&label(
            "Choisis un exemple, puis adapte le message.",
            Typography::Muted,
        ));
        ideas.append(&chips);
        ideas.set_visible(false);
        root.append(&ideas);

        let input = awra::Box::new(Orientation::Horizontal, 6);

        let listen = button("Voix", None, ButtonAppearance::Secondary);
        let compare = button("Voix + exemple", None, ButtonAppearance::Secondary);
        let audio = awra::Box::new(Orientation::Horizontal, 6);
        let mix = button(
            "Mix",
            Some("awra-studio-mixer-symbolic"),
            ButtonAppearance::Secondary,
        );
        mix.set_tooltip_text(Some("Envoyer à OpenAI jusqu’à 25 s du mix ou de l’essai actif avec ta consigne. Clé API séparée. Les solos restent actifs."));
        let (state, field) = (s.clone(), entry.clone());
        mix.connect_clicked(move |_| {
            if let Ok(mut st) = state.try_borrow_mut() {
                st.run_create(|s| {
                    s.ask_mix_audio(field.text().to_string())?;
                    s.dialogue.current_mut().draft.clear();
                    field.set_text("");
                    Ok(())
                });
            }
        });
        let audio_tools = awra::Box::new(Orientation::Vertical, 4);
        audio_tools.append(&label(
            "Envoyer à GPT · 25 s max · clé API",
            Typography::Label,
        ));
        let hint=label("Écris ta consigne, puis choisis l’extrait à envoyer. Le mix inclut les effets et respecte les solos.", Typography::Muted);
        hint.set_wrap(true);
        audio_tools.append(&hint);
        audio.append(&mix);
        for (b, example) in [(&listen, false), (&compare, true)] {
            b.set_tooltip_text(Some(if example {
                "Envoyer la consigne et jusqu’à 25 s de chaque extrait (voix et exemple) à OpenAI."
            } else {
                "Envoyer la consigne et jusqu’à 25 s de la voix sélectionnée à OpenAI."
            }));
            let (c, e) = (s.clone(), entry.clone());
            b.connect_clicked(move |_| {
                let mut st = c.borrow_mut();
                st.create.action = e.text().to_string();
                st.change_page(if example {
                    crate::create::Page::Example
                } else {
                    crate::create::Page::Voice
                });

                st.run_create(|st| {
                    st.ask_audio(example)?;
                    st.dialogue.current_mut().draft.clear();
                    e.set_text("");
                    Ok(())
                });
            });
            audio.append(b);
        }
        audio_tools.append(&audio);
        audio_tools.set_visible(false);
        root.append(&audio_tools);
        options.set_visible(false);
        root.append(&options);
        entry.set_placeholder_text(Some("Demande ce que tu veux à ton ingénieur…"));
        entry.set_hexpand(true);
        let send = button("", Some("mail-send-symbolic"), ButtonAppearance::Primary);
        send.set_tooltip_text(Some("Envoyer"));
        input.append(&entry);
        input.append(&send);
        root.append(&input);
        let submit = send.clone();
        let field = entry.clone();
        modes.connect_changed(move |_, i| {
            ideas.set_visible(i == 1);
            audio_tools.set_visible(i == 2);
            options.set_visible(i == 3);
            submit.set_visible(i != 2);
            field.set_placeholder_text(Some(if i == 2 {
                "Consigne pour l’écoute (facultative)"
            } else {
                "Demande à ton ingénieur…"
            }));
        });

        let panel = Rc::new(AssistantPanel {
            entry: entry.clone(),
            threads,
            modes,
            tabs,
            library,
            route,
            range,
            scope,
            actions,
            state: Default::default(),
            revision: std::cell::Cell::new(u64::MAX),
            listen,
            mix,
            compare,
            chips: suggestions,
            root,
            provider,
            profiles,
            picker,
            profile_state: Default::default(),
            identity,
            lookup: Default::default(),
            checked: Default::default(),
            list,
            scroller,
            busy_row,
            busy,
            shown: std::cell::Cell::new(0),
            undone: std::cell::Cell::new(0),
            send: send.clone(),
            report,
            retry,
            since: std::cell::Cell::new(None),
            s: s.clone(),
        });
        let go = {
            let c = s.clone();
            let e = entry.clone();
            move || {
                let t = e.text();
                if t.trim().is_empty()
                    || c.borrow().ai_busy.is_some()
                    || c.borrow().create.job.is_some()
                {
                    return;
                }
                e.set_text("");
                c.borrow_mut().ask_ai(&t);
            }
        };
        let g2 = go.clone();
        let mode = panel.modes.clone();
        entry.connect_activate(move |_| {
            if mode.selected() != 2 {
                g2()
            }
        });
        send.connect_clicked(move |_| go());
        let c = s.clone();
        let w = window.clone();
        settings.connect_clicked(move |_| super::settings_dialog::open_tab(&c, &w, 1));
        panel
    }

    /// Shows entries from `from` on (animated when `animate`).
    fn rebuild(&self, s: &Studio, from: usize, animate: bool) {
        if from == 0 {
            super::clear(&self.list);
        }
        for (i, e) in s.ai_entries.iter().enumerate().skip(from) {
            let card = awra::Card::new();
            if e.user {
                card.set_appearance(awra::CardAppearance::Tinted);
                card.set_halign(awra::Align::End);
                card.set_margin_start(40);
            } else {
                card.set_margin_end(20);
            }
            let col = awra::Box::new(Orientation::Vertical, 6);
            let who = awra::Box::new(Orientation::Horizontal, 5);
            if !e.user {
                who.append(&awra::Image::from_icon_name("awra-studio-ai-symbolic"));
            }
            who.append(&label(
                if e.user {
                    "VOUS"
                } else if !e.actions.is_empty()
                    || e.note.as_deref().is_some_and(|n| n.contains("· Studio"))
                {
                    "STUDIO"
                } else {
                    "ASSISTANT"
                },
                Typography::Eyebrow,
            ));
            col.append(&who);
            let text = label(&e.text, Typography::Body);
            text.set_wrap(true);
            text.set_selectable(true);
            col.append(&text);
            if let Some(n) = &e.note {
                let l = label(n, Typography::Muted);
                l.set_wrap(true);
                col.append(&l);
            }
            for (id, lbl) in &e.actions {
                let row = awra::Box::new(Orientation::Horizontal, 6);
                let done = e.undone.contains(id);
                let l = label(
                    &format!("{} {}", if done { "↶" } else { "✓" }, lbl),
                    Typography::Label,
                );
                l.set_hexpand(true);
                l.set_wrap(true);
                row.append(&l);
                let b = button(
                    if done { "Annulé" } else { "Annuler" },
                    None,
                    ButtonAppearance::Secondary,
                );
                b.set_sensitive(!done);
                let (c, id) = (self.s.clone(), *id);
                b.connect_clicked(move |_| {
                    let ok = c.borrow_mut().undo_transaction(id);
                    if !ok {
                        c.borrow_mut()
                            .toasts
                            .push("Impossible d'annuler : la piste a changé depuis".into());
                    }
                    c.borrow_mut().ui_revision += 1;
                });
                row.append(&b);
                col.append(&row);
            }
            if !e.user && e.actions.len() > 1 && e.undone.len() < e.actions.len() {
                let all = button(
                    "Tout annuler",
                    Some("edit-undo-symbolic"),
                    ButtonAppearance::Secondary,
                );
                all.set_halign(awra::Align::Start);
                let (c, ids, idx) = (
                    self.s.clone(),
                    e.actions.iter().map(|a| a.0).collect::<Vec<_>>(),
                    i,
                );
                all.connect_clicked(move |_| {
                    let mut st = c.borrow_mut();
                    for id in ids.iter().rev() {
                        st.undo_transaction(*id);
                    }
                    let _ = idx;
                    st.ui_revision += 1;
                });
                col.append(&all);
            }
            card.set_child(Some(&col));
            if animate {
                let r = super::appear(&card, awra::RevealerTransitionType::SlideDown);
                r.set_halign(if e.user {
                    awra::Align::End
                } else {
                    awra::Align::Fill
                });
                self.list.append(&r);
            } else {
                self.list.append(&card);
            }
        }
        // the newest message in view
        let sc = self.scroller.clone();
        awra::glib::timeout_add_local_once(std::time::Duration::from_millis(40), move || {
            super::scroll_to_end(&sc)
        });
    }
}

impl Panel for AssistantPanel {
    fn widget(&self) -> Widget {
        self.root.clone().upcast::<Widget>()
    }

    fn refresh(&self, s: &Studio) {
        let ready = s.ai_busy.is_none() && s.create.job.is_none();
        self.tabs.set_sensitive(ready);
        self.route.set_sensitive(ready);
        self.library.set_sensitive(ready && s.dialogue.route != 1);
        self.range.set_sensitive(ready);
        let chat = &s.dialogue;
        if self.revision.replace(chat.revision) != chat.revision {
            self.shown.set(0);
            self.entry.set_text(&chat.current().draft);
        }
        let sc = s.chat_scope();
        let tracks = sc
            .ids
            .iter()
            .filter_map(|id| s.doc.project.track(*id))
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let span = sc
            .range
            .map(|(a, z)| {
                format!(
                    "{:.2} mesures · {:.1}–{:.1} s",
                    (z - a) * s.doc.project.bpm / 240.,
                    a,
                    z
                )
            })
            .unwrap_or_else(|| "Morceau entier".into());
        let info = format!(
            "{}  ·  {}",
            span,
            if tracks.is_empty() { "Projet" } else { &tracks }
        );
        self.scope.set_text(&info);
        self.scope.set_tooltip_text(Some(&format!(
            "{info} · Ctrl + clic pour grouper les pistes"
        )));
        self.range.set_selected(u32::from(chat.whole));
        let titles = chat
            .threads
            .iter()
            .enumerate()
            .map(|(i, t)| {
                format!(
                    "{} · {}",
                    i + 1,
                    if t.title.is_empty() {
                        "Conversation"
                    } else {
                        &t.title
                    }
                )
            })
            .collect::<Vec<_>>();
        let t = chat.current();
        let key = format!(
            "{titles:?} {} {} {} {ready} {:?} {:?} {} {:?} {:?} {:?}",
            chat.revision,
            chat.active,
            chat.route,
            t.prompt.as_deref().map(|_| t.attachment.is_some()),
            t.range,
            t.library,
            t.credit,
            t.results,
            (
                &s.create.listening,
                s.create.isolated,
                s.create.preview.as_ref().map(|p| p.tx.id)
            )
        );
        if *self.state.borrow() != key {
            self.state.replace(key);
            super::while_updating(|| {
                self.threads
                    .set_strings(&titles.iter().map(String::as_str).collect::<Vec<_>>());
                self.threads.set_selected(chat.active as u32);
                self.route.set_selected(chat.route);
            });
            super::clear(&self.actions);
            if ready {
                let row = awra::FlowBox::new();
                row.set_selection_mode(awra::SelectionMode::None);
                row.set_min_children_per_line(1);
                row.set_max_children_per_line(4);
                row.set_column_spacing(4);
                row.set_row_spacing(4);
                let add = |name: &str, primary: bool, action: Box<dyn Fn(&mut Studio)>| {
                    let b = button(
                        name,
                        None,
                        if primary {
                            ButtonAppearance::Primary
                        } else {
                            ButtonAppearance::Secondary
                        },
                    );
                    let c = self.s.clone();
                    b.connect_clicked(move |_| action(&mut c.borrow_mut()));
                    row.append(&b);
                };
                use crate::services::SunoTask;
                if chat.route != 1 && (t.library || t.prompt.is_some()) {
                    if let Some(prompt) = &t.prompt {
                        let info = t
                            .attachment
                            .as_ref()
                            .map(|g| format!("Suno · MIDI de {} · sans audio vocal", g.label()))
                            .unwrap_or_else(|| "Suno · description seule".into());
                        let summary = label(&info, Typography::Muted);
                        summary.set_wrap(true);
                        self.actions.append(&summary);
                        let brief = awra::TextView::new();
                        brief.set_wrap_mode(awra::WrapMode::Word);
                        brief.set_size_request(-1, 94);
                        brief.set_text(prompt);
                        brief.set_tooltip_text(Some("Description envoyée à Suno · modifiable"));
                        let c = self.s.clone();
                        brief.connect_changed(move |e| {
                            if !super::updating() {
                                c.borrow_mut().dialogue.current_mut().prompt =
                                    Some(e.text().to_string());
                            }
                        });
                        self.actions.append(&brief);
                        add(
                            "Générer · crédits Suno",
                            true,
                            Box::new(|st| st.run_create(|st| st.chat_suno(None))),
                        );
                    }
                    if let Some(id) = t.credit.clone().filter(|_| t.library) {
                        let name = t
                            .results
                            .iter()
                            .find(|(k, _)| k == &id)
                            .map_or("ce titre", |(_, n)| n.as_str());
                        let info = label(&format!("Télécharger « {name} » ?"), Typography::Label);
                        info.set_wrap(true);
                        self.actions.append(&info);
                        add(
                            "Retour",
                            false,
                            Box::new(|st| {
                                st.dialogue.current_mut().credit = None;
                                st.create.credit = None;
                                st.ui_revision += 1;
                            }),
                        );
                        add(
                            "Télécharger · 1 crédit",
                            true,
                            Box::new(move |st| {
                                st.run_create(|st| {
                                    st.chat_suno(Some(SunoTask::Download(id.clone(), true)))
                                })
                            }),
                        );
                    } else if !t.results.is_empty() && t.library {
                        let hint=label("Compare sur Suno sans crédit. Solo et Avec le morceau nécessitent un fichier accessible.",Typography::Muted);
                        hint.set_wrap(true);
                        self.actions.append(&hint);
                        let versions = awra::Box::new(Orientation::Vertical, 8);
                        for (i, (id, name)) in t.results.iter().enumerate() {
                            versions.append(&version_row(&self.s, s, id, name, i, true));
                        }
                        if t.results.len() > 2 {
                            let sc = super::scrolled(&versions);
                            sc.set_vexpand(false);
                            sc.set_size_request(-1, 165);
                            self.actions.append(&sc);
                        } else {
                            self.actions.append(&versions);
                        }
                        if let Some(cursor) = t.cursor.clone() {
                            add(
                                "Suite",
                                false,
                                Box::new(move |st| {
                                    st.run_create(|st| {
                                        st.chat_suno(Some(SunoTask::Library(Some(cursor.clone()))))
                                    })
                                }),
                            );
                        }
                    } else if t.prompt.is_none() {
                        add(
                            "Vérifier · bibliothèque Suno",
                            true,
                            Box::new(|st| {
                                st.run_create(|st| st.chat_suno(Some(SunoTask::Library(None))))
                            }),
                        );
                    }
                    add(
                        "Fermer",
                        false,
                        Box::new(|st| {
                            st.stop_sample();
                            let t = st.dialogue.current_mut();
                            t.prompt = None;
                            t.library = false;
                            st.ui_revision += 1;
                        }),
                    );
                } else if let Some(p) = &s.create.preview {
                    if p.project
                        .tracks
                        .iter()
                        .any(|t| s.doc.project.track(t.id).is_none())
                    {
                        let solo = s.create.isolated == Some(p.tx.id);
                        let listen = button(
                            if solo {
                                "Réécouter avec le morceau"
                            } else {
                                "Solo · nouvelles pistes"
                            },
                            None,
                            ButtonAppearance::Secondary,
                        );
                        let c = self.s.clone();
                        listen.connect_clicked(move |_| {
                            if solo {
                                c.borrow_mut().audition(true)
                            } else {
                                c.borrow_mut().run_create(|s| s.solo_trial())
                            }
                        });
                        self.actions.append(&listen);
                    }
                    add("Original", !p.active, Box::new(|st| st.audition(false)));
                    add("Essai", p.active, Box::new(|st| st.audition(true)));
                    add(
                        "Appliquer",
                        true,
                        Box::new(|st| {
                            st.run_create(|st| {
                                st.keep()?;
                                st.ai_report = "Essai appliqué au morceau".into();
                                Ok(())
                            })
                        }),
                    );
                    add(
                        "Retirer",
                        false,
                        Box::new(|st| {
                            st.discard_preview();
                            st.ai_report = "Essai retiré".into();
                        }),
                    );
                }
                self.actions.append(&row);
                if t.library || t.prompt.is_some() || s.create.preview.is_some() {
                    let sc = self.scroller.clone();
                    awra::glib::timeout_add_local_once(
                        std::time::Duration::from_millis(45),
                        move || super::scroll_to_end(&sc),
                    );
                }
            }
        }
        self.profiles
            .set_visible(s.settings.ai.kind == studio_ai::ProviderKind::CodexCli);
        let p = &s.settings.chatgpt;
        let codex = s.settings.ai.kind == studio_ai::ProviderKind::CodexCli;
        self.identity.set_visible(codex);
        self.picker.sync(s);
        if codex
            && (self.checked.get() != Some(s.profile_revision)
                || self.profile_state.borrow().as_ref() != Some(p))
        {
            self.checked.set(Some(s.profile_revision));
            self.identity.set_text("Vérification du compte…");
            let (tx, rx) = std::sync::mpsc::channel();
            self.lookup.replace(Some(rx));
            let home = p.home();
            let custom = s.settings.ai.command.clone();
            std::thread::spawn(move || {
                let _ = tx.send(studio_ai::agent::profile_email(&custom, home.as_deref()));
            });
        }
        if self.profile_state.borrow().as_ref() != Some(p) {
            let mut names = p.names();
            names.push("+ Gérer les profils…");
            self.profiles.set_strings(&names);
            self.profiles.set_selected(p.index() as u32);
            self.profile_state.replace(Some(p.clone()));
        }
        if s.ai_retry.is_some() {
            self.retry
                .set_label(&format!("Réessayer avec {}", p.items[p.index()].name));
        }
        self.send.set_sensitive(ready);
        self.retry.set_visible(
            ready
                && s.ai_retry.is_some()
                && s.settings.ai.kind == studio_ai::ProviderKind::CodexCli,
        );
        self.report.set_visible(
            ready
                && !s.ai_report.is_empty()
                && !s
                    .ai_entries
                    .last()
                    .and_then(|e| e.note.as_ref())
                    .is_some_and(|n| n.starts_with(&s.ai_report)),
        );
        self.report.set_text(&s.ai_report);
        let can_listen = s.voice().is_some_and(|t| !t.clips.is_empty());
        self.listen.set_visible(can_listen);
        self.compare
            .set_visible(can_listen && s.reference().is_some());
        for b in [&self.listen, &self.compare, &self.mix] {
            b.set_sensitive(
                s.create.job.is_none()
                    && s.recording.is_none()
                    && s.ai_busy.is_none()
                    && !s.create.dictating,
            );
        }
        let voices = s
            .doc
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == studio_core::model::TrackKind::Vocal && !t.clips.is_empty())
            .count();
        for (i, b) in self.chips.iter().enumerate() {
            b.set_sensitive(ready);
            b.set_visible(match i {
                0 => voices == 0,
                1..=4 => voices > 0,
                5 => voices > 0,
                6 => voices > 1,
                7 => voices == 1,
                _ => s.doc.project.duration() > 0.,
            });
        }
        let cfg = &s.settings.ai;
        let model = if matches!(
            cfg.kind,
            studio_ai::ProviderKind::CodexCli | studio_ai::ProviderKind::ClaudeCli
        ) {
            String::new()
        } else {
            cfg.model()
        };
        self.provider
            .set_text(&if cfg.kind == studio_ai::ProviderKind::CodexCli {
                "ChatGPT".to_string()
            } else if model.is_empty() {
                cfg.kind.label().to_string()
            } else {
                format!("{} · {model}", cfg.kind.label())
            });
        let undone: usize = s.ai_entries.iter().map(|e| e.undone.len()).sum();
        let n = s.ai_entries.len();
        if n < self.shown.get()
            || undone != self.undone.get()
            || (self.shown.get() == 0 && (n > 0 || self.list.first_child().is_some()))
        {
            // undone actions change older messages: show them all again
            self.rebuild(s, 0, false);
        } else if n > self.shown.get() {
            self.rebuild(s, self.shown.get(), true);
        }
        self.shown.set(n);
        self.undone.set(undone);
    }

    fn tick(&self, s: &Studio) {
        let reply = self.lookup.borrow().as_ref().map(|rx| rx.try_recv());
        if let Some(result) = reply {
            if !matches!(result, Err(std::sync::mpsc::TryRecvError::Empty)) {
                self.lookup.replace(None);
                self.identity.set_text(
                    result
                        .ok()
                        .flatten()
                        .as_deref()
                        .unwrap_or("Compte non identifié · Vérifier dans les réglages"),
                );
            }
        }
        match s.ai_busy.as_ref().or_else(|| {
            s.create
                .job
                .as_ref()
                .filter(|j| j.chat.is_some())
                .map(|j| &j.label)
        }) {
            Some(p) => {
                if !self.busy_row.reveals_child() {
                    self.busy_row.set_reveal_child(true);
                    self.busy.set_active(true);
                }
                let start = self.since.get().unwrap_or_else(std::time::Instant::now);
                self.since.set(Some(start));
                let sender = s.ai_sender.as_deref().unwrap_or("En cours");
                let progress = format!("{sender} · {} s · {p}", start.elapsed().as_secs());
                if self.busy.label().as_deref() != Some(progress.as_str()) {
                    self.busy.set_label(Some(&progress));
                }
            }
            None => {
                self.since.set(None);
                if self.busy_row.reveals_child() {
                    self.busy_row.set_reveal_child(false);
                    self.busy.set_active(false);
                }
            }
        }
    }
}
