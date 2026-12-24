# Système visuel d'Angband

La fenêtre et l'extension Firefox reprennent le style de [neu](https://neu.beyondtheinnovation.com) (licence MIT) : tout est taillé dans une seule matière sombre, et seule la lumière dessine les contrôles. Les composants d'origine demandent React et Tailwind ; l'interface d'Angband n'a pas de dépendance, donc `app/ui/style.css` en refait les jetons et les formes en CSS.

## L'idée

Un contrôle bombé se presse. Un contrôle creusé se remplit ou contient. La lumière vient toujours d'en haut à gauche, et le survol ne change jamais le relief.

| Forme | Usage |
|---|---|
| Bombé (`--convex`, `--raised`) | boutons, listes déroulantes, touches du Moonlander, capuchons |
| Creusé (`--concave`, `--sunk`) | champs, curseurs, plateau des onglets, commande choisie sur la façade |
| Capuchon clair (`--cap`) | onglet ouvert, pastille des interrupteurs |

## Couleurs et relief

Tout se déduit de `--surface`, en tête de `style.css` : ombres, reflets, texte, accent. Pour changer de teinte, ne changer qu'elle, et reporter les valeurs dans `extension/popup.css`, qui les écrit en dur.

`--depth` règle le relief d'un élément : 1 pour une grande surface, 0,6 pour une carte, 0,33 pour un bouton ou un champ, 0,2 pour une touche de clavier. Il ne s'hérite pas.

L'accent bleu veut dire « choisi » ou « à faire ». Les autres couleurs vives viennent des LED et des ampoules, donc des réglages de l'utilisateur.

## La façade

Chaque commande porte dessous ce qu'elle fait : tout le profil se lit sans cliquer. Le texte vient de `describe()` dans `model.js` ; toute nouvelle action doit y avoir un texte (un test le vérifie). L'anneau et la rainure prennent la couleur de la LED et se remplissent jusqu'à la position réelle.

## Le Moonlander

Des touches bombées dans un plateau creusé. Chaque touche porte ce qu'elle écrira vraiment : les lettres viennent de Windows, selon le mode de frappe. Le trait du bas est la couleur de sa LED. Sous le dessin, les listes ; à droite, le détail, comme pour les ampoules.

## Typographie

Segoe UI, comme neu sous Windows. Bahnschrift resserrée là où la place manque : sous les commandes et sur les touches. 24 px pour le titre d'un volet, 16 px pour une section, 14 px pour le reste. Jamais de capitales décoratives.

## Mise en page

- Deux volets : à gauche ce qu'on choisit (façade ou liste), à droite ses réglages.
- Une carte par section, des lignes « libellé, champ » sur deux colonnes fixes.
- Un réglage seul est un interrupteur ; un choix parmi plusieurs est une case.
- Une suppression se confirme par un second clic sur le même bouton.
