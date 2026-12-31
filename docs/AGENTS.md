# Piloter le studio avec une IA

N'importe quelle IA capable d'utiliser un terminal ou le protocole MCP peut
prendre la main sur Awra Studio pendant qu'il est ouvert : pistes, effets,
autotune, mix, enregistrement, export, panneaux, thème, menus, dialogues.
Elle agit en direct, sous tes yeux, et chaque changement du morceau s'annule.

## Connecter ton IA

Le panneau **Agent IA** (bouton étincelle en haut) et **Réglages → Agent IA**
donnent les lignes à copier, avec le bon chemin.

| IA | Une seule fois |
| --- | --- |
| Claude Code | `claude mcp add --scope user awra-studio -- "C:\…\awra-studio.exe" mcp` |
| Codex | `codex mcp add awra-studio -- "C:\…\awra-studio.exe" mcp` |
| Claude Desktop, Cursor… | `{"mcpServers": {"awra-studio": {"command": "C:\\…\\awra-studio.exe", "args": ["mcp"]}}}` |
| Un agent avec un terminal | dis-lui de lire `awra-studio ctl guide` |
| Un client HTTP | l'adresse et le jeton affichés dans le panneau |

Demande ensuite ce que tu veux : « mets un autotune mélodique sur ma voix et
baisse l'instru », « passe l'interface en sombre avec le mixeur en bas »,
« exporte en MP3 ». Si le studio est fermé, il s'ouvre tout seul.

## En ligne de commande

```
awra-studio ctl guide                      le mode d'emploi pour l'agent
awra-studio ctl tools [outil]              les outils et leurs paramètres
awra-studio ctl build_vocal_chain track=Voix style=autotune
awra-studio ctl play
awra-studio ctl set_appearance theme=dark accent=orange
awra-studio ctl read panel=mixer           ce qui est à l'écran
awra-studio ctl click text=Exporter
awra-studio ctl drag ref=13 to='{"dy":40}'
awra-studio ctl screenshot file=C:\temp\studio.png
awra-studio ctl batch                      un appel JSON par ligne
```

Un outil, une action ou une commande d'interface s'écrit directement, avec
des `clé=valeur`. Le code de sortie est 0 si l'appel a réussi.

## Ce que l'agent peut faire

1. **Les outils du métier** : analyse, chaînes de voix, équilibre, mastering,
   référence, variantes, éditeur AutoTune, effets et plugins, paroles, Suno.
2. **Les actions de l'application** (`app_action`) : lecture, prises, montage,
   micro, fichiers, export, apparence, session, réglages.
3. **Le projet lui-même** (`apply_ops`) : n'importe quel champ, en une étape
   annulable.
4. **L'interface** (`ui`) : lire l'écran, cliquer, glisser, taper, faire
   défiler, déposer des fichiers, répondre à un sélecteur de fichiers, prendre
   une capture. Les gestes passent par les mêmes fonctions que ta souris et
   ton clavier : un bouton ajouté demain est pilotable sans rien déclarer.

## Garder la main

- L'interrupteur du panneau **Agent IA** coupe l'accès aussitôt.
- Le journal du panneau montre ce que chaque agent a fait, avec un bouton
  pour annuler. L'historique du projet fait la même chose.
- L'adresse n'est joignable que depuis cet ordinateur (`127.0.0.1`), derrière
  un jeton rangé dans `.awra-studio/agent.json` de ton dossier personnel. Les pages
  web sont refusées. Le jeton donne accès à tout le studio : ne le partage pas.
- Le mode d'emploi demande à l'IA ton accord avant de dépenser des crédits
  Suno, d'envoyer de l'audio à OpenAI ou de quitter un projet non enregistré.
  C'est une consigne, pas un verrou : un accès total reste un accès total.

## Le protocole

`POST /v1/call` avec `{"tool": "…", "args": {…}, "client": "nom"}` répond
`{"output", "error", "committed"}`. `GET /v1/tools`, `/v1/guide` et `/v1/ping`
décrivent le service. `POST /mcp` parle MCP. Toutes les requêtes portent
`Authorization: Bearer <jeton>`. Le port est 47800, ou un autre s'il est pris :
`agent.json` donne le bon.
