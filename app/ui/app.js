import { button, check, color, confirmButton, field, h, number, range, select, svg, text } from "./dom.js";
import * as m from "./model.js";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const TABS = { controls: "Commandes", govee: "Govee", browser: "Navigateur", settings: "Réglages" };
const MUTE = [["toggle", "Couper ou rétablir"], ["mute", "Couper"], ["unmute", "Rétablir"]];

let state = null;
let audio = { apps: [], devices: [] };
let tab = "controls";
/** Commande choisie sur le schéma : 0–8, ou "logo". */
let selected = 5;
let renaming = false;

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
  drawDevice();
  if (redraw) draw();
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

// --- En-tête -----------------------------------------------------------------

async function switchProfile(name) {
  await flush();
  if (state.connected) invoke("switch_profile", { name }).catch(toast);
  else edit(() => (device().currentProfile = name), true);
}

function header() {
  const tabs = h(
    "nav",
    null,
    ...Object.entries(TABS).map(([id, label]) => {
      const b = button(label, () => {
        tab = id;
        if (id === "controls") loadAudio();
        draw();
      });
      if (id === tab) b.setAttribute("aria-current", "page");
      return b;
    }),
  );
  const d = device();
  if (!d) return [tabs];
  const current = profile().name;
  let picker;
  if (renaming) {
    picker = text(current, (v) => {
      renaming = false;
      if (v === current) draw();
      else edit(() => m.renameProfile(d, current, v) || toast("Ce nom est vide ou déjà pris."), true);
    }, { "aria-label": "Nom du profil" });
    picker.onblur = () => {
      renaming = false;
      setTimeout(draw);
    };
  } else {
    picker = select(current, d.profiles.map((p) => [p.name, p.name]), switchProfile);
    picker.setAttribute("aria-label", "Profil");
  }
  const goTo = (make) => edit(() => (device().currentProfile = make() ?? current), true);
  return [
    tabs,
    h(
      "div.profiles",
      null,
      h("span", { className: state.connected ? "dot on" : "dot" }),
      h("span.muted", null, state.connected ? "PCPanel connectée" : "PCPanel non connectée"),
      picker,
      button("Renommer", () => {
        renaming = true;
        draw();
        document.querySelector(".profiles input")?.select();
      }),
      button("Dupliquer", () => goTo(() => m.duplicateProfile(device(), current))),
      button("Nouveau", () => goTo(() => m.addProfile(device()))),
      d.profiles.length > 1 && confirmButton("Supprimer", () => edit(() => m.deleteProfile(device(), current), true)),
    ),
  ];
}

// --- Schéma de la PCPanel ----------------------------------------------------

const KNOB_AT = [[90, 70], [270, 70], [70, 170], [180, 170], [290, 170]];
const SLIDER_X = [54, 138, 222, 306];
const TRACK = { top: 262, height: 170 };

function pick(what) {
  selected = what;
  draw();
}

/** Zone cliquable, aussi utilisable au clavier. */
function target(what, label, ...shapes) {
  return svg(
    "g",
    {
      class: selected === what ? "part selected" : "part",
      tabindex: 0,
      role: "button",
      "aria-label": label,
      "aria-pressed": selected === what,
      onclick: () => pick(what),
      onkeydown: (e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          pick(what);
          document.querySelector(".part.selected")?.focus();
        }
      },
    },
    ...shapes,
  );
}

const word = (x, y, value, cls) => {
  const t = svg("text", { x, y, class: cls, "text-anchor": "middle" });
  t.textContent = value;
  return t;
};

function deviceSvg() {
  const l = profile().lighting;
  const pos = (i) => state.positions[i];
  const parts = KNOB_AT.map(([x, y], i) => {
    const angle = ((-135 + ((pos(i) ?? 0) / 255) * 270) * Math.PI) / 180;
    return target(
      i,
      m.controlName(i),
      svg("circle", { cx: x, cy: y, r: 38, class: "halo", style: `fill:${m.shownColor(l.knobs[i], pos(i))}` }),
      svg("circle", { cx: x, cy: y, r: 30, class: "cap" }),
      svg("line", {
        x1: x + 12 * Math.sin(angle),
        y1: y - 12 * Math.cos(angle),
        x2: x + 25 * Math.sin(angle),
        y2: y - 25 * Math.cos(angle),
        class: "mark",
      }),
      word(x, y + 5, i + 1, "num"),
    );
  });
  SLIDER_X.forEach((x, s) => {
    const i = m.KNOBS + s;
    const y = TRACK.top + TRACK.height * (1 - (pos(i) ?? 0) / 255);
    parts.push(
      target(
        i,
        m.controlName(i),
        svg("rect", { x: x - 30, y: 228, width: 60, height: 226, class: "hit" }),
        svg("rect", { x: x - 20, y: 234, width: 40, height: 8, rx: 2, class: "halo", style: `fill:${l.sliderLabels[s]}` }),
        svg("rect", { x: x - 5, y: TRACK.top, width: 10, height: TRACK.height, rx: 5, class: "halo", style: `fill:${m.shownColor(l.sliders[s], pos(i))}` }),
        svg("rect", { x: x - 19, y: y - 9, width: 38, height: 18, rx: 4, class: "cap" }),
      ),
    );
  });
  const logo = l.logo.mode === "static" ? l.logo.color : "#8a8a8a";
  parts.push(
    target("logo", "Logo et éclairage global", svg("rect", { x: 152, y: 52, width: 56, height: 36, rx: 8, class: "halo", style: `fill:${logo}` }), word(180, 75, "Logo", "logo")),
  );
  return svg(
    "svg",
    { viewBox: "0 0 360 480", id: "panel", role: "group", "aria-label": "PCPanel Pro" },
    svg("rect", { x: 4, y: 4, width: 352, height: 472, rx: 22, class: "body" }),
    ...parts,
  );
}

function drawDevice() {
  const old = document.getElementById("panel");
  if (old && profile()) {
    const focused = old.contains(document.activeElement);
    old.replaceWith(deviceSvg());
    if (focused) document.querySelector(".part.selected")?.focus();
  }
}

// --- Éditeurs d'actions ------------------------------------------------------

/** Champ texte avec suggestions. */
function suggest(value, options, onpick, props = {}) {
  const id = `s${Math.random().toString(36).slice(2)}`;
  const input = text(value, onpick, props);
  input.setAttribute("list", id);
  return h("span.suggest", null, input, h("datalist", { id }, ...options.map((o) => h("option", { value: o }))));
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
        i === 0 ? "Application" : "Autre application",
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
    h("p.hint", null, "Tout en bas éteint. Rien n'est envoyé tant que la commande n'a pas bougé."),
  ],
  obsSourceVolume: (a, set) => [field("Source audio", text(a.source, set("source")))],
  media: (a, set) => [
    field("Touche", select(a.key, [["playPause", "Lecture ou pause"], ["prev", "Précédent"], ["next", "Suivant"], ["stop", "Stop"], ["mute", "Muet"]], set("key"))),
  ],
  profile: (a, set) => [field("Profil", select(a.name, device().profiles.map((p) => [p.name, p.name]), set("name")))],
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
    h(
      "fieldset",
      null,
      h("legend", null, "Périphériques"),
      ...audio.devices.map((d) =>
        check(`${d.name}${d.input ? " (entrée)" : ""}`, a.devices.includes(d.id), (on) =>
          edit(() => {
            const rest = get().devices.filter((x) => x !== d.id);
            get().devices = on ? [...rest, d.id] : rest;
          }),
        ),
      ),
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
  obsSetScene: (a, set) => [field("Scène", text(a.scene, set("scene")))],
  obsMuteSource: (a, set) => [
    field("Source audio", text(a.source, set("source"))),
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
      op.kind === "brightness" && field("Écart (−100 à 100)", number(op.delta, -100, 100, setOp("delta"))),
      op.kind === "color" && field("Couleur", color(op.color, setOp("color"))),
      op.kind === "temperature" && field("Kelvins", range(op.kelvin, 2000, 9000, setOp("kelvin"))),
      op.kind === "preset" && field("Preset", select(matching(op.name, names(govee().presets)), names(govee().presets), setOp("name"))),
      op.kind === "scene" && field("Scène", select(matching(op.name, names(govee().scenes)), names(govee().scenes), setOp("name"))),
    ];
  },
};

function actionEditor(title, list, i, types) {
  const get = () => profile()[list][i];
  const a = get();
  const set = (key, redraw = false) => (v) => edit(() => (get()[key] = v), redraw);
  const isDial = list === "analog";
  return h(
    "section",
    null,
    h("h2", null, title),
    field(
      "Action",
      select(a?.type ?? null, [[null, "Aucune"], ...Object.entries(types).map(([k, t]) => [k, t.label])], (type) =>
        edit(() => (profile()[list][i] = m.makeAction(types, type)), true),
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
    h("h2", null, "Course"),
    h(
      "div.row",
      null,
      field("Minimum (%)", number(c.minTrim, 0, 100, (v) => edit(() => (get().minTrim = v)))),
      field("Maximum (%)", number(c.maxTrim, 0, 100, (v) => edit(() => (get().maxTrim = v)))),
      i < m.KNOBS && field("Anti-rebond (ms)", number(c.buttonDebounceMs, 0, 200, (v) => edit(() => (get().buttonDebounceMs = v)))),
    ),
    check("Courbe logarithmique (plus fine dans le bas)", c.logarithmic, (v) => edit(() => (get().logarithmic = v))),
  );
}

function lightEditor(get, put) {
  const l = get();
  const gradient = l.mode === "volumeGradient";
  return [
    field(
      "Mode",
      select(l.mode, [["static", "Couleur fixe"], ["volumeGradient", "Selon la position"]], (mode) =>
        edit(() => put(mode === "static" ? { mode, color: l.to } : { mode, from: "#000000", to: l.color }), true),
      ),
    ),
    !gradient && field("Couleur", color(l.color, (v) => edit(() => (get().color = v)))),
    gradient &&
      h(
        "div.row",
        null,
        field("En bas", color(l.from, (v) => edit(() => (get().from = v)))),
        field("En haut", color(l.to, (v) => edit(() => (get().to = v)))),
      ),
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
    h("h2", null, "Éclairage"),
    l().mode !== "custom" && h("p.hint", null, "Un effet global est actif : ces couleurs sont masquées. Clique sur le logo pour le changer."),
    ...lightEditor(() => l()[list][at], (v) => (l()[list][at] = v)),
    s >= 0 && field("Étiquette", color(l().sliderLabels[s], (v) => edit(() => (l().sliderLabels[s] = v)))),
  );
}

function effectFields(get, keys) {
  const LABELS = { hue: "Teinte", brightness: "Luminosité", speed: "Vitesse", phaseShift: "Décalage", reverse: "Sens inverse", vertical: "Vertical", bounce: "Aller-retour" };
  return keys.map((k) =>
    typeof get()[k] === "boolean"
      ? check(LABELS[k], get()[k], (v) => edit(() => (get()[k] = v)))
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
    h(
      "section",
      null,
      h("h2", null, "Éclairage de la PCPanel"),
      field(
        "Effet",
        select(
          l().mode,
          [["custom", "Réglé commande par commande"], ["allColor", "Une seule couleur"], ["allRainbow", "Arc-en-ciel"], ["allWave", "Vague"], ["allBreath", "Respiration"]],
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

function controlsView() {
  if (!device()) {
    return [h("p.empty", null, "Branche la PCPanel Pro : son premier profil sera créé automatiquement.")];
  }
  const side =
    selected === "logo"
      ? globalLight()
      : [
          h("h1", null, m.controlName(selected)),
          actionEditor(selected < m.KNOBS ? "Rotation" : "Mouvement", "analog", selected, m.ANALOG_TYPES),
          selected < m.KNOBS && actionEditor("Appui", "buttons", selected, m.BUTTON_TYPES),
          curveEditor(selected),
          controlLight(selected),
        ];
  return [h("div.split", null, h("div.stage", null, deviceSvg()), h("div.side", null, ...side))];
}

// --- Govee -------------------------------------------------------------------

/** État d'ampoule : ce qui n'est pas coché reste inchangé. */
function lookEditor(get) {
  const l = get();
  if (l.on === false) {
    return h("div.row", null, check("Éteindre", true, () => edit(() => delete get().on, true)));
  }
  const kind = l.color ? "color" : l.kelvin ? "kelvin" : "none";
  return h(
    "div.row",
    null,
    check("Éteindre", false, () => edit(() => {
      for (const k of Object.keys(get())) delete get()[k];
      get().on = false;
    }, true)),
    field(
      "Lumière",
      select(kind, [["none", "Inchangée"], ["color", "Couleur"], ["kelvin", "Blanc"]], (v) =>
        edit(() => {
          delete get().color;
          delete get().kelvin;
          if (v === "color") get().color = "#ff8000";
          if (v === "kelvin") get().kelvin = 4000;
        }, true),
      ),
    ),
    kind === "color" && field("Couleur", color(l.color, (v) => edit(() => (get().color = v)))),
    kind === "kelvin" && field("Kelvins", range(l.kelvin, 2000, 9000, (v) => edit(() => (get().kelvin = v)))),
    check("Luminosité", l.brightness !== undefined, (on) =>
      edit(() => {
        if (on) get().brightness = 80;
        else delete get().brightness;
      }, true),
    ),
    l.brightness !== undefined && range(l.brightness, 1, 100, (v) => edit(() => (get().brightness = v))),
  );
}

const tryLook = (target, look) => invoke("govee_try", { target, look }).catch(toast);

const rename = (fn) => (v, el) => {
  const before = el.defaultValue;
  if (v !== before) edit(() => fn(before, v) || toast("Ce nom est vide ou déjà pris."), true);
};
function nameInput(value, fn) {
  const el = text(value, rename(fn), { "aria-label": "Nom" });
  el.defaultValue = value;
  return el;
}

function lookCard(list, item, bodyParts, tryIt) {
  const g = govee();
  const at = g[list].indexOf(item);
  const move = (step) => button(step < 0 ? "↑" : "↓", () => edit(() => m.moveLook(govee(), list, item.name, step), true));
  const up = move(-1);
  const down = move(1);
  up.disabled = at === 0;
  down.disabled = at === g[list].length - 1;
  up.setAttribute("aria-label", "Monter");
  down.setAttribute("aria-label", "Descendre");
  return h(
    "div.card",
    null,
    h(
      "div.row",
      null,
      nameInput(item.name, (from, to) => m.renameLook(cfg(), list, from, to)),
      check("Dans le cycle", m.inCycle(g, list, item.name), () => edit(() => m.toggleCycle(govee(), list, item.name), true)),
      up,
      down,
      button("Essayer", tryIt),
      confirmButton("Supprimer", () => edit(() => m.removeLook(cfg(), list, item.name), true)),
    ),
    ...bodyParts,
  );
}

function sceneCard(scene) {
  const entries = () => govee().scenes.find((s) => s.name === scene.name).entries;
  return lookCard(
    "scenes",
    scene,
    [
      ...scene.entries.map((e, i) =>
        h(
          "div.entry",
          null,
          lightPicker(e.target, (v) => edit(() => (entries()[i].target = v))),
          lookEditor(() => entries()[i].look),
          button("Retirer", () => edit(() => entries().splice(i, 1), true)),
        ),
      ),
      button("Ajouter une ampoule ou un groupe", () => edit(() => entries().push({ target: m.ALL_LIGHTS, look: { color: "#ff8000" } }), true)),
    ],
    () => entries().forEach((e) => tryLook(e.target, e.look)),
  );
}

function presetCard(preset) {
  const get = () => govee().presets.find((p) => p.name === preset.name).look;
  return lookCard("presets", preset, [lookEditor(get)], () => tryLook(m.ALL_LIGHTS, get()));
}

function goveeView() {
  const g = govee();
  const add = (list, make) => () =>
    edit(() => govee()[list].push({ name: m.uniqueName(list === "scenes" ? "Scène" : "Preset", govee()[list].map((x) => x.name)), ...make }), true);
  return [
    h(
      "section",
      null,
      h("h2", null, "Ampoules"),
      h(
        "div.row",
        null,
        button("Chercher sur le réseau", () => {
          invoke("govee_scan").catch(toast);
          toast("Recherche lancée. Les nouvelles ampoules apparaissent ici d'elles-mêmes.");
        }, "main"),
        g.lights.length > 0 && button("Identifier", () => invoke("govee_identify").catch(toast)),
        state.hasGoveeControl &&
          confirmButton("Réimporter GoveeControl", () =>
            invoke("import_govee").then((w) => report("GoveeControl importé.", w)).catch(toast)),
      ),
      g.lights.length === 0
        ? h("p.hint", null, "Aucune ampoule. Active « Contrôle LAN » pour chacune dans l'appli Govee Home, puis lance la recherche.")
        : h(
            "table",
            null,
            h("thead", null, h("tr", null, h("th", null, "Nom"), h("th", null, "Adresse"), h("th", null, "Modèle"), h("th", null, ""))),
            h(
              "tbody",
              null,
              ...g.lights.map((l) =>
                h(
                  "tr",
                  null,
                  h("td", null, nameInput(l.name, (from, to) => m.renameLight(cfg(), from, to))),
                  h("td", null, l.ip ?? "inconnue"),
                  h("td", null, l.sku),
                  h("td", null, confirmButton("Oublier", () => edit(() => m.removeLight(cfg(), l.id), true))),
                ),
              ),
            ),
          ),
    ),
    h(
      "section",
      null,
      h("h2", null, "Groupes"),
      ...Object.entries(g.groups).map(([name, members]) =>
        h(
          "div.card",
          null,
          h(
            "div.row",
            null,
            nameInput(name, (from, to) => m.renameGroup(cfg(), from, to)),
            confirmButton("Supprimer", () => edit(() => delete govee().groups[name], true)),
          ),
          h(
            "div.row",
            null,
            ...g.lights.map((l) =>
              check(l.name, members.some((x) => m.slug(x) === m.slug(l.name)), (on) =>
                edit(() => {
                  const rest = govee().groups[name].filter((x) => m.slug(x) !== m.slug(l.name));
                  govee().groups[name] = on ? [...rest, l.name] : rest;
                }),
              ),
            ),
          ),
        ),
      ),
      button("Nouveau groupe", () => edit(() => (govee().groups[m.uniqueName("Groupe", m.targetNames(govee()))] = []), true)),
    ),
    h("section", null, h("h2", null, "Scènes"), ...g.scenes.map(sceneCard), button("Nouvelle scène", add("scenes", { entries: [] }))),
    h(
      "section",
      null,
      h("h2", null, "Presets"),
      h("p.hint", null, "Un état à appliquer à l'ampoule ou au groupe choisi sur le bouton. « Essayer » l'applique à toutes les ampoules."),
      ...g.presets.map(presetCard),
      button("Nouveau preset", add("presets", { look: { color: "#ff8000" } })),
    ),
  ];
}

// --- Navigateur --------------------------------------------------------------

function browserView() {
  const b = state.browser;
  const token = cfg().settings.browser.token;
  return [
    h(
      "section",
      null,
      h("h2", null, "Extension Firefox"),
      h("p", null, h("span", { className: b.connected ? "dot on" : "dot" }), b.connected ? " Reliée à Potard" : " Non reliée"),
      h(
        "ol",
        null,
        h("li", null, "Crée le fichier de l'extension : ", button("Créer et ouvrir le dossier", () => invoke("export_extension").then((p) => toast(`Extension écrite : ${p}`)).catch(toast), "main")),
        h("li", null, "Dans Firefox Developer Edition, ouvre ", h("code", null, "about:config"), " et mets ", h("code", null, "xpinstall.signatures.required"), " à ", h("code", null, "false"), "."),
        h("li", null, "Glisse ", h("code", null, "potard-firefox.xpi"), " dans Firefox et accepte l'accès aux sites."),
        h("li", null, "Clique sur l'icône Potard de Firefox et colle ce jeton :"),
      ),
      h(
        "div.row",
        null,
        text(token, () => {}, { readOnly: true, className: "token", "aria-label": "Jeton", onfocus: (e) => e.target.select() }),
        button("Copier", () => navigator.clipboard.writeText(token).then(() => toast("Jeton copié."), toast)),
      ),
    ),
    h(
      "section",
      null,
      h("h2", null, "Sites en lecture"),
      b.playing.length ? h("ul", null, ...b.playing.map((s) => h("li", null, s))) : h("p.hint", null, "Aucun site ne joue de son."),
      h("p.hint", null, "Le volume d'un site se multiplie avec celui de Firefox dans Windows."),
    ),
  ];
}

// --- Réglages ----------------------------------------------------------------

function settingsView() {
  const s = () => cfg().settings;
  const obs = s().obs;
  const vm = s().voicemeeter;
  return [
    h(
      "section",
      null,
      h("h2", null, "Windows"),
      check("Démarrer avec Windows", state.autostart, (on) =>
        invoke("autostart", { on })
          .then((v) => {
            state.autostart = v;
            draw();
          })
          .catch(toast),
      ),
    ),
    h(
      "section",
      null,
      h("h2", null, "OBS"),
      check("Piloter OBS", obs.enabled, (v) => edit(() => (s().obs.enabled = v), true)),
      obs.enabled &&
        h(
          "div.row",
          null,
          field("Adresse", text(obs.address, (v) => edit(() => (s().obs.address = v)))),
          field("Port", number(obs.port, 1, 65535, (v) => edit(() => (s().obs.port = v)))),
          field("Mot de passe", text(obs.password, (v) => edit(() => (s().obs.password = v || null)), { type: "password" })),
        ),
      h("p.hint", null, "À activer aussi dans OBS : Outils, Paramètres du serveur WebSocket."),
    ),
    h(
      "section",
      null,
      h("h2", null, "Voicemeeter"),
      check("Piloter Voicemeeter", vm.enabled, (v) => edit(() => (s().voicemeeter.enabled = v), true)),
      vm.enabled && field("Dossier d'installation", text(vm.path, (v) => edit(() => (s().voicemeeter.path = v)))),
    ),
    h(
      "section",
      null,
      h("h2", null, "Logiciel PCPanel officiel"),
      state.hasOfficial
        ? h("div", null,
            h("p.hint", null, "Remplace tous les profils de Potard, ainsi que les réglages OBS et Voicemeeter, par ceux de l'officiel."),
            confirmButton("Réimporter la config officielle", () =>
              invoke("import_official").then((w) => report("Config officielle importée.", w)).catch(toast)))
        : h("p.hint", null, "Aucune config officielle trouvée sur ce PC."),
    ),
    h("p.hint", null, `Potard ${state.version}`),
  ];
}

// --- Affichage ---------------------------------------------------------------

const VIEWS = { controls: controlsView, govee: goveeView, browser: browserView, settings: settingsView };

function draw() {
  const view = document.getElementById("view");
  const scroll = view.scrollTop;
  document.getElementById("top").replaceChildren(...header().filter(Boolean));
  view.replaceChildren(...VIEWS[tab]().filter(Boolean));
  view.scrollTop = scroll;
}

/** Redessine, mais pas sous les doigts de quelqu'un qui remplit un champ. */
let stale = false;
function drawSoon() {
  const el = document.activeElement;
  if (el?.matches?.("input:not([type=checkbox]), select")) stale = true;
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
      drawDevice();
    }),
    on("connection", (id) => {
      state.connected = id;
      state.positions = Array(9).fill(null);
      drawSoon();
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
}

window.addEventListener("pagehide", flush);
start().catch(toast);
