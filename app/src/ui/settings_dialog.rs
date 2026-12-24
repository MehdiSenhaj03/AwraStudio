//! Settings, in three tabs: Appearance (theme, accent, glass or opaque,
//! the opacity of each part, previewed live), the AI assistant, and
//! audio & sessions.

use std::cell::RefCell;
use std::rc::Rc;

use awra::prelude::*;
use awra::{Orientation, Typography};
use studio_ai::ProviderKind;

use super::appearance::{self, Appearance, ACCENTS, PARTS};
use super::{label, S};

fn row(grid: &awra::Grid, r: i32, title: &str, w: &impl IsWidget) -> awra::Label {
    let l = label(title, Typography::Label);
    l.set_valign(awra::Align::Center);
    l.set_xalign(0.0);
    // the same label column on every tab
    l.set_size_request(230, -1);
    grid.attach(&l, 0, r, 1, 1);
    w.as_ref().set_hexpand(true);
    grid.attach(w, 1, r, 1, 1);
    l
}

fn grid() -> awra::Grid {
    let g = awra::Grid::new();
    g.set_row_spacing(10);
    g.set_column_spacing(14);
    g
}

/// The Appearance tab; edits `draft` and applies it at once.
fn appearance_tab(draft: &Rc<RefCell<Appearance>>) -> awra::Box {
    let col = awra::Box::new(Orientation::Vertical, 14);
    let g = grid();
    let theme = awra::SegmentedControl::new();
    for t in ["Système", "Clair", "Sombre"] {
        theme.append(t);
    }
    theme.set_selected(draft.borrow().theme as u32);
    row(&g, 0, "Thème", &theme);
    let accents = awra::Dropdown::from_strings(&ACCENTS.iter().map(|a| a.0).collect::<Vec<_>>());
    let cur = draft.borrow().accent.clone().unwrap_or_default();
    accents.set_selected(ACCENTS.iter().position(|a| a.1 == cur).unwrap_or(0) as u32);
    row(&g, 1, "Couleur d'accent", &accents);
    let blur = awra::Switch::new();
    blur.set_active(draft.borrow().blur);
    blur.set_halign(awra::Align::Start);
    row(&g, 2, "Effet verre (flou du bureau)", &blur);
    col.append(&g);

    let presets = awra::Box::new(Orientation::Horizontal, 6);
    let glass = awra::Button::with_label("Verre (par défaut)");
    let clear = awra::Button::with_label("Verre léger");
    let opaque = awra::Button::with_label("Tout opaque");
    for b in [&glass, &clear, &opaque] {
        b.set_appearance(awra::ButtonAppearance::Secondary);
        presets.append(b);
    }
    col.append(&super::section("Transparence"));
    col.append(&presets);
    let hint = label(
        "Règle l'opacité de chaque élément : 0 % laisse voir le bureau à travers, 100 % est opaque. « Auto » garde le réglage du thème.",
        Typography::Muted,
    );
    hint.set_wrap(true);
    col.append(&hint);

    let pg = grid();
    let mut sliders: Vec<(&'static str, awra::Slider, awra::Label, awra::CheckButton)> = Vec::new();
    for (i, (key, name, what)) in PARTS.iter().enumerate() {
        let names = awra::Box::new(Orientation::Vertical, 0);
        names.append(&label(name, Typography::Label));
        let w = label(what, Typography::Muted);
        w.set_wrap(true);
        w.set_max_width_chars(28);
        names.append(&w);
        pg.attach(&names, 0, i as i32, 1, 1);
        let auto = awra::CheckButton::with_label("Auto");
        let sl = awra::Slider::with_range(Orientation::Horizontal, 0.0, 1.0, 0.01);
        sl.set_draw_value(false);
        sl.set_hexpand(true);
        sl.set_size_request(180, -1);
        let val = label("", Typography::Label);
        val.set_width_chars(5);
        val.set_tabular_digits(true);
        pg.attach(&sl, 1, i as i32, 1, 1);
        pg.attach(&val, 2, i as i32, 1, 1);
        pg.attach(&auto, 3, i as i32, 1, 1);
        sliders.push((key, sl, val, auto));
    }
    col.append(&pg);

    let sliders = Rc::new(sliders);
    // shows the draft's values (or the theme's when Auto)
    let sync = {
        let (sl, d) = (sliders.clone(), draft.clone());
        Rc::new(move || {
            super::while_updating(|| {
                let a = d.borrow().clone();
                for (key, s, v, auto) in sl.iter() {
                    let eff = appearance::effective(key);
                    s.set_value(eff);
                    v.set_text(&format!("{:.0} %", eff * 100.0));
                    auto.set_active(a.get(key).is_none());
                }
            })
        })
    };
    let commit = {
        let (d, sync) = (draft.clone(), sync.clone());
        Rc::new(move || {
            appearance::apply(&d.borrow());
            sync();
        })
    };
    sync();
    for (key, s, _, auto) in sliders.iter() {
        let (d, c) = (draft.clone(), commit.clone());
        let k = *key;
        s.connect_value_changed(move |w| {
            if super::updating() {
                return;
            }
            d.borrow_mut().set(k, Some(w.value()));
            c();
        });
        let (d, c) = (draft.clone(), commit.clone());
        auto.connect_toggled(move |b| {
            if super::updating() {
                return;
            }
            let v = if b.is_active() { None } else { Some(appearance::effective(k)) };
            d.borrow_mut().set(k, v);
            c();
        });
    }
    let (d, c) = (draft.clone(), commit.clone());
    theme.connect_changed(move |_, i| {
        d.borrow_mut().theme = i as u8;
        c();
    });
    let (d, c) = (draft.clone(), commit.clone());
    accents.connect_selected_notify(move |dd| {
        let a = ACCENTS[dd.selected() as usize % ACCENTS.len()].1;
        d.borrow_mut().accent = if a.is_empty() { None } else { Some(a.to_string()) };
        c();
    });
    let (d, c) = (draft.clone(), commit.clone());
    blur.connect_active_notify(move |w| {
        if super::updating() {
            return;
        }
        d.borrow_mut().blur = w.is_active();
        c();
    });
    for (b, make) in [
        (glass, Appearance::default as fn() -> Appearance),
        (clear, Appearance::clear_glass as fn() -> Appearance),
        (opaque, Appearance::opaque as fn() -> Appearance),
    ] {
        let (d, c, bl) = (draft.clone(), commit.clone(), blur.clone());
        b.connect_clicked(move |_| {
            let mut a = make();
            let cur = d.borrow().clone();
            a.theme = cur.theme;
            a.accent = cur.accent;
            *d.borrow_mut() = a;
            super::while_updating(|| bl.set_active(d.borrow().blur));
            c();
        });
    }
    col
}

pub fn open(s: &S, window: &awra::Window) {
    open_tab(s, window, 0);
}

/// Login may wait for a browser callback. Only the latest check can change
/// this dialog, even if the user switches provider while it is running.
#[derive(Clone)]
struct LoginLink {
    copy:awra::Button,
    url:Rc<RefCell<Option<String>>>,
    pending:Rc<RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>>>,
}
impl LoginLink{
    fn clear(&self){
        if let Some(flag)=self.pending.take(){flag.store(true,std::sync::atomic::Ordering::Relaxed);}
        self.url.replace(None);
        self.copy.set_visible(false);
    }
}
fn check_chatgpt(button:&awra::Button, info:&awra::Label, generation:Rc<std::cell::Cell<u64>>, custom:String, home:Option<std::path::PathBuf>, sign_in:bool, other:bool, link:LoginLink) {
    link.clear();
    use studio_ai::agent::{profile_session,CodexSession};
    use awra::glib::ControlFlow;
    let id=generation.get()+1;
    generation.set(id);
    button.set_sensitive(false);
    info.set_text("Vérification de la session ChatGPT…");
    let (tx,rx)=std::sync::mpsc::channel();
    let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    link.pending.replace(Some(cancel.clone()));
    std::thread::spawn(move||{
        let notify=tx.clone();
        let result=if sign_in&&other{
            studio_ai::agent::browser_login(&custom,home.as_deref(),move|url|{let _=notify.send(Err(Some(url)));},cancel)
        }else{profile_session(&custom,home.as_deref(),sign_in,||{let _=notify.send(Err(None));})};
        let email=if matches!(result,Ok(CodexSession::ChatGpt)){studio_ai::agent::profile_email(&custom,home.as_deref())}else{None};
        let _=tx.send(Ok((result,email)));
    });
    let (button,info)=(button.downgrade(),info.downgrade());
    awra::glib::timeout_add_local(std::time::Duration::from_millis(80),move||{
        let (Some(b),Some(l))=(button.upgrade(),info.upgrade()) else{link.clear();return ControlFlow::Break};
        if generation.get()!=id{return ControlFlow::Break;}
        let (result,email)=match rx.try_recv(){
            Ok(Err(Some(url)))=>{
                link.url.replace(Some(url));
                link.copy.set_label("Copier le lien de connexion");
                link.copy.set_visible(true);
                l.set_text("Colle ce lien privé dans le navigateur de ton choix sur cet ordinateur. Garde cette fenêtre ouverte.");
                return ControlFlow::Continue
            }
            Ok(Err(None))=>{l.set_text("Termine la connexion dans ton navigateur. La vérification reprendra ici.");return ControlFlow::Continue}
            Ok(Ok(result))=>result,
            Err(std::sync::mpsc::TryRecvError::Empty)=>return ControlFlow::Continue,
            Err(_)=>(Err("Vérification interrompue.".into()),None)
        };
        link.clear();
        b.set_sensitive(true);
        b.set_label("Vérifier la connexion");
        match result {
            Ok(CodexSession::ChatGpt)=>l.set_text(&format!("✓ ChatGPT connecté · {}",email.as_deref().unwrap_or("Adresse indisponible"))),
            Ok(CodexSession::SignedOut)=>{b.set_label("Se connecter à ChatGPT");l.set_text("Codex détecté. Connecte ton compte dans le navigateur.");}
            Ok(CodexSession::ApiKey)=>l.set_text("Codex utilise une clé API. Pour utiliser ton abonnement, connecte ChatGPT dans Codex."),
            Err(reason)=>l.set_text(&reason),
        }
        ControlFlow::Break
    });
}

/// Opens the settings on a tab (0 appearance, 1 AI, 2 audio & session).
pub fn open_tab(s: &S, window: &awra::Window, tab: u32) {
    let st = s.borrow();
    let cfg = st.settings.ai.clone();
    let before = st.settings.appearance.clone();
    let draft = Rc::new(RefCell::new(before.clone()));
    let dlg = awra::Dialog::new(Some(window));
    dlg.set_title(Some("Réglages"));
    dlg.set_content_width(640);

    let root = awra::Box::new(Orientation::Vertical, 14);
    let tabs = awra::SegmentedControl::new();
    for t in ["Apparence", "Assistant IA", "Audio et session"] {
        tabs.append(t);
    }
    tabs.set_halign(awra::Align::Center);
    let stack = awra::Stack::new();
    stack.set_transition_type(awra::StackTransitionType::Crossfade);
    stack.set_transition_duration(awra::motion_duration(&awra::StyleManager::default(), awra::MotionPreset::Fast));
    root.append(&tabs);
    root.append(&stack);

    // Appearance
    // tall enough to see every part at once; scrolls on small screens
    let look = super::scrolled(&appearance_tab(&draft));
    look.set_propagate_natural_height(true);
    look.set_max_content_height(560);
    stack.add_named(&look, Some("look"));

    // AI
    let ai = awra::Box::new(Orientation::Vertical, 12);
    let intro = label(
        "L’ingénieur local fonctionne hors ligne. ChatGPT via Codex utilise ton abonnement pour le chat et les commandes de mixage. L’envoi d’extraits audio à GPT demande une clé API OpenAI séparée.",
        Typography::Muted,
    );
    intro.set_wrap(true);
    ai.append(&intro);
    let g = grid();
    let kinds: Vec<&str> = ProviderKind::ALL.iter().map(|k| k.label()).collect();
    let provider = awra::Dropdown::from_strings(&kinds);
    provider.set_selected(ProviderKind::ALL.iter().position(|k| *k == cfg.kind).unwrap_or(0) as u32);
    row(&g, 0, "Modèle", &provider);
    let model = awra::Entry::new();
    model.set_text(&cfg.model);
    let model_l = row(&g, 1, "Nom du modèle", &model);
    let key = awra::PasswordEntry::new();
    key.set_text(&cfg.api_key);
    let key_l = row(&g, 2, "Clé API", &key);
    let url = awra::Entry::new();
    url.set_text(&cfg.base_url);
    url.set_placeholder_text(Some("par défaut"));
    let url_l = row(&g, 3, "Adresse du serveur", &url);
    let cmd = awra::Entry::new();
    cmd.set_text(&cfg.command);
    let cmd_l = row(&g, 4, "Commande (CLI)", &cmd);
    let login = awra::Button::with_label("Se connecter…");
    login.set_appearance(awra::ButtonAppearance::Secondary);
    let profiles=Rc::new(RefCell::new(st.settings.chatgpt.clone()));
    let selector=awra::Dropdown::from_strings(&profiles.borrow().names());
    selector.set_selected(profiles.borrow().index() as u32);
    selector.set_hexpand(true);
    let list=awra::Box::new(Orientation::Horizontal,6);
    list.append(&selector);
    let add=awra::Button::with_label("+ Ajouter");
    list.append(&add);
    let list_l=row(&g,5,"Profil ChatGPT",&list);
    let edit=awra::Box::new(Orientation::Horizontal,6);
    let nickname=awra::Entry::new();
    nickname.set_hexpand(true);
    nickname.set_placeholder_text(Some("Ex. Perso, Pro, Studio…"));
    let rename=awra::Button::with_label("Renommer");
    edit.append(&nickname);
    edit.append(&rename);
    let edit_l=row(&g,6,"Nouveau nom",&edit);
    let login_l = row(&g, 7, "Connexion", &login);
    let proactive = awra::Switch::new();
    proactive.set_active(cfg.proactive);
    proactive.set_halign(awra::Align::Start);
    row(&g, 8, "Conseils après chaque prise", &proactive);
    ai.append(&g);
    let account=label("",Typography::Label);
    account.set_wrap(true);
    ai.append(&account);
    let generation=Rc::new(std::cell::Cell::new(0));
    let browser=awra::Box::new(Orientation::Horizontal,8);
    let other=awra::Switch::new();
    browser.append(&other);
    browser.append(&label("Utiliser un autre navigateur",Typography::Label));
    ai.append(&browser);
    let link=LoginLink{copy:awra::Button::with_label("Copier le lien de connexion"),url:Default::default(),pending:Default::default()};
    link.clear();
    let value=link.url.clone();
    link.copy.connect_clicked(move|b|{
        if let Some(url)=value.borrow().as_ref(){
            b.set_clipboard_text(url);
            b.set_label("Lien copié · Copier à nouveau");
        }
    });
    ai.append(&link.copy);
    let hint=label("Ajoute un profil, donne-lui un nom puis connecte le compte voulu dans ton navigateur. Le prochain message partagera le contexte récent du fil et du morceau avec le profil choisi.",Typography::Muted);
    hint.set_wrap(true);
    ai.append(&hint);
    let refresh_profiles={
        let profiles=profiles.clone();
        let selector=selector.clone();
        let nickname=nickname.clone();
        move ||super::while_updating(||{
            let p=profiles.borrow();
            selector.set_strings(&p.names());
            selector.set_selected(p.index() as u32);
            nickname.set_text("");
        })
    };
    {
        let (p,a,refresh)=(profiles.clone(),account.clone(),refresh_profiles.clone());
        rename.connect_clicked(move |_|{
            if !p.borrow_mut().rename(&nickname.text()){
                a.set_text("Choisis un nom non vide et différent des autres profils.");
                return;
            }
            refresh();
            a.set_text("Nom modifié. Clique sur Enregistrer pour le conserver.");
        });
    }
    stack.add_named(&ai, Some("ai"));

    // Audio & session
    let au = awra::Box::new(Orientation::Vertical, 12);
    au.append(&super::audio::controls(s, 230));
    au.append(&super::section("Enregistrement et session"));
    let g2 = grid();
    let name = awra::Entry::new();
    name.set_text(&st.settings.user_name);
    row(&g2, 0, "Ton nom (sessions)", &name);
    let latency = awra::SpinButton::with_range(0.0, 300.0, 1.0);
    latency.set_value(st.settings.latency_ms);
    row(&g2, 1, "Compensation de latence (ms)", &latency);
    let count_in = awra::Switch::new();
    count_in.set_active(st.settings.count_in);
    count_in.set_halign(awra::Align::Start);
    row(&g2, 2, "Une mesure avant la prise", &count_in);
    let upnp = awra::Switch::new();
    upnp.set_active(st.settings.try_upnp);
    upnp.set_halign(awra::Align::Start);
    row(&g2, 3, "Ouvrir le port sur la box (UPnP)", &upnp);
    au.append(&g2);
    let au = super::scrolled(&au);
    au.set_propagate_natural_height(true);
    au.set_max_content_height(560);
    stack.add_named(&au, Some("audio"));
    drop(st);

    let st2 = stack.clone();
    tabs.connect_changed(move |_, i| st2.set_visible_child_name(["look", "ai", "audio"][i as usize % 3]));
    if tab > 0 {
        tabs.set_selected(tab.min(2));
        stack.set_visible_child_name(["look", "ai", "audio"][tab.min(2) as usize]);
    }

    let update_sensitivity = {
        let (key, url, cmd, login, model) = (key.clone(), url.clone(), cmd.clone(), login.clone(), model.clone());
        let labels = (key_l, url_l, cmd_l, login_l, model_l);
        let account=account.clone();
        let generation=generation.clone();
        let profiles=profiles.clone();
        let link=link.clone();
        let list=list.downgrade();
        let edit=edit.downgrade();
        // only what the chosen model needs is shown
        move |k: ProviderKind| {
            let show = |w: &awra::Widget, l: &awra::Label, on: bool| {
                w.set_visible(on);
                l.set_visible(on);
            };
            show(key.as_ref(), &labels.0, k.needs_key() || k == ProviderKind::OpenAiCompatible);
            show(url.as_ref(), &labels.1, matches!(k, ProviderKind::OpenAi | ProviderKind::Anthropic | ProviderKind::OpenAiCompatible));
            show(cmd.as_ref(), &labels.2, matches!(k, ProviderKind::CodexCli | ProviderKind::ClaudeCli));
            cmd.set_placeholder_text(Some(if k == ProviderKind::ClaudeCli { "par défaut : claude -p …" } else { "par défaut : codex exec …" }));
            show(login.as_ref(), &labels.3, k.login_command().is_some());
            generation.set(generation.get()+1);
            login.set_sensitive(true);
            login.set_label("Se connecter…");
            account.set_visible(k==ProviderKind::CodexCli);
            link.clear();browser.set_visible(k==ProviderKind::CodexCli);
            let (Some(list),Some(edit))=(list.upgrade(),edit.upgrade()) else{return};
            show(list.as_ref(),&list_l,k==ProviderKind::CodexCli);
            show(edit.as_ref(),&edit_l,k==ProviderKind::CodexCli);
            hint.set_visible(k==ProviderKind::CodexCli);
            if k==ProviderKind::CodexCli {
                if cmd.text().trim().is_empty(){
                    check_chatgpt(&login,&account,generation.clone(),String::new(),profiles.borrow().home(),false,false,link.clone());
                }else{
                    login.set_label("Vérifier la connexion");
                    account.set_text("Commande personnalisée. Vérifie la session avant d’enregistrer.");
                }
            }
            show(model.as_ref(), &labels.4, !matches!(k, ProviderKind::Local | ProviderKind::CodexCli | ProviderKind::ClaudeCli));
            model.set_placeholder_text(Some(k.default_model()));
        }
    };
    update_sensitivity(cfg.kind);
    {
        let (p,update)=(profiles.clone(),update_sensitivity.clone());
        let refresh=refresh_profiles.clone();
        add.connect_clicked(move |_|{
            p.borrow_mut().add();
            refresh();
            update(ProviderKind::CodexCli);
        });
    }
    {
        let (p,update)=(profiles.clone(),update_sensitivity.clone());
        selector.connect_selected_notify(move |d|{
            if super::updating(){return;}
            let mut profiles=p.borrow_mut();
            let Some(item)=profiles.items.get(d.selected() as usize) else{return};
            profiles.active=item.id;
            drop(profiles);
            update(ProviderKind::CodexCli);
        });
    }
    let u2 = update_sensitivity.clone();
    provider.connect_selected_notify(move |d| u2(ProviderKind::ALL[d.selected() as usize % ProviderKind::ALL.len()]));
    {
        let (provider, c, command) = (provider.clone(), s.clone(),cmd.clone());
        let (info,seq,check)=(account.clone(),generation.clone(),login.clone());
        let link=link.clone();
        let clear=link.clone();
        cmd.connect_changed(move |_|{
            clear.clear();
            seq.set(seq.get()+1);
            check.set_sensitive(true);
            info.set_text("Commande modifiée. Vérifie à nouveau la connexion.");
        });
        let profiles=profiles.clone();
        login.connect_clicked(move |b| {
            let k = ProviderKind::ALL[provider.selected() as usize % ProviderKind::ALL.len()];
            if k==ProviderKind::CodexCli{
                let p=profiles.borrow();
                // Keep the new login addressable even when the browser returns
                // after the settings window closes. Activation still needs Save.
                let mut st=c.borrow_mut();
                for item in &p.items {
                    if !st.settings.chatgpt.items.iter().any(|old|old.id==item.id){
                        st.settings.chatgpt.items.push(item.clone());
                    }
                }
                st.settings.save();
                st.ui_revision+=1;
                drop(st);
                check_chatgpt(b,&account,generation.clone(),command.text(),p.home(),true,other.is_active(),link.clone());
            } else if let Some(cmd) = k.login_command() {
                match std::process::Command::new(cmd[0]).args(&cmd[1..]).spawn() {
                    Ok(mut child) => {std::thread::spawn(move||{let _=child.wait();}); c.borrow_mut().toasts.push("Termine la connexion dans le navigateur.".into());}
                    Err(e) => c.borrow_mut().toasts.push(format!("Impossible de lancer « {} » ({e}).", cmd[0])),
                }
            }
        });
    }
    dlg.set_body(Some(&root));
    dlg.add_response("cancel", "Annuler");
    dlg.add_response("ok", "Enregistrer");
    dlg.set_response_appearance("ok", awra::ButtonAppearance::Primary);
    dlg.set_default_response(Some("ok"));
    let c = s.clone();
    dlg.connect_response(None, move |d, r| {
        link.clear();
        let mut st = c.borrow_mut();
        if r == "ok" {
            let kind=ProviderKind::ALL[provider.selected() as usize % ProviderKind::ALL.len()];
            st.select_profile(kind,profiles.borrow().clone());
            let ai = &mut st.settings.ai;
            ai.model = model.text();
            ai.api_key = key.text();
            ai.base_url = url.text();
            ai.command = cmd.text();
            ai.proactive = proactive.is_active();
            st.settings.user_name = name.text();
            st.settings.latency_ms = latency.value();
            st.settings.count_in = count_in.is_active();
            st.settings.try_upnp = upnp.is_active();
            st.remember_latency(latency.value());
            st.settings.appearance = draft.borrow().clone();
            st.settings.save();
            st.ui_revision += 1;
        } else {
            // the live preview goes back
            appearance::apply(&before);
        }
        drop(st);
        d.close();
    });
    dlg.present();
}

/// The Appearance tab alone (screenshots).
pub fn appearance_preview(s: &S) -> awra::Box {
    let draft = Rc::new(RefCell::new(s.borrow().settings.appearance.clone()));
    let b = appearance_tab(&draft);
    b.set_margins(20, 20, 20, 20);
    b
}

/// Opens the settings on the Appearance tab (from the interface menu).
pub fn open_appearance(s: &S, window: &awra::Window) {
    open_tab(s, window, 0);
}
