import { button, check, color, confirmButton, field, h, number, range, select, text } from "./dom.js";
import { keyboardTab } from "./keyboard.js";
import * as m from "./model.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const TABS = { controls: "Commandes", keyboard: "Clavier", govee: "Ampoules", browser: "Navigateur", settings: "Réglages" };
const MUTE = [["toggle", "Couper ou rétablir"], ["mute", "Couper"], ["unmute", "Rétablir"]];

let state = null;
let audio = { apps: [], devices: [] };
let obs = { status: null, scenes: [], sources: [] };
let tab = "controls";
/** Volet de droite : commande choisie sur le schéma (0–8), "logo", ou "profile". */
let selected = 5;
let renaming = false;
/** Élément ouvert dans l'onglet Ampoules : liste et nom (ou identifiant). */
let opened = { list: "lights", key: null };

// --- État et enregistrement --------------------------------------------------

const cfg = () => state.config;
const govee = () => cfg().govee;
const serial = () => state.connected ?? Object.keys(cfg().devices)[0] ?? null;
const device = () => cfg().devices[serial()] ?? null;
const profile = () => {
  const d = device();
  return d && (d.profiles.find((p) => p.name === d.currentProfile) ?? d.profiles[0]);
};

let pending = null;

function flush() {
  if (!pending) return Promise.resolve();
  clearTimeout(pending);
  pending = null;
  return invoke("set_config", { config: cfg() }).catch(toast);
}

/** Modifie la config, l'enregistre, et redessine si la forme de la page change. */
function edit(change, redraw = false) {
  change();
  clearTimeout(pending);
  pending = setTimeout(flush, 150);
  if (redraw) draw();
  else {
    drawFace();
    keyboard.drawBoard();
  }
}

let toastTimer = null;
function toast(message) {
  const el = document.getElementById("toast");
  el.textContent = String(message);
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (el.hidden = true), 7000);
}

function report(done, warnings) {
  toast(warnings.length ? `${done} À vérifier : ${warnings.join(" ; ")}` : done);
}

// --- En-tête et profils --------------------------------------------------------

function header() {
  return [
    h(
      "nav",
      null,
      ...Object.entries(TABS).map(([id, label]) => {
        const b = button(label, () => {
          tab = id;
          if (id === "controls") {
            loadAudio();
            loadObs();
          }
          draw();
        });
        if (id === tab) b.setAttribute("aria-current", "page");
        return b;
      }),
    ),
    h("div.links", null, linkState(state.connected, "PCPanel"), linkState(keyboard.ready(), "Moonlander")),
  ];
}

const linkState = (on, name) =>
  h("p.link", { title: on ? `${name} : prêt` : `${name} : débranché ou pas prêt` }, h(on ? "span.lamp.on" : "span.lamp"), name);

async function switchProfile(name) {
  await flush();
  if (state.connected) invoke("switch_profile", { name }).catch(toast);
  else edit(() => m.chooseProfile(device(), name), true);
}

function pressed(b, on) {
  b.setAttribute("aria-pressed", on);
  return b;
}

function startRename() {
  renaming = true;
  draw();
  document.querySelector(".profiles input")?.select();
}

function profilesBar() {
  const d = device();
  const current = profile().name;
  const stop = () => {
    renaming = false;
    setTimeout(draw);
  };
  const tabs = d.profiles.map((p) => {
    if (p.name !== current) return pressed(button(p.name, () => switchProfile(p.name)), false);
    if (!renaming) {
      const b = pressed(button(p.name, () => {}), true);
      b.ondblclick = startRename;
      return b;
    }
    return text(current, (v) => {
      if (v !== current) edit(() => m.renameProfile(device(), current, v, cfg().keyboard.actions) || toast("Ce nom est vide ou déjà pris."));
    }, {
      "aria-label": "Nom du profil",
      onblur: stop,
      onkeydown: (e) => {
        if (e.key === "Enter") e.target.blur();
        if (e.key === "Escape") {
          e.target.value = current;
          e.target.blur();
        }
      },
    });
  });
  const goTo = (make) => edit(() => m.chooseProfile(device(), make() ?? current), true);
  return h(
    "div.profiles",
    null,
    ...tabs,
    h(
      "details.menu",
      null,
      h("summary", null, "Profil"),
      h(
        "div",
        null,
        button("Nouveau", () => goTo(() => m.addProfile(device()))),
        button("Dupliquer", () => goTo(() => m.duplicateProfile(device(), current))),
        button("Renommer", startRename),
        button("Applis liées", () => {
          selected = "profile";
          draw();
        }),
        d.profiles.length > 1 && confirmButton("Supprimer", () => edit(() => m.deleteProfile(device(), current, cfg().keyboard.actions), true)),
      ),
    ),
  );
}

document.addEventListener("click", (e) => {
  for (const menu of document.querySelectorAll(".menu[open]")) if (!menu.contains(e.target)) menu.open = false;
});

// --- Façade de la PCPanel ----------------------------------------------------

const deviceName = (id) => audio.devices.find((d) => d.id === id)?.name ?? "Périphérique absent";

function caption(i) {
  const turn = m.describe(profile().analog[i], deviceName);
  const presses = i < m.KNOBS ? m.GESTURES.map(([list, , word]) => [word, m.describe(profile()[list][i], deviceName)]) : [];
  return h(
    "span.caption",
    null,
    turn && h("span", null, turn),
    ...presses.map(([word, what]) => what && h("small", null, `${word} : ${what}`)),
  );
}

/** Position et couleurs, sans reconstruire la commande. */
function paint(el, i) {
  const l = profile().lighting;
  const value = state.positions[i];
  const slider = i - m.KNOBS;
  // Même règle que le moteur : un effet global garde ses couleurs.
  const muted = state.muted[i] && l.mode === "custom" && cfg().settings.mutedColor;
  el.classList.toggle("muted", Boolean(muted));
  el.style.setProperty("--at", (value ?? 0) / 255);
  if (slider < 0) {
    el.style.setProperty("--led", muted || m.faceColor(l, l.knobs[i], value, i / 9));
  } else {
    el.style.setProperty("--led", m.faceColor(l, { mode: "static", color: l.sliderLabels[slider] }, value, i / 9));
    el.style.setProperty("--led2", muted || m.faceColor(l, l.sliders[slider], value, i / 9));
  }
}

function part(what, label, cls, ...children) {
  const b = h(`button.ctl${cls}`, { type: "button", "aria-label": label, onclick: () => {
    selected = what;
    draw();
    document.querySelector('.ctl[aria-pressed="true"]')?.focus();
  } }, ...children);
  b.dataset.part = what;
  return pressed(b, selected === what);
}

function control(i) {
  const shape =
    i < m.KNOBS ? [h("span.ring", null, h("i"))] : [h("span.mark"), h("span.slot", null, h("i"))];
  const below = caption(i);
  const el = part(i, `${m.controlName(i)}, ${below.textContent || "aucune action"}`, "", ...shape, below);
  paint(el, i);
  return el;
}

function face() {
  const l = profile().lighting;
  const logo = part("logo", "Logo et éclairage général", ".brand", h("b", null, "PCPanel"));
  logo.style.setProperty("--led", m.faceColor(l, l.logo, 0, 0.5));
  return h(
    "div.face",
    { id: "face" },
    h("div.bank.top", null, control(0), logo, control(1)),
    h("div.bank.mid", null, control(2), control(3), control(4)),
    h("div.bank.faders", null, control(5), control(6), control(7), control(8)),
  );
}

function drawFace() {
  const old = document.getElementById("face");
  if (!old || !profile()) return;
  const focused = old.contains(document.activeElement);
  old.replaceWith(face());
  if (focused) document.querySelector('.ctl[aria-pressed="true"]')?.focus();
}

// --- Éditeurs d'actions ------------------------------------------------------

/** Champ texte avec suggestions. */
function suggest(value, options, onpick, props = {}) {
  const id = `s${Math.random().toString(36).slice(2)}`;
  const input = text(value, onpick, props);
  input.setAttribute("list", id);
  return h("span.suggest", null, input, h("datalist", { id }, ...options.map((o) => h("option", { value: o }))));
}

/** Nom d'une scène ou d'une source d'OBS. `list` : "scenes" ou "sources". */
function obsField(label, list, value, onpick) {
  const input = suggest(value, obs[list], onpick, { onfocus: loadObs });
  input.querySelector("datalist").dataset.obs = list;
  const hint = m.obsHint(cfg().settings.obs.enabled, obs.status);
  return [field(label, input), h("p.hint.under.obs-hint", { hidden: !hint }, hint)];
}

/** Met à jour suggestions et mots sur place : le champ en cours de saisie n'est pas redessiné. */
async function loadObs() {
  obs = await invoke("obs_lists").catch(() => obs);
  for (const el of document.querySelectorAll("datalist[data-obs]")) {
    el.replaceChildren(...obs[el.dataset.obs].map((o) => h("option", { value: o })));
  }
  const hint = m.obsHint(cfg().settings.obs.enabled, obs.status);
  for (const el of document.querySelectorAll(".obs-hint")) {
    el.textContent = hint;
    el.hidden = !hint;
  }
}

const deviceOptions = (withDefault) => [
  ...(withDefault ? [[null, "Sortie par défaut de Windows"]] : []),
  ...audio.devices.map((d) => [d.id, `${d.name}${d.input ? " (entrée)" : ""}`]),
];

const lightOptions = () => [
  [m.ALL_LIGHTS, "Toutes les ampoules"],
  ...Object.keys(govee().groups).map((g) => [g, `Groupe ${g}`]),
  ...govee().lights.map((l) => [l.name, l.name]),
];

/** Valeur existante écrite autrement (casse, accents) → valeur de la liste. */
const matching = (value, options) => options.find(([v]) => v && value && m.slug(v) === m.slug(value))?.[0] ?? value;

function lightPicker(value, onpick) {
  const options = lightOptions();
  return select(value === m.ALL_LIGHTS ? value : matching(value, options.slice(1)), options, onpick);
}

const RANGES = [
  ["NEG_INF_TO_12", "−∞ à 12 dB"],
  ["NEG_INF_TO_ZERO", "−∞ à 0 dB"],
  ["NEG_40_TO_12", "−40 à 12"],
  ["NEG_12_TO_12", "−12 à 12"],
  ["ZERO_TO_10", "0 à 10"],
];
const DIALS = ["GAIN", "AUDIBILITY", "COMP", "GATE", "LIMIT", "EQGAIN1", "EQGAIN2", "EQGAIN3", "REVERB", "DELAY", "FX1", "FX2", "RETURNREVERB", "RETURNDELAY", "RETURNFX1", "RETURNFX2"];
const SWITCHES = ["MUTE", "SOLO", "MONO", "MC", "EQ", "A1", "A2", "A3", "A4", "A5", "B1", "B2", "B3", "SEL", "MIXA", "MIXB", "REPEAT", "COMPOSITE"];
const PRESSES = [["TOGGLE", "Basculer"], ["ENABLE", "Activer"], ["DISABLE", "Désactiver"], ["STRING", "Envoyer un texte"]];

function voicemeeterFields(get, isDial) {
  const a = get();
  const set = (i) => (v) => edit(() => (get().raw[i] = v), true);
  const mode = field(
    "Mode",
    select(a.mode, [["basic", "Basique"], ["advanced", "Avancé"]], (v) =>
      edit(() => {
        get().mode = v;
        get().raw = v === "basic" ? ["STRIP", "0", isDial ? "GAIN" : "MUTE"] : ["", isDial ? "NEG_INF_TO_12" : "TOGGLE"];
      }, true),
    ),
  );
  if (a.mode === "advanced") {
    return [
      mode,
      field("Paramètre", text(a.raw[0], set(0), { placeholder: "Strip[0].Gain" })),
      field(isDial ? "Plage" : "Effet", select(a.raw[1], isDial ? RANGES : PRESSES, set(1))),
      a.raw[1] === "STRING" && field("Texte", text(a.raw[2], set(2))),
    ];
  }
  return [
    mode,
    field("Piste", select(a.raw[0], [["STRIP", "Entrée"], ["BUS", "Sortie"]], set(0))),
    field("Numéro", select(a.raw[1], Array.from({ length: 8 }, (_, n) => [String(n), String(n + 1)]), set(1))),
    field("Réglage", select(a.raw[2], (isDial ? DIALS : SWITCHES).map((d) => [d, d]), set(2))),
  ];
}

const sitePlaceholder = { placeholder: "youtube.com" };

/** Champs de chaque type d'action. `get` relit l'action courante, `set(clé)` l'enregistre. */
const FIELDS = {
  appVolume: (a, set, get) => [
    ...[...a.apps, ""].slice(0, Math.max(2, a.apps.length + 1)).map((app, i) =>
      field(
        i === 0 ? "Application" : "Et aussi",
        suggest(app, audio.apps, (v) =>
          edit(() => {
            const apps = [...get().apps];
            apps[i] = v;
            get().apps = apps.filter(Boolean);
          }, true), { placeholder: "firefox.exe" }),
      ),
    ),
    field("Périphérique", select(a.device, [[null, "Tous"], ...deviceOptions(false)], set("device"))),
  ],
  focusVolume: () => [],
  deviceVolume: (a, set) => [field("Périphérique", select(a.device, deviceOptions(true), set("device")))],
  siteVolume: (a, set) => [field("Site", suggest(a.site, state.browser.playing, set("site"), sitePlaceholder))],
  goveeBrightness: (a, set) => [
    field("Ampoule ou groupe", lightPicker(a.target, set("target"))),
    h("p.hint.under", null, "Tout en bas éteint. Rien n'est envoyé tant que la commande n'a pas bougé."),
  ],
  obsSourceVolume: (a, set) => obsField("Source audio", "sources", a.source, set("source")),
  media: (a, set) => [
    field("Touche", select(a.key, [["playPause", "Lecture ou pause"], ["prev", "Précédent"], ["next", "Suivant"], ["stop", "Stop"], ["mute", "Muet"]], set("key"))),
  ],
  profile: (a, set) => [field("Profil", select(a.name, (device()?.profiles ?? []).map((p) => [p.name, p.name]), set("name")))],
  siteMute: (a, set) => [
    field("Site", suggest(a.site, state.browser.playing, set("site"), sitePlaceholder)),
    field("Effet", select(a.mode, MUTE, set("mode"))),
  ],
  muteApp: (a, set) => [
    field("Application", suggest(a.app, audio.apps, set("app"), { placeholder: "discord.exe" })),
    field("Effet", select(a.mode, MUTE, set("mode"))),
  ],
  muteDevice: (a, set) => [
    field("Périphérique", select(a.device, deviceOptions(true), set("device"))),
    field("Effet", select(a.mode, MUTE, set("mode"))),
  ],
  setDefaultDevice: (a, set) => [field("Périphérique", select(a.device, deviceOptions(false), set("device")))],
  toggleDefaultDevice: (a, set, get) => [
    field(
      "Périphériques",
      h("span.group", null, ...audio.devices.map((d) =>
        check(`${d.name}${d.input ? " (entrée)" : ""}`, a.devices.includes(d.id), (on) =>
          edit(() => {
            const rest = get().devices.filter((x) => x !== d.id);
            get().devices = on ? [...rest, d.id] : rest;
          }),
        ),
      )),
    ),
  ],
  run: (a, set) => [field("Programme, fichier ou adresse", text(a.command, set("command"), { placeholder: "https://…" }))],
  keystroke: (a, set) => [field("Touches", text(a.keys, set("keys"), { placeholder: "ctrl+shift+m" }))],
  endProgram: (a, set) => [
    field(
      "Programme",
      select(a.target.kind, [["named", "Un programme précis"], ["focused", "Celui au premier plan"]], (kind) =>
        set("target", true)(kind === "named" ? { kind, name: "" } : { kind }),
      ),
    ),
    a.target.kind === "named" &&
      field("Nom", suggest(a.target.name, audio.apps, (name) => set("target")({ kind: "named", name }), { placeholder: "jeu.exe" })),
  ],
  obsSetScene: (a, set) => obsField("Scène", "scenes", a.scene, set("scene")),
  keyboardMode: (a, set) => [
    field("Mode", select(a.name, cfg().keyboard.modes.map((k) => [k.name, k.name]), set("name"))),
    checkRow("Un second appui revient au premier mode", Boolean(a.toggle), set("toggle")),
  ],
  keyboardModeNext: () => [],
  keyboardLayer: (a, set) => [field("Couche", select(a.layer, keyboard.layerOptions(), set("layer")))],
  keyboardProfile: (a, set) => [field("Profil", select(a.name, cfg().keyboard.profiles.map((p) => [p.name, p.name]), set("name")))],
  obsMuteSource: (a, set) => [
    ...obsField("Source audio", "sources", a.source, set("source")),
    field("Effet", select(a.mode, MUTE, set("mode"))),
  ],
  govee: (a, set, get) => {
    const op = a.op;
    const setOp = (key) => (v) => edit(() => (get().op[key] = v));
    const names = (list) => list.map((x) => [x.name, x.name]);
    return [
      field(
        "Effet",
        select(op.kind, Object.entries(m.GOVEE_OPS).map(([k, o]) => [k, o.label]), (kind) =>
          edit(() => {
            get().op = { kind, ...m.GOVEE_OPS[kind].make() };
            if (!m.opHasTarget(kind)) get().target = m.ALL_LIGHTS;
          }, true),
        ),
      ),
      m.opHasTarget(op.kind) && field("Ampoule ou groupe", lightPicker(a.target, set("target"))),
      op.kind === "brightness" && field("Écart en %", number(op.delta, -100, 100, setOp("delta"))),
      op.kind === "color" && field("Couleur", color(op.color, setOp("color"))),
      op.kind === "temperature" && field("Kelvins", range(op.kelvin, 2000, 9000, setOp("kelvin"))),
      op.kind === "preset" && field("Preset", select(matching(op.name, names(govee().presets)), names(govee().presets), setOp("name"))),
      op.kind === "scene" && field("Scène", select(matching(op.name, names(govee().scenes)), names(govee().scenes), setOp("name"))),
    ];
  },
};

/** `get` lit l'action, `put` la remplace. */
function actionEditor(title, get, put, types) {
  const a = get();
  const set = (key, redraw = false) => (v) => edit(() => (get()[key] = v), redraw);
  const isDial = types === m.ANALOG_TYPES;
  return h(
    "section",
    null,
    h("h2", null, title),
    field(
      "Action",
      select(a?.type ?? null, [[null, "Aucune action"], ...Object.entries(types).map(([k, t]) => [k, t.label])], (type) =>
        edit(() => put(m.makeAction(types, type)), true),
      ),
    ),
    ...(a ? (a.type === "voicemeeter" ? voicemeeterFields(get, isDial) : FIELDS[a.type](a, set, get)) : []),
  );
}

// --- Réglages et éclairage d'une commande ------------------------------------

function curveEditor(i) {
  const get = () => profile().controls[i];
  const c = get();
  return h(
    "section",
    null,
    h("h2", null, "Réponse"),
    field(
      "Course",
      h("span.inline", null, "de", number(c.minTrim, 0, 100, (v) => edit(() => (get().minTrim = v))), "à", number(c.maxTrim, 0, 100, (v) => edit(() => (get().maxTrim = v))), "%"),
    ),
    field(
      "Courbe",
      select(c.logarithmic, [[false, "Régulière"], [true, "Plus fine dans le bas"]], (v) => edit(() => (get().logarithmic = v))),
    ),
    i < m.KNOBS &&
      field("Anti-rebond", h("span.inline", null, number(c.buttonDebounceMs, 0, 200, (v) => edit(() => (get().buttonDebounceMs = v))), "ms")),
  );
}

function lightEditor(get, put) {
  const l = get();
  const gradient = l.mode === "volumeGradient";
  return [
    field(
      "Couleur",
      select(l.mode, [["static", "Fixe"], ["volumeGradient", "Selon la position"]], (mode) =>
        edit(() => put(mode === "static" ? { mode, color: l.to } : { mode, from: "#000000", to: l.color }), true),
      ),
    ),
    gradient
      ? field("Du bas au haut", h("span.inline", null, color(l.from, (v) => edit(() => (get().from = v))), color(l.to, (v) => edit(() => (get().to = v)))))
      : field("", color(l.color, (v) => edit(() => (get().color = v)))),
  ];
}

function controlLight(i) {
  const l = () => profile().lighting;
  const s = i - m.KNOBS;
  const list = s < 0 ? "knobs" : "sliders";
  const at = s < 0 ? i : s;
  return h(
    "section",
    null,
    h("h2", null, "Lumière"),
    l().mode !== "custom" && h("p.hint", null, "Un effet global est actif : ces couleurs sont masquées. Clique sur le logo de la façade pour le changer."),
    ...lightEditor(() => l()[list][at], (v) => (l()[list][at] = v)),
    s >= 0 && field("Trait du haut", color(l().sliderLabels[s], (v) => edit(() => (l().sliderLabels[s] = v)))),
  );
}

const checkRow = (label, value, onpick) => h("div.under", null, check(label, value, onpick));

function effectFields(get, keys) {
  const LABELS = { hue: "Teinte", brightness: "Luminosité", speed: "Vitesse", phaseShift: "Décalage", reverse: "Sens inverse", vertical: "Vertical", bounce: "Aller-retour" };
  return keys.map((k) =>
    typeof get()[k] === "boolean"
      ? checkRow(LABELS[k], get()[k], (v) => edit(() => (get()[k] = v)))
      : field(LABELS[k], range(get()[k], 0, 255, (v) => edit(() => (get()[k] = v)))),
  );
}

function globalLight() {
  const l = () => profile().lighting;
  const logo = l().logo;
  const setLogo = (mode) =>
    edit(() => {
      l().logo =
        mode === "static"
          ? { mode, color: "#ff8000" }
          : { mode, brightness: 255, speed: 20, ...(mode === "breath" ? { hue: 0 } : {}) };
    }, true);
  const effects = {
    allRainbow: ["rainbow", ["brightness", "speed", "phaseShift", "reverse", "vertical"]],
    allWave: ["wave", ["hue", "brightness", "speed", "reverse", "bounce"]],
    allBreath: ["breath", ["hue", "brightness", "speed"]],
  };
  const effect = effects[l().mode];
  return [
    h("h1", null, "Lumière"),
    h(
      "section",
      null,
      h("h2", null, "Toute la PCPanel"),
      field(
        "Effet",
        select(
          l().mode,
          [["custom", "Chaque commande la sienne"], ["allColor", "Une seule couleur"], ["allRainbow", "Arc-en-ciel"], ["allWave", "Vague"], ["allBreath", "Respiration"]],
          (v) => edit(() => (l().mode = v), true),
        ),
      ),
      l().mode === "allColor" && field("Couleur", color(l().allColor, (v) => edit(() => (l().allColor = v)))),
      ...(effect ? effectFields(() => l()[effect[0]], effect[1]) : []),
    ),
    h(
      "section",
      null,
      h("h2", null, "Logo"),
      field("Mode", select(logo.mode, [["static", "Couleur fixe"], ["rainbow", "Arc-en-ciel"], ["breath", "Respiration"]], setLogo)),
      ...(logo.mode === "static"
        ? [field("Couleur", color(logo.color, (v) => edit(() => (l().logo.color = v))))]
        : effectFields(() => l().logo, logo.mode === "breath" ? ["hue", "brightness", "speed"] : ["brightness", "speed"])),
    ),
  ];
}

const split = (kind, left, right) =>
  h(`div.split.${kind}`, null, h("div.left", null, ...left.filter(Boolean)), h("div.right", null, ...right.filter(Boolean)));

const slotEditor = (title, list, types) => {
  const i = selected;
  return actionEditor(title, () => profile()[list][i], (a) => (profile()[list][i] = a), types);
};

function pressEditors(i) {
  const waits = Boolean(profile().double[i]);
  return [
    ...m.GESTURES.map(([list, title]) => slotEditor(title, list, m.BUTTON_TYPES)),
    waits && h("p.hint", null, "Le clic simple attend un tiers de seconde, le temps de reconnaître un double-clic."),
  ];
}

/** Applications qui activent le profil quand elles passent au premier plan. */
function linkedApps() {
  const { name, apps } = profile();
  return [
    h("h1", null, `Profil ${name}`),
    h(
      "section",
      null,
      h("h2", null, "Applis liées"),
      h("p.hint", null, "Ce profil s'active quand une de ces applis passe au premier plan. En la quittant, tu retrouves le profil d'avant."),
      ...[...apps, ""].map((app, i) =>
        field(
          i === 0 ? "Application" : "Et aussi",
          suggest(app, audio.apps, (v) =>
            edit(() => {
              const next = [...profile().apps];
              next[i] = v;
              m.linkApps(device(), name, next);
            }, true), { placeholder: "jeu.exe" }),
        ),
      ),
    ),
  ];
}

function controlsView() {
  if (!device()) {
    return h(
      "div.single",
      null,
      h("div.empty", null, h("h1", null, "Branche ta PCPanel Pro"), h("p.soft", null, "Angband la reconnaît tout seul et crée un premier profil.")),
    );
  }
  const right =
    selected === "logo"
      ? globalLight()
      : selected === "profile"
        ? linkedApps()
        : [
          h("h1", null, m.controlName(selected)),
          slotEditor(selected < m.KNOBS ? "Tourner" : "Glisser", "analog", m.ANALOG_TYPES),
          ...(selected < m.KNOBS ? pressEditors(selected) : []),
          curveEditor(selected),
          controlLight(selected),
        ];
  return split("console", [profilesBar(), face()], right);
}

// --- Ampoules ----------------------------------------------------------------

function chips(looks) {
  return h("span.chips", { "aria-hidden": "true" }, ...looks.slice(0, 5).map((l) => {
    const c = m.lookColor(l);
    const i = h(c ? "i" : "i.off");
    if (c) i.style.setProperty("--c", c);
    return i;
  }));
}

/** État d'ampoule : ce qui n'est pas réglé reste inchangé. */
function lookEditor(get) {
  const l = get();
  const kind = l.on === false ? "off" : l.color ? "color" : l.kelvin ? "kelvin" : "none";
  return [
    field(
      "Lumière",
      select(kind, [["none", "Sans changer la couleur"], ["color", "Couleur"], ["kelvin", "Blanc"], ["off", "Éteinte"]], (v) =>
        edit(() => {
          const look = get();
          for (const k of ["on", "color", "kelvin"]) delete look[k];
          if (v === "off") {
            delete look.brightness;
            look.on = false;
          }
          if (v === "color") look.color = "#ff8000";
          if (v === "kelvin") look.kelvin = 4000;
        }, true),
      ),
    ),
    kind === "color" && field("", color(l.color, (v) => edit(() => (get().color = v)))),
    kind === "kelvin" && field("Kelvins", range(l.kelvin, 2000, 9000, (v) => edit(() => (get().kelvin = v)))),
    kind !== "off" &&
      checkRow("Régler l'intensité", l.brightness !== undefined, (on) =>
        edit(() => {
          if (on) get().brightness = 80;
          else delete get().brightness;
        }, true),
      ),
    l.brightness !== undefined && field("Intensité", range(l.brightness, 1, 100, (v) => edit(() => (get().brightness = v)))),
  ].filter(Boolean);
}

/** Réglages d'une ampoule qui suit le son. */
function soundEditor(get) {
  const s = get();
  const set = (key) => (v) => edit(() => (get()[key] = v));
  // La plus basse des deux intensités reste sous la plus haute.
  const limit = (key, other, bound) => (v) =>
    edit(() => {
      get()[key] = v;
      get()[other] = bound(get()[other], v);
    });
  const settle = (el) => {
    el.addEventListener("change", () => draw());
    return el;
  };
  return [
    field("Écouter", select(s.source, m.SOUND_SOURCES, set("source"))),
    field("Au calme", color(s.calm, set("calm"))),
    field("Au plus fort", color(s.loud, set("loud"))),
    field("Intensité au calme", settle(range(s.min, 1, 100, limit("min", "max", Math.max)))),
    field("Intensité au plus fort", settle(range(s.max, 1, 100, limit("max", "min", Math.min)))),
    field("Réactivité", range(s.speed, 0, 100, set("speed"))),
    h("p.hint", null, "Une réactivité basse donne des variations lentes. Après un changement, clique de nouveau sur « Essayer ». Angband ne lit que le niveau du micro : rien n'est enregistré."),
  ];
}

const tryLook = (target, look, sound = null) => invoke("govee_try", { target, look, sound }).catch(toast);

/** Renomme avec `fn(avant, après)` et garde l'élément ouvert. */
function nameField(value, fn, follow = true) {
  return field(
    "Nom",
    text(value, (v) => {
      if (v === value) return;
      edit(() => {
        if (!fn(value, v)) toast("Ce nom est vide ou déjà pris.");
        else if (follow) opened.key = v;
      }, true);
    }),
  );
}

const inGroup = (members, name) => members.some((x) => m.slug(x) === m.slug(name));

function membership(group, light) {
  return (on) =>
    edit(() => {
      const rest = govee().groups[group].filter((x) => m.slug(x) !== m.slug(light));
      govee().groups[group] = on ? [...rest, light] : rest;
    }, true);
}

function lightDetail(l) {
  const groups = Object.entries(govee().groups);
  return [
    h("div.head", null, h("h1", null, l.name), confirmButton("Oublier", () => edit(() => m.removeLight(cfg(), l.id), true))),
    h(
      "section",
      null,
      nameField(l.name, (from, to) => m.renameLight(cfg(), from, to), false),
      field("Adresse", h("span", null, l.ip ?? "Inconnue, lance une recherche")),
      l.sku && field("Modèle", h("span", null, l.sku)),
      groups.length > 0 &&
        field("Groupes", h("span.group", null, ...groups.map(([g, members]) => check(g, inGroup(members, l.name), membership(g, l.name))))),
    ),
  ];
}

function groupDetail([name, members]) {
  return [
    h("div.head", null, h("h1", null, name), confirmButton("Supprimer", () => edit(() => delete govee().groups[name], true))),
    h(
      "section",
      null,
      nameField(name, (from, to) => m.renameGroup(cfg(), from, to)),
      field(
        "Ampoules",
        govee().lights.length
          ? h("span.group", null, ...govee().lights.map((l) => check(l.name, inGroup(members, l.name), membership(name, l.name))))
          : h("span.soft", null, "Aucune ampoule connue"),
      ),
    ),
  ];
}

/** En-tête et rang, communs aux scènes et aux presets. */
function lookHead(list, item, tryIt) {
  const items = govee()[list];
  const at = items.indexOf(item);
  const move = (label, step, off) => {
    const b = button(label, () => edit(() => m.moveLook(govee(), list, item.name, step), true));
    b.disabled = off;
    return b;
  };
  return [
    h(
      "div.head",
      null,
      h("h1", null, item.name),
      h("span.inline", null, button("Essayer", tryIt, "main"), confirmButton("Supprimer", () => edit(() => m.removeLook(cfg(), list, item.name), true))),
    ),
    h(
      "section",
      null,
      nameField(item.name, (from, to) => m.renameLook(cfg(), list, from, to)),
      field("Ordre", h("span.inline", null, move("Monter", -1, at === 0), move("Descendre", 1, at === items.length - 1))),
      checkRow(
        list === "scenes" ? "Passe avec « Scène + » et « Scène − »" : "Passe avec « Preset suivant » et « Preset précédent »",
        m.inCycle(govee(), list, item.name),
        () => edit(() => m.toggleCycle(govee(), list, item.name), true),
      ),
    ),
  ];
}

function sceneDetail(scene) {
  const entries = () => govee().scenes.find((s) => s.name === scene.name).entries;
  return [
    ...lookHead("scenes", scene, () => entries().forEach((e) => tryLook(e.target, e.look, e.sound))),
    h(
      "section",
      null,
      h("h2", null, "Ce que fait la scène"),
      ...scene.entries.map((e, i) => {
        const box = h(
          "div.entry",
          null,
          field("Pour", lightPicker(e.target, (v) => edit(() => (entries()[i].target = v), true))),
          checkRow("Suivre le son", Boolean(e.sound), (on) =>
            edit(() => {
              if (on) entries()[i].sound = m.softSound();
              else delete entries()[i].sound;
            }, true),
          ),
          ...(e.sound ? soundEditor(() => entries()[i].sound) : lookEditor(() => entries()[i].look)),
          h("div.under", null, button("Retirer", () => edit(() => entries().splice(i, 1), true))),
        );
        box.style.setProperty("--c", m.lookColor(m.entryLook(e)) ?? "var(--edge)");
        return box;
      }),
      button("Ajouter des ampoules", () => edit(() => entries().push({ target: m.ALL_LIGHTS, look: { color: "#ff8000" } }), true)),
    ),
  ];
}

function presetDetail(preset) {
  const get = () => govee().presets.find((p) => p.name === preset.name).look;
  return [
    ...lookHead("presets", preset, () => tryLook(m.ALL_LIGHTS, get())),
    h(
      "section",
      null,
      h("h2", null, "Lumière du preset"),
      h("p.hint", null, "Le bouton de la PCPanel choisit les ampoules. « Essayer » l'applique à toutes."),
      ...lookEditor(get),
    ),
  ];
}

/** Listes de gauche : contenu, ajout et volet de droite. */
const LISTS = {
  lights: { title: "Ampoules", items: (g) => g.lights.map((l) => [l.id, l.name, l.sku, null, l]), detail: lightDetail },
  groups: {
    title: "Groupes",
    items: (g) => Object.entries(g.groups).map(([n, ms]) => [n, n, String(ms.length), null, [n, ms]]),
    detail: groupDetail,
    add: (g) => {
      const name = m.uniqueName("Groupe", m.targetNames(g));
      g.groups[name] = [];
      return name;
    },
  },
  scenes: {
    title: "Scènes",
    items: (g) => g.scenes.map((s) => [s.name, s.name, "", s.entries.map(m.entryLook), s]),
    detail: sceneDetail,
    add: (g) => addLook(g.scenes, "Scène", { entries: [{ target: m.ALL_LIGHTS, look: { color: "#ff8000" } }] }),
    addSound: (g) => addLook(g.scenes, "Ambiance sonore", { entries: [{ target: m.ALL_LIGHTS, look: { color: "#ff8000" }, sound: m.softSound() }] }),
  },
  presets: {
    title: "Presets",
    items: (g) => g.presets.map((p) => [p.name, p.name, "", [p.look], p]),
    detail: presetDetail,
    add: (g) => addLook(g.presets, "Preset", { look: { color: "#ff8000" } }),
  },
};

function addLook(list, base, content) {
  const name = m.uniqueName(base, list.map((x) => x.name));
  list.push({ name, ...content });
  return name;
}

function search() {
  invoke("govee_scan").catch(toast);
  toast("Recherche lancée. Les ampoules trouvées s'ajoutent à la liste.");
}

function goveeView() {
  const g = govee();
  const left = Object.entries(LISTS).map(([list, def]) => {
    const add = (label, make, title = "") => {
      const b = button(label, () => edit(() => (opened = { list, key: make(govee()) }), true));
      b.title = title;
      return b;
    };
    return h(
      "div.list",
      null,
      h(
        "header",
        null,
        h("h2", null, def.title),
        list === "lights"
          ? button("Chercher", search)
          : h("span.adds", null, add("Ajouter", def.add), def.addSound && add("Sonore", def.addSound, "Ajouter une scène qui suit le son")),
      ),
      ...def.items(g).map(([key, name, note, looks]) =>
        pressed(
          h("button.item", { type: "button", onclick: () => {
            opened = { list, key };
            draw();
          } }, looks && chips(looks), h("span.name", null, name), note && h("small", null, note)),
          opened.list === list && opened.key === key,
        ),
      ),
    );
  });
  const item = LISTS[opened.list].items(g).find(([key]) => key === opened.key);
  const right = item ? LISTS[opened.list].detail(item[4]) : goveeHome(g);
  return split("library", left, right);
}

function goveeHome(g) {
  const again =
    state.hasGoveeControl &&
    confirmButton("Réimporter GoveeControl", () => invoke("import_govee").then((w) => report("GoveeControl importé.", w)).catch(toast));
  if (g.lights.length === 0) {
    return [
      h("h1", null, "Aucune ampoule pour l'instant"),
      h("p.hint", null, "Dans l'appli Govee Home, active « Contrôle LAN » pour chaque ampoule. Lance ensuite la recherche : elles doivent être sur le même réseau que ce PC."),
      h("div.inline", null, button("Chercher les ampoules", search, "main"), again),
    ];
  }
  return [
    h("h1", null, g.lights.length > 1 ? `${g.lights.length} ampoules` : "1 ampoule"),
    h("p.hint", null, "Choisis une ampoule, un groupe, une scène ou un preset dans la liste pour le régler."),
    h("p.hint", null, "« Identifier » donne une couleur différente à chaque ampoule pendant quelques secondes, puis leur rend leur état."),
    h("div.inline", null, button("Identifier", () => invoke("govee_identify").catch(toast), "main"), again),
  ];
}

// --- Navigateur --------------------------------------------------------------

function browserView() {
  const b = state.browser;
  const token = cfg().settings.browser.token;
  const copy = () => navigator.clipboard.writeText(token).then(() => toast("Jeton copié."), toast);
  const create = () => invoke("export_extension").then((p) => toast(`Extension créée : ${p}`)).catch(toast);
  const steps = h(
    "ol",
    null,
    h("li", null, h("div.inline", null, "Crée le fichier de l'extension.", button("Créer l'extension", create, b.connected ? "" : "main"))),
    h("li", null, "Dans Firefox Developer Edition, ouvre ", h("code", null, "about:config"), " et passe ", h("code", null, "xpinstall.signatures.required"), " à ", h("code", null, "false"), "."),
    h("li", null, "Glisse ", h("code", null, "angband-firefox.xpi"), " dans Firefox et accepte l'accès aux sites."),
    h("li", null, h("div.inline", null, "Clique sur l'icône Angband dans Firefox et colle le jeton.", button("Copier le jeton", copy))),
  );
  return h(
    "div.single",
    null,
    h(
      "section",
      null,
      h("h1", null, b.connected ? "Firefox est relié" : "Relie Firefox à Angband"),
      h("p.hint", null, "Chaque site a son propre volume, qui se multiplie avec celui de Firefox dans Windows."),
      b.connected ? h("details.help", null, h("summary", null, "Réinstaller l'extension"), steps) : steps,
    ),
    b.connected &&
      h(
        "section",
        null,
        h("h2", null, "En train de jouer"),
        b.playing.length
          ? h("ul.sites", null, ...b.playing.map((s) => h("li", null, s)))
          : h("p.hint", null, "Aucun son en ce moment. Lance une vidéo : son site apparaît ici."),
      ),
  );
}

// --- Réglages ----------------------------------------------------------------

function settingsView() {
  const s = () => cfg().settings;
  const { obs, voicemeeter: vm } = s();
  return h(
    "div.single",
    null,
    h(
      "section",
      null,
      h("h1", null, "Réglages"),
      check("Démarrer Angband avec Windows", state.autostart, (on) =>
        invoke("autostart", { on })
          .then((v) => {
            state.autostart = v;
            draw();
          })
          .catch(toast),
      ),
      check("Annoncer les changements de profil à l'écran", s().announceProfile, (v) => edit(() => (s().announceProfile = v))),
      check("Montrer les sons coupés sur la PCPanel", s().mutedColor !== null, (on) =>
        edit(() => (s().mutedColor = on ? "#ff0000" : null), true),
      ),
      s().mutedColor !== null && field("Couleur", color(s().mutedColor, (v) => edit(() => (s().mutedColor = v)))),
    ),
    h(
      "section",
      null,
      h("h2", null, "OBS"),
      check("Piloter OBS", obs.enabled, (v) => edit(() => (s().obs.enabled = v), true)),
      ...(obs.enabled
        ? [
            field("Adresse", text(obs.address, (v) => edit(() => (s().obs.address = v)))),
            field("Port", number(obs.port, 1, 65535, (v) => edit(() => (s().obs.port = v)))),
            field("Mot de passe", text(obs.password, (v) => edit(() => (s().obs.password = v || null)), { type: "password" })),
            h("p.hint", null, "Dans OBS, active le serveur WebSocket depuis le menu Outils."),
          ]
        : []),
    ),
    h(
      "section",
      null,
      h("h2", null, "Voicemeeter"),
      check("Piloter Voicemeeter", vm.enabled, (v) => edit(() => (s().voicemeeter.enabled = v), true)),
      vm.enabled && field("Dossier", text(vm.path, (v) => edit(() => (s().voicemeeter.path = v)))),
    ),
    state.hasOfficial &&
      h(
        "section",
        null,
        h("h2", null, "Logiciel PCPanel officiel"),
        h("p.hint", null, "Remplace tes profils et tes réglages OBS et Voicemeeter par ceux de l'officiel."),
        confirmButton("Réimporter sa config", () => invoke("import_official").then((w) => report("Config officielle importée.", w)).catch(toast)),
      ),
    h("p.soft", null, `Version ${state.version}`),
  );
}

// --- Affichage ---------------------------------------------------------------

const keyboard = keyboardTab({
  config: cfg,
  state: () => state,
  apps: () => audio.apps,
  invoke,
  edit,
  draw,
  flush,
  toast,
  report,
  split,
  suggest,
  pressed,
  checkRow,
  actionEditor,
});

const VIEWS = { controls: controlsView, keyboard: keyboard.view, govee: goveeView, browser: browserView, settings: settingsView };

function draw() {
  const view = document.getElementById("view");
  const panes = () => [...view.querySelectorAll(".left, .right, .single")];
  const scroll = view.dataset.tab === tab ? panes().map((p) => p.scrollTop) : [];
  view.dataset.tab = tab;
  document.getElementById("top").replaceChildren(...header());
  view.replaceChildren(VIEWS[tab]());
  panes().forEach((p, i) => (p.scrollTop = scroll[i] ?? 0));
}

/** Redessine, mais pas sous les doigts de quelqu'un qui remplit un champ. */
let stale = false;
function drawSoon() {
  const el = document.activeElement;
  // Une liste déroulée donne le focus à ses options.
  if (el?.matches?.("input:not([type=checkbox]), select, option")) stale = true;
  else draw();
}
document.addEventListener("focusout", () => {
  if (!stale) return;
  setTimeout(() => {
    if (stale) {
      stale = false;
      drawSoon();
    }
  });
});

async function loadAudio() {
  audio = await invoke("list_audio").catch(() => audio);
  drawSoon();
}

async function start() {
  // S'abonner d'abord : rien ne se perd entre la photo de départ et le premier événement.
  const early = [];
  const on = (name, f) => listen(name, (e) => (state ? f(e.payload) : early.push(() => f(e.payload))));
  await Promise.all([
    on("config", (config) => {
      // Une modification locale attend encore d'être envoyée : c'est elle qui fait foi.
      if (pending || JSON.stringify(config) === JSON.stringify(cfg())) return;
      state.config = config;
      drawSoon();
    }),
    on("analog", ([index, value]) => {
      state.positions[index] = value;
      const el = document.querySelector(`.ctl[data-part="${index}"]`);
      if (el) paint(el, index);
    }),
    on("muted", (muted) => {
      state.muted = muted;
      for (const el of document.querySelectorAll(".ctl[data-part]")) {
        if (el.dataset.part !== "logo") paint(el, Number(el.dataset.part));
      }
    }),
    on("connection", (id) => {
      state.connected = id;
      state.positions = Array(9).fill(null);
      drawSoon();
    }),
    on("keyboard", (status) => {
      state.keyboard = status;
      drawSoon();
    }),
    on("keyboardMode", (name) => {
      state.keyboardMode = name;
      if (tab === "keyboard") drawSoon();
    }),
    on("browser", (status) => {
      state.browser = status;
      if (tab === "browser") drawSoon();
    }),
  ]);
  state = await invoke("get_state");
  early.forEach((f) => f());
  draw();
  loadAudio();
  loadObs();
  keyboard.load();
}

window.addEventListener("pagehide", flush);
start().catch(toast);
