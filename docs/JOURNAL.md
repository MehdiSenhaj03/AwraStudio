# Awra Studio — journal de développement

Ce fichier est la mémoire du projet : décisions, état d'avancement, pièges.
Il est mis à jour à chaque étape importante (il doit suffire pour reprendre
le travail après une perte de contexte).

## Contexte et contraintes

- Demande : développer intégralement « Awra Studio » (studio musical natif,
  Rust + framework Awra, IA agentique, collaboration P2P, plugins VST3/CLAP,
  Linux Fedora/Wayland + Windows). Travail en autonomie totale.
- Branche imposée : `claude/awra-studio-project-78gw3w` du dépôt
  `MehdiSenhajYnov/Awra`. Impossible de créer un nouveau dépôt GitHub depuis
  cette session : le studio vit dans `studio/`, un workspace Cargo autonome
  qui dépend d'Awra par chemin relatif (`../bindings/rust/awra`). Il peut être
  extrait tel quel dans son propre dépôt (il suffit de remplacer le chemin
  de la dépendance `awra` par un `git = ...`).
- Awra 2 = bibliothèque C (BUI, rendu logiciel, Wayland/X11/Win32) + crate
  Rust `awra` à l'API style gtk-rs. Compile avec CMake via `awra-sys`.
  Dépendances système Linux : `wayland-client`, `wayland-cursor`,
  `xkbcommon` (+ `alsa` pour l'audio du studio).
- Test headless : `awra::Window::offscreen(title, w, h, scale)` +
  `render_offscreen` + snapshot PNG → captures d'écran sans affichage.

## Décisions d'architecture (prises en autonomie)

1. **Un seul langage de mutation : les `Op`** (`studio-core::ops`). L'UI,
   l'agent IA et la collaboration modifient le projet exclusivement via des
   transactions d'`Op`. Chaque op appliquée renvoie son inverse → undo/redo
   gratuit, interventions de l'IA annulables, et synchronisation P2P par
   simple diffusion des transactions.
2. **Positions en secondes (f64)** dans le modèle ; le moteur convertit en
   échantillons à la fréquence du projet (48 kHz par défaut).
3. **DSP natif Rust** (`studio-dsp`) : EQ paramétrique, compresseur, gate,
   de-esser, reverb, delay, saturation, autotune (YIN + pitch-shift
   synchrone), limiteur, doubleur, largeur stéréo, débruiteur. Même graphe
   (`MixGraph`) pour le temps réel et l'export hors-ligne.
4. **Plugins** VST3/CLAP via `studio-plugins` qui fournit des `Processor`
   au `MixGraph` par une fabrique injectée (le DSP ne dépend pas des
   plugins).
5. **IA** (`studio-ai`) : agent avec outils (analyse, effets, mix,
   mastering, interface). Fournisseurs : OpenAI (clé API), Anthropic (clé
   API), modèles locaux compatibles OpenAI (Ollama, LM Studio, llama.cpp),
   et « ponts CLI » vers les outils officiels déjà connectés à
   l'abonnement de l'utilisateur (Codex CLI = Sign in with ChatGPT,
   Claude Code). Un **ingénieur local** déterministe (règles + analyse)
   fonctionne sans aucun modèle.
6. **Collaboration P2P** (`studio-collab`) : un participant héberge (TCP),
   les autres rejoignent avec un code d'invitation (adresse + secret).
   Chiffrement ChaCha20-Poly1305 avec clé dérivée du secret, découverte
   LAN par UDP broadcast, ouverture de port UPnP optionnelle. L'hôte
   séquence les transactions (ordre total), relaie les fichiers audio par
   empreinte, synchronise le transport (horloge estimée par ping).
   Aucun serveur central.
7. **Interface personnalisable** : arbre de disposition sérialisable
   (splits / onglets / panneaux) reconstruit en widgets Awra ; éditable
   à la main (mode édition) et par l'IA (ops de disposition).

## État d'avancement

Toutes les briques sont livrées et testées (voir README.md pour l'usage,
ARCHITECTURE.md pour la conception). Pistes pour la suite :
- éditeur graphique VST3 intégré (IPlugView) ; fenêtres CLAP embarquées ;
- comping de prises ;
- voix temps réel entre participants (Opus) et relais de NAT (STUN) ;
- export MP3/FLAC ; stems ;
- assistant créatif (toplines, flows, harmonies) en plus de l'ingénieur.

(voir la section « Journal » plus bas, la plus récente en haut)

## Journal

- 2026-12-31 : **le chat IA est retiré, n'importe quel agent pilote le
  studio.** Partis : `ui/assistant.rs`, `profiles.rs`, `studio-ai/agent*`,
  `local.rs`. Arrivés : `control/` (serveur local + MCP + `ctl`),
  `ui/remote.rs` (lecture de l'écran, vrais gestes), `ui/agent.rs`,
  `ui/files.rs`, `ui wait suno` dans les outils. Voir `docs/AGENTS.md`.
  Pièges : (1) un geste doit se jouer dans un seul tour de l'interface, car
  Windows envoie `BK_motion(-100000)` quand le vrai curseur sort de la
  fenêtre ; (2) les captures d'une fenêtre en verre ont de la transparence :
  `picture()` les aplatit ; (3) `cargo test` écrivait dans la vraie
  configuration (`settings.json`, `Versions`, Musique) : `config_dir` et
  `music_dir` pointent maintenant vers un dossier temporaire sous `cfg(test)` ;
  (4) Claude Desktop est une application du Store : ses processus voient une
  copie privée de `%APPDATA%`. `agent.json` est donc dans `~/.awra-studio`, et
  `ctl` fait ouvrir le studio par `explorer.exe`.

- Édition au quotidien (demande : « clic droit sur un enregistrement →
  diviser en 2 à la tête de lecture, et plein d'autres petits trucs ») :
  `app/src/edit.rs` regroupe les opérations (une étape annulable chacune),
  utilisées par la timeline, le clavier et l'IA : couper (au clic, à la
  tête de lecture), dupliquer, copier / couper / coller, supprimer, muet,
  gain, normaliser (crête à −1 dB), fondus, rogner, déplacer vers une
  piste, caler sur la mesure, boucler, repères, dupliquer / monter /
  descendre une piste, voir tout, avancer d'un temps. Un clip posé
  (dupliqué, collé, déplacé, rogné) remplace ce qui était dessous
  (`make_room`), comme dans les DAW. Timeline : menus clic droit (clip,
  piste vide, règle), bords de clip à glisser (rognage, durée affichée),
  pastilles de fondu en haut des clips, rampes de fondu dessinées,
  repères sur la règle (même rangée que les sections, sans chevauchement),
  double-clic sur le volume → 0 dB. Raccourcis : S, Ctrl+D/C/X/V, Suppr /
  Retour arrière, flèches (Maj : mesure), Fin, M, Ctrl+0, Échap. IA :
  duplicate_clip, copy_clip/paste, trim_clip, move_clip, set_fades,
  normalize_clip, mute_clip, duplicate_track, move_track, add_marker,
  zoom_to_fit ; l'ingénieur local comprend « coupe la voix à 1:20 ».
  Awra (main) : dans un champ texte, toute touche va d'abord au champ (les
  raccourcis de la fenêtre seulement s'il ne s'en sert pas) — Suppr dans
  les paroles effaçait le clip sélectionné. Test `everyday_editing`.

- Micro, retour casque et IA aux pleins pouvoirs (demande : « choix du
  micro introuvable », « l'IA ne sait pas quel micro j'ai, donne-lui un
  accès intégral », « retour micro le plus instantané possible ») :
  - Moteur : `list_devices()`, `Engine::with_devices(DeviceChoice)` (micro
    et sortie par nom, aucun micro, taille de tampon), `close()` puis
    réouverture à chaud (`Studio::reopen_audio`, position conservée).
    `AWRA_STUDIO_FAKE_DEVICES="a;b|c;d"` simule des périphériques (tests,
    captures).
  - Retour micro : tampons fixes (128 par défaut, 64/256/512, repli sur la
    taille de la carte si refusée) en entrée et en sortie ; anneau de
    retour gardé à une période d'entrée au plus (avant : jusqu'à 3 blocs) ;
    plus de blocs de 512 au rééchantillonnage de sortie ; retour aussi
    quand le micro tourne à une autre fréquence (interpolation, avant : pas
    de retour du tout) ; trois modes (`Cmd::MonitorMode`) : direct (après
    la chaîne, 0 échantillon de retard), faible latence (par défaut :
    `Processor::set_low_latency` → le débruiteur, 21 ms, s'écarte ;
    l'autotune passe d'une fenêtre de 30 à 10 ms), complet. Latence
    affichée (`Engine::monitor_latency_ms`). Option « m'entendre hors
    prise » (piste armée ou voix sélectionnée). Test
    `the_voice_comes_back_at_once`.
  - Interface : bouton micro dans la barre du haut (popover : micro,
    niveau en direct, sortie, retour, tampon, latence) ; les mêmes
    contrôles dans Réglages → Audio et session.
  - IA : `get_app_state` (tout l'état hors projet, périphériques listés
    sur le fil de l'agent), `app_action` (≈ 45 actions : transport,
    enregistrement, sélection, vue, audio, réglages, apparence, fichiers,
    historique, session, plugins, fenêtre ; `appctl.rs`),
    `get_project_full` et `apply_ops` (toutes les `Op` en JSON, ids en
    chaînes, noms acceptés pour pistes/sections/marqueurs, une transaction
    annulable). Consignes système mises à jour, 24 étapes par tour, extrait
    de l'état du logiciel dans le contexte. L'ingénieur local comprend les
    demandes sur le logiciel (micro, sortie, latence, lecture, position,
    métronome, enregistrer, sauvegarder, exporter, thème…). Tests
    `raw_ops_reach_every_detail`, `the_engineer_sees_and_drives_the_whole_app`.

- Audit visuel complet (demande : « plus aucun bug visuel, artefact,
  élément mal placé »). Outils : le mode capture (`--screenshot`, avec
  maintenant `--size WxH` réellement appliqué, `--dock "<disposition>"`,
  `--master-chain`, `--open-settings N`) et, pour les menus, popovers et
  dialogues, l'application réelle sous Xvfb pilotée par XTEST
  (python-xlib) avec des captures `import -window root`. Sous Xvfb sans
  compositeur, les coins des popups sont noirs : ce n'est pas un bug de
  l'appli. Corrigé :
  - Timeline : vumètres de piste restés allumés après l'arrêt ; tête de
    lecture non redessinée après un déplacement à l'arrêt (Début, etc.) ;
    un enregistrement sans micro créait une piste et reculait la tête ;
    dézoom illimité (le morceau devenait minuscule, repères de paroles
    superposés) → zoom borné au morceau, étiquettes de sections qui ne se
    chevauchent plus ; zoom maximal sans aucun repère → temps « 3.2 » ;
    fines rayures dans les formes d'onde zoomées (`Peaks::range`
    interpole sous un bloc, test ajouté) ; nom du clip qui reste visible ;
    grille masquée derrière l'accueil d'un projet vide ; menu « Ajouter
    une piste » ouvert sous la pilule et plus dessus.
  - Menus : entrées alignées à gauche avec raccourcis (Ctrl+N/O/S/I/,
    ajoutés), menu Interface en sections (Disposition, Panneaux) avec une
    vraie colonne de coches.
  - Mixage : faders du master alignés sur ceux des pistes ; panoramiques
    remplis depuis le centre (nouvelle API Awra `Slider::set_origin`) ;
    vumètre master légendé « Sortie » (il ressemblait à un séparateur).
  - Effets : tout le panneau défile quand il est petit (après « agrandis
    la timeline » il était coupé) ; « Pan » masqué sur le master ; colonne
    de libellés commune aux réglages essentiels et avancés.
  - Assistant : suggestions sur deux colonnes même en panneau étroit
    (libellés raccourcis) ; progression étape par étape de l'ingénieur
    local ; défilement qui suit le message jusqu'au bout de son animation ;
    messages sans identifiants internes (« lyrics », « right », « clean »).
  - Réglages : dialogue assez haut pour voir toutes les opacités ; onglet
    IA qui masque les champs inutiles au lieu de les griser ; colonne de
    libellés identique sur les trois onglets ; le bouton ⚙ de l'assistant
    ouvre directement l'onglet IA.
  - Divers : historique vide expliqué, filtre de plugins avec texte
    d'aide, titre du panneau Fichiers, code d'invitation sur une tuile,
    « Quitter la session » moins envahissant.
  - Awra : `awra_slider_set_origin`, Dock qui laisse au moins 20 % au
    voisin d'un panneau agrandi.

- Passe UI/UX (demande : bouton « + Audio » qui débordait, fond opaque,
  transparence réglable par élément, micro-animations, glisser-déposer) :
  - Timeline réécrite (`ui/timeline.rs`) : une pilule « + Ajouter une
    piste » dans la colonne d'en-têtes (menu Voix / Adlibs / Audio / Instru
    / Importer) remplace la rangée de boutons qui débordait ; survols,
    curseurs, fantôme + ombre + ligne d'accroche au glisser de clip, zoom
    et défilements adoucis, suivi de lecture lissé, formes d'onde en fondu,
    surbrillance des nouvelles pistes, pastille R qui pulse. Projet vide :
    « Importer une instru… » / « Essayer la démo ».
  - Glisser-déposer externe : Awra donne la position pendant le survol
    (DROP_HOVER) mais pas les fichiers → aperçu générique (piste visée
    encadrée, clip fantôme, « Ajouter à « X » · mm:ss », ou rangée « +
    Nouvelle piste »), puis décodage en arrière-plan
    (`Studio::import_files` / `pump_imports`, imports en cours visibles).
    Test `dropped_files_land_on_a_track_or_a_new_one`.
  - Apparence (`ui/appearance.rs`, onglet « Apparence » des réglages) :
    thème, accent, flou, préréglages Verre / Verre léger / Tout opaque,
    opacité de 6 parties. S'appuie sur la nouvelle API Awra
    `awra_style_set_material_opacity` (la teinte est composée sur le
    canvas pour qu'une carte opaque garde la couleur du thème) ; fond des
    panneaux dessiné par l'app (`panel_background`).
  - Effets : palette d'effets (nom + description) au lieu d'une liste
    déroulante, chaînes rapides qui passent à la ligne (FlowBox), réglages
    avancés dépliés par un Revealer (sans reconstruction), cartes ajoutées
    qui glissent. Assistant : messages ajoutés un à un en glissant,
    indicateur de frappe, défilement adouci. Dock : fondus entre
    dispositions et onglets. Bouton d'enregistrement qui « respire ».
  - Awra (main `2c43dfa`) : opacité des matériaux, raccourcis de fenêtre
    qui ne volent plus les touches tapées dans un champ (Espace/R/S),
    transitions du Dock. `rev` mis à jour dans `Cargo.toml`.
  - Captures : `awra-studio --screenshot x.png --demo [--dark]
    [--appearance opaque|clear|panels] [--settings] [--drop-hover x,y]`.

- Le studio a désormais son propre dépôt (`MehdiSenhajYnov/AwraStudio`,
  branche `main`), extrait avec son historique (`git subtree split`) du
  dossier `studio/` de la branche `claude/awra-studio-project-78gw3w`
  d'Awra (le dossier y a ensuite été supprimé). Awra est une dépendance
  git épinglée sur `main` (rev `68a0eb9`, qui contient Dock / LevelMeter /
  texte de canvas et le correctif child-visible). Pour faire évoluer le framework : modifier Awra,
  pousser, puis mettre à jour `rev` dans `Cargo.toml` (`cargo update -p awra`).
  Les chemins `studio/…` plus bas datent d'avant l'extraction.

- Passe de finition (54 tests, 0 avertissement) : correctif framework
  (un enfant retiré redevient child-visible, comme gtk_widget_unparent ;
  panneaux du Dock rétrécissables), détection de tonalité par pics
  spectraux sur FFT 16384 (test sur une grille d'accords), autotune calé
  automatiquement sur la tonalité de l'instru, tests des boucles d'agent
  contre un faux serveur HTTP (Anthropic, OpenAI-compatible, repli local,
  pont CLI), menu de piste, boucle (Maj+glisser la règle), sauvegarde auto,
  suivi de la tête de lecture, connexion de session en arrière-plan,
  arrêt propre de l'hôte. Build Windows MinGW croisé testé sous Wine.

- App fonctionnelle et testée : `cargo test -p awra-studio` (4 tests :
  edits/undo/moteur, tour d'IA via worker, export WAV, DEUX studios en
  session loopback). Captures headless :
  `awra-studio --screenshot out.png --demo [--layout mixing] [--select 1]
  [--ask "…"] [--dark] [--size WxH]` (force AWRA_STUDIO_NO_AUDIO).
  Captures de référence dans `studio/docs/screenshots/`.
  Pièges rencontrés : SVG d'icônes → pas de `stroke` (le moteur remplit),
  utiliser des chemins pleins ; tableaux `[a.as_ref(), …]` ambigus →
  helper `ui::wd(&w)` ; `&ProcessorFactory` exige une closure 'static
  (cloner le PluginManager).

- Framework Awra enrichi (commit séparé) : `awra::Dock` (espace de travail
  à panneaux, arbre split/onglets sérialisable `h(0.7,a,v(0.5,b,c))`,
  `t(0,a,b)`, mode édition avec barre déplacer/agrandir/masquer),
  `awra::LevelMeter`, `Canvas::text` / `text_width` (+ C
  `awra_canvas_text_width`, awra-sys régénéré par tools/gen_rust_sys.py).
- App `studio/app` EN COURS : `studio.rs` (struct Studio : doc, assets,
  engine, plugins, session+replica, IA via `aihost.rs` [worker thread +
  ProxyHost, requêtes Snapshot/Commit/Layout/UndoAi servies dans `tick()`]),
  `assets.rs` (décodage en arrière-plan + Peaks), `settings.rs`
  (config_dir()/awra-studio/settings.json, `AWRA_STUDIO_CONFIG` pour
  surcharger), `demo.rs` (projet démo synthétisé), `ui/mod.rs` (Ui : Dock,
  panneaux trait `Panel{widget,refresh,tick}`, timer 33 ms `frame()`,
  garde `updating()` contre la ré-entrance des signaux, presets
  d'interface PRESETS, `apply_layout(LayoutCommand)`).

- `studio-plugins` terminé : CLAP via `clap-sys` 0.5 (scan, instance,
  params, état, timers hôte, fenêtre flottante x11/win32), VST3 via le
  crate `vst3` 0.3 (bindings générés du SDK : composant, contrôleur
  séparé + IConnectionPoint, IBStream mémoire, IParameterChanges maison,
  état ; pas d'éditeur VST3 intégré — paramètres affichés par le studio).
  `PluginManager::create(slot, sr, block)` sert de fabrique au MixGraph ;
  scan hors-processus via `awra-studio --scan-plugin <fichier>` (JSON).
  Test d'intégration avec un vrai plugin CLAP (`test-plugins/awra-test-gain`).
  Clés des paramètres plugin dans `EffectSlot.params` = id numérique en
  texte (CLAP : valeur réelle ; VST3 : normalisée 0..1).

- `studio-collab` terminé (5 tests : loopback hôte/invité, mauvais code
  refusé, convergence de modifs concurrentes). API : `Session::host(name,
  port, upnp)` → `invite` (code `AWRA-<adresses base32>-<secret 16 car.>`),
  `Session::join(code, name)`, `poll()` → `Event` (Welcome, Remote, Ack,
  WantsProject [l'hôte répond `welcome(peer, project, seq)`], WantsAsset,
  Asset, Transport{delay_ms}, Chat, Peers…). `Replica` (rebase des modifs
  locales non acquittées via inverses) : l'app DOIT passer toutes ses
  modifs par `replica.local(doc, tx)` puis `session.propose(tx)`.
  `Document::commit_inv` ajouté au core. Découverte LAN par UDP 47801.

- `studio-ai` terminé (10 tests dont 3 d'intégration : document réel →
  rendu → analyse → actions → undo). Points clés :
  - `host::StudioHost` = ce que l'app doit fournir (project, analyses,
    measure_lufs, commit, layout, plugins, undo_ai). Appelé depuis un
    thread de travail dans l'app (proxy par canaux vers le thread UI).
  - `tools.rs` : 22 outils JSON (get_project, analyze_*, set_track,
    add/set/remove_effect, build_vocal_chain, balance_mix, master,
    match_reference, create_variants, apply_variant, finish_song,
    set_layout, set_song_info, add_lyrics, list/add_plugin, undo_last_ai).
  - `local.rs` : ingénieur hors-ligne (règles FR/EN → mêmes outils) ;
    comprend tous les exemples de la vision (test dédié).
  - `agent.rs` : Anthropic Messages API (en-tête anthropic-version
    2026-10-21, modèle par défaut claude-opus-5-5, `fallbacks: "default"`
    + beta server-side-fallback-2026-07-01, blocs assistant renvoyés tels
    quels), OpenAI Chat Completions (+ compatibles : Ollama par défaut
    http://localhost:11434/v1), ponts CLI Codex (`codex exec`, connexion
    `codex login` = Sign in with ChatGPT) et Claude Code (`claude -p`)
    via protocole JSON {say, calls, done}. En cas d'échec → ingénieur local.

- Crates terminées et testées : `studio-core` (7 tests), `studio-dsp`
  (16 tests : effets, autotune qui ramène 450 Hz → 440 Hz, débruiteur STFT,
  loudness BS.1770, graphe de mix), `studio-analysis` (5 tests : tempo,
  tonalité, RT60, matching de référence), `studio-engine` (cpal 0.15,
  thread « null » si pas de carte son ; `AWRA_STUDIO_NO_AUDIO=1` force ce
  mode). Versions épinglées volontairement anciennes et connues : cpal 0.15,
  symphonia 0.5, rtrb 0.3.

- 2026-11-10 : exploration d'Awra, build OK (`cargo build --example smoke`,
  backend x11 headless). Création du workspace `studio/`.
