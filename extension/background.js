"use strict";
/* global siteOf, settingFor */
// Relie Angband (WebSocket local) aux onglets.

const DEFAULTS = { port: 47811, token: "" };
const RETRY_MS = 5000;

let socket = null;
let retry = null;
let sites = {};
let status = "off"; // off | connecting | connected | token
/** « onglet:cadre » → domaine, pour les cadres qui jouent du son. */
const playing = new Map();

async function connect() {
  clearTimeout(retry);
  const { port, token } = await browser.storage.local.get(DEFAULTS);
  if (socket) return;
  if (!token) {
    status = "off";
    return;
  }
  status = "connecting";
  const ws = new WebSocket(`ws://127.0.0.1:${port}/`);
  socket = ws;
  ws.onopen = () => ws.send(JSON.stringify({ type: "hello", token }));
  ws.onmessage = (e) => receive(JSON.parse(e.data));
  ws.onclose = () => {
    if (socket !== ws) return;
    socket = null;
    release();
    // Jeton refusé : inutile d'insister, l'alarme ou un nouveau jeton relanceront.
    if (status !== "token") {
      status = "connecting";
      retry = setTimeout(connect, RETRY_MS);
    }
  };
}

function reconnect() {
  const old = socket;
  socket = null;
  old?.close();
  release();
  status = "off";
  connect();
}

/** Sans Angband, plus rien ne peut rétablir un son coupé : rendre la main aux pages. */
async function release() {
  sites = {};
  for (const tab of await browser.tabs.query({})) tell(tab.id, { type: "release" });
}

function receive(msg) {
  switch (msg.type) {
    case "state":
      status = "connected";
      sites = msg.sites;
      updateTabs();
      askTabs();
      break;
    case "site":
      sites[msg.site] = { volume: msg.volume, muted: msg.muted };
      updateTabs(msg.site);
      break;
    case "ping":
      // Un appel d'API suffit à repousser l'arrêt de cette page par Firefox.
      browser.runtime.getPlatformInfo();
      break;
    case "error":
      status = "token";
      break;
  }
}

function tell(tabId, msg) {
  // Pages internes et onglets sans script : pas de destinataire, c'est normal.
  browser.tabs.sendMessage(tabId, msg).catch(() => {});
}

async function updateTabs(onlySite) {
  for (const tab of await browser.tabs.query({})) {
    const host = siteOf(tab.url);
    if (!host) continue;
    if (onlySite && host !== onlySite && !host.endsWith("." + onlySite)) continue;
    tell(tab.id, { type: "setting", setting: settingFor(sites, host) });
  }
}

async function askTabs() {
  playing.clear();
  reportPlaying();
  for (const tab of await browser.tabs.query({})) tell(tab.id, { type: "report" });
}

function playingSites() {
  return [...new Set(playing.values())].sort();
}

function reportPlaying() {
  if (status === "connected" && socket?.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify({ type: "playing", sites: playingSites() }));
  }
}

function forgetTab(tabId) {
  let changed = false;
  for (const key of playing.keys()) {
    if (key.startsWith(tabId + ":")) changed = playing.delete(key) || changed;
  }
  if (changed) reportPlaying();
}

browser.runtime.onMessage.addListener((msg, sender) => {
  if (msg.type === "popup") {
    return Promise.resolve({ status, playing: playingSites() });
  }
  if (!sender.tab) return undefined;
  const host = siteOf(sender.tab.url);
  if (msg.type === "ready") {
    connect();
    return Promise.resolve(settingFor(sites, host));
  }
  if (msg.type === "playing") {
    const key = `${sender.tab.id}:${sender.frameId}`;
    if (msg.playing && host) playing.set(key, host);
    else playing.delete(key);
    reportPlaying();
  }
  return undefined;
});

browser.tabs.onRemoved.addListener(forgetTab);
browser.tabs.onUpdated.addListener((tabId, change) => {
  if (change.status === "loading" && change.url) forgetTab(tabId);
});
browser.storage.onChanged.addListener((changes) => {
  if (changes.token || changes.port) reconnect();
});
// Relance la liaison si Firefox a arrêté cette page ou si Angband était fermé.
browser.alarms.create("connect", { periodInMinutes: 1 });
browser.alarms.onAlarm.addListener(connect);
browser.runtime.onStartup.addListener(connect);
browser.runtime.onInstalled.addListener(connect);
connect();
