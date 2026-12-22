# Potard — conception

*22 décembre 2026. « Potard » est un nom de travail (décision de Claude), on peut le changer.*

## Pourquoi

PCPanel (le fabricant) a fermé : le logiciel officiel (version installée : 2.2.x de 2022) ne sera plus mis à jour, et son code n'est pas public. Jean veut **un logiciel neuf, écrit en Rust**, qui remplace l'officiel pour **sa propre PCPanel Pro sous Windows 11**, publié en repo public sur son compte GitHub (`jeanBarbaroux`), commits et push à son nom.

Ce n'est **pas** un fork : ni de l'officiel, ni de l'édition communautaire `nvdweem/PCPanel` (Java, GPL-3), ni de `blueprintcoders/pcpanel-revive` (Rust). Ces projets peuvent servir de **documentation** (protocole USB, format de `save.json`), mais aucun code n'en est copié.

## Objectifs

1. **Reprendre au minimum toutes les fonctions de l'officiel 2.2**, pour la PCPanel Pro.
2. **Reprendre la config actuelle** : au premier lancement, `%LOCALAPPDATA%\PCPanel Software\save.json` est importé sans perte (les 3 profils `profile1`, `Salon`, `Chambre`, leurs actions, réglages de potards et éclairages).
3. **Govee en natif** : remplacer le bricolage actuel (`%USERPROFILE%\GoveeControl` : 9 faux `.exe` « variateurs » dont le volume sert de luminosité, `govee.js`, `govee.vbs`, `start-all.vbs`).
4. **Volume par site web** : régler/couper le son d'un site précis (ex. youtube.com) dans Firefox, via une extension livrée avec le projet.

## Non-objectifs (v1)

- PCPanel Mini et RGB, Linux, macOS. L'architecture doit seulement ne pas les rendre impossibles (le modèle d'appareil est une abstraction : nombre de potards/sliders/LEDs, protocole).
- Les intégrations ajoutées par l'édition communautaire (Discord, Home Assistant, MQTT, Wave Link…). Elles pourront être proposées une par une plus tard.
- Extension Chrome/Edge (plus tard possible, même code d'extension).
- Mise à jour automatique de l'appli.

## Anti-objectifs (échec même si « ça marche »)

- Latence perceptible entre le mouvement d'un slider et le changement de volume/luminosité (cible : < 30 ms pour l'audio local, comme l'officiel).
- Consommation en arrière-plan visible (cible : ~0 % CPU au repos, < 50 Mo RAM fenêtre fermée).
- Perte ou corruption de la config officielle : l'import **ne modifie jamais** `save.json`, il le lit seulement.
- Une appli qui demande des droits administrateur.

## Contraintes

- Matériel : PCPanel Pro (HID USB) — 5 potards cliquables, 4 sliders, LEDs RGB (potards, sliders, étiquettes de sliders, logo). Numéro de série de l'appareil de Jean : `5743E7333130`.
- Windows 11 ; WebView2 présent (utilisé par Tauri).
- L'officiel et Potard ne doivent pas tourner en même temps (les deux réagiraient aux commandes). Au premier lancement, Potard détecte l'officiel (processus `PCPanel.exe`, démarrage automatique) et propose de le désactiver — sans le désinstaller.
- Firefox release n'installe durablement que des extensions signées : l'extension est signée par Mozilla en mode **non listé** (AMO « self-distribution », gratuit).
- Licence : **GPL-3.0** (décision de Claude) — cohérent avec l'écosystème et évite toute ambiguïté vu qu'on lit du code GPL pour comprendre le protocole.

## Approches considérées

1. **Tauri** — moteur Rust + fenêtre de réglages en web (WebView2). Meilleure UI, schéma interactif de la PCPanel facile, fenêtre détruite quand fermée donc arrière-plan léger. **Choisie.**
2. **egui (100 % Rust)** — un seul petit exe, rapide à écrire, mais UI plus « outil » et schéma de l'appareil laborieux.
3. **Slint** — UI native soignée, mais écosystème plus petit.

Pour le volume par site, une seule voie fiable : Windows ne voit qu'une session audio pour tout Firefox, donc seule une **extension navigateur** peut agir sur le volume d'un site. Alternatives écartées : volume par processus (agit sur tout Firefox), routage/capture audio (lourd, fragile).

Choix fait par Claude (Jean a délégué le « comment ») ; Jean l'a validé (« Go »).

## Ce que voit Jean

- **Icône dans la zone de notification** : démarre avec Windows (option), menu : ouvrir les réglages, profil actif (changer de profil), quitter.
- **Fenêtre de réglages** : schéma de la PCPanel Pro reproduisant sa disposition physique. Clic sur un potard / slider / bouton de potard → panneau à droite : choix de l'action et ses paramètres, réglages de la commande (min/max, logarithmique, anti-rebond), éclairage. En haut : sélecteur de profils (créer, renommer, dupliquer, supprimer). Le schéma reflète en direct la position réelle des potards/sliders et les couleurs.
- **Onglet Govee** : ampoules découvertes sur le réseau (nom, IP, modèle), renommage, « identifier » (chaque ampoule prend une couleur), groupes, presets, scènes.
- **Onglet Navigateur** : état de la connexion de l'extension Firefox, lien d'installation, liste des sites actuellement en lecture.
- **Onglet Réglages** : démarrage avec Windows, OBS (adresse, port, mot de passe), Voicemeeter (chemin), réimport de la config officielle.

## Fonctions à reprendre (parité officiel 2.2)

Identifiants entre parenthèses = type dans `save.json` officiel.

**Potards et sliders (actions analogiques)**
- Volume d'applis (`app_volume`) : 1 ou 2 processus, périphérique de sortie optionnel.
- Volume de l'appli au premier plan (`focus_volume`).
- Volume d'un périphérique (`device_volume`), sortie ou entrée (micro).
- Volume d'une source OBS (`obs_dial`).
- Voicemeeter, mode basique (strip/bus, gain) et avancé (paramètre libre) (`voicemeeter_dial`).

**Boutons (clic sur un potard)**
- Raccourci clavier (`keystroke`).
- Lancer une commande / un programme (`shortcut`).
- Touches média (`media` : `media1`…`media5` = lecture/pause, stop, précédent, suivant, muet — mapping exact à vérifier dans la doc de l'édition communautaire, `VolumeButton`).
- Fermer un programme : celui au premier plan ou un précis (`end_program`).
- Définir le périphérique par défaut (`sound_device`) ; basculer entre plusieurs (`toggle_device`).
- Couper une appli / un périphérique : basculer, couper, rétablir (`mute_app`, `mute_device`).
- OBS : changer de scène, couper une source (`obs_button`).
- Voicemeeter boutons basique/avancé (`voicemeeter_button`).
- Changer de profil (`profile`).

**Réglages par commande** : `minTrim`, `maxTrim`, `logarithmic`, `buttonDebounce`.

**Éclairage** : modes globaux (CUSTOM, RAINBOW, WAVE, BREATH, avec teinte/luminosité/vitesse/sens) ; en mode CUSTOM, par potard, par slider et par étiquette de slider : STATIC, VOLUME_GRADIENT (couleur selon la position) ; logo : STATIC, RAINBOW, BREATH. Couleurs propres à chaque profil.

**Profils** : plusieurs par appareil, profil courant mémorisé.

## Ajouts

### Govee natif
- Protocole LAN Govee (UDP) : découverte multicast `239.255.255.250:4001`, réponses sur 4002, commandes sur 4003 (`turn`, `brightness`, `colorwc`, `devStatus`). Comportement de référence : `GoveeControl\govee.js` (envoi doublé pour fiabilité Wi-Fi, envoi depuis chaque interface réseau pour la découverte, rescan si une ampoule ne répond plus).
- **Actions analogiques** : luminosité d'une ampoule ou d'un groupe (0 = éteint).
- **Actions bouton** : allumer / éteindre / basculer, luminosité +/-, couleur, température, preset, cycle de presets, scène, scène suivante / précédente.
- **Import** : `GoveeControl\devices.json` (ampoules et noms) et `config.json` (groupes, presets, cycle, scènes, `sceneCycle`, `sceneGroup`). Les commandes `wscript.exe …\govee.vbs <args>` de `save.json` sont converties en actions Govee natives ; les `app_volume` sur `Govee-<nom>.exe` deviennent « luminosité Govee <nom> ».
- Après import, Potard indique que les variateurs et `start-all.vbs` (dossier Démarrage) ne sont plus utiles, et propose de retirer `start-all.vbs` du démarrage. Il ne supprime rien d'autre.
- Le throttling compte : un slider qui bouge envoie au plus une commande toutes les ~50 ms par ampoule, la dernière valeur étant toujours envoyée.

### Volume par site
- Extension Firefox (WebExtension MV3) connectée à l'appli par WebSocket local (`127.0.0.1`, port fixe, jeton partagé généré par l'appli et collé une fois dans l'extension — ou native messaging, au choix du builder).
- Elle signale les sites qui jouent du son et applique un volume (0–100 %) et un muet à tous les éléments `<audio>`/`<video>` des onglets du site visé (domaine, sous-domaines inclus), y compris ceux ajoutés plus tard dans la page.
- Actions : **analogique** « volume du site X » ; **bouton** « couper/rétablir le site X ». Le volume choisi se réapplique quand un nouvel onglet du site joue.
- Limite assumée : les sons produits via Web Audio API (certains jeux web) peuvent ne pas être couverts en v1.

## Décisions issues de la relecture (décisions de Claude, à vérifier par Jean)

- **Volume par site × volume Firefox** : les deux se multiplient (c'est le comportement naturel : volume Windows de la session Firefox × volume de l'élément dans la page). Toutes les fenêtres et tous les onglets du site suivent.
- **État Govee** : `GoveeControl\state.json` est importé aussi (scène courante, position des cycles, instantané pour identifier/restaurer), pour que scène+/scène- reprennent là où elles en sont.
- **Fonctions non utilisées par Jean** (OBS, Voicemeeter, raccourci clavier, fermer un programme, périphérique par défaut) : implémentées et couvertes par des tests unitaires ; pas de vérification de bout en bout avec OBS/Voicemeeter installés en v1.
- **Tests matériel** : le plan prévoit des points d'étape où Jean bouge les commandes de sa PCPanel ; en dehors, développement avec entrées simulées. Réactiver l'officiel doit rester trivial (Potard le désactive seulement au démarrage, réversible depuis ses réglages).

## Décisions de Jean (après relecture)

- **Signature de l'extension** : Jean crée un compte Mozilla et des clés API AMO (JWT issuer/secret) le moment venu, et les ajoute en secrets GitHub (`AMO_JWT_ISSUER`, `AMO_JWT_SECRET`) ; la CI signe l'extension en mode non listé. Le plan prévoit une étape qui attend Jean ; d'ici là, l'extension se teste en module temporaire (`about:debugging`).
- **Positions au lancement et au changement de profil** :
  - **Audio** (et autres cibles locales) : la position physique s'applique immédiatement, comme l'officiel.
  - **Govee** : « le premier mouvement prend la main » — au lancement et au changement de profil, rien n'est envoyé aux ampoules tant que le slider/potard n'a pas bougé (variation significative, ex. ≥ 2 %). Ensuite, la position s'applique en absolu.

## Format de config

Config propre à Potard dans `%APPDATA%\Potard\config.json` (format versionné, lisible). L'import de `save.json` et de GoveeControl produit cette config ; les fichiers d'origine ne sont jamais modifiés.

## Laissé au builder

- Structure du workspace Rust (crates), choix des bibliothèques (ex. `hidapi`, `windows` pour WASAPI/IAudioSessionManager2, `obws` pour OBS 5, chargement dynamique de `VoicemeeterRemote64.dll`).
- Détails du protocole HID de la Pro (à lire dans la doc/le code de l'édition communautaire, `device/provider/pcpanel`, sans copier).
- Framework front de la fenêtre Tauri.
- Tests : la logique (conversion `save.json`, courbes trim/log, scènes Govee, choix de cible par domaine) en tests unitaires ; le matériel et l'audio testés à la main avec la PCPanel de Jean.
- CI GitHub Actions (build + tests + artefact installeur).
