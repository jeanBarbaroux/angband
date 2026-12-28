// Opérations sur la config, sans interface : même format que `config.json`.

export const ALL_LIGHTS = "*";
export const KNOBS = 5;

const clone = (v) => JSON.parse(JSON.stringify(v));

/** Forme comparable d'un nom, comme `slug` côté Rust. */
export const slug = (s) =>
  s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-|-$/g, "");

/** `base`, sinon « base 2 », « base 3 »… */
export function uniqueName(base, taken) {
  const used = new Set(taken.map(slug));
  if (!used.has(slug(base))) return base;
  for (let n = 2; ; n++) if (!used.has(slug(`${base} ${n}`))) return `${base} ${n}`;
}

export const controlName = (i) => (i < KNOBS ? `Molette ${i + 1}` : `Slider ${i - KNOBS + 1}`);

/** Mot sous un champ OBS quand il n'y a pas de liste. `status` : réponse de `obs_lists`, `null` avant la première. */
export function obsHint(enabled, status) {
  if (!enabled) return "Active OBS dans Réglages pour choisir dans la liste.";
  if (status === null || status === "connected") return "";
  return "OBS n'est pas connecté : tu peux écrire le nom à la main.";
}

// --- Profils -----------------------------------------------------------------

/** Les trois gestes d'un bouton : liste du profil, titre de l'éditeur, mot sur la façade. */
export const GESTURES = [
  ["buttons", "Appuyer", "clic"],
  ["hold", "Maintenir", "maintien"],
  ["double", "Double-clic", "double"],
];

const presses = (profile) => GESTURES.flatMap(([list]) => profile[list]);

/** Profil choisi à la main : le profil d'avant l'appli n'est plus à reprendre. */
export function chooseProfile(device, name) {
  device.currentProfile = name;
  delete device.autoFrom;
}

/** Lie une appli à ce profil, et la retire des autres. */
export function linkApps(device, name, apps) {
  const wanted = [...new Map(apps.map((a) => a.trim()).filter(Boolean).map((a) => [a.toLowerCase(), a])).values()];
  const taken = new Set(wanted.map((a) => a.toLowerCase()));
  for (const p of device.profiles) {
    p.apps = p.name === name ? wanted : p.apps.filter((a) => !taken.has(a.trim().toLowerCase()));
  }
}

export function emptyProfile(name) {
  const off = () => ({ mode: "static", color: "#000000" });
  return {
    name,
    analog: Array(9).fill(null),
    buttons: Array(5).fill(null),
    hold: Array(5).fill(null),
    double: Array(5).fill(null),
    apps: [],
    controls: Array.from({ length: 9 }, () => ({
      minTrim: 0,
      maxTrim: 100,
      logarithmic: false,
      buttonDebounceMs: 50,
    })),
    lighting: {
      mode: "custom",
      allColor: "#000000",
      rainbow: { phaseShift: 0, brightness: 255, speed: 20, reverse: false, vertical: false },
      wave: { hue: 0, brightness: 255, speed: 20, reverse: false, bounce: false },
      breath: { hue: 0, brightness: 255, speed: 20 },
      knobs: Array.from({ length: 5 }, off),
      sliderLabels: Array(4).fill("#000000"),
      sliders: Array.from({ length: 4 }, off),
      logo: off(),
    },
  };
}

export function addProfile(device) {
  const name = uniqueName("Nouveau profil", device.profiles.map((p) => p.name));
  device.profiles.push(emptyProfile(name));
  return name;
}

export function duplicateProfile(device, name) {
  const at = device.profiles.findIndex((p) => p.name === name);
  if (at < 0) return null;
  const copy = clone(device.profiles[at]);
  copy.name = uniqueName(`${name} (copie)`, device.profiles.map((p) => p.name));
  copy.apps = []; // une appli n'active qu'un profil
  device.profiles.splice(at + 1, 0, copy);
  return copy.name;
}

/** Renomme aussi dans les boutons et les actions de clavier qui mènent à ce profil. `false` si le nom est vide ou pris. */
export function renameProfile(device, from, to, keyActions = []) {
  to = to.trim();
  if (!to || device.profiles.some((p) => p.name === to)) return false;
  for (const p of device.profiles) {
    if (p.name === from) p.name = to;
    for (const b of presses(p)) if (b?.type === "profile" && b.name === from) b.name = to;
  }
  for (const { action } of keyActions) if (action?.type === "profile" && action.name === from) action.name = to;
  if (device.currentProfile === from) device.currentProfile = to;
  if (device.autoFrom === from) device.autoFrom = to;
  return true;
}

/** Le dernier profil ne se supprime pas. Les boutons et les touches qui y menaient n'ont plus d'action. */
export function deleteProfile(device, name, keyActions = []) {
  if (device.profiles.length < 2) return false;
  device.profiles = device.profiles.filter((p) => p.name !== name);
  for (const p of device.profiles) {
    for (const [list] of GESTURES) p[list] = p[list].map((b) => (b?.type === "profile" && b.name === name ? null : b));
  }
  for (const k of keyActions) if (k.action?.type === "profile" && k.action.name === name) k.action = null;
  if (device.autoFrom === name) delete device.autoFrom;
  if (device.currentProfile === name) chooseProfile(device, device.autoFrom ?? device.profiles[0].name);
  return true;
}

// --- Govee -------------------------------------------------------------------

function* actions(config) {
  for (const d of Object.values(config.devices)) {
    for (const p of d.profiles) yield* [...p.analog, ...presses(p)].filter(Boolean);
  }
  for (const k of config.keyboard?.actions ?? []) if (k.action) yield k.action;
}

const same = (a, b) => slug(a) === slug(b);

/** Ampoules et groupes partagent les mêmes noms de cibles. */
export const targetNames = (govee) => [...govee.lights.map((l) => l.name), ...Object.keys(govee.groups)];

function renameTarget(config, from, to) {
  const g = config.govee;
  for (const s of g.scenes) for (const e of s.entries) if (same(e.target, from)) e.target = to;
  for (const a of actions(config)) {
    if ((a.type === "goveeBrightness" || a.type === "govee") && same(a.target, from)) a.target = to;
  }
  for (const key of Object.keys(g.currentPresets)) {
    if (same(key, from) && key !== to) {
      g.currentPresets[to] = g.currentPresets[key];
      delete g.currentPresets[key];
    }
  }
}

function free(names, from, to) {
  return slug(to) !== "" && !names.some((n) => same(n, to) && !same(n, from));
}

export function renameLight(config, from, to) {
  to = to.trim();
  const g = config.govee;
  if (!free(targetNames(g), from, to)) return false;
  for (const l of g.lights) if (l.name === from) l.name = to;
  for (const [k, members] of Object.entries(g.groups)) g.groups[k] = members.map((m) => (same(m, from) ? to : m));
  renameTarget(config, from, to);
  return true;
}

export function renameGroup(config, from, to) {
  to = to.trim();
  const g = config.govee;
  if (!free(targetNames(g), from, to)) return false;
  g.groups = Object.fromEntries(Object.entries(g.groups).map(([k, v]) => [k === from ? to : k, v]));
  renameTarget(config, from, to);
  return true;
}

export function removeLight(config, id) {
  const g = config.govee;
  const light = g.lights.find((l) => l.id === id);
  if (!light) return;
  g.lights = g.lights.filter((l) => l !== light);
  for (const [k, members] of Object.entries(g.groups)) g.groups[k] = members.filter((m) => !same(m, light.name));
}

const LISTS = {
  scenes: { cycle: "sceneCycle", op: "scene" },
  presets: { cycle: "presetCycle", op: "preset" },
};

/** Renomme une scène ou un preset partout où il est cité. */
export function renameLook(config, list, from, to) {
  to = to.trim();
  const g = config.govee;
  const { cycle, op } = LISTS[list];
  if (!free(g[list].map((x) => x.name), from, to)) return false;
  for (const x of g[list]) if (x.name === from) x.name = to;
  g[cycle] = g[cycle].map((n) => (same(n, from) ? to : n));
  if (list === "scenes" && g.currentScene && same(g.currentScene, from)) g.currentScene = to;
  if (list === "presets") {
    for (const [k, v] of Object.entries(g.currentPresets)) if (same(v, from)) g.currentPresets[k] = to;
  }
  for (const a of actions(config)) if (a.type === "govee" && a.op.kind === op && same(a.op.name, from)) a.op.name = to;
  return true;
}

export function removeLook(config, list, name) {
  const g = config.govee;
  g[list] = g[list].filter((x) => x.name !== name);
  g[LISTS[list].cycle] = g[LISTS[list].cycle].filter((n) => !same(n, name));
}

/** Un cycle vide parcourt toute la liste. */
export function inCycle(govee, list, name) {
  const cycle = govee[LISTS[list].cycle];
  return cycle.length === 0 || cycle.some((n) => same(n, name));
}

export function toggleCycle(govee, list, name) {
  const key = LISTS[list].cycle;
  const order = govee[list].map((x) => x.name);
  const current = govee[key].length ? govee[key] : order;
  govee[key] = current.some((n) => same(n, name)) ? current.filter((n) => !same(n, name)) : [...current, name];
}

/** Déplace un élément ; le cycle suit l'ordre de la liste. */
export function moveLook(govee, list, name, step) {
  const items = govee[list];
  const at = items.findIndex((x) => x.name === name);
  const to = at + step;
  if (at < 0 || to < 0 || to >= items.length) return;
  [items[at], items[to]] = [items[to], items[at]];
  const key = LISTS[list].cycle;
  const order = items.map((x) => slug(x.name));
  govee[key].sort((a, b) => order.indexOf(slug(a)) - order.indexOf(slug(b)));
}

// --- Actions -----------------------------------------------------------------

export const ANALOG_TYPES = {
  appVolume: { label: "Volume d'une appli", make: () => ({ apps: [], device: null }) },
  focusVolume: { label: "Volume de l'appli au premier plan", make: () => ({}) },
  deviceVolume: { label: "Volume d'un périphérique", make: () => ({ device: null }) },
  siteVolume: { label: "Volume d'un site web", make: () => ({ site: "" }) },
  goveeBrightness: { label: "Luminosité Govee", make: () => ({ target: ALL_LIGHTS }) },
  obsSourceVolume: { label: "Volume d'une source OBS", make: () => ({ source: "" }) },
  voicemeeter: { label: "Voicemeeter", make: () => ({ mode: "basic", raw: ["STRIP", "0", "GAIN"] }) },
};

export const BUTTON_TYPES = {
  media: { label: "Touche média", make: () => ({ key: "playPause" }) },
  profile: { label: "Changer de profil", make: () => ({ name: "" }) },
  govee: { label: "Ampoules Govee", make: () => ({ target: ALL_LIGHTS, op: { kind: "toggle" } }) },
  siteMute: { label: "Couper le son d'un site web", make: () => ({ site: "", mode: "toggle" }) },
  muteApp: { label: "Couper le son d'une appli", make: () => ({ app: "", mode: "toggle" }) },
  muteDevice: { label: "Couper un périphérique", make: () => ({ device: null, mode: "toggle" }) },
  setDefaultDevice: { label: "Choisir le périphérique par défaut", make: () => ({ device: "" }) },
  toggleDefaultDevice: { label: "Alterner entre des périphériques", make: () => ({ devices: [] }) },
  run: { label: "Ouvrir un programme, un fichier ou un site", make: () => ({ command: "" }) },
  keystroke: { label: "Raccourci clavier", make: () => ({ keys: "" }) },
  endProgram: { label: "Fermer un programme", make: () => ({ target: { kind: "named", name: "" } }) },
  obsSetScene: { label: "Scène OBS", make: () => ({ scene: "" }) },
  obsMuteSource: { label: "Couper une source OBS", make: () => ({ source: "", mode: "toggle" }) },
  voicemeeter: { label: "Voicemeeter", make: () => ({ mode: "basic", raw: ["STRIP", "0", "MUTE"] }) },
  keyboardMode: { label: "Mode de frappe", make: () => ({ name: "", toggle: true }) },
  keyboardModeNext: { label: "Mode de frappe suivant", make: () => ({}) },
  keyboardLayer: { label: "Couche du clavier", make: () => ({ layer: 0 }) },
  keyboardProfile: { label: "Profil du clavier", make: () => ({ name: "" }) },
};

export const makeAction = (types, type) => (type ? { type, ...types[type].make() } : null);

export const GOVEE_OPS = {
  toggle: { label: "Allumer ou éteindre", make: () => ({}) },
  on: { label: "Allumer", make: () => ({}) },
  off: { label: "Éteindre", make: () => ({}) },
  brightness: { label: "Luminosité + ou −", make: () => ({ delta: 10 }) },
  color: { label: "Couleur", make: () => ({ color: "#ff8000" }) },
  temperature: { label: "Température de blanc", make: () => ({ kelvin: 4000 }) },
  preset: { label: "Preset", make: () => ({ name: "" }) },
  presetCycle: { label: "Preset suivant", make: () => ({}) },
  presetPrev: { label: "Preset précédent", make: () => ({}) },
  scene: { label: "Scène", make: () => ({ name: "" }) },
  sceneNext: { label: "Scène suivante", make: () => ({}) },
  scenePrev: { label: "Scène précédente", make: () => ({}) },
};

/** Les scènes portent leurs propres cibles. */
export const opHasTarget = (kind) => !kind.startsWith("scene");

/** Couleur affichée d'une commande, selon sa position (0–255). */
export function shownColor(light, value) {
  if (light.mode !== "volumeGradient") return light.color ?? "#000000";
  const t = (value ?? 0) / 255;
  const part = (hex, i) => parseInt(hex.slice(1 + 2 * i, 3 + 2 * i), 16);
  const mix = [0, 1, 2].map((i) => Math.round(part(light.from, i) + t * (part(light.to, i) - part(light.from, i))));
  return "#" + mix.map((n) => n.toString(16).padStart(2, "0")).join("");
}

// --- Étiquettes et couleurs de la façade ------------------------------------

const appName = (exe) => {
  const name = exe.replace(/\.exe$/i, "");
  return name.charAt(0).toUpperCase() + name.slice(1);
};
const MEDIA = { playPause: "Lecture", prev: "Précédent", next: "Suivant", stop: "Stop", mute: "Muet" };
const cut = (mode, what) => `${mode === "unmute" ? "Rétablir" : "Couper"} ${what}`;
const lamps = (target) => (target === ALL_LIGHTS ? "Ampoules" : target);

const GOVEE_LABEL = {
  toggle: (a) => lamps(a.target),
  on: (a) => `Allumer ${lamps(a.target)}`,
  off: (a) => `Éteindre ${lamps(a.target)}`,
  brightness: (a) => `${lamps(a.target)} ${a.op.delta < 0 ? "−" : "+"}${Math.abs(a.op.delta)}`,
  color: (a) => `Couleur ${lamps(a.target)}`,
  temperature: (a) => `${a.op.kelvin} K`,
  preset: (a) => a.op.name || "Preset",
  presetCycle: () => "Preset +",
  presetPrev: () => "Preset −",
  scene: (a) => `Scène ${a.op.name}`,
  sceneNext: () => "Scène +",
  scenePrev: () => "Scène −",
};

const LABEL = {
  appVolume: (a) => a.apps.map(appName).join(", "),
  focusVolume: () => "Premier plan",
  deviceVolume: (a, device) => (a.device ? device(a.device) : "Volume général"),
  siteVolume: (a) => a.site,
  goveeBrightness: (a) => lamps(a.target),
  obsSourceVolume: (a) => a.source,
  voicemeeter: (a) => (a.mode === "advanced" ? a.raw[0] : `${a.raw[2]} ${Number(a.raw[1]) + 1}`),
  media: (a) => MEDIA[a.key],
  profile: (a) => a.name,
  govee: (a) => GOVEE_LABEL[a.op.kind](a),
  siteMute: (a) => cut(a.mode, a.site),
  muteApp: (a) => cut(a.mode, appName(a.app)),
  muteDevice: (a, device) => cut(a.mode, a.device ? device(a.device) : "le son"),
  setDefaultDevice: (a, device) => device(a.device),
  toggleDefaultDevice: () => "Changer de sortie",
  run: (a) => a.command.replace(/^https?:\/\/(www\.)?/, "").replace(/^.*[\\/](?=[^\\/]+$)/, ""),
  keystroke: (a) => a.keys,
  endProgram: (a) => `Fermer ${a.target.kind === "named" ? appName(a.target.name) : "l'appli"}`,
  obsSetScene: (a) => a.scene,
  obsMuteSource: (a) => cut(a.mode, a.source),
  keyboardMode: (a) => a.name,
  keyboardModeNext: () => "Mode suivant",
  keyboardLayer: (a) => `Couche ${a.layer}`,
  keyboardProfile: (a) => a.name,
};

/** Texte court écrit sous la commande ; « À compléter » si l'action n'a pas encore sa cible. */
export function describe(action, deviceName = () => "Périphérique") {
  if (!action) return "";
  return LABEL[action.type](action, deviceName).trim() || "À compléter";
}

const hueColor = (hue) => {
  const f = (n) => {
    const k = (n + (hue / 255) * 12) % 12;
    return Math.round(255 * (0.5 - 0.5 * Math.max(-1, Math.min(k - 3, 9 - k, 1))));
  };
  return "#" + [f(0), f(8), f(4)].map((n) => n.toString(16).padStart(2, "0")).join("");
};

/** Couleur d'une zone de la façade, effets globaux compris. `order` : rang de 0 à 1. */
export function faceColor(lighting, light, value, order) {
  switch (lighting.mode) {
    case "allColor":
      return lighting.allColor;
    case "allRainbow":
      return hueColor(order * 255);
    case "allWave":
      return hueColor(lighting.wave.hue);
    case "allBreath":
      return hueColor(lighting.breath.hue);
  }
  if (light.mode === "rainbow") return hueColor(order * 255);
  if (light.mode === "breath") return hueColor(light.hue);
  return shownColor(light, value);
}

/** Ce que les ampoules écoutent quand elles suivent le son. */
export const SOUND_SOURCES = [
  ["auto", "Le PC, ou la pièce quand il se tait"],
  ["pc", "Le son du PC"],
  ["room", "Le son de la pièce (micro)"],
];

/** Réglage de départ : visible, sans clignoter ; mêmes valeurs que `SoundLook` côté Rust. */
export const softSound = () => ({ source: "auto", calm: "#ff7a28", loud: "#d64896", min: 15, max: 90, speed: 50 });

/** État montré en aperçu pour une ligne de scène. */
export const entryLook = (entry) => (entry.sound ? { color: entry.sound.loud } : entry.look);

/** Couleur d'aperçu d'un état d'ampoule ; `null` si elle est éteinte. */
export function lookColor(look) {
  if (look.on === false) return null;
  if (look.color) return look.color;
  const [warm, cool] = [[255, 170, 90], [205, 224, 255]];
  const t = look.kelvin ? Math.min(1, Math.max(0, (look.kelvin - 2000) / 7000)) : 0.35;
  return "#" + warm.map((w, i) => Math.round(w + t * (cool[i] - w)).toString(16).padStart(2, "0")).join("");
}
