# Angband — ce qu'il reste à faire

*Mis à jour le 26 décembre 2026.*

Conception complète : [`docs/superpowers/specs/2026-12-22-angband-design.md`](superpowers/specs/2026-12-22-angband-design.md).

## État actuel

Les six parties sont écrites. **Seule la partie 1 (le cœur) a été essayée sur le matériel.** Les parties 2 à 6 et les corrections du 23 décembre ont été faites sans PCPanel, sans ampoules et hors du réseau de la maison.

| Partie | Où | Vérifié par |
|---|---|---|
| 1. Cœur | `crates/angband-core`, `angband-hid`, `angband-win` | tests, essai sur le matériel (avant les corrections) |
| 2. Govee | `angband-core/src/govee*.rs`, `angband-net/src/govee/` | tests, fausse ampoule en UDP local |
| 3. Réglages | `app/ui`, `app/src/window.rs` | tests du modèle, vraie fenêtre ouverte avec la config de test (sans PCPanel) |
| 4. Volume par site | `extension/`, `angband-net/src/browser.rs` | tests, et essai complet avec Firefox Developer Edition |
| 5. OBS, Voicemeeter | `angband-net/src/obs.rs`, `angband-win/src/voicemeeter.rs` | tests, faux serveur OBS ; jamais avec les vrais logiciels |
| 6. Clavier | `angband-keyboard`, `app/ui/keyboard.js`, `firmware/moonlander` | tests avec un clavier simulé, vraie fenêtre ; jamais avec un Moonlander |

## À vérifier à la maison

### Passage à Angband

- [ ] Réinstaller l'extension Firefox : son identifiant a changé avec le nom.

### Clavier, dans cet ordre

- [ ] Ajouter bépo, azerty et qwerty dans Windows (Paramètres, Langue, Français, Options, Claviers).
- [ ] Télécharger depuis Oryx le firmware actuel et le garder : c'est le retour en arrière.
- [ ] Brancher le clavier avec Angband ouvert, **avant de flasher** : l'onglet Clavier doit parler du firmware d'origine. S'il annonce une révision B, ne pas flasher.
- [ ] Clavier, Firmware, « Télécharger le firmware » : `angband-moonlander.bin` arrive dans les téléchargements. Le flasher ; la diode Moonlander passe au vert.
- [ ] Ouvrir le profil (« Profil », « Ouvrir un fichier »), puis vérifier quelques touches, couleurs et couches.
- [ ] Touches Azerty et Qwerty : un appui y passe, un second revient au bépo. Essayer dans plusieurs applications.
- [ ] Couche chiffres, rangée du haut à droite : Salon, Chambre, preset précédent et suivant du salon. Il faut des groupes (ou ampoules) nommés « Salon » et « Chambre ».
- [ ] Macros : « Autoriser », puis tenir les deux touches qui clignotent.
- [ ] Débrancher et rebrancher : le profil est toujours là, sans réécriture longue.

### Nouveautés de la version 0.2

- [ ] Molette, « Maintenir » (une demi-seconde) et « Double-clic ». Sans ces actions, le clic part toujours à l'appui, sans attente.
- [ ] Profil, « Applis liées » : le profil arrive avec l'appli, et celui d'avant revient quand on la quitte. Un profil choisi à la main reste.
- [ ] Couper une appli dans Windows : sa commande passe au rouge en une seconde au plus, puis reprend sa couleur. Sans effet quand un effet global (arc-en-ciel, vague) est actif.
- [ ] Changer de profil : son nom s'affiche en bas de l'écran, sans prendre le focus. Un jeu en plein écran exclusif peut le masquer.

### Le reste

- [ ] **Import de GoveeControl.** Le format exact de `devices.json`, `config.json` et `state.json` n'était pas connu : l'import accepte plusieurs écritures. Lire `%APPDATA%\Angband\logs\` après le premier lancement. Une action non comprise reste sur l'ancien script, qui continue de marcher. La config d'avant est dans `config.avant-govee.json`.
- [ ] Ampoules H6008 : la compatibilité avec le contrôle local n'est pas confirmée, les sources publiques se contredisent. Dans l'appli Govee Home, réglages de l'ampoule, chercher « Contrôle LAN » (« LAN Control ») et l'activer, puis « Chercher » dans l'onglet Ampoules. Sans cette option, l'ampoule n'est probablement pas pilotable en local.
- [ ] Ampoules : slider (0 = éteint), scène +/−, scène orange, bouton « Identifier ». Rien ne doit partir au changement de profil tant que le slider n'a pas bougé.
- [ ] Scène sonore : Ampoules, Scènes, « Sonore », puis « Essayer » avec de la musique. La lumière doit onduler sans clignoter ; sinon, régler « Réactivité » et les intensités. Les premières valeurs, trop lentes, ne se voyaient pas (essai du 28 décembre) ; celles-ci sont calées sur un son mesuré sur le PC.
- [ ] Même scène, PC muet pendant cinq secondes : le témoin du micro apparaît dans Windows et la lumière suit la pièce. Remettre de la musique : le témoin disparaît en une à deux secondes.
- [ ] Si le micro par défaut est celui d'un casque Bluetooth, son ouverture peut faire passer le casque en qualité « appel » : choisir alors « Le son du PC ».
- [ ] Si les ampoules obéissent mais que la recherche ne trouve rien : pare-feu Windows (port UDP 4002).
- [ ] Accepter ou non le retrait de `Govee variateurs.lnk` du démarrage : il est déplacé dans `%APPDATA%\Angband`, pas supprimé.
- [ ] Extension Firefox : l'installer depuis l'onglet Navigateur, puis essayer un slider sur `youtube.com`.
- [ ] OBS, s'il sert : l'activer dans Réglages, choisir « Scène OBS » sur un bouton. Les scènes proposées suivent l'ordre d'OBS, et les sources proposées ont toutes du son (avant obs-websocket 5.6, toutes les sources apparaissent).
- [ ] Bouton maintenu pendant le branchement de la PCPanel : il ne doit rien déclencher.
- [ ] Changer de profil puis quitter aussitôt : le profil doit être retenu.

## Reste à faire

- [ ] Signature Mozilla (facultative avec Firefox Developer Edition) : créer le compte, ajouter les secrets `AMO_JWT_ISSUER` et `AMO_JWT_SECRET`, puis lancer le workflow « Signer l'extension ».

## Choix à connaître

- Son : Angband lit le niveau calculé par Windows, jamais le son. Le micro n'est ouvert que si une ampoule allumée en a besoin.
- Une ampoule qui suit le son s'arrête dès qu'un autre réglage la touche (scène, preset, couleur, luminosité). Éteinte puis rallumée, elle le retrouve.
- OBS passe par `tungstenite` et non `obws` : la même bibliothèque sert déjà à l'extension, et cela évite un moteur asynchrone.
- L'état « coupé » des sources OBS et de Voicemeeter n'est pas lu : leurs commandes gardent leur couleur.
- Sans ampoule connue, Angband n'ouvre aucun port et n'envoie rien : il faut cliquer sur « Chercher ».
- Les ampoules connues sont interrogées toutes les 30 secondes ; deux silences de suite relancent une recherche.
- Les sons produits par Web Audio (certains jeux) échappent au volume par site.

## Pour reprendre

- Outils : Rust (rustup, MSVC), Visual Studio Build Tools (C++), `tauri-cli` 2 (`cargo tauri`), Node pour les tests de l'interface et de l'extension.
- Tests : voir le [README](../README.md). Tests matériel : `cargo test -p angband-win --features hw -- --include-ignored`.
- Installeur : `cargo tauri build` dans `app/` → `target/release/bundle/nsis/Angband_<version>_x64-setup.exe`.
- Journaux : `%APPDATA%\Angband\logs\` ; config : `%APPDATA%\Angband\config.json`.
- Le démarrage automatique de l'officiel est sauvegardé dans la config (`officialAutostartBackup`) ; l'entrée « Réactiver le logiciel PCPanel officiel » du menu le remet.
