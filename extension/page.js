"use strict";
// Dans la page : applique volume et muet à tous les <audio>/<video>, y compris ceux créés plus tard
// ou jamais insérés dans le document (`new Audio()`).

(() => {
  /** Au-delà, la page se bat pour son propre volume : on cède jusqu'au prochain réglage. */
  const MAX_FIXES = 20;
  const WINDOW_MS = 2000;

  let want = { volume: null, muted: false };
  let announced = false;
  const known = new Set();
  /** Éléments coupés par Angband, et non par la page. */
  const mutedByUs = new WeakSet();
  const fixes = new WeakMap();

  function apply(el) {
    if (want.volume !== null && Math.abs(el.volume - want.volume) > 0.005) el.volume = want.volume;
    if (want.muted && !el.muted) {
      mutedByUs.add(el);
      el.muted = true;
    } else if (!want.muted && mutedByUs.has(el)) {
      mutedByUs.delete(el);
      el.muted = false;
    }
  }

  function applyGuarded(el) {
    const now = Date.now();
    let f = fixes.get(el);
    if (!f || now - f.since > WINDOW_MS) fixes.set(el, (f = { since: now, count: 0 }));
    if (f.count >= MAX_FIXES) return;
    f.count += 1;
    apply(el);
  }

  function announce() {
    const now = [...known].some((el) => !el.paused && !el.ended);
    if (now !== announced) {
      announced = now;
      document.dispatchEvent(new CustomEvent("angband:playing", { detail: now ? "1" : "0" }));
    }
  }

  function onEvent(e) {
    const el = e.target;
    if (!(el instanceof HTMLMediaElement)) return;
    if (e.type === "volumechange") {
      applyGuarded(el);
      return;
    }
    if (e.type === "play" || e.type === "playing") {
      watch(el);
      apply(el);
    } else if (el.paused || el.ended) {
      // Ne pas retenir en mémoire un son terminé.
      known.delete(el);
    }
    announce();
  }

  const EVENTS = ["play", "playing", "pause", "ended", "emptied", "volumechange"];
  const wired = new WeakSet();

  function watch(el) {
    known.add(el);
    // Hors du document (ou dans un shadow DOM), les écouteurs de `document` ne voient rien.
    if (!wired.has(el) && el.getRootNode() !== document) {
      wired.add(el);
      for (const type of EVENTS) el.addEventListener(type, onEvent);
    }
  }

  for (const type of EVENTS) document.addEventListener(type, onEvent, true);

  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function (...args) {
    try {
      watch(this);
      apply(this);
    } catch {
      // `this` n'est pas un média : laisser le navigateur répondre.
    }
    return play.apply(this, args);
  };

  document.addEventListener("angband:setting", (e) => {
    want = JSON.parse(e.detail);
    for (const el of new Set([...document.querySelectorAll("audio,video"), ...known])) {
      fixes.delete(el);
      apply(el);
    }
  });
  // Angband est fermé : le son reste tel quel, mais la page peut de nouveau le changer.
  document.addEventListener("angband:release", () => {
    want = { volume: null, muted: false };
  });
})();
