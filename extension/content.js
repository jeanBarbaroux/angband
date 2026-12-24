"use strict";
// Passe-plat entre l'extension et `page.js`, qui vit dans la page.

(() => {
  let isPlaying = false;

  const apply = (setting) => {
    if (setting) document.dispatchEvent(new CustomEvent("angband:setting", { detail: JSON.stringify(setting) }));
  };
  const report = (playing = isPlaying) => {
    browser.runtime.sendMessage({ type: "playing", playing }).catch(() => {});
  };
  const askSetting = () => {
    browser.runtime
      .sendMessage({ type: "ready" })
      .then(apply)
      .catch(() => {});
  };

  document.addEventListener("angband:playing", (e) => {
    isPlaying = e.detail === "1";
    report();
  });
  browser.runtime.onMessage.addListener((msg) => {
    if (msg.type === "setting") apply(msg.setting);
    if (msg.type === "release") document.dispatchEvent(new CustomEvent("angband:release"));
    if (msg.type === "report" && isPlaying) report();
  });
  // Page quittée ou cadre retiré : plus de son ici.
  addEventListener("pagehide", () => {
    if (isPlaying) report(false);
  });
  // Page gardée en mémoire puis retrouvée (« Précédent ») : elle a manqué les réglages entre-temps.
  addEventListener("pageshow", (e) => {
    if (!e.persisted) return;
    askSetting();
    if (isPlaying) report();
  });
  askSetting();
})();
