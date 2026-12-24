# Clavier Moonlander : conception

*23 décembre 2026. Direction validée par Jean : tout se règle dans Angband, sans Oryx.*

## Pourquoi

Angband devient le cœur domotique de l'appartement et du PC. Le Moonlander doit y entrer comme la PCPanel et les ampoules : se régler ici, déclencher le reste, et suivre la disposition en cours (bépo d'habitude, azerty et qwerty au besoin).

## Buts

- Régler dans Angband tout ce qu'offrait Oryx : touches, couches, appui long, double appui, combos, macros, couleurs, délais.
- Changer de disposition Windows (bépo, azerty, qwerty) à la main ou selon l'appli au premier plan, avec la couche et la couleur qui vont avec.
- Une touche du clavier peut lancer n'importe quelle action d'Angband (scène, volume, OBS…).
- Voir les lettres réellement produites par chaque touche dans la disposition choisie.

## Hors sujet

- Lire ou afficher les touches frappées. Angband ne reçoit que la couche active et les touches « action Angband ».
- Flasher depuis Angband. C'est fait une fois, avec l'outil de ZSA.

## Approches étudiées

| | Pour | Contre |
|---|---|---|
| A. Garder Oryx pour éditer | rien à refaire | dépendance à un site ; refusé |
| B1. Angband compile un firmware à chaque changement | aucune limite | chaîne de compilation sur le PC, un flash par changement |
| **B2. Un firmware flashé une fois, réglé à chaud** | changement immédiat, base existante | un premier flash |

B2 est retenue. Vial (GPL) fournit déjà un firmware Moonlander réglable par USB. Angband y ajoute une petite couche : couleurs par couche, changement de couche, touches « action Angband ».

## Morceaux

| Morceau | Rôle |
|---|---|
| `firmware/moonlander/` | keymap Vial d'Angband, compilé par GitHub (`firmware.yml`) |
| `crates/angband-core/src/keyboard.rs` | modèle : profils, modes, règles |
| `crates/angband-keyboard/` | protocole, synchronisation, thread USB |
| `crates/angband-win/src/layout.rs` | dispositions Windows et lettres produites |
| `app/ui/keyboard*.js`, `keys.js` | onglet Clavier |

## Règles

- **Angband fait foi.** À la connexion, il lit le clavier et n'écrit que les différences. Sans profil enregistré, il reprend celui du clavier.
- **Le clavier est autonome** : touches, macros et couleurs y sont stockées et marchent sans Angband.
- **Modes** : un nom, une disposition Windows, et au choix une couche et une couleur. Le premier est celui de départ. Changer de mode n'écrit rien dans la mémoire du clavier.
- **Règles** : appli au premier plan vers mode. Quand plus aucune règle ne s'applique, le mode d'avant revient.
- **Macros verrouillées** : le firmware exige de maintenir deux touches avant d'accepter une macro, pour qu'un logiciel malveillant ne puisse pas en glisser une. On garde cette protection.
- **Texte dans une macro** : converti en appuis selon la disposition choisie à la saisie, car le clavier envoie des positions et non des lettres.
- Un firmware ZSA d'origine est reconnu et laissé intact.

## Protocole ajouté

Rapport de 32 octets, sur le canal de Vial. Demande `0x50`, réponse en écho ; événement `0x51`.

| Demande | Contenu |
|---|---|
| `50 00` | présentation : `50 00 version couches leds 'A' 'N' 'G'` |
| `50 01` | couche active |
| `50 02 n` | aller à la couche n |
| `50 03 couche début nombre` | lire des couleurs (TSV, 8 au plus) |
| `50 04 couche début nombre …` | écrire des couleurs |
| `50 05 couche` | garder les couleurs de cette couche |
| `50 06 t s v` | teinte passagère des touches sans couleur (`0 0 0` : aucune) |

Événements : `51 01 couche`, `51 02 numéro enfoncée`.
Une couleur `0 0 0` veut dire « pas de couleur » : l'animation reste visible.

## À vérifier sur le matériel

Tout ce qui touche au clavier : flash, écriture en mémoire, couleurs, ordre des LED, touches de déverrouillage.

## Ajouts pendant la réalisation

- **Bascule de mode.** Une action « Mode de frappe » peut revenir au premier mode au second appui. La couche de base suffit alors pour les trois dispositions : le clavier envoie des positions, Windows choisit les lettres.
- **Fichiers de profil.** Un profil s'enregistre et s'ouvre en JSON, avec les actions que ses touches lancent.
- **Reprise d'Oryx, une fois.** Une touche vide d'Oryx laisse passer la couche du dessous. Les anciens noms QMK qu'Oryx emploie encore sont dans `keynames.tsv`.
