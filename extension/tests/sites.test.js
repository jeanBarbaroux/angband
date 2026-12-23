"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { siteOf, settingFor, NEUTRAL } = require("../sites.js");

test("domaine d'une adresse", () => {
  assert.equal(siteOf("https://www.youtube.com/watch?v=1"), "youtube.com");
  assert.equal(siteOf("about:addons"), null);
  assert.equal(siteOf(undefined), null);
});

test("sous-domaines inclus, le plus précis gagne", () => {
  const sites = { "youtube.com": { volume: 0.5, muted: false }, "music.youtube.com": { volume: 0.1, muted: true } };
  assert.equal(settingFor(sites, "m.youtube.com").volume, 0.5);
  assert.deepEqual(settingFor(sites, "music.youtube.com"), { volume: 0.1, muted: true });
  assert.equal(settingFor(sites, "notyoutube.com"), NEUTRAL);
});
