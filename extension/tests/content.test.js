"use strict";
// `content.js` entre une fausse page et une fausse extension.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../content.js"), "utf8");
const settle = () => new Promise(setImmediate);

function frame() {
  const document = new EventTarget();
  const window = new EventTarget();
  const f = { setting: { volume: 0.3, muted: false }, sent: [], applied: [], released: 0 };
  let listener;
  const browser = {
    runtime: {
      sendMessage: async (msg) => {
        f.sent.push({ ...msg });
        return msg.type === "ready" ? f.setting : undefined;
      },
      onMessage: { addListener: (l) => (listener = l) },
    },
  };
  class CustomEvent extends Event {
    constructor(type, init) { super(type); this.detail = init?.detail; }
  }
  document.addEventListener("angband:setting", (e) => f.applied.push(JSON.parse(e.detail)));
  document.addEventListener("angband:release", () => (f.released += 1));
  const addEventListener = window.addEventListener.bind(window);
  vm.runInNewContext(source, { document, browser, CustomEvent, JSON, addEventListener });
  f.playing = (detail) => document.dispatchEvent(new CustomEvent("angband:playing", { detail }));
  f.receive = (msg) => listener(msg);
  f.fire = (type, persisted) => window.dispatchEvent(Object.assign(new Event(type), { persisted }));
  return f;
}

test("une page retrouvée par « Précédent » reprend le réglage du moment", async () => {
  const f = frame();
  await settle();
  f.setting = { volume: 0.7, muted: false };
  f.fire("pageshow", true);
  await settle();
  assert.deepEqual(f.applied.map((s) => s.volume), [0.3, 0.7]);
});

test("un cadre qui disparaît n'est plus en lecture, et l'est de nouveau s'il revient", async () => {
  const f = frame();
  f.playing("1");
  f.fire("pagehide", true);
  f.fire("pageshow", true);
  await settle();
  const reports = f.sent.filter((m) => m.type === "playing").map((m) => m.playing);
  assert.deepEqual(reports, [true, false, true]);
});

test("transmet à la page la fin de la liaison", () => {
  const f = frame();
  f.receive({ type: "release" });
  assert.equal(f.released, 1);
});
