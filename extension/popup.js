"use strict";

const $ = (id) => document.getElementById(id);
const ALL = { origins: ["<all_urls>"] };
const TEXT = {
  off: "Colle le jeton affiché par Angband.",
  connecting: "Angband ne répond pas. Est-il lancé ?",
  connected: "Relié à Angband.",
  token: "Jeton refusé par Angband.",
};

async function refresh() {
  const { status, playing } = await browser.runtime.sendMessage({ type: "popup" });
  $("status").textContent = TEXT[status];
  $("playing").textContent = playing.length ? `En lecture : ${playing.join(", ")}` : "";
  $("allow").hidden = await browser.permissions.contains(ALL);
}

$("allow").addEventListener("click", async () => {
  await browser.permissions.request(ALL);
  refresh();
});
$("form").addEventListener("submit", async (e) => {
  e.preventDefault();
  await browser.storage.local.set({ token: $("token").value.trim(), port: Number($("port").value) || 47811 });
  setTimeout(refresh, 500);
});

browser.storage.local.get({ port: 47811, token: "" }).then(({ port, token }) => {
  $("port").value = port;
  $("token").value = token;
});
refresh();
setInterval(refresh, 1000);
