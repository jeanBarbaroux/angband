// Clavier Moonlander, sans interface : géométrie, codes de touche QMK, opérations sur un profil.

import { uniqueName } from "./model.js";

export const KEY_COUNT = 72;
export const LAYER_MAX = 16;
export const LIST_MAX = 32;

// --- Géométrie ---------------------------------------------------------------

/** `[x, y, largeur, hauteur]` de chaque touche, en unités, dans l'ordre du firmware. */
export const GEOMETRY = (() => {
  const drop = { 0: 0.375, 1: 0.375, 2: 0.125, 3: 0, 4: 0.125, 5: 0.25, 6: 0.25, 10: 0.25, 11: 0.25, 12: 0.125, 13: 0, 14: 0.125, 15: 0.375, 16: 0.375 };
  const row = (r, from, to) => Array.from({ length: to - from + 1 }, (_, i) => [from + i, r + drop[from + i], 1, 1]);
  return [
    ...[0, 1, 2].flatMap((r) => [...row(r, 0, 6), ...row(r, 10, 16)]),
    ...row(3, 0, 5),
    ...row(3, 11, 16),
    ...row(4, 0, 4),
    [5, 4.5, 2, 1],
    [10, 4.5, 2, 1],
    ...row(4, 12, 16),
    ...[5, 6, 7, 9, 10, 11].map((x) => [x, 5.5, 1, 1.5]),
  ];
})();

// --- Codes de base -----------------------------------------------------------

/** Touches sans caractère : `[nom QMK, code, nom, texte sur la touche]`. */
export const GROUPS = {
  "Édition": [
    ["KC_ENTER", 0x28, "Entrée", "⏎"], ["KC_ESCAPE", 0x29, "Échap", "Échap"], ["KC_BACKSPACE", 0x2a, "Retour arrière", "⌫"],
    ["KC_TAB", 0x2b, "Tabulation", "Tab"], ["KC_SPACE", 0x2c, "Espace", "Espace"], ["KC_DELETE", 0x4c, "Supprimer", "Suppr"],
    ["KC_INSERT", 0x49, "Insertion", "Inser"], ["KC_CAPS_LOCK", 0x39, "Verrouillage majuscules", "Verr. maj"],
    ["KC_APPLICATION", 0x65, "Menu contextuel", "Menu"],
  ],
  "Déplacement": [
    ["KC_LEFT", 0x50, "Flèche gauche", "←"], ["KC_DOWN", 0x51, "Flèche bas", "↓"], ["KC_UP", 0x52, "Flèche haut", "↑"], ["KC_RIGHT", 0x4f, "Flèche droite", "→"],
    ["KC_HOME", 0x4a, "Début", "Début"], ["KC_END", 0x4d, "Fin", "Fin"], ["KC_PAGE_UP", 0x4b, "Page précédente", "Page ↑"], ["KC_PAGE_DOWN", 0x4e, "Page suivante", "Page ↓"],
  ],
  "Modificateurs": [
    ["KC_LEFT_CTRL", 0xe0, "Ctrl gauche", "Ctrl"], ["KC_LEFT_SHIFT", 0xe1, "Maj gauche", "Maj"], ["KC_LEFT_ALT", 0xe2, "Alt", "Alt"], ["KC_LEFT_GUI", 0xe3, "Windows gauche", "Win"],
    ["KC_RIGHT_CTRL", 0xe4, "Ctrl droite", "Ctrl"], ["KC_RIGHT_SHIFT", 0xe5, "Maj droite", "Maj"], ["KC_RIGHT_ALT", 0xe6, "AltGr", "AltGr"], ["KC_RIGHT_GUI", 0xe7, "Windows droite", "Win"],
  ],
  "Fonctions": [
    ...Array.from({ length: 12 }, (_, i) => [`KC_F${i + 1}`, 0x3a + i, `F${i + 1}`, `F${i + 1}`]),
    ...Array.from({ length: 12 }, (_, i) => [`KC_F${i + 13}`, 0x68 + i, `F${i + 13}`, `F${i + 13}`]),
    ["KC_PRINT_SCREEN", 0x46, "Impression écran", "Impr"], ["KC_SCROLL_LOCK", 0x47, "Arrêt défilement", "Défil"], ["KC_PAUSE", 0x48, "Pause", "Pause"],
  ],
  "Pavé numérique": [
    ...Array.from({ length: 9 }, (_, i) => [`KC_KP_${i + 1}`, 0x59 + i, `Pavé ${i + 1}`, `${i + 1}`]),
    ["KC_KP_0", 0x62, "Pavé 0", "0"], ["KC_KP_DOT", 0x63, "Pavé point", "."], ["KC_KP_SLASH", 0x54, "Pavé diviser", "÷"], ["KC_KP_ASTERISK", 0x55, "Pavé multiplier", "×"],
    ["KC_KP_MINUS", 0x56, "Pavé moins", "−"], ["KC_KP_PLUS", 0x57, "Pavé plus", "+"], ["KC_KP_ENTER", 0x58, "Pavé Entrée", "⏎"], ["KC_NUM_LOCK", 0x53, "Verrouillage numérique", "Verr. num"],
  ],
  "Son et système": [
    ["KC_AUDIO_VOL_UP", 0xa9, "Volume plus", "Vol +"], ["KC_AUDIO_VOL_DOWN", 0xaa, "Volume moins", "Vol −"], ["KC_AUDIO_MUTE", 0xa8, "Muet", "Muet"],
    ["KC_MEDIA_PLAY_PAUSE", 0xae, "Lecture ou pause", "Lecture"], ["KC_MEDIA_NEXT_TRACK", 0xab, "Piste suivante", "Suiv."], ["KC_MEDIA_PREV_TRACK", 0xac, "Piste précédente", "Préc."],
    ["KC_MEDIA_STOP", 0xad, "Arrêter la lecture", "Stop"], ["KC_MEDIA_SELECT", 0xaf, "Lecteur multimédia", "Lecteur"],
    ["KC_BRIGHTNESS_UP", 0xbd, "Écran plus clair", "Écran +"], ["KC_BRIGHTNESS_DOWN", 0xbe, "Écran plus sombre", "Écran −"],
    ["KC_CALCULATOR", 0xb2, "Calculatrice", "Calc."], ["KC_MY_COMPUTER", 0xb3, "Explorateur de fichiers", "Fichiers"], ["KC_MAIL", 0xb1, "Messagerie", "Mail"],
    ["KC_WWW_HOME", 0xb5, "Navigateur", "Web"], ["KC_WWW_BACK", 0xb6, "Page web précédente", "Web ←"], ["KC_WWW_FORWARD", 0xb7, "Page web suivante", "Web →"],
    ["KC_WWW_REFRESH", 0xb9, "Actualiser la page", "Actual."], ["KC_WWW_SEARCH", 0xb4, "Rechercher", "Cherch."],
    ["KC_SYSTEM_SLEEP", 0xa6, "Mettre le PC en veille", "Veille"], ["KC_SYSTEM_POWER", 0xa5, "Éteindre le PC", "Éteindre"], ["KC_SYSTEM_WAKE", 0xa7, "Réveiller le PC", "Réveil"],
  ],
  "Souris": [
    ["MS_UP", 0xcd, "Souris vers le haut", "Souris ↑"], ["MS_DOWN", 0xce, "Souris vers le bas", "Souris ↓"], ["MS_LEFT", 0xcf, "Souris à gauche", "Souris ←"], ["MS_RGHT", 0xd0, "Souris à droite", "Souris →"],
    ["MS_BTN1", 0xd1, "Clic gauche", "Clic g."], ["MS_BTN2", 0xd2, "Clic droit", "Clic d."], ["MS_BTN3", 0xd3, "Clic du milieu", "Clic m."], ["MS_BTN4", 0xd4, "Bouton souris précédent", "Clic ←"], ["MS_BTN5", 0xd5, "Bouton souris suivant", "Clic →"],
    ["MS_WHLU", 0xd9, "Molette vers le haut", "Mol. ↑"], ["MS_WHLD", 0xda, "Molette vers le bas", "Mol. ↓"], ["MS_WHLL", 0xdb, "Molette à gauche", "Mol. ←"], ["MS_WHLR", 0xdc, "Molette à droite", "Mol. →"],
    ["MS_ACL0", 0xdd, "Souris lente", "Lente"], ["MS_ACL1", 0xde, "Souris moyenne", "Moyenne"], ["MS_ACL2", 0xdf, "Souris rapide", "Rapide"],
  ],
};

/** Commandes exécutées par le clavier lui-même. */
export const SPECIALS = [
  ["QK_CAPS_WORD_TOGGLE", 0x7c73, "Majuscules pour un mot", "Mot maj"],
  ["QK_REPEAT_KEY", 0x7c79, "Répéter la dernière touche", "Répéter"],
  ["QK_ALT_REPEAT_KEY", 0x7c7a, "Répéter autrement", "Rép. alt"],
  ["QK_LAYER_LOCK", 0x7c7b, "Verrouiller la couche tenue", "Verr. couche"],
  ["QK_GRAVE_ESCAPE", 0x7c16, "Échap, ou touche du haut à gauche avec Maj", "Échap `"],
  ["QK_LOCK", 0x7c59, "Garder enfoncée la touche suivante", "Bloquer"],
  ["QK_AUTO_SHIFT_TOGGLE", 0x7c15, "Majuscule en appuyant longtemps : activer ou non", "Maj auto"],
  ["QK_COMBO_TOGGLE", 0x7c52, "Combos : activer ou non", "Combos"],
  ["QK_KEY_OVERRIDE_TOGGLE", 0x7c5d, "Remplacements : activer ou non", "Rempl."],
  ["QK_DYNAMIC_MACRO_RECORD_START_1", 0x7c53, "Enregistrer la macro volante 1", "Enreg. 1"],
  ["QK_DYNAMIC_MACRO_RECORD_START_2", 0x7c54, "Enregistrer la macro volante 2", "Enreg. 2"],
  ["QK_DYNAMIC_MACRO_RECORD_STOP", 0x7c55, "Finir l'enregistrement", "Fin enr."],
  ["QK_DYNAMIC_MACRO_PLAY_1", 0x7c56, "Jouer la macro volante 1", "Jouer 1"],
  ["QK_DYNAMIC_MACRO_PLAY_2", 0x7c57, "Jouer la macro volante 2", "Jouer 2"],
  ["QK_RGB_MATRIX_TOGGLE", 0x7842, "Lumière : allumer ou éteindre", "Lumière"],
  ["QK_RGB_MATRIX_MODE_NEXT", 0x7843, "Lumière : effet suivant", "Effet +"],
  ["QK_RGB_MATRIX_MODE_PREVIOUS", 0x7844, "Lumière : effet précédent", "Effet −"],
  ["QK_RGB_MATRIX_HUE_UP", 0x7845, "Lumière : teinte suivante", "Teinte +"],
  ["QK_RGB_MATRIX_HUE_DOWN", 0x7846, "Lumière : teinte précédente", "Teinte −"],
  ["QK_RGB_MATRIX_SATURATION_UP", 0x7847, "Lumière : plus vive", "Vive"],
  ["QK_RGB_MATRIX_SATURATION_DOWN", 0x7848, "Lumière : plus pâle", "Pâle"],
  ["QK_RGB_MATRIX_VALUE_UP", 0x7849, "Lumière : plus forte", "Lum. +"],
  ["QK_RGB_MATRIX_VALUE_DOWN", 0x784a, "Lumière : plus faible", "Lum. −"],
  ["QK_RGB_MATRIX_SPEED_UP", 0x784b, "Lumière : plus rapide", "Vit. +"],
  ["QK_RGB_MATRIX_SPEED_DOWN", 0x784c, "Lumière : plus lente", "Vit. −"],
  ["", 0x7e00, "Couleurs des couches : montrer ou non", "Couleurs"],
  ["", 0x7e01, "Intensité des voyants du clavier", "Voyants"],
  ["QK_REBOOT", 0x7c01, "Redémarrer le clavier", "Redém."],
  ["QK_BOOTLOADER", 0x7c00, "Passer le clavier en mode flash", "Flash"],
];

const NAMED = new Map([...Object.values(GROUPS).flat(), ...SPECIALS].map(([, code, name, cap]) => [code, { name, cap }]));

// --- Rôles -------------------------------------------------------------------

export const ROLES = {
  key: "Une touche",
  holdMod: "Une touche, et un modificateur si je la maintiens",
  holdLayer: "Une touche, et une couche si je la maintiens",
  layer: "Changer de couche",
  oneShot: "Modificateur pour la touche suivante",
  dance: "Plusieurs gestes",
  macro: "Macro",
  app: "Action Angband",
  special: "Commande du clavier",
  through: "La même que la couche du dessous",
  none: "Rien",
};

export const LAYER_MOVES = {
  mo: ["Tant que je maintiens", 0x5220],
  tg: ["Allumer ou éteindre", 0x5260],
  to: ["Y aller et quitter les autres", 0x5200],
  osl: ["Pour la touche suivante", 0x5280],
  tt: ["Maintien, ou bascule en tapant plusieurs fois", 0x52c0],
  df: ["Couche de départ, jusqu'au débranchement", 0x5240],
  pdf: ["Couche de départ, retenue par le clavier", 0x52e0],
  lm: ["Maintien, avec un modificateur", 0x5000],
};

export const MODS = [["Ctrl", 1], ["Maj", 2], ["Alt", 4], ["Win", 8]];
/** Modificateurs du côté droit : Alt devient AltGr. */
export const RIGHT = 0x10;

export function decode(code) {
  const layer = code & 0x0f;
  if (code === 0) return { role: "none" };
  if (code === 1) return { role: "through" };
  if (code <= 0x1fff) return { role: "key", mods: code >> 8, key: code & 0xff };
  if (code <= 0x3fff) return { role: "holdMod", mods: (code >> 8) & 0x1f, key: code & 0xff };
  if (code <= 0x4fff) return { role: "holdLayer", layer: (code >> 8) & 0x0f, key: code & 0xff };
  if (code <= 0x51ff) return { role: "layer", move: "lm", layer: (code >> 5) & 0x0f, mods: code & 0x1f };
  if (code >= 0x52a0 && code <= 0x52bf) return { role: "oneShot", mods: code & 0x1f };
  for (const [move, [, base]] of Object.entries(LAYER_MOVES)) {
    if (move !== "lm" && code >= base && code < base + LAYER_MAX) return { role: "layer", move, layer };
  }
  if (code >= 0x5700 && code < 0x5700 + LIST_MAX) return { role: "dance", index: code - 0x5700 };
  if (code >= 0x7700 && code < 0x7700 + LIST_MAX) return { role: "macro", index: code - 0x7700 };
  if (code >= 0x7e40 && code < 0x7e40 + LIST_MAX) return { role: "app", index: code - 0x7e40 };
  return { role: "special", code };
}

export function encode(k) {
  switch (k.role) {
    case "none":
      return 0;
    case "through":
      return 1;
    case "key":
      return (k.mods << 8) | k.key;
    case "holdMod":
      return 0x2000 | (k.mods << 8) | k.key;
    case "holdLayer":
      return 0x4000 | (k.layer << 8) | k.key;
    case "layer":
      return k.move === "lm" ? 0x5000 | (k.layer << 5) | k.mods : LAYER_MOVES[k.move][1] | k.layer;
    case "oneShot":
      return 0x52a0 | k.mods;
    case "dance":
      return 0x5700 | k.index;
    case "macro":
      return 0x7700 | k.index;
    case "app":
      return 0x7e40 | k.index;
    default:
      return k.code;
  }
}

/** Point de départ quand on change le rôle d'une touche ; sa lettre est gardée si possible. */
export function withRole(code, role) {
  const old = decode(code);
  const key = old.key || 0x04;
  const start = {
    key: { mods: 0, key },
    holdMod: { mods: 1, key },
    holdLayer: { layer: 1, key },
    layer: { move: "mo", layer: 1 },
    oneShot: { mods: 2 },
    dance: { index: 0 },
    macro: { index: 0 },
    app: { index: 0 },
    special: { code: SPECIALS[0][1] },
  };
  return encode({ role, ...start[role] });
}

// --- Étiquettes --------------------------------------------------------------

/** Devant un accent, dans les légendes : la touche est morte, elle attend une lettre. */
const DEAD = "◌";
const bare = (s) => s.replace(DEAD, "");

export function modsText(mods) {
  // Noms d'usage des combinaisons complètes.
  if ((mods & 0x0f) === 0x0f) return "Hyper";
  if ((mods & 0x0f) === 0x07) return "Meh";
  const right = mods & RIGHT;
  return MODS.filter(([, bit]) => mods & bit)
    .map(([name]) => (right && name === "Alt" ? "AltGr" : name))
    .join("+");
}

const at = (list, i, what) => list?.[i]?.name || `${what} ${i + 1}`;
const layerName = (ctx, i) => ctx.layers?.[i]?.name || `Couche ${i}`;

/** Texte d'une touche simple : principal, avec Maj, avec AltGr. */
function plain(key, legends) {
  const known = NAMED.get(key);
  if (known) return { main: known.cap };
  const l = legends?.[key]?.map(bare);
  if (!l) return { main: `0x${key.toString(16)}` };
  const letter = l[0] !== l[1] && l[0].toUpperCase() === l[1];
  const alt = l[2] && l[2] !== l[0] ? l[2] : "";
  return letter ? { main: l[1], alt } : { main: l[0] || l[1], top: l[0] ? l[1] : "", alt };
}

/**
 * Ce qui s'écrit sur une touche : `main`, et selon les cas `top`, `alt` et `hold` (maintien).
 * `ctx` : `{ legends, layers, tapDances, macros, actions }`.
 */
export function cap(code, ctx) {
  const k = decode(code);
  switch (k.role) {
    case "none":
      return { main: "" };
    case "through":
      return { main: "▽", quiet: true };
    case "key": {
      if (!k.mods) return plain(k.key, ctx.legends);
      if (!k.key) return { main: modsText(k.mods) };
      // Maj ou AltGr seuls donnent un caractère : on l'affiche tel quel.
      const level = { 0x02: 1, 0x12: 1, 0x14: 2, 0x16: 3 }[k.mods];
      const c = level && ctx.legends?.[k.key]?.[level];
      return c ? { main: bare(c) } : { main: plain(k.key, ctx.legends).main, hold: `${modsText(k.mods)} +` };
    }
    case "holdMod":
      return { ...plain(k.key, ctx.legends), hold: modsText(k.mods) };
    case "holdLayer":
      return { ...plain(k.key, ctx.legends), hold: layerName(ctx, k.layer) };
    case "layer":
      return { main: layerName(ctx, k.layer), hold: { mo: "maintien", tg: "bascule", to: "aller", osl: "une fois", tt: "maintien", df: "départ", pdf: "départ", lm: modsText(k.mods ?? 0) }[k.move] };
    case "oneShot":
      return { main: modsText(k.mods), hold: "une fois" };
    case "dance": {
      const d = ctx.tapDances?.[k.index];
      if (!d) return { main: `Geste ${k.index + 1}` };
      return d.name ? { main: d.name } : { main: d.tap ? cap(d.tap, { ...ctx, tapDances: [] }).main : `Geste ${k.index + 1}`, hold: "gestes" };
    }
    case "macro":
      return { main: at(ctx.macros, k.index, "Macro") };
    case "app":
      return { main: at(ctx.actions, k.index, "Action") };
    default:
      return { main: NAMED.get(k.code)?.cap ?? `0x${k.code.toString(16)}` };
  }
}

/** Nom complet, pour les listes et les lecteurs d'écran. */
export function keyName(code, ctx) {
  if (code === 0) return "Rien";
  if (code === 1) return "Comme la couche du dessous";
  const k = decode(code);
  const known = NAMED.get(k.role === "key" && !k.mods ? k.key : k.code);
  if (known) return known.name;
  const c = cap(code, ctx);
  if (k.role === "key") return c.hold ? `${c.hold} ${c.main}` : c.main;
  return c.hold ? `${c.main} (${c.hold})` : c.main;
}

// --- Choix d'une touche ------------------------------------------------------

/** Touches qui produisent un caractère dans la disposition affichée. */
export const characterKeys = (legends) =>
  Object.keys(legends ?? {})
    .map(Number)
    // 0x32 est la jumelle de 0x31, 0x2c est « Espace ».
    .filter((k) => k !== 0x32 && k !== 0x2c)
    .sort((a, b) => a - b);

const LEVELS = [0, 0x0200, 0x1400, 0x1600];

/** Code qui tape ce caractère, touche morte comprise ; `null` s'il est introuvable. */
export function codeFor(char, legends) {
  for (const want of [char, DEAD + char]) {
    for (let level = 0; level < 4; level++) {
      const key = Object.keys(legends ?? {}).find((k) => legends[k][level] === want);
      if (key) return LEVELS[level] | Number(key);
    }
  }
  return null;
}

const plainText = (s) => s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "");

/** Caractère écrit par ce code, majuscule comprise ; vide si ce n'en est pas un. */
export function typed(code, legends) {
  const level = LEVELS.indexOf(code & 0xff00);
  return (level >= 0 && legends?.[code & 0xff]?.[level]?.trim()) || "";
}

/** Résultats de recherche : le caractère tapé d'abord, puis les noms. `simple` : sans modificateur. */
export function searchKeys(query, legends, simple = false) {
  const q = query.trim();
  if (!q) return [];
  const found = [];
  if ([...q].length === 1) {
    const code = codeFor(q, legends) ?? codeFor(q.toLowerCase(), legends);
    if (code !== null && (!simple || code <= 0xff)) found.push(code);
  }
  const words = plainText(q);
  for (const [, code, name, short] of Object.values(GROUPS).flat()) {
    if (plainText(`${name} ${short}`).includes(words) && !found.includes(code)) found.push(code);
  }
  return found;
}

const ACCENTS = { "\u0300": "`", "\u0301": "´", "\u0302": "^", "\u0303": "~", "\u0308": "¨", "\u0327": "¸", "\u030c": "ˇ", "\u0304": "¯", "\u030a": "°", "\u0328": "˛", "\u0306": "˘" };

/**
 * Suite de frappes qui écrit ce texte. `missing` : caractères impossibles dans cette disposition.
 */
export function typeText(text, legends) {
  const steps = [];
  const missing = new Set();
  const tap = (key) => steps.push({ kind: "tap", key });
  for (const char of text.replace(/\r\n?/g, "\n").normalize("NFC")) {
    if (char === "\n") tap(0x28);
    else if (char === "\t") tap(0x2b);
    else if (char === " ") tap(0x2c);
    else {
      const direct = codeFor(char, legends);
      const isDead = direct !== null && !Object.values(legends).some((l) => l.includes(char));
      if (direct !== null) {
        tap(direct);
        // Une touche morte suivie d'un espace écrit l'accent seul.
        if (isDead) tap(0x2c);
        continue;
      }
      const [letter, mark, extra] = char.normalize("NFD");
      const accent = mark && !extra && codeFor(ACCENTS[mark] ?? "", legends);
      const base = accent && codeFor(letter, legends);
      if (accent && base !== null) {
        tap(accent);
        tap(base);
      } else missing.add(char);
    }
  }
  return { steps, missing: [...missing] };
}

// --- Réglages ----------------------------------------------------------------

/** `[groupe, [[numéro, libellé, unité ou null, maximum, bit]]]` ; un `bit` désigne une case à cocher. */
export const SETTINGS = [
  ["Appui court ou long", [
    [7, "Durée d'un appui long", "ms", 10000],
    [22, "Long dès qu'une autre touche est frappée entre-temps", null, 1, 0],
    [23, "Long dès qu'une autre touche est enfoncée", null, 1, 0],
    [26, "Court si l'autre touche est du même côté", null, 1, 0],
    [24, "Un appui long sans autre touche tape quand même la lettre", null, 1, 0],
    [25, "Répétition après un double appui avant", "ms", 10000],
    [27, "Toujours court en frappe rapide, avant", "ms", 10000],
    [20, "Appuis pour basculer une couche", "fois", 100],
  ]],
  ["Combos et modificateurs", [
    [2, "Délai entre les touches d'un combo", "ms", 10000],
    [5, "Appuis pour bloquer un modificateur « une fois »", "fois", 50],
    [6, "Abandon d'un modificateur « une fois » après", "ms", 60000],
  ]],
  ["Majuscule en appuyant longtemps", [
    [3, "Activer", null, 1, 0],
    [4, "Durée avant la majuscule", "ms", 1000],
    [3, "Aussi quand un modificateur est tenu", null, 1, 1],
    [3, "Pas pour les lettres", null, 1, 4],
    [3, "Pas pour les chiffres", null, 1, 3],
    [3, "Pas pour les autres signes", null, 1, 2],
    [3, "Répéter la touche ensuite", null, 1, 5],
  ]],
  ["Souris au clavier", [
    [9, "Départ du pointeur après", "ms", 10000],
    [10, "Pas toutes les", "ms", 10000],
    [11, "Taille d'un pas", "px", 1000],
    [12, "Vitesse maximale", null, 1000],
    [13, "Pas avant la vitesse maximale", null, 1000],
    [14, "Départ de la molette après", "ms", 10000],
    [15, "Cran de molette toutes les", "ms", 10000],
    [16, "Vitesse maximale de la molette", null, 1000],
    [17, "Crans avant la vitesse maximale", null, 1000],
  ]],
  ["Compatibilité", [
    [21, "Accepter plus de six touches à la fois", null, 1, 7],
    [21, "Bloquer la touche Windows", null, 1, 4],
    [21, "Échanger Ctrl et Verrouillage majuscules", null, 1, 0],
    [21, "Échanger Alt et Windows à gauche", null, 1, 2],
    [18, "Durée d'une frappe simulée", "ms", 1000],
    [19, "Durée simulée du verrouillage majuscules", "ms", 1000],
  ]],
];

/** Animations de fond, par numéro. */
export const EFFECTS = [
  [0, "Éteint"], [2, "Couleur unie"], [3, "Couleur unie, modificateurs à part"], [4, "Dégradé de haut en bas"], [5, "Dégradé de gauche à droite"],
  [6, "Respiration"], [7, "Bande pâle"], [8, "Bande sombre"], [9, "Hélice pâle"], [10, "Hélice sombre"], [11, "Spirale pâle"], [12, "Spirale sombre"],
  [13, "Toutes les teintes"], [14, "Arc-en-ciel horizontal"], [15, "Arc-en-ciel vertical"], [16, "Chevrons arc-en-ciel"],
  [17, "Arc-en-ciel vers le centre"], [18, "Arc-en-ciel vers deux centres"], [19, "Hélice arc-en-ciel"], [20, "Spirale arc-en-ciel"],
  [21, "Deux phares"], [22, "Phare arc-en-ciel"], [23, "Hélices arc-en-ciel"], [24, "Gouttes de pluie"], [25, "Gouttes multicolores"],
  [26, "Teinte qui respire"], [27, "Teinte en balancier"], [28, "Vague de teinte"], [29, "Chaleur de la frappe"], [30, "Pluie numérique"],
  [31, "Éclat de la touche frappée"], [32, "Teinte de la touche frappée"], [33, "Halo autour de la touche"], [34, "Halos multiples"], [35, "Croix sur la touche"], [36, "Croix multiples"],
  [37, "Rayons depuis la touche"], [38, "Rayons multiples"], [39, "Onde arc-en-ciel"], [40, "Ondes arc-en-ciel multiples"], [41, "Onde unie"], [42, "Ondes unies multiples"],
  [43, "Pluie de pixels"], [44, "Fractale"],
];

export const hsvToHex = ({ hue, sat, val }) => {
  const h = (hue / 256) * 6;
  const f = (n) => {
    const k = (n + h) % 6;
    return Math.round(val - val * (sat / 255) * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return "#" + [f(5), f(3), f(1)].map((n) => n.toString(16).padStart(2, "0")).join("");
};

/** Teinte et saturation d'une couleur choisie à l'écran ; l'intensité se règle à part. */
export function hexToHueSat(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  if (!d) return { hue: 0, sat: 0 };
  const h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return { hue: Math.round((h / 6) * 256) % 256, sat: Math.round((d / max) * 255) };
}

// --- Opérations sur un profil ------------------------------------------------

export const newLayer = (name, key = 1) => ({ name, keys: Array(KEY_COUNT).fill(key), colors: Array(KEY_COUNT).fill(null) });

/** Disposition d'usine : les lettres viennent ensuite de Windows (bépo, azerty ou qwerty). */
// prettier-ignore
const STARTER = [
  0x2e, 0x1e, 0x1f, 0x20, 0x21, 0x22, 0x50, 0x4f, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2d,
  0x4c, 0x14, 0x1a, 0x08, 0x15, 0x17, 0x5261, 0x5261, 0x1c, 0x18, 0x0c, 0x12, 0x13, 0x31,
  0x2a, 0x04, 0x16, 0x07, 0x09, 0x0a, 0x0f00, 0x0700, 0x0b, 0x0d, 0x0e, 0x0f, 0x33, 0x34,
  0xe1, 0x1d, 0x1b, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xe5,
  0x35, 0x64, 0xe2, 0x50, 0x4f, 0x29, 0x28, 0x52, 0x51, 0x2f, 0x30, 0xe6,
  0x2c, 0x2a, 0xe3, 0xe0, 0x2b, 0x28,
];

export function starterProfile(name) {
  return {
    name,
    layers: [{ ...newLayer("Base"), keys: [...STARTER] }, newLayer("Symboles")],
    tapDances: [],
    combos: [],
    overrides: [],
    altRepeats: [],
    macros: [],
    settings: {},
    light: null,
  };
}

/** Ce qu'il faut pour refaire ce profil ailleurs : lui-même et les actions que ses touches lancent. */
export const exportProfile = (keyboard, p) => ({ angband: "clavier", profile: p, actions: keyboard.actions });

/**
 * Ajoute un profil lu dans un fichier et le rend courant. Ses actions rejoignent les tiennes, sans doublon.
 * Lève une erreur si le fichier n'est pas un profil.
 */
export function importProfile(keyboard, file) {
  const p = file?.profile;
  const fits = (l) => Array.isArray(l?.keys) && l.keys.length === KEY_COUNT && l.keys.every((c) => Number.isInteger(c) && c >= 0 && c <= 0xffff);
  if (file?.angband !== "clavier" || !Array.isArray(p?.layers) || !p.layers.length || !p.layers.every(fits)) {
    throw new Error("Ce fichier n'est pas un profil de clavier Angband.");
  }
  const copy = { ...starterProfile(p.name || "Clavier"), ...JSON.parse(JSON.stringify(p)) };
  copy.name = uniqueName(copy.name, keyboard.profiles.map((x) => x.name));
  const moved = (file.actions ?? []).map((a) => {
    const same = keyboard.actions.findIndex((b) => b.name === a.name && JSON.stringify(b.action) === JSON.stringify(a.action));
    if (same >= 0) return same;
    if (keyboard.actions.length >= LIST_MAX) return null;
    return keyboard.actions.push(a) - 1;
  });
  mapCodes(copy, (code) => {
    const k = decode(code);
    if (k.role !== "app") return code;
    const index = moved[k.index] ?? null;
    return index === null ? 0 : encode({ role: "app", index });
  });
  keyboard.profiles.push(copy);
  keyboard.currentProfile = copy.name;
}

/** Applique `f` à chaque code de touche du profil. */
export function mapCodes(p, f) {
  for (const l of p.layers) l.keys = l.keys.map(f);
  for (const d of p.tapDances) for (const k of ["tap", "hold", "doubleTap", "tapHold"]) d[k] = f(d[k]);
  for (const c of p.combos) {
    c.keys = c.keys.map(f);
    c.output = f(c.output);
  }
  for (const o of p.overrides) [o.trigger, o.replacement] = [f(o.trigger), f(o.replacement)];
  for (const a of p.altRepeats) [a.key, a.alt] = [f(a.key), f(a.alt)];
  for (const m of p.macros) for (const s of m.steps) if (s.kind !== "delay") s.key = f(s.key);
}

/** Retire un numéro : les suivants reculent d'un, les touches qui l'utilisaient sont vidées. */
const without = (role, gone) => (code) => {
  const k = decode(code);
  if (k.role !== role || k.index < gone) return code;
  return k.index === gone ? 0 : encode({ ...k, index: k.index - 1 });
};

export function removeDance(p, i) {
  p.tapDances.splice(i, 1);
  mapCodes(p, without("dance", i));
}

export function removeMacro(p, i) {
  p.macros.splice(i, 1);
  mapCodes(p, without("macro", i));
}

/** Les actions sont communes à tous les profils. */
export function removeAction(keyboard, i) {
  keyboard.actions.splice(i, 1);
  for (const p of keyboard.profiles) mapCodes(p, without("app", i));
}

export function addLayer(p) {
  if (p.layers.length >= LAYER_MAX) return null;
  p.layers.push(newLayer(uniqueName("Nouvelle couche", p.layers.map((l) => l.name))));
  return p.layers.length - 1;
}

/** Retire une couche et corrige tout ce qui la désigne. La couche de base reste. */
export function removeLayer(keyboard, p, gone) {
  if (gone === 0 || !p.layers[gone]) return false;
  p.layers.splice(gone, 1);
  const shift = (i) => (i > gone ? i - 1 : i);
  mapCodes(p, (code) => {
    const k = decode(code);
    if (k.layer === undefined) return code;
    if (k.layer !== gone) return encode({ ...k, layer: shift(k.layer) });
    return k.role === "holdLayer" ? k.key : 0;
  });
  const low = (1 << gone) - 1;
  for (const o of p.overrides) o.layers = (o.layers & low) | ((o.layers >> 1) & ~low & 0x7fff) | (o.layers === 0xffff ? 0x8000 : 0);
  if (keyboard.currentProfile === p.name) {
    for (const m of keyboard.modes) if (typeof m.layer === "number") m.layer = m.layer === gone ? null : shift(m.layer);
  }
  return true;
}

function* buttonActions(config) {
  for (const d of Object.values(config.devices)) for (const p of d.profiles) yield* p.buttons;
  for (const a of config.keyboard.actions) yield a.action;
}

function rename(config, list, type, from, to) {
  to = to.trim();
  if (!to || list.some((x) => x.name === to)) return false;
  for (const x of list) if (x.name === from) x.name = to;
  for (const a of buttonActions(config)) if (a?.type === type && a.name === from) a.name = to;
  return true;
}

/** Renomme un mode, y compris dans les règles et les boutons. */
export function renameMode(config, from, to) {
  if (!rename(config, config.keyboard.modes, "keyboardMode", from, to)) return false;
  for (const r of config.keyboard.rules) if (r.mode === from) r.mode = to.trim();
  return true;
}

export function renameKeyboardProfile(config, from, to) {
  if (!rename(config, config.keyboard.profiles, "keyboardProfile", from, to)) return false;
  if (config.keyboard.currentProfile === from) config.keyboard.currentProfile = to.trim();
  return true;
}

export function removeMode(keyboard, name) {
  keyboard.modes = keyboard.modes.filter((m) => m.name !== name);
  keyboard.rules = keyboard.rules.filter((r) => r.mode !== name);
}
