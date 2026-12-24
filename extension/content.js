"use strict";
// Passe-plat entre l'extension et `page.js`, qui vit dans la page.

(() => {
  let isPlaying = false;

  const apply = (setting) => {
    if (setting) document.dispatchEvent(new CustomEvent("angband:setting", { detail: JSON.stringify(setting) }));
  };
  const report = () => {
    browser.runtime.sendMessage({ type: "playing", playing: isPlaying }).catch(() => {});
  };

  document.addEventListener("angband:playing", (e) => {
    isPlaying = e.detail === "1";
    report();
  });
  browser.runtime.onMessage.addListener((msg) => {
    if (msg.type === "setting") apply(msg.setting);
    if (msg.type === "report" && isPlaying) report();
  });
  browser.runtime
    .sendMessage({ type: "ready" })
    .then(apply)
    .catch(() => {});
})();
