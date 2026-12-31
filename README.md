<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

# Awra Studio

Un studio musical natif, simple à prendre en main, libre d'aller loin, avec
un studio que **n'importe quelle IA peut piloter en direct** et des
**sessions à plusieurs sans serveur**. Construit en Rust sur le framework [Awra](https://github.com/MehdiSenhajYnov/Awra).

**[Connecter Claude ou une autre IA](docs/AGENTS.md)** ·
**[Créer ton premier refrain](docs/CREATION.md)** · Commence avec la voix, une
instru ou quelques mots. Dans **Créer**, compare les prises, recale une phrase,
essaie un effet d’après un extrait et exporte le résultat. Le guide explique
aussi comment activer l’écoute GPT et connecter Suno.

![Awra Studio piloté par une IA : le panneau Agent IA montre ce qu'elle a fait](docs/screenshots/agent.png)

## Ce qu'on peut faire

- **Poser une instru, enregistrer, finir le son.** Glisse une instru dans
  la fenêtre et clique sur **Chanter ici**. Pour partir de ta voix seule,
  choisis **Chanter maintenant**. Dans **Finir**, compare le mix proposé
  avec ta version, garde le résultat et exporte en WAV, en MP3 avec FFmpeg
  ou en pistes séparées calées sur le début.
- **Laisser une IA piloter** : connecte Claude, Codex, Cursor ou un modèle
  local (MCP, ligne de commande ou HTTP) et demande « mets un autotune
  mélodique », « mixe nos deux voix », « mets les paroles à droite »,
  « exporte en MP3 ». Elle a accès à tout, du mastering au moindre bouton,
  et chaque changement s'annule.
- **L'ingénieur intégré**, sans connexion : chaînes de voix prêtes,
  équilibre du mix, mastering et finition en un clic, d'après des mesures.
- **Effets sur exemple**. Découpe à l’écoute le passage qui t’intéresse
  et choisis les mots de ta voix à traiter. Le studio propose une
  approximation que tu peux régler ou abandonner.
- **Interface à ta main** : panneaux déplaçables, redimensionnables,
  masquables (mode édition `Ctrl+E`), espaces prêts (Enregistrement,
  Écriture, Mixage, Minimal, À plusieurs).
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

## Connecter une IA

```powershell
claude mcp add --scope user awra-studio -- "C:\chemin\vers\awra-studio.exe" mcp
```

Le studio donne la ligne exacte à copier dans le panneau **Agent IA**, ainsi
que celles pour Codex, Cursor, Claude Desktop et les clients HTTP. Depuis un
terminal, `awra-studio ctl help` donne accès aux mêmes outils. Tout est dans
[docs/AGENTS.md](docs/AGENTS.md).

Les boutons d'écoute GPT demandent une clé API OpenAI (Réglages → Agent IA).
Suno se connecte séparément. Tout le reste marche hors ligne.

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

| Mixage (thème sombre) | Session à plusieurs |
| --- | --- |
| ![](docs/screenshots/mixage-sombre.png) | ![](docs/screenshots/session.png) |

| Glisser un fichier sur une piste | Apparence et transparence |
| --- | --- |
| ![](docs/screenshots/glisser-deposer.png) | ![](docs/screenshots/apparence.png) |

La même interface sous Windows : [docs/screenshots/windows-wine.png](docs/screenshots/windows-wine.png).

## Documentation

- [docs/AGENTS.md](docs/AGENTS.md) : piloter le studio avec une IA.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) : comment c'est construit.
- [docs/JOURNAL.md](docs/JOURNAL.md) : le journal de développement
  (décisions, état, pièges).

## Licence

GPL-3.0-or-later, comme Awra 2.
