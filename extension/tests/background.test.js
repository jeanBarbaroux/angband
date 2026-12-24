"use strict";
// `background.js` avec un faux Firefox et un faux Angband.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const { siteOf, settingFor } = require("../sites.js");

const source = fs.readFileSync(path.join(__dirname, "../background.js"), "utf8");
const settle = () => new Promise(setImmediate);

async function start() {
  const f = { told: [], sockets: [] };
  const on = {};
  const event = (name) => ({ addListener: (l) => (on[name] = l) });
  class WebSocket {
    static OPEN = 1;
    readyState = 1;
    constructor() { f.sockets.push(this); }
    send() {}
    close() {}
  }
  const browser = {
    storage: { local: { get: async () => ({ port: 1, token: "jeton" }) }, onChanged: event("storage") },
    tabs: {
      query: async () => [{ id: 7, url: "https://www.youtube.com/" }],
      sendMessage: async (tab, msg) => void f.told.push({ tab, type: msg.type }),
      onRemoved: event("removed"),
      onUpdated: event("updated"),
    },
    runtime: { onMessage: event("message"), onStartup: event("startup"), onInstalled: event("installed") },
    alarms: { create() {}, onAlarm: event("alarm") },
  };
  vm.runInNewContext(source, { browser, WebSocket, siteOf, settingFor, setTimeout() {}, clearTimeout() {} });
  await settle();
  f.fromAngband = (msg) => f.sockets.at(-1).onmessage({ data: JSON.stringify(msg) });
  f.ready = () => on.message({ type: "ready" }, { tab: { id: 7, url: "https://www.youtube.com/" }, frameId: 0 });
  f.changeToken = () => on.storage({ token: {} });
  f.fromAngband({ type: "state", sites: { "youtube.com": { volume: 0.2, muted: true } } });
  await settle();
  f.told.length = 0;
  return f;
}

test("liaison perdue : les onglets sont libérés et les nouvelles pages restent neutres", async () => {
  const f = await start();
  assert.equal((await f.ready()).muted, true);
  f.sockets[0].onclose();
  await settle();
  assert.deepEqual(f.told, [{ tab: 7, type: "release" }]);
  assert.deepEqual({ ...(await f.ready()) }, { volume: null, muted: false });
});

test("nouveau jeton : l'ancien réglage est aussi libéré", async () => {
  const f = await start();
  f.changeToken();
  await settle();
  assert.deepEqual(f.told, [{ tab: 7, type: "release" }]);
});
