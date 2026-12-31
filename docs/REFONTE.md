# Awra Studio · De l’idée au morceau

> Depuis le 31 décembre 2026, le chat intégré a été remplacé par l’accès des agents IA ([AGENTS.md](AGENTS.md)). Les passages ci-dessous qui parlent de l’assistant décrivent l’état d’avant.

Proposition de refonte produit et technique, à valider à l’écoute et avec des personnes qui découvrent le studio.

Le [guide de création](CREATION.md) décrit les commandes disponibles dans la version Windows, leurs limites et les vérifications effectuées. Le présent document conserve les objectifs de conception et les critères des essais avec des musiciens.

[Parcours](#2-un-seul-morceau-plusieurs-façons-de-travailler) · [Instru et toplines](#3-composer-dans-lordre-qui-vient) · [Recalage](#4--recale-ma-voix-en-gardant-mon-flow-) · [Références](#5--je-veux-cet-effet-là-ici-) · [IA et Suno](#7-ce-que-lia-doit-pouvoir-entendre-et-faire) · [Awra](#8-faire-progresser-awra-avec-chaque-étape) · [Ordre des travaux](#9-ordre-de-réalisation)

## Le résultat qu’on cherche

Une personne ouvre Awra parce qu’elle a une mélodie en tête. Elle la fredonne avant de la perdre, essaie deux instrus, garde le premier phrasé avec les paroles de la troisième prise, double les fins de phrase comme dans un extrait qu’elle aime et repart avec un refrain qu’elle peut envoyer. Elle n’a eu besoin de connaître ni la tonalité, ni la notion de piste, ni le nom d’un effet. Si elle veut avancer un seul mot ou régler un compresseur, tout reste éditable.

**Le premier jalon est un refrain de 30 secondes que la personne a envie de faire écouter.** Le second est de pouvoir en faire un morceau entier, de le rouvrir le lendemain et d’en modifier un détail sans perdre le reste.

## 1. Ce qui gêne aujourd’hui

Constats tirés du code et des rendus de l’accueil et du projet de démonstration sous Windows. Les difficultés ressenties restent à observer avec des utilisateurs.

Sur l’accueil actuel, on peut lire « Finaliser » et « Voix étouffée » avant même d’avoir chanté. Pour enregistrer une idée à cet instant, il faut reconnaître un petit disque dans la barre du haut. La première modification à tester est de donner cette place à « Chanter maintenant » et de réserver les suggestions de mix au moment où il y a quelque chose à écouter.

| Aujourd’hui | Conséquence | Décision proposée |
|---|---|---|
| L’[accueil dans la timeline](../app/src/ui/timeline.rs) propose d’importer une instru ou d’essayer la démo. Le premier fichier déposé hors piste est traité comme une instru. | Un mémo vocal ou une référence peut partir au mauvais endroit. | Proposer de chanter immédiatement. Pour un dépôt ambigu, permettre de choisir « Instru », « Ma voix » ou « Exemple à écouter ». |
| Le [panneau IA](AGENTS.md) propose six demandes fixes. Les [effets, pistes et messages](screenshots/ia-finaliser.png) se disputent l’attention. | Il faut déjà savoir quoi demander et où regarder. | Une action principale selon ce qui est sélectionné. Les réglages s’ouvrent à la demande. |
| Une [prise](../app/src/studio.rs) devient un clip sur une piste. Les [variantes](../crates/studio-core/src/model.rs) sauvegardent un mix. | Essayer trois mélodies et garder une phrase de chacune demande du montage. | Regrouper les essais d’un même passage et rendre le choix de chaque phrase réversible. |
| Le [calage actuel](../app/src/edit.rs) déplace le début du clip sur une mesure. | Un silence avant le premier mot ou un retard au milieu du refrain fausse le résultat. | Identifier le départ des phrases, puis corriger localement si nécessaire. |
| Au-delà de 70 s, [l’analyse de référence](../app/src/aihost.rs) prend 60 s au milieu. Le [rapprochement sonore](../crates/studio-analysis/src/reference.rs) utilise notamment la largeur stéréo globale pour suggérer un doubleur. | L’effet voulu peut être hors de la fenêtre ou provenir des instruments. | Choisir le passage source, la caractéristique à reprendre et la destination. Faire écouter une hypothèse. |
| La sauvegarde périodique concerne les projets déjà enregistrés. | Une idée captée avant de donner un nom au projet est particulièrement fragile. | Créer un brouillon local dès la première action utile. Sécuriser chaque prise à l’arrêt. |

Conserver le moteur natif, les prises brutes, les transactions annulables, le graphe commun à l’écoute et à l’export, les effets, les plugins, les paroles et la collaboration. La refonte porte sur la manière de créer et sur les opérations musicales qui manquent.

## 2. Un seul morceau, plusieurs façons de travailler

### Avant la première note

- **Chanter maintenant** ouvre le micro et permet de garder une idée sans instru. L’enregistrement démarre sur une action explicite. Aucun compte, nom de fichier ou tempo à saisir.
- **Ajouter une instru** ouvre les fichiers, les instrus récentes et, si connecté, le catalogue personnel Suno. Le glisser-déposer reste disponible.
- **Créer une instru** accepte des mots, une mélodie fredonnée, un rythme tapé ou une construction manuelle.
- Les brouillons récents se reconnaissent à leur nom, leur date et un extrait écoutable. Un morceau de démo permet d’essayer les gestes sans micro.

### Une fois dans le morceau

En haut, garder toujours aux mêmes endroits **Écouter**, **Enregistrer**, **Annuler** et **Exporter**. Au centre, montrer le morceau par parties nommées et écoutables. En dessous, afficher la voix et l’instru du passage actif. Après sélection, afficher le nom de la cible, par exemple « Ma voix · Refrain 2 · cette phrase ». Si la structure est incertaine, proposer « Passage 1 » et permettre de le renommer ou de redéfinir ses bords.

| Ce que je fais | Action mise en avant | Autres gestes à proximité |
|---|---|---|
| J’écoute l’instru | Chanter ici | Répéter ce passage, écrire mes paroles |
| Je viens de chanter | Me réécouter | Réessayer, garder ce passage |
| Je sélectionne une phrase | Améliorer ma voix | Me recaler, changer le son, refaire cette phrase |
| Je compare un changement | Garder | Original, ajuster, abandonner |
| J’écoute le morceau entier | Préparer une version à partager | Réorganiser, entendre sur différents systèmes, exporter les pistes |

Trois accès à la même opération. Un bouton pour la demande fréquente, une consigne écrite ou dictée pour le détail, les réglages complets pour le contrôle. « Afficher les pistes » déplie l’éditeur actuel au même endroit et au même instant. Garder les raccourcis, le mixeur, le dock personnalisable et la session à plusieurs. L’utilisateur peut rester dans cette vue.

Les actions importantes ont un libellé et une cible généreuse. Aucun geste essentiel réservé au survol, au clic droit ou au glisser-déposer. Prévoir navigation au clavier, contraste élevé, agrandissement du texte, retour visuel du décompte et messages d’erreur avec un geste de récupération. Distinguer visiblement le micro de dictée du micro qui enregistre la chanson.

### La règle d’écoute

Sur une modification du son, faire tourner le même passage avec une courte amorce. Basculer entre l’original et l’essai à volume perçu comparable, sans repartir au début. Afficher « Garder », « Ajuster » et « Revenir à l’original ». Après validation, une seule annulation restaure tout le changement. À l’export et au réglage du niveau final, permettre aussi d’entendre le vrai niveau de sortie.

## 3. Composer dans l’ordre qui vient

### Quand on a déjà une instru

Lancer l’écoute dès que possible. Analyser en arrière-plan le tempo, le premier temps, les variations, la tonalité et les parties répétées. Ne pas bloquer l’enregistrement sur cette analyse. Si l’intro est libre, permettre de marquer « Le rythme démarre ici » ou de taper le rythme. L’utilisateur peut verrouiller ses repères.

### Quand on part de zéro

1. **Décrire**. « Piano triste, batterie qui arrive au refrain, assez de place pour une voix grave. » Proposer des exemples sonores si les mots manquent.
2. **Fredonner**. Conserver la mélodie comme piste guide. Essayer une base compatible avec sa vitesse et sa tonalité. Distinguer « accompagner ma mélodie » de « reprendre ma mélodie dans l’instru ». Si le générateur s’écarte de l’idée, garder la prise guide et proposer un autre accompagnement.
3. **Construire soi-même**. Commencer par un rythme, une basse ou des accords. Ajouter des boucles compatibles, jouer des notes sur un clavier simple ou placer les coups sur une grille. Permettre l’édition des notes, l’import MIDI et les instruments virtuels par étapes. Un accompagnement local simple doit rester possible hors ligne.
4. **Comparer dans le contexte**. À chaque fois que la voix existe, la faire entendre sur les deux propositions. Préparer une copie de travail avec les repères compatibles. Si les accords ou la structure divergent, le signaler et proposer un autre passage. Ne jamais modifier la voix d’origine pour faire passer une proposition.
5. **Affiner**. « Garde le piano, enlève la batterie sur les deux dernières mesures. » Avec des pistes séparées, effectuer un montage précis. Avec une stéréo seule, proposer une séparation ou une nouvelle version en indiquant que d’autres éléments peuvent changer.

### Quand on cherche une topline

- Choisir un passage à l’oreille avec « Début ici » et « Fin ici », ou sélectionner le refrain détecté. Lancer « Essayer des mélodies ». Le décompte est audible et visible, même au début du morceau.
- Laisser l’instru tourner. À chaque tour, garder une prise séparée, avec ses respirations et ses débords. Un seul essai au premier plan. Une étoile pendant le chant conserve l’idée sans interrompre la prise.
- À l’arrêt, proposer « 1, 2, 3 » au même endroit dans l’instru. L’utilisateur peut épingler une prise guide, chanter par-dessus, conserver le début de la 1 et la fin de la 3, puis refaire un mot avec un peu de contexte avant et après. Les raccords ont des fondus courts ajustables.
- Accepter les « la la la ». Afficher les paroles si elles existent, puis proposer un alignement des mots modifiable. Toujours permettre la sélection par l’audio seul. À la demande, essayer une autre fin mélodique ou une harmonie sur un son guide distinct.
- Pendant la prise, offrir « M’entendre », « Plus de voix » et « Plus d’instru ». Si le retour est trop tardif, alléger les effets de contrôle. Toujours enregistrer le signal brut. En cas de silence ou de saturation, proposer le bon périphérique ou un essai guidé et conserver ce qui a été capté.

## 4. « Recale ma voix en gardant mon flow »

Le bouton s’appelle **Me recaler**. Il agit sur la sélection visible et produit un essai. Si la personne a déjà fredonné le bon rythme, **Suivre cette prise** devient la meilleure indication de son intention. Elle peut aussi taper le rythme ou laisser Awra proposer un placement d’après l’instru.

| Problème entendu | Traitement envisagé | Protection |
|---|---|---|
| Toutes les prises sont en retard avec un casque donné | Mesurer le retard de la chaîne entrée/sortie quand c’est possible, mémoriser par configuration et contrôler la compensation existante. | Éviter la double compensation. Ne pas déduire le retard matériel d’un seul chant. |
| La phrase démarre tard, puis reste en place | Déplacer le groupe de mots d’un bloc. | Garder le débit, les silences utiles et les respirations. |
| Quelques syllabes décrochent | Comparer les attaques avec les repères musicaux ou une prise guide. Placer quelques points d’ancrage, étirer les zones adaptées sans changer la hauteur. | Borner les déformations, protéger consonnes et attaques, réécouter les jonctions. |
| Le flow est volontairement en arrière, syncopé ou ternaire | Estimer le placement récurrent de la voix et corriger les écarts autour de ce placement. | Garder le balancement. Permettre de verrouiller un mot ou de déplacer un repère. |
| Deux intentions paraissent plausibles | Faire écouter deux placements courts, ou proposer « Tape le rythme de cette phrase ». | Garder intactes les zones incertaines. Aucun recalage forcé. |

Commencer par **Naturel**. Un curseur va de « Garder mon débit » à « Très calé ». **Corriger les notes** reste indépendant. Si la prise est déjà en place, le logiciel peut simplement le dire. Dans la vue détaillée, montrer les points déplacés et permettre de restaurer un seul mot.

Développer d’abord le déplacement global et par groupes avec raccords. Tester ensuite l’étirement local hors temps réel, avec préécoute calculée et mise en cache. Évaluer sur chant tenu, rap rapide, triolet, départ avant le temps, contretemps, adlibs, tempo variable et pistes avec repisse. Comparer à l’aveugle l’original et l’essai avec l’artiste. Une distance plus faible à la grille ne suffit pas à valider le résultat.

## 5. « Je veux cet effet-là, ici »

**Exemple complet** — Le morceau de référence contient un doublage entre 1 min 12 et 1 min 18. Je le veux uniquement sur les deux derniers mots de chaque phrase du deuxième refrain.

1. Dans « Changer le son », choisir **Prendre un exemple**. Ouvrir un fichier dans un lecteur distinct. La référence reste hors mix et hors export.
2. Écouter en boucle, poser le début et la fin par deux boutons ou deux poignées. Garder le lien vers la source et les bornes, sans découper le fichier original.
3. Choisir ce qui plaît à l’oreille parmi deux ou trois hypothèses, par exemple « La voix se dédouble », « Le dernier mot se répète », « La voix devient plus lointaine ». Autoriser « Je ne sais pas, fais-moi écouter » et une consigne libre.
4. Montrer la destination indépendamment de la source. Accepter « ici », une phrase surlignée, une zone de la forme d’onde ou « tous les refrains ». Préécouter sur **ma** voix avec l’instru. Si l’alignement des mots est douteux, laisser ajuster les deux bords.
5. Pour le doublage, proposer un double discret, un double large ou **Chanter une vraie deuxième voix**. Pour cette dernière, faire entendre la prise guide et proposer d’aligner la nouvelle prise sur elle. Ne pas recycler la voix de la référence.
6. « Un peu moins large, et laisse le premier mot tout seul. » Le système modifie l’essai actif. À la validation, garder la recette réutilisable dans « Mes sons » et les réglages manuels.

Un morceau mixé peut masquer l’origine d’un effet. Comparer le passage à ce qui le précède si la personne autorise ce contexte, analyser si utile une voix séparée, puis confronter les hypothèses au rendu sur la voix cible. Annoncer une approximation quand plusieurs chaînes sont plausibles. Ne pas prétendre avoir identifié le plugin d’origine.

**Autotune et autres effets.** Proposer « Naturel », « Mélodique », « Très marqué » avec une intensité et un bouton de comparaison. Estimer la gamme sur l’instru, permettre de corriger les notes cibles et de protéger un glissé. Pour les autres commandes, préférer des gestes audibles comme « rapprocher », « adoucir les S », « élargir », « répéter la fin ». Exposer ensuite les réglages réels. Préserver les effets déjà posés et les choix verrouillés. Sur une fin de mot, laisser mourir l’écho sans envoyer les mots suivants dans l’effet.

## 6. Passer du refrain à un morceau terminé

- **Arranger** par blocs écoutables. Dupliquer un refrain, raccourcir l’intro, ajouter une transition, déplacer un couplet avec paroles, prises et effets. Demander si une retouche concerne cette occurrence ou toutes les répétitions quand la cible est ambiguë.
- **Habiller** avec des doubles, réponses, harmonies, silences et montées. Chaque proposition est une couche indépendante, réglable et désactivable. Permettre une reprise chantée à la place du guide.
- **Mixer** avec « J’entends mal les mots », « Garde les basses », « Rapproche ma voix ». Protéger les passages validés et comparer à niveau égal. Prévoir une écoute mono et une simulation de petit haut-parleur clairement identifiée.
- **Finir** par « Écouter la version finale ». Vérifier le début, les fins de réverbération, les crêtes et les fichiers manquants. Proposer « Fichier léger à envoyer » avec encodage à ajouter, « Haute qualité » en WAV et « Pistes séparées » alignées. Montrer le dossier de sortie et permettre de réécouter le fichier exporté.
- **Reprendre ou collaborer**. Nommer une version, retrouver une ancienne prise, inviter depuis les options du morceau. Les essais restent privés jusqu’à validation ou partage explicite. À la réouverture, retrouver les médias utilisés sans dépendre d’une URL temporaire.

## 7. Ce que l’IA doit pouvoir entendre et faire

L’assistant reçoit la cible, la consigne et les choix à préserver. Il peut demander une écoute de la voix brute, de la voix traitée, de l’instru, du mélange ou d’un exemple. L’application prépare uniquement les extraits utiles. Elle affiche ce qui va quitter la machine et vers quel service. Un refus laisse disponibles les gestes locaux. Aucun envoi de prise, de référence ou de voix d’un collaborateur par défaut.

| Responsable | Travail | Vérification |
|---|---|---|
| Moteur et analyse locale | Lire, mesurer, repérer, traiter, préécouter et exporter. | Même rendu pour l’aperçu validé et l’export, à réglages et format égaux. Aucune attente réseau dans le traitement du micro. |
| Modèle capable d’écouter, dont Astra si le mode de connexion le permet | Entendre l’exemple et la cible, comprendre « le truc qui répond à la fin », proposer des gestes disponibles, réécouter le résultat. | Tester chaque connexion avec de vrais extraits. Indiquer clairement si le modèle reçoit du son ou uniquement des mesures. |
| Suno via MCP | Générer des instrus, explorer des variantes, récupérer des repères musicaux et éventuellement des pistes séparées sur les contenus compatibles. | Vérifier les fonctions accessibles au compte, le retour audio exploitable, les coûts et le comportement en cas d’interruption. |
| Personne qui crée | Choisir le geste, comparer à l’oreille, modifier, verrouiller ou rejeter. | Le parcours courant peut se faire sans écrire une seule instruction à l’IA. |

### Deux essais techniques à faire dès le départ

**Écoute audio.** Les [fournisseurs de l’assistant](../crates/studio-ai/src/tools.rs) et le [pont de l’application](../app/src/aihost.rs) utilisent actuellement du contexte, des outils et des mesures. Vérifier séparément le chemin des octets audio pour chaque connexion. Préparer deux extraits d’une même phrase avec des traitements différents et des noms neutres. Inverser les extraits, puis vérifier si le modèle localise et distingue l’effet. Tester aussi une phrase sèche. Si l’écoute est indisponible, garder l’analyse locale, la sélection d’extrait et les recettes à essayer.

**Suno.** Les outils disponibles dans la session de développement exposent notamment la création instrumentale, l’analyse de clips, l’écoute sur question, la séparation et le téléchargement sous conditions. La connexion de l’application à un compte utilisateur reste à construire et à tester. Vérifier en priorité la possibilité de récupérer un fichier réutilisable dans un projet. Prévoir un connecteur avec connexion explicite, état de la tâche, coût visible avant dépense, reprise sans double facturation et récupération après redémarrage. Distinguer « arrêter d’attendre » et « annuler la génération ». Vérifier le format et les éventuels crédits de téléchargement. Les repères reçus peuvent être partiels. L’import classique et la création locale restent disponibles.

### Les changements à apporter au cœur du studio

| Zone | Évolution proposée |
|---|---|
| `studio-core` | Représenter les sélections source et cible, sections, groupes de prises, choix par phrase, carte des temps, ancrages de recalage et effets locaux. Garder les positions audio en secondes et relier les repères musicaux au temps réel. Distinguer les versions complètes des variantes de mix. |
| `studio-engine` | Décompte au départ, enregistrement continu sur plusieurs tours, repères précis de chaque passage, récupération des prises interrompues, profils de latence par périphérique et configuration. |
| `studio-analysis` | Séparer l’estimation du tempo de la localisation des temps. Détecter attaques, pauses, phrases et notes, avec un degré de confiance. Ajouter l’association facultative aux paroles et à une prise guide. |
| `studio-dsp` | Ajouter raccords, étirement local qui préserve la hauteur, automation et effets ciblés. Commencer par des couches traitées hors ligne si nécessaire. Vérifier les transitions, la latence des effets et les queues. |
| `studio-ai` | Donner aux boutons et à l’IA les mêmes actions délimitées. Produire un essai à partir d’une version donnée, le mesurer, le faire écouter et valider en une transaction. Intégrer les connecteurs selon leurs capacités réelles. |
| `app` | Orchestrer l’accueil, les brouillons, la sélection commune, les contrôles d’écoute, les suggestions contextuelles et la vue détaillée. Signaler une cible modifiée pendant un calcul et proposer de recalculer. |
| `studio-collab` et plugins | Synchroniser les choix validés et les médias nécessaires. Prévoir un rendu audio de secours pour un effet absent chez un collaborateur. Vérifier l’état des plugins et les écarts entre préécoute et export. |

Ouvrir les anciens projets avec des valeurs par défaut et tester la migration sur copies. Séparer les originaux, les choix éditables et les rendus temporaires reconstruisibles. Un essai ne doit ni écraser un montage concurrent ni ajouter une entrée d’historique à chaque mouvement de curseur.

## 8. Faire progresser Awra avec chaque étape

**Règle de développement.** Pour tout défaut d’interaction, de rendu, d’accessibilité ou de performance, chercher une reproduction minimale dans Awra. Si un autre logiciel peut rencontrer le même problème, le corriger dans le framework avec un test. Toute nouvelle capacité générique rejoint son API publique. Awra Studio compose ces outils et porte les décisions musicales.

Le 23 décembre 2026, la dépendance du [workspace](../Cargo.toml) est passée de `56e84918` à [`3422d4e`](https://github.com/MehdiSenhajYnov/Awra/commit/3422d4ea08327fdd924ebd472554262bf47c25cc), soit 28 commits supplémentaires. À cette date, cette révision de `dev` contient tout `main` et six commits de plus. Studio utilise une révision précise, donc modifier le dépôt voisin ne change pas automatiquement sa compilation.

Pour les évolutions suivantes, mesurer les problèmes sur la révision livrée puis sur la branche de développement. Tester localement les deux projets ensemble, puis épingler une révision publiée et validée dans le manifeste et le verrou Cargo. Garder les chemins propres à une machine hors du dépôt.

| Besoin dans Studio | Travail à faire dans Awra | Ce que conserve Studio |
|---|---|---|
| Choisir six secondes dans un fichier | Étendre `WaveformView`, qui expose déjà la position et un marqueur éditable. Ajouter deux bornes, déplacement de l’intervalle, focus distinct, réglage clavier, libellés accessibles, aperçu et validation. Examiner la réutilisation de la vue temporelle de `Timeline`. | Décodage, lecture en boucle, sens musical de la sélection, extraction audio, déclenchement de l’analyse. |
| Sélectionner une phrase ou revoir une prise | Réutiliser les contrôles de sélection et les collections. Corriger dans Awra les problèmes de focus, navigation, défilement et mise à l’échelle observés avec une reproduction. | Alignement des mots, choix des essais, rythme, harmonie, rendu des raccords. |
| Utiliser l’accueil sans souris et passer aux réglages | Employer de vrais boutons Awra, les rôles accessibles et `Dock`. Compléter au besoin la gestion du focus et du redimensionnement dans le framework. | Contenu des actions, hiérarchie visuelle du morceau et choix de la vue. |
| Garder une lecture fluide sur de longs projets | Mesurer le coût du dessin et des interactions. Corriger dans Awra les invalidations inutiles ou les problèmes d’entrée reproductibles hors du studio. | Cache de crêtes audio, nombre de pistes visibles, calculs audio et dessin musical multipiste. |

**Premier apport recommandé à Awra** — la sélection d’intervalle dans `WaveformView`. La faire fonctionner dans un exemple autonome sans dépendance au studio. Tester les bords, le croisement des poignées, l’annulation par Échap, le changement de durée, une durée nulle, les anciens usages à un marqueur et le clavier seul. Suivre le guide de contribution du framework pour l’API C dans `include/awra/awra.h`, l’implémentation dans `src/media.c`, la régénération de `awra-sys`, l’enveloppe Rust sûre et les contrôles visuels. Vérifier clair, sombre, contraste élevé, échelles 1 et 2, Windows et Linux.

## 9. Ordre de réalisation

Chaque lot se termine par un parcours que quelqu’un peut essayer. Les travaux incertains démarrent tôt sous forme de petits tests. Ne pas attendre la disponibilité d’un service externe pour améliorer l’enregistrement.

| Lot | Démonstration attendue | Condition de passage |
|---|---|---|
| 0 · Observer et lever les risques | Faire essayer l’actuel. Prototyper le choix d’un extrait dans Awra. Tester l’écoute réelle, le retour d’une génération dans le projet et la qualité d’un recalage sur quelques phrases. | Lister ce qui fonctionne localement, ce qui requiert un compte, ce qui doit rester expérimental et les gestes qui bloquent les débutants. |
| 1 · Un premier refrain | Ouvrir, chanter ou importer, refaire trois essais en boucle, écouter, activer un autotune, annuler, exporter et rouvrir. | Aucune piste à préparer, aucune prise perdue, aucun compte requis. |
| 2 · Garder les meilleures phrases | Assembler deux prises, refaire une phrase, comparer à niveau égal et appliquer un effet local. | Retour à chaque original et sauvegarde fidèle du montage. |
| 3 · Recaler la voix | Corriger un retard global, puis un groupe de mots, puis suivre une prise guide. Déployer l’étirement local seulement après validation sonore. | La phrase décalée est améliorée à l’oreille. Un contretemps volontaire et les passages verrouillés restent intacts. |
| 4 · Partir d’un exemple | Délimiter un extrait avec Awra, retrouver un doublage et le placer sur deux mots de la cible. | La référence reste inaudible dans l’export. L’effet est ajustable et les autres phrases restent intactes. |
| 5 · Créer l’instru | Décrire ou fredonner une idée, comparer deux bases sous la voix, conserver une version locale. Développer aussi la construction par boucles puis par notes. | Un projet validé reste lisible hors ligne. Une panne réseau ou une génération ratée ne bloque pas la prise. |
| 6 · Finir et partager | Passer du refrain au morceau, éditer les détails, inviter, mixer, exporter une version légère ou des pistes séparées. | Rouvrir un ancien projet et un nouveau, retrouver la même version, annuler et vérifier le rendu final. |

Le connecteur Suno peut avancer dès le lot 0 et être proposé plus tôt si l’aller-retour est fiable. Les lots 3 et 4 s’appuient tous deux sur la sélection et la préécoute du lot 2.

## 10. Comment savoir si c’est vraiment simple

Première vague proposée avec cinq personnes qui n’ont jamais utilisé de logiciel musical, dont des personnes peu à l’aise avec l’ordinateur, puis des chanteurs et producteurs expérimentés. Observer sans expliquer les commandes. Rejouer les mêmes consignes après chaque itération. Les chiffres ci-dessous sont des objectifs de conception à tester.

| Consigne donnée à la personne | Critère visé |
|---|---|
| « Chante une idée et fais-la-moi écouter. » | Première voix réécoutée en moins d’une minute sur un poste avec micro fonctionnel. Mesurer à part le temps des autorisations système. |
| « Essaie trois fins, garde ta préférée, puis retrouve la première. » | Au moins quatre débutants sur cinq le font sans aide. Chaque prise reste disponible après réouverture. |
| « Cette phrase part en retard. Remets-la en place sans perdre ton style. » | Une action pour entendre la proposition. Comparaison à l’aveugle et contrôle de passages déjà bien placés. |
| « Je veux ce double sur ces deux mots seulement. » | Au moins quatre sur cinq distinguent seuls l’extrait source et la destination. Contrôler le rendu hors de la zone, en tenant compte des queues d’effet. |
| « Fais-moi écouter ton refrain sur mon téléphone. » | Au moins quatre sur cinq trouvent et réécoutent le fichier produit en moins de cinq minutes à partir d’une instru disponible et d’une idée prête. |
| « Je veux régler moi-même le délai et annuler uniquement cette modification. » | Un utilisateur expert conserve la sélection, les autres effets, son montage et ses raccourcis. |

Tester aussi un micro absent, un casque à forte latence, une mauvaise estimation de tonalité, un extrait ambigu, un service indisponible, un disque plein et une fermeture inattendue. Relever les hésitations, les erreurs de cible, les retours arrière et les moments où la personne doit demander un mot technique. Corriger ces points avant d’ajouter de nouvelles suggestions.
