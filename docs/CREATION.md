# Ton premier refrain dans Awra Studio

## Se repérer

**Espace** lance la lecture. Appuie à nouveau pour revenir au point de départ, même après plusieurs tours de boucle. **Maj + Espace** met la lecture en pause sur place. À la reprise, cette position devient le nouveau point de départ. Dans AutoTune, **Arrêter** revient au départ et **Ⅱ** garde la position. **Début** ramène le curseur à zéro.

L’onglet souligné indique où tu travailles. Dans **Instru** et **Ma voix**, la ligne **Outils** change ce qui s’affiche dans l’onglet. Les titres en capitales regroupent les commandes. Dans **Chanter**, le bouton **Enregistrer** lance la prise. Les boutons **Voix** et **Instru** à côté de l’icône de dossier ouvrent un fichier.

Sur une piste, survole **M** pour couper le son, **S** pour écouter en solo et **R** pour enregistrer. Le libellé sous le nom indique ce qui se passera au clic. Double-clique sur la réglette de volume pour revenir à 0 dB. Clique sur le nom pour sélectionner la piste et utilise Ctrl + clic pour en grouper plusieurs.

## Le chat et le son

**Chat** envoie ton message à l’assistant. **Idées** ajoute un exemple à ton brouillon. Relis-le avant d’envoyer. **Options** regroupe le modèle et son effort de raisonnement pour Codex, ainsi que la disposition du chat. Le profil se change en haut du fil.

La ligne **Contexte** résume la durée et les pistes. Survole-la pour lire les noms longs. Le choix **Tout le morceau** étend la durée des analyses locales. Il ne donne aucun droit supplémentaire sur les fichiers. L’analyse peut mesurer les pistes isolément, même si certaines sont coupées dans le mix.

Pour une écoute audio, ouvre **Audio**, écris une question et clique sur **Mix**. Ce clic envoie à OpenAI jusqu’à 25 secondes du passage, avec les effets, les solos et les sourdines du rendu. Sans zone active pour le chat, le studio prend le début de l’essai actif ou du morceau. Retire les solos pour entendre l’ensemble. La réponse est un diagnostic et tu peux demander des modifications dans **Chat**. Une clé API OpenAI séparée est nécessaire. Le compte ChatGPT utilisé pour le texte reste indépendant.

## Choisir un instrument

Dans **Instru → Sons**, choisis une famille et un son. **Écouter** joue une courte phrase en boucle sans ajouter de piste. **Rejouer mon chant** reprend les notes estimées sur les prises sélectionnées. **Doux**, **Brillant** et **Octave basse** relancent chacun une version de la mélodie avec le timbre choisi. Compare avec l’original, puis applique la version que tu préfères. Un nouvel essai remplace la préécoute précédente.

**Jouer un MIDI** interprète le fichier avec le timbre sélectionné. **+ Audio ou SF2** importe une banque SoundFont ou un échantillon de 60 secondes maximum. Le studio copie le fichier dans la bibliothèque locale. Un échantillon se joue par transposition depuis le do central (note MIDI 60 par défaut). Le rythme et le timbre changent avec la hauteur. Privilégie un son court et isolé. Les kits de batterie suivent la hauteur des notes MIDI pour choisir les percussions.

La banque [GeneralUser GS de S. Christian Collins](https://github.com/mrbumpy409/GeneralUser-GS) fournit 274 programmes mélodiques et bruitages ainsi que 13 kits de batterie. Sa licence est fournie dans GeneralUser-LICENSE.txt. Dix sons de synthèse complètent cette banque. Les pistes créées sont des rendus audio. Pour modifier la partition ou le timbre, relance une version à partir de la voix ou du MIDI.

## Dessiner la justesse d’une prise

Sélectionne la voix ou une boucle, puis ouvre **Ma voix → AutoTune**. L’analyse se fait sur ton ordinateur. **Notes cibles** s’ouvre en premier. L’orange suit ta voix et le bleu indique la note visée. L’intensité et le temps de correction déterminent à quel point la voix s’en rapproche.

Maintiens **Maj** et glisse sur la règle pour délimiter une zone. **Réinitialiser la sélection** restaure les notes détectées et retire les variations locales d’intensité. **Notes seules** et **Intensité seule** permettent de choisir. Les réglages globaux restent en place. **Ctrl + Z** annule le geste.

Chaque segment détecté a deux points bleus, au début et à la fin. Ils sont initialement à la même hauteur. Glisse la fin pour faire monter ou descendre la note sans modifier la suivante. Les silences restent libres. Les anciennes courbes manuelles sont conservées. **Points automatiques** permet de les remplacer par les paliers détectés, avec annulation possible.

1. Clique sur la ligne de la note voulue au moment choisi. Glisse le point verticalement pour changer de demi-ton, horizontalement pour déplacer la transition. Un clic droit retire le point.
2. Place un deuxième point. Sélectionne le premier et règle **Vers la suite**. **Palier** garde la note jusqu’au point suivant. **Linéaire** et **Lisse** créent un glissement. L’accélération et la décélération changent le départ et l’arrivée du glissement.
3. Le dernier point agit jusqu’à la fin du bloc chanté qui le contient. La correction automatique reprend ensuite. La transposition est limitée à une octave dans chaque direction. Glisse sur la forme d’onde sous les notes pour écouter un mot en boucle.
4. Si tu changes de piste ou de boucle, le brouillon reste sur la prise indiquée. **Ouvrir la sélection** permet de travailler ailleurs. Utilise **Reprendre un brouillon** ou rouvre la même voix et la même zone pour retrouver les points. Si tu modifies les clips sources ou l’effet AutoTune, annule cette modification pour reprendre le brouillon initial. Les brouillons restent en mémoire pendant la session. Clique sur **Appliquer** avant de fermer le projet.

Dans les trois vues, clique sur la règle graduée juste au-dessus du graphe ou glisse dessus pour revenir sur un mot. La tête de lecture suit le temps du projet en minutes, secondes et centièmes. Si tu as isolé un segment dans l’éditeur, la lecture reste dans ce segment. Le geste ne crée aucun point et ne modifie pas la boucle.

ChatGPT peut lire les notes chantées et les points du brouillon, régler la hauteur, le dosage et les transitions, découper les blocs, déplacer la lecture, préparer un essai et annuler ses retouches. Demande « Entre 16 et 18 secondes, glisse vers un La, puis fais-moi écouter sans appliquer ». Une mesure du signal ne signifie pas que ChatGPT a reçu le son. Les commandes générales des panneaux sont disponibles en mode **Tout le morceau**. La sélection protégée autorise les retouches AutoTune sur un brouillon entièrement inclus dans le passage.

**Ctrl + Z** annule la dernière retouche AutoTune, même si tu as changé d’onglet. **Ctrl + Maj + Z** ou **Ctrl + Y** la rétablit. Les flèches en haut du studio suivent le même historique. Après **Appliquer**, la correction se retrouve dans l’historique du projet.

Dans les trois vues, place le pointeur sur un mot et utilise **Ctrl + molette** pour zoomer autour de ce mot. Une fois la vue agrandie, la **molette seule** déplace le passage visible dans le temps. Le défilement horizontal du pavé tactile fonctionne aussi. Quand toute la zone est visible, la molette seule fait défiler le panneau.

La miniature montre le passage analysé. Déplace son cadre violet ou clique ailleurs pour parcourir la prise. **Cadrer** agrandit la sélection. **Tout voir** ou un double-clic dans la miniature rétablit la vue complète sans toucher aux corrections. Pour travailler au-delà de la zone analysée, élargis la boucle avant l’analyse.

1. Lance **Écouter**. Choisis **Solo** pour entendre la voix avec ses effets ou **Projet** pour conserver le mix. **Correction ON/OFF** permet de comparer sans changer les réglages enregistrés. Cette écoute concerne l’Autotune intégré.
2. Ajuste **Intensité globale** et **Temps de correction**. Une valeur courte en millisecondes accroche rapidement les notes. Une valeur longue laisse davantage de place aux transitions.
3. Dans **Intensité**, clique dans la grille violette pour poser un point de dosage. Glisse horizontalement pour le déplacer dans le temps et verticalement pour régler son niveau. Un clic sur le chant ajoute un point au niveau courant. Choisis **Vers le suivant** pour modifier la transition. **Palier** garde la valeur jusqu’au point suivant. **Bézier** affiche deux poignées orange à déplacer verticalement. Leurs positions horizontales restent au tiers et aux deux tiers du segment.
4. Glisse sur le chant ou la forme d’onde pour boucler un mot. Le curseur **Segment** remplace l’intensité globale sur ce passage. Le niveau du point multiplie cette intensité. Par exemple, un point à 50 % sur un segment à 80 % donne 40 % de correction avant le réglage de la note. La surface violette indique ce produit. **Tout le passage** étend la lecture sans supprimer les retouches.
5. Pour modifier les notes automatiques, ouvre **Blocs de notes**. Les points de **Notes cibles** ont priorité sur les blocs. Déplace un bloc vers le haut ou le bas, ou utilise **− 1** et **+ 1**. Le curseur de la note multiplie la correction. **Couper ici** permet d’isoler une syllabe. Reviens dans **Notes cibles** pour les points clés de hauteur.
6. Clique sur **Appliquer** pour garder les modifications. La sélection du lecteur, le solo et la désactivation temporaire restent privés. **Fermer l’essai** arrête la préécoute et conserve le brouillon en mémoire.

Les corrections restent aux secondes du projet si tu déplaces un clip. Rouvre la même boucle pour retrouver exactement ses points. Si tu élargis la sélection à plusieurs courbes, le studio reconstruit leur intensité par pas de 20 ms et reprend un temps de correction commun. Écoute avant de valider. Les accords et les voix superposées rendent la détection de hauteur moins fiable.

## Régler sa voix

Dans **Ma voix → Banque**, sélectionne une chaîne vocale ou un effet puis **Essayer sur ma voix**. Les flèches indiquent l’ordre des traitements. Quand la chaîne contient l’autotune intégré, ajuste **Correction**, **Vitesse** et **Naturel** en écoutant la boucle. Le studio prend la tonalité du projet quand elle est connue et passe en chromatique sinon. **Mémoriser** enregistre les réglages dans **Mes sons**. Réutiliser le même nom remplace le preset. **Appliquer** valide l’essai sur le morceau.

## Demander un son à GPT

- « Rejoue les notes de cette boucle avec un sax alto doux. Garde ma voix. »
- « Crée une basse 808 à partir du synthé, raccourcis le relâchement et mémorise-la sous Basse courte. »
- « Fais une chaîne avec une correction rapide, une compression douce et un écho discret. Garde la tonalité du projet. »
- « Cherche SnapTune, installe-le et fais-moi écouter une correction naturelle sur le couplet. »

La recherche publique utilise GitHub. Les paquets automatiques Windows x64 sont [RipplerX](https://github.com/tiagolr/ripplerx), [SnapTune](https://github.com/NicoFerni/snaptune), [GATE-12](https://github.com/tiagolr/gate12), [TIME-12](https://github.com/tiagolr/time12), [FILT-R](https://github.com/tiagolr/filtr), [REEV-R](https://github.com/tiagolr/reevr) et [QDelay](https://github.com/tiagolr/qdelay). Le studio vérifie le SHA-256 du ZIP et extrait le VST3 dans son dossier local extensions. Il ne lance aucun installateur. Pour les autres VST3, installe-les depuis leur éditeur et lance l’analyse des plugins du studio. Les licences et activations restent gérées par l’éditeur.

Le test de chargement et le rendu des instruments utilisent un processus séparé. Les effets actifs tournent dans le moteur audio du studio. Les projets qui utilisent ces effets nécessitent les mêmes plugins pour restituer le mix.

Pour essayer sans micro, clique sur **Essayer la démo**, puis sur **Ma voix → Passage**. Sélectionne une phrase sur la forme d’onde. Dans **Effets**, clique sur **Doubler**, alterne entre **A · Original** et **B · Essai**, puis clique sur **Appliquer**. Une seule annulation restaure la version précédente. **Pistes** ouvre l’éditeur détaillé. **Créer** te ramène aux commandes guidées.

## Modèle et raisonnement dans le chat

Avec ChatGPT via la commande Codex intégrée, ouvre **Options** en bas du chat et sélectionne un modèle, puis choisis **Thinking**. **Auto · Codex** laisse les deux choix au client. Quand un modèle précis est choisi, **Auto** utilise son effort par défaut. Les choix sont mémorisés par compte et prennent effet au prochain message du fil. Une commande CLI personnalisée conserve ses propres options. Le compte rendu reprend le modèle et l’effort quand Codex les communique.

L’effort règle le raisonnement. Pour les nouvelles pistes, le studio mesure localement la crête et signale le risque de saturation. Ces mesures figurent dans le fil au tour suivant. La préécoute ne déclenche aucun envoi audio automatique. **Écoute GPT** reste une action séparée avec une clé API.

## Créer depuis le chat

1. Clique sur **Créer** pour ouvrir le chat à droite, sur toute la hauteur. **Disposition** permet de le placer en bas. Le menu Interface donne accès aux autres espaces de travail et au mode édition.
2. Clique sur le nom de ta voix, puis fais **Ctrl + clic** sur les autres pistes à inclure. Un clic simple remplace le groupe. Vérifie les noms et la durée sous le sélecteur Suno. Le chat suit le passage choisi, puis la boucle, puis le clip sélectionné. **Tout le morceau** lève la limite temporelle pour les demandes suivantes. **Suivre la zone** la réactive. La boucle du projet reste mémorisée.
3. Essaie « Ajoute des trompettes avec les notes que j’ai chantées ». Le studio analyse chaque piste séparément et crée une piste par voix. La trompette locale utilise des notes enregistrées de [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE), sous licence CC0. Le piano et la basse fonctionnent aussi. La détection donne de meilleurs résultats avec une seule mélodie par prise. Un accord, du bruit ou un vibrato prononcé peuvent fausser les notes.
4. Alterne entre **Original** et **Essai**. **Appliquer** garde les pistes dans le morceau. **Retirer** abandonne l’essai. Il existe une seule préécoute pour le projet, partagée entre les conversations.
5. Pour une création libre, sélectionne ChatGPT dans les réglages. **Suno · Auto** laisse le modèle proposer une génération. **Sans Suno** bloque les nouvelles demandes au connecteur depuis le chat. **Avec Suno** privilégie la génération musicale. Tu peux aussi écrire « Utilise Suno pour créer un beat jazz à 92 BPM ». Vérifie ou modifie la description avant de confirmer l’utilisation de crédits. ChatGPT rédige la description et choisit entre le texte seul et un guide MIDI. La carte indique les prises, les notes et les secondes concernées quand le guide est joint. Suno reçoit la partition et la description après validation. Le fichier du micro reste local dans ce parcours. L’import MIDI nécessite un compte Suno compatible. Si l’envoi échoue, aucune génération de remplacement n’est lancée automatiquement. Le morceau téléchargé est proposé sur une piste supplémentaire, à partir du début de la zone choisie et limité à sa durée. Vérifie le rythme à l’oreille.
6. Après génération, chaque version a sa ligne. **Écouter sur Suno** ouvre le titre dans ton navigateur pour le comparer sans crédit de téléchargement. **Solo** joue la version seule et **Avec le morceau** la place au début de la zone choisie. Ces deux écoutes dans le studio nécessitent un flux ou un fichier accessible sans crédit supplémentaire. Si Suno demande un crédit, utilise l’écoute dans le navigateur ou choisis **Importer** puis confirme la dépense. Les deux derniers fichiers écoutés restent en mémoire le temps du projet. Clique sur **Arrêter** pour revenir au studio.
7. Le bouton dossier à côté du menu Suno retrouve les titres de ta bibliothèque. Pour isoler les pistes ajoutées par une préécoute, clique sur **Solo · nouvelles pistes** ou demande « Fais-moi écouter seulement les nouvelles pistes ». **Réécouter avec le morceau** rétablit le mix de l’essai. Ces écoutes ne modifient pas les boutons Solo des pistes enregistrées.

### Donner une direction à ChatGPT

Avec **ChatGPT via Codex**, le modèle choisit les outils pour chaque message. Si tu écris « finalement essaie avec Suno », il peut réutiliser le relevé précédent du même fil, même après avoir retiré l’essai. Les anciens fils créés avant cette mise à jour n’ont pas encore de relevé mémorisé. Sélectionne à nouveau ta prise pour le premier essai. La préécoute locale reste disponible en mode hors ligne. Les propositions Suno du chat nécessitent un modèle connecté.

Tu peux demander « Écris une basse et des percussions sur deux pistes, laisse de la place à ma voix » ou « Transforme cette prise en nappe inversée et ajoute-la sur une piste séparée ». Le modèle peut écrire une partition, relever les notes et importer des fichiers locaux. Avec la commande Codex par défaut, il peut aussi exécuter du code audio dans le mode **workspace-write** et utiliser les programmes installés. Il peut demander une copie WAV des pistes sélectionnées pour ce traitement. Sous Windows, les copies et rendus de travail peuvent rester dans `%TEMP%\AwraStudio-audio` sous un identifiant par projet, partagé par les profils de ce projet. Le traitement dépend des outils disponibles et du fonctionnement du bac à sable Codex. Une commande personnalisée conserve ses propres permissions.

**+ Nouveau** ouvre un fil indépendant. Le menu numéroté permet de retrouver les autres fils. **×** puis **Effacer ?** supprime le fil courant. Les conversations et brouillons des projets enregistrés sont conservés localement à la fermeture ou au changement de projet. Les actions en attente ne sont pas relancées. Tu peux changer de profil ChatGPT dans un fil. Le prochain message partage le contexte récent avec le compte choisi.

## Enregistrer sans préparer de piste

- Si tu as déjà le rythme en tête, choisis **Chanter maintenant**. Si tu as une prod, commence par **Ajouter une instru**, puis **Chanter → Enregistrer**. Un mémo vocal s’ouvre avec **Importer ma voix**. Le bouton micro permet de choisir l’entrée et le casque.
- Pour répéter une phrase, glisse sur les numéros de mesures en haut. Tire un bord violet pour ajuster. Un clic simple déplace le curseur. Pour retirer la boucle, clique sur le bouton violet au-dessus des pistes ou double-clique sur la règle.
- Pour boucler un clip, sélectionne-le puis clique sur **Boucler le clip**. Dans **Chanter**, les boutons **1, 2, 3, 4, 8** créent une boucle à partir du début de la mesure du curseur. Clique dans la barre de progression pour écouter à cet endroit.
- Pour plus de précision, ouvre **Ajuster**. Place les poignées de début et de fin ou clique sur **Début ici**, puis **Fin ici** en écoutant le morceau. Active **En boucle** et chante plusieurs tours. La fonction **Rechanter ce passage** lance directement une prise en boucle.
- Marque un bon tour avec **Marquer ce tour**. À l’arrêt, **Mes prises** affiche les tours de la voix sélectionnée. Clique sur une prise pour l’essayer en entier ou sur les ciseaux de la colonne **Passage** pour composer le refrain avec plusieurs interprétations.
- Une fois ton premier essai gardé, tu peux choisir une deuxième phrase sur une autre prise. Tu peux aussi enregistrer une deuxième voix, puis épingler une prise comme guide de rythme.
- Dans **Chanter** et **Ma voix**, monte **Voix du morceau** si la voix est trop faible face à l’instru. Ce curseur agit sur toute la piste indiquée pendant la prise, à la réécoute et dans l’export. Tu peux reprendre un enregistrement existant. Monte progressivement, par exemple de +6 à +9 dB, puis écoute. La limite est +24 dB. Baisse si la jauge passe au rouge. La flèche de retour ramène à 0 dB.
- Pour t’entendre davantage sans modifier le mix, branche un casque et active **M’entendre**. Le curseur **Casque** ajoute du volume au retour micro seul. Choisis **Voix brute**, **Effets rapides** ou **Tous les effets** pour écouter le traitement de la piste. Les doublages sur d’autres pistes se réécoutent après la prise.
- Les deux réglages préservent le fichier micro brut. Si une écriture sur le disque échoue, la prise reste en mémoire et le studio propose de réessayer.

Les prises sont brutes. L’arrêt de la prise déclenche la sauvegarde du brouillon local pour un nouveau projet hors session. Les modifications suivantes sont enregistrées périodiquement. Utilise **Enregistrer sous** pour choisir le dossier définitif. Un arrêt brutal pendant la capture peut perdre le tour en cours.

## Trouver une instru

À la réouverture, AwraStudio réutilise une copie de travail des fichiers importés d’au moins dix secondes. Elle reste sur ton ordinateur, hors du dossier du projet. Si le fichier ou la fréquence du projet change, le studio refait la conversion. Il relit aussi l’original si le cache est absent ou endommagé.

Sous Windows, le cache se trouve dans `%LOCALAPPDATA%\awra-studio\audio-cache`. Le studio conserve jusqu’à 1 Gio de copies et retire les plus anciennes en premier. Tu peux vider ce dossier quand le studio est fermé. Les prises enregistrées au micro et les exemples de référence ne passent pas par ce cache. Les sources de plus de 128 Mio et les copies décodées de plus de 256 Mio sont chargées directement.

**Instru → Composer → Créer ici** synthétise du piano, une basse et une batterie sur des pistes séparées. Essaie « piano triste, 92 BPM, sans basse » ou « majeur, 110 BPM, batterie au refrain ». Le générateur local reconnaît un vocabulaire limité. Il fait varier les accords à chaque essai. Les seize cases règlent la grosse caisse. Pour comparer deux propositions, garde la première puis génère la seconde et alterne entre **A · Original** et **B · Essai**. Les anciennes pistes instrumentales sont conservées en sourdine après validation.

- **Suivre ma mélodie** estime le tempo et la tonalité d’une voix pour l’accompagner.
- **Rejouer les notes que je chante** relève les hauteurs d’une voix seule et les rejoue sur un instrument. Le clavier utilise des demi-temps, jusqu’à 64 pas. Clique sur une note relevée et sur sa remplaçante, ou sur **Silence**. Une mélodie gardée conserve ses notes dans le projet. Un MIDI importé est joué au tempo du projet et devient une piste audio.
- **GPT · imaginer une instru pour ma voix** prépare une description modifiable à partir de la voix et de tes idées. Relis-la avant de lancer une génération.
- **Instru → Suno → Ma bibliothèque** retrouve les titres récents du compte Suno. **Générer avec Suno · crédits** envoie le texte et lance une génération instrumentale. Choisis ensuite une version. Si Suno demande un crédit de téléchargement, valide séparément le titre. L’import devient un fichier audio local quand tu gardes l’essai. En cas de coupure, regarde d’abord la bibliothèque. La dernière demande inachevée peut être reprise avec le même identifiant.
- Pour créer une variation, ouvre **Ma bibliothèque**, choisis **Partir de ce titre** puis décris ce que tu veux changer. **Créer une variation · crédits** transmet le texte et l’identifiant du morceau Suno. **Repartir de zéro** retire ce titre de la demande.

## Travailler la voix

**Ma voix → Rythme → Me recaler** propose un placement selon les attaques du chant et le rythme de l’instru. Pour une intro libre, place la tête de lecture sur une pulsation et utilise **Le rythme démarre ici**. Tu peux aussi taper le tempo dans **Instru**. Pour conserver le débit interne, essaie **Recaler la phrase d’un bloc**. Si une prise est bien placée, désigne-la comme guide dans **Chanter**, puis choisis **Suivre ma prise guide**.

Pour préserver un contretemps, sélectionne-le et choisis **Protéger ce passage du recalage**. Sélectionne ensuite la phrase entière et relance le recalage. Ces protections s’appliquent à la piste et aux instants choisis pendant la session de travail. Réévalue-les si tu déplaces la musique. Le placement automatique reste expérimental, notamment pour le rap rapide, les changements de tempo et les prises avec repisse.

Dans **Effets**, choisis un style de voix à la fois. **Naturel**, **Mélodique** et **Autotune** corrigent les notes. **Nettoyer** applique un réglage fixe. **Harmonie**, **Doubler**, **Écho** et **Réverb** peuvent se cumuler. Un clic lance l’essai en boucle. Les effets cochés font partie de l’essai. Déplace leurs curseurs pour les doser en direct ou reclique pour retirer un effet. **Mémoriser ces réglages** conserve la combinaison et les intensités. **Annuler** retire les effets essayés. Le volume de la piste se règle séparément. Essaie aussi « Double ma voix avec de l’autotune et un écho discret » dans l’assistant local.

**Comparer à volume égal** mesure jusqu’aux vingt premières secondes de l’essai et atténue le côté le plus fort durant la comparaison. Désactive-le pour entendre les niveaux réels. La compensation d’écoute ne va jamais dans le fichier exporté.

## Retrouver un effet dans un morceau

1. Dans **Exemple**, ajoute le fichier. Sur la première forme d’onde, isole l’effet que tu veux, écoute-le et choisis **Mémoriser l’extrait**.
2. Sur la forme d’onde de **ta voix**, délimite les mots à traiter. Tu peux aussi passer par **Repérer les mots avec GPT**, cliquer sur le premier puis le dernier mot et ajuster les bornes. Les repères sont approximatifs.
3. Essaie **+ Exemple** en local, ou écris « Je veux la voix qui se dédouble au fond, sans l’écho » et fais écouter les deux extraits à GPT. Le studio essaie de reproduire ce qu’il entend avec ses propres effets. Un mix stéréo peut rendre le diagnostic ambigu.
4. Compare, puis garde ou abandonne. L’exemple demeure hors du mix et des exports. Comme les autres médias du projet, il peut être partagé avec les participants d’une session.

Tu peux aussi écrire ta demande dans la conversation et choisir **Audio → Voix** ou **Audio → Voix + exemple**. Pour « double seulement les deux derniers mots », sélectionne une phrase de moins de 25 secondes. GPT peut proposer les bornes des mots dans la phrase. Le studio refuse les bornes hors extrait et affiche les secondes visées pour que tu puisses les corriger avant de garder l’essai.

## Finir et partager

Dans **Structure**, repère les parties ou pose les marqueurs à la main. Les noms suggérés à partir des variations d’énergie sont indicatifs. Clique sur un marqueur pour écouter la partie. **Répéter le passage** et **Retirer le passage** proposent un montage des pistes, des marqueurs et des paroles datées.

Pour déplacer un couplet, sélectionne-le, arrête la lecture et place le curseur à sa destination avant de cliquer sur **Déplacer au curseur**. Les prises alternatives suivent le montage. Après un export WAV ou MP3, **Réécouter le fichier exporté** lit le fichier depuis le disque sans le rajouter dans le mix.

Dans **Finir**, essaie **Mixer et finaliser**. Compare les versions, vérifie aussi **Écoute téléphone** pour une simulation mono, puis **Appliquer**. Choisis le MP3 pour un fichier léger, le WAV pour la qualité ou les pistes séparées pour transmettre le projet à un autre musicien. **Garder une version** crée une copie du montage validé. **Inviter quelqu’un** ouvre la collaboration.

## Changer de compte ChatGPT pendant la conversation

Dans **Réglages → Assistant IA**, choisis **ChatGPT via Codex**. **Principal** reprend la session habituelle de Codex sur cet ordinateur. Clique sur **+ Ajouter**, saisis un nom comme « Pro », puis clique sur **Renommer**. Clique sur **Se connecter à ChatGPT** et choisis le compte voulu dans ton navigateur. Le nom est ton étiquette personnelle. L’adresse du compte actif apparaît sous le sélecteur du chat et dans les réglages quand Codex la fournit.

Pour choisir un autre navigateur, active **Utiliser un autre navigateur** avant de cliquer sur **Se connecter à ChatGPT**. Clique sur **Copier le lien de connexion** puis colle le lien dans le navigateur voulu sur ce même ordinateur. Garde les réglages ouverts jusqu’à la confirmation. Le lien est privé et temporaire. Changer de profil ou fermer la fenêtre interrompt cette connexion. Clique sur **Enregistrer**. Tu peux répéter ces étapes pour chaque compte.

Le menu à côté de **ChatGPT** change le compte du prochain message. Une réponse déjà lancée se termine sur son compte d’origine. Le morceau, le brouillon de ton message et le fil visible restent en place. Lorsque tu envoies un message ou réessaies une demande, le compte sélectionné reçoit le contexte du projet et jusqu’aux vingt-quatre derniers messages de la conversation. Pense à cette transmission si tu alternes entre travail et usage personnel.

Le profil actif est mémorisé au redémarrage. L’historique de conversation reste en mémoire pendant la session du projet. Les boutons d’écoute audio continuent d’utiliser la clé API OpenAI configurée séparément.

## Connexions facultatives et limites

| Fonction | Configuration et données |
|---|---|
| Studio local | Pas de compte pour chanter, éditer, composer localement, comparer et exporter en WAV. Le MP3 utilise FFmpeg dans le PATH. |
| GPT audio | Dans les réglages de l’assistant, choisis OpenAI et saisis une clé API, ou définis `OPENAI_API_KEY`. Les boutons d’écoute envoient la consigne et au plus 25 s de mix ou de voix brute, plus au plus 25 s de l’exemple si demandé. La dictée envoie la consigne vocale à l’arrêt ou après 15 s. Le bouton d’annulation de la dictée arrête la capture sans envoi. |
| ChatGPT via Codex | Dans **Réglages → Assistant IA**, choisis **ChatGPT via Codex**. Laisse la commande vide pour la détection automatique. Si ta session est déjà ouverte, clique sur **Enregistrer**. Sinon, clique sur **Se connecter à ChatGPT**, puis termine dans le navigateur. Les demandes du chat partagent la consigne et le contexte du projet avec le modèle. Le panneau affiche la progression et les modifications enregistrées. Si le quota est épuisé, un nouvel essai peut être lancé après le délai indiqué. L’ingénieur local reste disponible en le sélectionnant explicitement. |
| Conversation | L’envoi classique utilise le fournisseur choisi et les outils du projet. Les boutons d’écoute GPT sollicitent séparément l’API audio. Le modèle utilisé pour l’écoute est `gpt-6.3-astra`. |
| Suno | Node.js et npx sont nécessaires. Au premier appel, le studio utilise `mcp-remote@0.19.1` et ouvre la connexion au compte Suno dans le navigateur si nécessaire. Le studio transmet la description à Suno. Le chant reste hors de cet envoi. La génération et les téléchargements peuvent utiliser des crédits. Arrêter l’attente dans le studio ne garantit pas l’arrêt du traitement distant. |

Les tests automatisés couvrent le montage, la sauvegarde, le recalage sur signaux synthétiques, les essais, la comparaison, le rendu et les échanges simulés avec GPT et Suno. Les services sur compte réel, les retours casque sur matériel physique et les essais d’utilisation avec des débutants restent à valider. La détection des parties n’établit pas de carte de tempo variable. Le connecteur Suno importe actuellement la version stéréo. Les pistes séparées exportées sont celles du projet Awra Studio.
