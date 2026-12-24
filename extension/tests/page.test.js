"use strict";
// `page.js` dans une page simulée : juste ce qu'il utilise du DOM.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../page.js"), "utf8");

function page() {
  const document = new EventTarget();
  const inDocument = [];
  document.querySelectorAll = () => inDocument;
  class HTMLMediaElement extends EventTarget {
    #volume = 1;
    #muted = false;
    paused = true;
    ended = false;
    attached = false;
    fire(type) {
      const e = new Event(type);
      Object.defineProperty(e, "target", { value: this });
      (this.attached ? document : this).dispatchEvent(e);
    }
    get volume() { return this.#volume; }
    set volume(v) { this.#volume = v; this.fire("volumechange"); }
    get muted() { return this.#muted; }
    set muted(v) { this.#muted = v; this.fire("volumechange"); }
    getRootNode() { return this.attached ? document : this; }
    play() { this.paused = false; this.fire("play"); }
    pause() { this.paused = true; this.fire("pause"); }
  }
  class CustomEvent extends Event {
    constructor(type, init) { super(type); this.detail = init.detail; }
  }
  vm.runInNewContext(source, { document, HTMLMediaElement, CustomEvent, Date, JSON, Math, Set, WeakSet, WeakMap });
  const heard = [];
  document.addEventListener("angband:playing", (e) => heard.push(e.detail));
  return {
    heard,
    element(attached) {
      const el = new HTMLMediaElement();
      el.attached = attached;
      if (attached) inDocument.push(el);
      return el;
    },
    release: () => document.dispatchEvent(new Event("angband:release")),
    set: (setting) =>
      document.dispatchEvent(new CustomEvent("angband:setting", { detail: JSON.stringify(setting) })),
  };
}

test("règle les éléments présents et ceux ajoutés plus tard", () => {
  const p = page();
  const first = p.element(true);
  p.set({ volume: 0.3, muted: false });
  assert.equal(first.volume, 0.3);
  const later = p.element(true);
  later.play();
  assert.equal(later.volume, 0.3);
});

test("règle un son jamais inséré dans la page", () => {
  const p = page();
  const el = p.element(false);
  el.play();
  p.set({ volume: 0.2, muted: false });
  assert.equal(el.volume, 0.2);
  el.volume = 1;
  assert.equal(el.volume, 0.2);
});

test("le muet de la page est respecté", () => {
  const p = page();
  const byPage = p.element(true);
  const free = p.element(true);
  byPage.muted = true;
  p.set({ volume: null, muted: true });
  assert.ok(byPage.muted && free.muted);
  p.set({ volume: null, muted: false });
  assert.ok(byPage.muted);
  assert.ok(!free.muted);
});

test("ne boucle pas contre une page qui impose son volume", () => {
  const p = page();
  const el = p.element(false);
  el.play();
  let count = 0;
  el.addEventListener("volumechange", () => {
    count += 1;
    if (count < 1000 && el.volume !== 0.9) el.volume = 0.9;
  });
  p.set({ volume: 0.2, muted: false });
  assert.ok(count < 100, String(count));
});

test("annonce le début et la fin de la lecture", () => {
  const p = page();
  const el = p.element(true);
  el.play();
  el.pause();
  assert.deepEqual(p.heard, ["1", "0"]);
});

test("sans Angband, la page reprend la main sur le son", () => {
  const p = page();
  const el = p.element(true);
  el.play();
  p.set({ volume: 0.2, muted: true });
  p.release();
  assert.deepEqual([el.volume, el.muted], [0.2, true], "rien ne change tout seul");
  el.muted = false;
  el.volume = 0.8;
  assert.deepEqual([el.volume, el.muted], [0.8, false]);
});
