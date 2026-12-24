<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

# Awra Studio

Un studio musical natif, simple à prendre en main, libre d'aller loin, avec
un **ingénieur du son IA qui agit** et des **sessions à plusieurs sans
serveur**. Construit en Rust sur le framework [Awra](https://github.com/MehdiSenhajYnov/Awra).

**[Créer ton premier refrain](docs/CREATION.md)** · Commence avec la voix, une
instru ou quelques mots. Dans **Créer**, compare les prises, recale une phrase,
essaie un effet d’après un extrait et exporte le résultat. Le guide explique
aussi comment activer l’écoute GPT et connecter Suno.

![Awra Studio : l'IA vient de finaliser un morceau](docs/screenshots/ia-finaliser.png)

## Ce qu'on peut faire

- **Poser une instru, enregistrer, finir le son.** Glisse une instru dans
  la fenêtre et clique sur **Chanter ici**. Pour partir de ta voix seule,
  choisis **Chanter maintenant**. Dans **Finir**, compare le mix proposé
  avec ta version, garde le résultat et exporte en WAV, en MP3 avec FFmpeg
  ou en pistes séparées calées sur le début.
- **Parler à l'ingénieur IA** : « rends ma voix plus propre », « mets un
  autotune bien calibré », « ma voix est étouffée », « fais ressortir les
  adlibs », « mixe nos deux voix », « fais un mastering propre », « essaie
  un rendu plus mélodique », « propose plusieurs variantes »… Il écoute
  (analyse), décide, règle les effets lui-même ; chaque action a son bouton
  **Annuler**. Après une prise, il propose spontanément des améliorations.
- **Effets sur exemple**. Découpe à l’écoute le passage qui t’intéresse
  et choisis les mots de ta voix à traiter. Le studio propose une
  approximation que tu peux régler ou abandonner.
- **Interface à ta main** : panneaux déplaçables, redimensionnables,
  masquables (mode édition `Ctrl+E`), espaces prêts (Enregistrement,
  Écriture, Mixage, Minimal, À plusieurs)… et l'IA réorganise l'interface
  sur demande (« mets les paroles à droite et agrandis la timeline »,
  « ajoute les réglages d'autotune sous ma piste », « simplifie mon
  interface »).
- **À plusieurs, chacun chez soi** : l'un héberge, les autres collent le
  code d'invitation. Pistes, prises (les fichiers voyagent), paroles,
  réglages, lecture synchronisée et discussion. Chiffré, pair à pair,
  aucun serveur : les projets restent sur vos machines.
- **Micro et retour casque** : le bouton micro de la barre du haut (à côté
  du métronome) choisit le micro et la sortie, montre le niveau du micro
  en direct et règle le retour : *direct* (ta voix telle quelle, le plus
  rapide), *effets en faible latence* (autotune à fenêtre courte, le
  débruiteur s'écarte le temps de la prise) ou *tous les effets*. Petits
  tampons (128 échantillons par défaut, 64 au plus rapide) : quelques
  millisecondes entre le micro et le casque, affichées en direct. La prise
  elle-même est toujours enregistrée brute et traitée en pleine qualité.
- **Une IA qui a la main sur tout** : en plus du son, l'ingénieur lit
  l'état complet du logiciel (micro, sortie, latence, lecture, réglages,
  interface, session, historique, fichiers) et fait tout ce qu'on ferait à
  la main : « quel micro j'ai ? », « utilise le micro USB », « réduis la
  latence », « va à 1:20 », « active le métronome », « passe en mode
  sombre », « sauvegarde », « exporte en WAV 16 bits », « ouvre une
  session »… et peut retoucher n'importe quel détail du projet (fondus,
  clips, paroles, pistes, effets) en une modification annulable.
- **Glisser-déposer** : lâche un ou plusieurs fichiers audio sur une
  piste (ils s'y posent à l'endroit visé, l'un après l'autre) ou sous les
  pistes (chacun devient une nouvelle piste). Pendant le survol, un aperçu
  montre la piste visée, l'emplacement calé sur la grille et le temps.
- **Apparence** (`Projet → Réglages…` ou `Interface → Apparence et
  transparence…`) : thème, couleur d'accent, verre flouté ou tout opaque,
  et l'opacité de chaque partie (fond de la fenêtre, barre du haut,
  panneaux, cartes, menus, pistes) réglable au pourcent, appliquée en
  direct.
- **Paroles** : un carnet de couplets / refrains partagé et lié à la
  timeline.
- **Effets intégrés** : égaliseur, compresseur, noise gate, de-esser,
  débruiteur spectral, réverbe, delay synchronisé, saturation,
  **autotune temps réel** (tonalité, gamme, vitesse, humanisation),
  limiteur, doubleur, largeur stéréo. **Plugins VST3 et CLAP** en plus.

## Les modèles d'IA

L'**ingénieur local** fonctionne sans aucune connexion. Pour des demandes
libres, connecte ce que tu as déjà (Projet ▸ Réglages de l'assistant) :

| Choix | Ce qu'il faut |
| --- | --- |
| ChatGPT (abonnement) | l'outil officiel **Codex CLI** : `codex login` = « Sign in with ChatGPT » ; Awra Studio le pilote (`codex exec`) |
| Claude (abonnement) | **Claude Code** connecté (`claude`) ; Awra Studio le pilote (`claude -p`) |
| Claude (clé API) | une clé Anthropic ; modèle par défaut `claude-opus-5-5` |
| OpenAI (clé API) | une clé OpenAI |
| Modèle local | Ollama, LM Studio, llama.cpp… (API compatible OpenAI, `http://localhost:11434/v1` par défaut) |

Le dialogue dispose d’outils pour l’analyse, les essais, les effets, le mix,
les références et l’interface. Les actions d’écoute audio GPT nécessitent une
clé API OpenAI. Suno se connecte séparément via MCP. Les commandes locales
restent disponibles hors ligne.

## Installer depuis les sources

```sh
git clone https://github.com/MehdiSenhajYnov/AwraStudio
cd AwraStudio
```

Cargo récupère le framework Awra (dépendance git, épinglée) et le compile
avec CMake.

### Fedora (Wayland ou X11)

```sh
sudo dnf install gcc gcc-c++ cmake ninja-build pkgconf-pkg-config \
    wayland-devel libxkbcommon-devel alsa-lib-devel rust cargo
cargo build --release -p awra-studio
./target/release/awra-studio            # ou --demo pour le morceau de démonstration
./packaging/install-linux.sh            # raccourci dans le menu des applications
```

L'audio passe par ALSA, donc par PipeWire sur Fedora (paquet
`pipewire-alsa`, installé par défaut).

### Windows

Avec Rust (MSVC), CMake et Git installés :

```powershell
cargo build --release -p awra-studio
.\target\release\awra-studio.exe
```

Ou depuis Linux, en croisé avec MinGW-w64 (`.cargo/config.toml` est prêt) :

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu -p awra-studio
```

L'exécutable ne dépend que de DLL du système.

## Raccourcis

| Touche | Action |
| --- | --- |
| `Espace` | lecture / pause |
| `R` | enregistrer sur la piste sélectionnée (en crée une au besoin) |
| `Début` | revenir au début |
| `Ctrl+Z` / `Ctrl+Maj+Z` | annuler / rétablir |
| `S` | couper à la tête de lecture (piste sélectionnée) |
| double-clic sur un clip | le couper à cet endroit |
| clic droit sur un clip | couper ici, dupliquer, copier, muet, normaliser, fondus, gain, caler, boucler, déplacer vers une piste, renommer, supprimer |
| clic droit sur la timeline / la règle | coller, tête de lecture, repère, boucle sur la mesure, voir tout |
| glisser un bord de clip / une pastille en haut | rogner / régler le fondu (`Maj` : sans aimanter) |
| `Ctrl+D` | dupliquer le clip (la copie remplace ce qui était dessous) |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | copier / couper / coller le clip à la tête de lecture |
| `Suppr` / `Retour arrière` | supprimer le clip sélectionné |
| `←` / `→` (`Maj` : par mesure) | avancer / reculer d'un temps |
| `Fin` | aller à la fin du morceau |
| `M` | rendre muette la piste sélectionnée |
| `Ctrl+0` | voir tout le morceau |
| `Échap` | désélectionner le clip |
| double-clic sur le volume d'une piste | remettre à 0 dB |
| `Ctrl+molette` | zoom ; `Maj+molette` : défiler dans le temps |
| Glisser sur la règle | dessiner une boucle, tirer ses bords pour l’ajuster, double-cliquer pour la retirer |
| Bouton au-dessus des pistes | boucler le clip sélectionné ou désactiver la boucle |
| double-clic / clic droit sur une piste | renommer, type, couleur, dupliquer, monter / descendre, supprimer |
| `Ctrl+E` | personnaliser l'interface |
| `Ctrl+S` | enregistrer le projet |
| `Ctrl+N` / `Ctrl+O` | nouveau projet / ouvrir un projet |
| `Ctrl+I` | importer de l'audio |
| `Ctrl+,` | réglages |

## Le projet sur disque

Un projet est un dossier `Nom.awra/` : `project.json` (pistes, clips,
effets, paroles, références, variantes) et `assets/` (les fichiers audio,
nommés par leur empreinte BLAKE3 : une prise partagée en session n'est
stockée qu'une fois). Enregistrement automatique toutes les deux minutes
une fois le projet enregistré.

## En images

| Mixage (thème sombre) | L'IA réorganise l'interface | Session à plusieurs |
| --- | --- | --- |
| ![](docs/screenshots/mixage-sombre.png) | ![](docs/screenshots/ia-interface.png) | ![](docs/screenshots/session.png) |

| Glisser un fichier sur une piste | Apparence et transparence |
| --- | --- |
| ![](docs/screenshots/glisser-deposer.png) | ![](docs/screenshots/apparence.png) |

La même interface sous Windows : [docs/screenshots/windows-wine.png](docs/screenshots/windows-wine.png).

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) : comment c'est construit.
- [docs/JOURNAL.md](docs/JOURNAL.md) : le journal de développement
  (décisions, état, pièges).

## Licence

GPL-3.0-or-later, comme Awra 2.
