# Système visuel d'Angband

La fenêtre s'inspire des consoles de mixage de studio. Les valeurs sont les variables CSS en tête de `app/ui/style.css`.

## L'idée

**La bande.** Les ingénieurs du son collent une bande de papier sous leurs faders et y écrivent ce que chacun commande. Ici, chaque rangée de la façade a la sienne : tout le profil se lit sans cliquer. Le texte vient de `describe()` dans `model.js` ; toute nouvelle action doit y avoir une étiquette (un test le vérifie).

C'est le seul élément expressif. Le reste se tait.

## Couleurs

| Variable | Valeur | Rôle |
|---|---|---|
| `--enamel` | `#33464f` | fond, bleu-gris émaillé |
| `--enamel-deep` | `#293a42` | barre du haut, champs |
| `--enamel-high` | `#40555f` | volet de réglages |
| `--ink`, `--ink-soft` | `#f0f3ee`, `#b9c7c9` | texte, texte secondaire |
| `--tape`, `--tape-ink` | `#f3e8be`, `#25220f` | bande, sélection, action principale |
| `--face` | `#15181a` | façade de la PCPanel, rails |

Le crème est le seul accent : il veut dire « choisi » ou « à faire ». Les autres couleurs vives viennent des LED et des ampoules, donc des réglages de l'utilisateur.

## Le Moonlander

Dessiné sur la même façade noire que la PCPanel. Chaque touche porte ce qu'elle écrira vraiment : les lettres viennent de Windows, selon le mode de frappe. La couleur d'une touche est celle de sa LED. Sous le dessin, les listes ; à droite, le détail, comme pour les ampoules.

## Typographie

Bahnschrift, la DIN fournie avec Windows : une seule famille, resserrée sur la bande. 26 px pour le titre d'un volet, 17 px pour une section, 15 px pour le reste. Jamais de capitales décoratives.

## Mise en page

- Deux volets : à gauche ce qu'on choisit (façade ou liste), à droite ses réglages.
- Réglages en lignes « libellé, champ », sur deux colonnes fixes. Pas de cartes : un filet sépare les sections.
- Coins de 3 px pour les contrôles, 16 px pour la façade, qui est un objet.
- Une suppression se confirme par un second clic sur le même bouton.
