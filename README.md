# Potard

Logiciel libre, écrit en Rust, pour piloter une **PCPanel Pro** sous Windows : volume par application, volume de l'application au premier plan, périphériques audio, touches média, raccourcis, profils et éclairage RGB.

Le fabricant PCPanel ayant fermé, son logiciel ne reçoit plus de mises à jour. Potard est une réécriture complète qui reprend ses fonctions et importe automatiquement la configuration existante (`save.json`).

> **Projet indépendant, non affilié à PCPanel / getpcpanel.com.**

## Statut

En développement. Prévu :

1. Le cœur : PCPanel Pro, son, boutons, profils, éclairage, import de la config officielle.
2. Ampoules Govee en natif (réseau local).
3. Fenêtre de réglages.
4. Volume par site web (extension Firefox).
5. OBS et Voicemeeter.

## Compiler

Prérequis : Rust stable (toolchain MSVC) et les outils de compilation C++ de Visual Studio.

```
cargo test --workspace
cargo run -p potard-app
```

## Licence

GPL-3.0. Voir [LICENSE](LICENSE).
