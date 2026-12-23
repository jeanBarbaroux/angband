import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import * as k from "../ui/keys.js";

// Noms et codes officiels de QMK, les mêmes que pour l'import Oryx.
const QMK = new Map(
  readFileSync(new URL("../../crates/angband-keyboard/src/keynames.tsv", import.meta.url), "utf8")
    .trim()
    .split("\n")
    .map((l) => l.split("\t"))
    .map(([n, c]) => [n, parseInt(c, 16)]),
);

const AZERTY = {
  0x04: ["q", "Q", "", ""],
  0x08: ["e", "E", "€", ""],
  0x14: ["a", "A", "", ""],
  0x1f: ["é", "2", "◌~", ""],
  0x2c: [" ", " ", "", ""],
  0x2f: ["◌^", "◌¨", "", ""],
  0x11: ["n", "N", "", ""],
};

const sample = () => {
  const p = k.starterProfile("Test");
  p.layers.push(k.newLayer("Trois"));
  return p;
};

test("chaque code de la table est celui de QMK", () => {
  for (const [name, code] of [...Object.values(k.GROUPS).flat(), ...k.SPECIALS]) {
    if (name) assert.equal(QMK.get(name), code, name);
  }
});

test("un dessin et une touche de départ pour chaque position", () => {
  assert.equal(k.GEOMETRY.length, k.KEY_COUNT);
  assert.equal(k.starterProfile("x").layers[0].keys.length, k.KEY_COUNT);
  const seen = new Set(k.GEOMETRY.map(([x, y]) => `${x},${y}`));
  assert.equal(seen.size, k.KEY_COUNT);
});

test("décoder puis encoder redonne le code", () => {
  for (let code = 0; code <= 0xffff; code++) assert.equal(k.encode(k.decode(code)), code, code.toString(16));
});

test("chaque rôle a un point de départ de ce rôle", () => {
  for (const role of Object.keys(k.ROLES)) assert.equal(k.decode(k.withRole(0x14, role)).role, role);
  assert.equal(k.decode(k.withRole(0x2114, "holdLayer")).key, 0x14, "la lettre est gardée");
});

test("textes des touches", () => {
  const ctx = { legends: AZERTY, layers: [{ name: "Base" }, { name: "Nav" }], macros: [{ name: "Mail" }], actions: [], tapDances: [{ name: "", tap: 0x14 }] };
  const cap = (c) => k.cap(c, ctx);
  assert.deepEqual(cap(0x14), { main: "A", alt: "" });
  assert.deepEqual(cap(0x1f), { main: "é", top: "2", alt: "~" });
  assert.equal(cap(0x1408).main, "€");
  assert.deepEqual([cap(0x0114).main, cap(0x0114).hold], ["A", "Ctrl +"]);
  assert.equal(cap(0x4114).hold, "Nav");
  assert.equal(cap(0x5221).main, "Nav");
  assert.equal(cap(0x7700).main, "Mail");
  assert.equal(cap(0x7e41).main, "Action 2");
  assert.equal(cap(0x5700).main, "A");
  assert.equal(k.keyName(0x28, ctx), "Entrée");
  assert.equal(k.keyName(0x0114, ctx), "Ctrl + A");
});

test("la recherche trouve un caractère ou un nom", () => {
  assert.deepEqual(k.searchKeys("€", AZERTY), [0x1408]);
  assert.deepEqual(k.searchKeys("€", AZERTY, true), []);
  assert.ok(k.searchKeys("entree", AZERTY).includes(0x28));
  assert.deepEqual(k.searchKeys(" ", AZERTY), []);
});

test("un texte devient des frappes, accents compris", () => {
  const taps = (t) => k.typeText(t, AZERTY).steps.map((s) => s.key);
  assert.deepEqual(taps("Aé\n"), [0x0214, 0x1f, 0x28]);
  assert.deepEqual(taps("ê"), [0x2f, 0x08]);
  assert.deepEqual(taps("ë ñ"), [0x022f, 0x08, 0x2c, 0x141f, 0x11]);
  assert.deepEqual(taps("^"), [0x2f, 0x2c], "accent seul");
  assert.deepEqual(k.typeText("a漢", AZERTY).missing, ["漢"]);
});

test("supprimer une couche corrige tout ce qui la désigne", () => {
  const p = sample();
  p.layers[0].keys.splice(0, 5, 0x5221, 0x5222, 0x4114, 0x4214, 0x5042);
  p.overrides = [{ trigger: 0, replacement: 0, layers: 0b0101 }, { trigger: 0, replacement: 0, layers: 0xffff }];
  const kb = { currentProfile: "Test", modes: [{ layer: 1 }, { layer: 2 }, { layer: null }], profiles: [p] };
  assert.equal(k.removeLayer(kb, p, 0), false);
  assert.ok(k.removeLayer(kb, p, 1));
  assert.deepEqual(p.layers[0].keys.slice(0, 5), [0, 0x5221, 0x14, 0x4114, 0x5022]);
  assert.deepEqual(p.overrides.map((o) => o.layers), [0b0011, 0xffff]);
  assert.deepEqual(kb.modes.map((m) => m.layer), [null, 1, null]);
});

test("supprimer un geste, une macro ou une action renumérote les autres", () => {
  const p = sample();
  p.tapDances = [{ tap: 4 }, { tap: 5 }];
  p.macros = [{ steps: [] }, { steps: [{ kind: "delay", ms: 5 }, { kind: "tap", key: 0x5701 }] }];
  p.layers[0].keys.splice(0, 5, 0x5700, 0x5701, 0x7701, 0x7e40, 0x7e41);
  k.removeDance(p, 0);
  k.removeMacro(p, 0);
  const kb = { actions: [{}, {}], profiles: [p] };
  k.removeAction(kb, 0);
  assert.deepEqual(p.layers[0].keys.slice(0, 5), [0, 0x5700, 0x7700, 0, 0x7e40]);
  assert.deepEqual(p.macros[0].steps, [{ kind: "delay", ms: 5 }, { kind: "tap", key: 0x5700 }]);
});

test("un profil passe par un fichier, ses actions avec lui", () => {
  const lamp = { name: "Lampes", action: { type: "media", key: "mute" } };
  const p = sample();
  p.layers[0].keys.splice(0, 3, 0x7e40, 0x7e41, 0x04);
  const file = JSON.parse(JSON.stringify(k.exportProfile({ actions: [{ name: "Azerty", action: null }, lamp] }, p)));
  const kb = { actions: [{ name: "Autre", action: null }, lamp], profiles: [{ name: "Test" }], currentProfile: "Test" };
  k.importProfile(kb, file);
  assert.equal(kb.currentProfile, "Test 2");
  assert.deepEqual(kb.actions.map((a) => a.name), ["Autre", "Lampes", "Azerty"]);
  assert.deepEqual(kb.profiles[1].layers[0].keys.slice(0, 3), [0x7e42, 0x7e41, 0x04]);
  for (const bad of [null, {}, { angband: "clavier", profile: { layers: [{ keys: [1] }] } }]) assert.throws(() => k.importProfile(kb, bad));
});

test("renommer un mode ou un profil suit partout", () => {
  const config = {
    devices: { a: { profiles: [{ buttons: [{ type: "keyboardMode", name: "Bépo" }, null] }] } },
    keyboard: { currentProfile: "P", profiles: [{ name: "P" }], modes: [{ name: "Bépo" }, { name: "Azerty" }], rules: [{ mode: "Bépo" }], actions: [{ action: { type: "keyboardProfile", name: "P" } }] },
  };
  assert.equal(k.renameMode(config, "Bépo", "Azerty"), false);
  assert.ok(k.renameMode(config, "Bépo", " Dvorak "));
  assert.equal(config.devices.a.profiles[0].buttons[0].name, "Dvorak");
  assert.equal(config.keyboard.rules[0].mode, "Dvorak");
  assert.ok(k.renameKeyboardProfile(config, "P", "Q"));
  assert.equal(config.keyboard.currentProfile, "Q");
  assert.equal(config.keyboard.actions[0].action.name, "Q");
});

test("couleurs", () => {
  assert.equal(k.hsvToHex({ hue: 0, sat: 255, val: 255 }), "#ff0000");
  assert.equal(k.hsvToHex({ hue: 128, sat: 255, val: 255 }), "#00ffff");
  assert.deepEqual(k.hexToHueSat("#00ffff"), { hue: 128, sat: 255 });
  assert.deepEqual(k.hexToHueSat("#808080"), { hue: 0, sat: 0 });
});
