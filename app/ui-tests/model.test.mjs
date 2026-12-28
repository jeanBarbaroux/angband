import test from "node:test";
import assert from "node:assert/strict";
import * as m from "../ui/model.js";

function config() {
  const a = m.emptyProfile("A");
  const b = m.emptyProfile("B");
  a.buttons[0] = { type: "profile", name: "B" };
  a.buttons[1] = { type: "govee", target: "*", op: { kind: "scene", name: "Nuit" } };
  a.analog[5] = { type: "goveeBrightness", target: "cheminee" };
  return {
    devices: { S: { displayName: "x", currentProfile: "B", profiles: [a, b] } },
    govee: {
      lights: [{ id: "1", name: "Cheminée" }, { id: "2", name: "Cuisine" }],
      groups: { Salon: ["cheminée", "Cuisine"] },
      presets: [],
      presetCycle: [],
      scenes: [
        { name: "Nuit", entries: [{ target: "Cheminée", look: { on: false } }] },
        { name: "Jour", entries: [] },
      ],
      sceneCycle: ["Nuit", "Jour"],
      currentScene: "Nuit",
      currentPresets: { Cheminée: "x" },
    },
  };
}

test("renommer un profil suit les boutons et le profil courant", () => {
  const d = config().devices.S;
  assert.ok(m.renameProfile(d, "B", " Salon "));
  assert.equal(d.profiles[0].buttons[0].name, "Salon");
  assert.equal(d.currentProfile, "Salon");
  assert.ok(!m.renameProfile(d, "A", "Salon"));
  assert.ok(!m.renameProfile(d, "A", " "));
});

test("supprimer un profil nettoie les boutons, jamais le dernier", () => {
  const d = config().devices.S;
  assert.ok(m.deleteProfile(d, "B"));
  assert.equal(d.profiles[0].buttons[0], null);
  assert.equal(d.currentProfile, "A");
  assert.ok(!m.deleteProfile(d, "A"));
});

test("dupliquer donne une copie indépendante au nom libre", () => {
  const d = config().devices.S;
  assert.equal(m.duplicateProfile(d, "A"), "A (copie)");
  assert.equal(m.duplicateProfile(d, "A"), "A (copie) 2");
  d.profiles[1].buttons[0].name = "Z";
  assert.equal(d.profiles[0].buttons[0].name, "B");
});

test("renommer une ampoule suit groupes, scènes et actions", () => {
  const c = config();
  assert.ok(m.renameLight(c, "Cheminée", "Âtre"));
  assert.deepEqual(c.govee.groups.Salon, ["Âtre", "Cuisine"]);
  assert.equal(c.govee.scenes[0].entries[0].target, "Âtre");
  assert.equal(c.devices.S.profiles[0].analog[5].target, "Âtre");
  assert.deepEqual(c.govee.currentPresets, { Âtre: "x" });
  assert.ok(!m.renameLight(c, "Âtre", "salon"), "nom déjà pris par un groupe");
});

test("renommer une scène suit le cycle et les boutons", () => {
  const c = config();
  assert.ok(m.renameLook(c, "scenes", "Nuit", "Soir"));
  assert.deepEqual(c.govee.sceneCycle, ["Soir", "Jour"]);
  assert.equal(c.govee.currentScene, "Soir");
  assert.equal(c.devices.S.profiles[0].buttons[1].op.name, "Soir");
});

test("cycle : vide = tout, puis exclusions et ordre", () => {
  const g = config().govee;
  g.sceneCycle = [];
  assert.ok(m.inCycle(g, "scenes", "Jour"));
  m.toggleCycle(g, "scenes", "Jour");
  assert.deepEqual(g.sceneCycle, ["Nuit"]);
  m.toggleCycle(g, "scenes", "Jour");
  m.moveLook(g, "scenes", "Jour", -1);
  assert.deepEqual(g.sceneCycle, ["Jour", "Nuit"]);
});

test("dégradé selon la position", () => {
  const light = { mode: "volumeGradient", from: "#000000", to: "#ff8000" };
  assert.equal(m.shownColor(light, 255), "#ff8000");
  assert.equal(m.shownColor(light, null), "#000000");
  assert.equal(m.shownColor({ mode: "static", color: "#123456" }, 9), "#123456");
});

test("le texte sous chaque commande dit ce qu'elle fait", () => {
  assert.equal(m.describe(null), "");
  assert.equal(m.describe({ type: "appVolume", apps: ["firefox.exe"], device: null }), "Firefox");
  assert.equal(m.describe({ type: "siteVolume", site: "" }), "À compléter");
  assert.equal(m.describe({ type: "govee", target: "*", op: { kind: "scenePrev" } }), "Scène −");
  assert.equal(m.describe({ type: "deviceVolume", device: "x" }, () => "Casque"), "Casque");
  assert.equal(m.describe({ type: "run", command: "C:\\Jeux\\jeu.exe" }), "jeu.exe");
});

test("chaque type d'action a une étiquette", () => {
  for (const types of [m.ANALOG_TYPES, m.BUTTON_TYPES]) {
    for (const type of Object.keys(types)) assert.ok(m.describe(m.makeAction(types, type)), type);
  }
  for (const [kind, op] of Object.entries(m.GOVEE_OPS)) {
    assert.ok(m.describe({ type: "govee", target: "*", op: { kind, ...op.make() } }), kind);
  }
});

test("couleurs de la façade et des ampoules", () => {
  const l = m.emptyProfile("x").lighting;
  assert.equal(m.faceColor({ ...l, mode: "allColor", allColor: "#010203" }, l.logo, 0, 0), "#010203");
  assert.equal(m.faceColor({ ...l, mode: "allBreath" }, l.logo, 0, 0), "#ff0000");
  assert.equal(m.lookColor({ on: false }), null);
  assert.equal(m.lookColor({ kelvin: 9000 }), "#cde0ff");
});

test("le mot sous un champ OBS dit pourquoi la liste manque", () => {
  assert.match(m.obsHint(false, "disabled"), /^Active OBS/);
  assert.match(m.obsHint(false, "connected"), /^Active OBS/);
  assert.match(m.obsHint(true, "waiting"), /pas connecté/);
  // OBS vient d'être activé : le service ne l'a pas encore vu.
  assert.match(m.obsHint(true, "disabled"), /pas connecté/);
  assert.equal(m.obsHint(true, "connected"), "");
  assert.equal(m.obsHint(true, null), "");
});

test("maintien et double-clic suivent aussi les noms", () => {
  const c = config();
  const d = c.devices.S;
  d.profiles[0].hold[2] = { type: "profile", name: "B" };
  d.profiles[0].double[2] = { type: "govee", target: "Cheminée", op: { kind: "toggle" } };
  assert.ok(m.renameLight(c, "Cheminée", "Âtre"));
  assert.equal(d.profiles[0].double[2].target, "Âtre");
  m.renameProfile(d, "B", "Jeu");
  assert.equal(d.profiles[0].hold[2].name, "Jeu");
  const keys = [{ name: "k", action: { type: "profile", name: "Jeu" } }];
  m.deleteProfile(d, "Jeu", keys);
  assert.equal(d.profiles[0].hold[2], null);
  assert.equal(keys[0].action, null);
});

test("une appli n'active qu'un seul profil", () => {
  const d = config().devices.S;
  m.linkApps(d, "A", ["jeu.exe", " JEU.exe ", "", "obs.exe"]);
  assert.deepEqual(d.profiles[0].apps, ["JEU.exe", "obs.exe"]);
  m.linkApps(d, "B", ["Obs.exe"]);
  assert.deepEqual(d.profiles.map((p) => p.apps), [["JEU.exe"], ["Obs.exe"]]);
  m.duplicateProfile(d, "A");
  assert.deepEqual(d.profiles[1].apps, []);
});

test("profil d'avant l'appli : suivi au renommage, repris à la suppression, oublié au choix", () => {
  const d = config().devices.S;
  d.autoFrom = "A";
  m.renameProfile(d, "A", "Maison");
  assert.equal(d.autoFrom, "Maison");
  m.deleteProfile(d, "B");
  assert.equal(d.currentProfile, "Maison");
  assert.equal(d.autoFrom, undefined);
  d.autoFrom = "Maison";
  m.chooseProfile(d, "Maison");
  assert.equal(d.autoFrom, undefined);
});

test("une ligne qui suit le son montre sa couleur la plus vive", () => {
  const sound = m.softSound();
  assert.equal(m.lookColor(m.entryLook({ look: { on: false }, sound })), sound.loud);
  assert.equal(m.lookColor(m.entryLook({ look: { color: "#010203" } })), "#010203");
  assert.ok(m.SOUND_SOURCES.some(([k]) => k === sound.source));
});
