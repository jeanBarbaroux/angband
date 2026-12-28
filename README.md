# Angband

Le centre de commande du PC et de l'appartement, sous Windows. Logiciel libre écrit en Rust, il réunit :

- une **PCPanel Pro** : volume par application ou par site, périphériques audio, touches média, raccourcis, éclairage, trois gestes par bouton (clic, maintien, double-clic) et profils liés aux applications ;
- un clavier **ZSA Moonlander** : touches, couches, macros, couleurs, et passage entre bépo, azerty et qwerty, sans Oryx ;
- des ampoules **Govee**, sur le réseau local, avec des scènes qui suivent en douceur le son du PC ou de la pièce ;
- OBS et Voicemeeter.

Le fabricant PCPanel ayant fermé, son logiciel ne reçoit plus de mises à jour. Angband est une réécriture complète qui reprend ses fonctions et importe automatiquement la configuration existante (`save.json`).

> **Projet indépendant, non affilié à PCPanel, ZSA ou Govee.**

## Statut

En développement. Écrit :

1. Le cœur : PCPanel Pro, son, boutons, profils, éclairage, import de la config officielle.
2. Ampoules Govee en natif (réseau local), avec import de GoveeControl.
3. Fenêtre de réglages.
4. Volume par site web (extension Firefox, dossier `extension/`).
5. OBS et Voicemeeter.
6. Clavier Moonlander, avec son firmware ([`firmware/moonlander`](firmware/moonlander/README.md)).

Seul le cœur a été essayé sur le matériel. Ce qu'il reste à vérifier : [docs/A-FAIRE.md](docs/A-FAIRE.md).

## Compiler

Prérequis : Rust stable (toolchain MSVC) et les outils de compilation C++ de Visual Studio.

```
cargo test --workspace
node --test extension/tests/sites.test.js extension/tests/page.test.js extension/tests/content.test.js extension/tests/background.test.js app/ui-tests/model.test.mjs app/ui-tests/keys.test.mjs
cargo run -p angband-app
```

## Licence

GPL-3.0. Voir [LICENSE](LICENSE).
