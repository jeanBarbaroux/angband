# Firmware Angband pour Moonlander

Vial (GPL-2.0-or-later) avec trois ajouts : couleurs par couche, changement de couche depuis le PC, touches « action Angband ». Le code ajouté est sous la même licence.

**Matériel : Moonlander Mark I, révision A** (USB `3297:1969`). La révision B (`3297:1972`) a un autre chargeur de démarrage et n'est pas prise en charge. L'onglet Clavier de Angband dit laquelle est branchée.

## Obtenir le fichier

GitHub le compile à chaque changement : onglet **Actions**, workflow **Firmware Moonlander**, fichier `angband-moonlander`.

## Flasher, une seule fois

1. Garde de côté ton fichier de firmware actuel (depuis Oryx) : c'est le retour en arrière.
2. Ouvre Keymapp, ou `zapp flash angband-moonlander.bin`, et choisis le fichier.
3. Appuie sur le bouton de réinitialisation du clavier, avec un trombone.
4. Rebranche le clavier. Angband le reconnaît et y écrit ton profil.

Pour revenir au firmware d'origine, refais la même chose avec l'ancien fichier. Le mode de flash est gravé dans la puce : un mauvais firmware ne le supprime pas.
