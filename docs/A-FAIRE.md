# Potard — ce qu'il reste à faire

*Projet en pause depuis le 22 décembre 2026.*

Conception complète : [`docs/superpowers/specs/2026-12-22-potard-design.md`](superpowers/specs/2026-12-22-potard-design.md).

## État actuel

**Partie 1 — le cœur : terminée** (plan : [`docs/superpowers/plans/2026-12-22-potard-1-coeur.md`](superpowers/plans/2026-12-22-potard-1-coeur.md)).
Potard remplace le logiciel officiel sur la PCPanel Pro :
- toutes les actions de l'officiel 2.2 (son, boutons, profils, éclairage) ;
- import automatique de `save.json` au premier lancement ;
- icône dans la zone de notification ;
- démarrage avec Windows ;
- désactivation réversible du logiciel officiel.

Vérifié par 65 tests et par un essai sur le matériel.

Les ampoules Govee marchent encore grâce à l'ancien bricolage : les faux `.exe` « variateurs » et `govee.vbs`, dans `%USERPROFILE%\GoveeControl`.

Installeur : `cargo tauri build` dans `app/` → `target/release/bundle/nsis/Potard_<version>_x64-setup.exe`.

## Parties restantes (un plan chacune, à écrire au moment de s'y remettre)

### 2. Govee intégré
- Protocole LAN Govee en Rust, en reprenant le comportement de `GoveeControl\govee.js` :
  - découverte en multicast sur `239.255.255.250:4001`, réponses sur le port 4002, commandes sur le port 4003 ;
  - chaque commande envoyée deux fois ;
  - nouveau scan si une ampoule ne répond plus.
- Actions analogiques : luminosité d'une ampoule ou d'un groupe (0 = éteint).
- Actions bouton : allumer, éteindre, basculer, luminosité +/-, couleur, température, preset, cycle de presets, scène, scène suivante ou précédente.
- Règle décidée : **« le premier mouvement prend la main »**. Au lancement et au changement de profil, rien n'est envoyé aux ampoules tant que le slider n'a pas bougé (variation d'au moins 2 %).
- Débit limité : au plus une commande toutes les ~50 ms par ampoule, la dernière valeur étant toujours envoyée.
- Import de `devices.json`, `config.json` et `state.json` de GoveeControl. Les actions `wscript.exe …govee.vbs …` deviennent des actions Govee natives, et `app_volume` sur `Govee-<nom>.exe` devient « luminosité Govee <nom> ».
- Après l'import, proposer de retirer le raccourci `Govee variateurs.lnk` du dossier Démarrage, sans rien supprimer d'autre.

### 3. Fenêtre de réglages
- Fenêtre Tauri : schéma de la PCPanel Pro ; un clic sur une commande permet de choisir son action, ses réglages (min/max, log, anti-rebond) et son éclairage.
- Gestion des profils : créer, renommer, dupliquer, supprimer.
- Onglets Govee, Navigateur et Réglages (OBS, Voicemeeter, réimport de l'officiel).
- Le schéma suit en direct la position des commandes. Ajouter `capabilities/default.json`.

### 4. Volume par site web
- Extension Firefox (WebExtension MV3) reliée à Potard par WebSocket local (127.0.0.1, jeton partagé) ou par native messaging.
- Volume et muet par domaine sur tous les `<audio>`/`<video>`, y compris ceux ajoutés plus tard dans la page.
- Jean utilise **Firefox Developer Edition**, qui accepte les extensions non signées. La signature Mozilla (non listée, clés AMO en secrets GitHub `AMO_JWT_ISSUER` / `AMO_JWT_SECRET`) reste utile pour la stabilité ; Jean est d'accord pour créer le compte.

### 5. OBS et Voicemeeter
- Déjà importés et stockés ; le moteur répond « pas encore pris en charge ».
- À brancher : OBS WebSocket 5 (crate `obws`) et `VoicemeeterRemote64.dll` chargée dynamiquement.

## Petits défauts connus (relevés en relecture)

- [ ] Quitter moins d'une seconde après un changement de profil ne sauvegarde pas ce changement (vider la file de sauvegarde à la fermeture).
- [ ] Une entrée de `save.json` d'un type connu mais sans paramètres devient « aucune action » sans avertissement.
- [ ] Les profils sans nom deviennent tous « profil » : les renuméroter.
- [ ] À la reconnexion, un bouton maintenu enfoncé peut déclencher son action (ignorer les boutons `initial`).
- [ ] Si l'audio Windows est indisponible au démarrage, le moteur s'arrête et seul le journal le dit.
- [ ] `ShellExecuteW` est appelé depuis un thread MTA ; Microsoft recommande STA.
- [ ] Le journal d'erreur est indexé par commande ; le vider au changement de profil.
- [ ] Fichier vide inutile : `crates/potard-core/Cargo.toml.tmp`.

## Idées d'amélioration proposées (non validées)

- Maintien du bouton et double-clic : une deuxième action par bouton.
- Couleur d'un potard selon le son coupé (rouge quand muet).
- Changement de profil automatique selon l'appli au premier plan.
- Notification discrète au changement de profil.

## Pour reprendre

- Outils : Rust (rustup, MSVC) et Visual Studio Build Tools (C++) sont installés ; `tauri-cli` 2 aussi (`cargo tauri`).
- Tests : `cargo test --workspace`. Tests matériel : `cargo test -p potard-win --features hw -- --include-ignored`.
- Journaux : `%APPDATA%\Potard\logs\` ; config : `%APPDATA%\Potard\config.json`.
- Le démarrage automatique de l'officiel est sauvegardé dans la config (`officialAutostartBackup`) ; l'entrée « Réactiver le logiciel PCPanel officiel » du menu le remet.
