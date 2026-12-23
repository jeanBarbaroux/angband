"use strict";
// Choix du réglage qui s'applique à une adresse.

const NEUTRAL = { volume: null, muted: false };

/** Domaine d'une adresse web, sans « www. » ; `null` hors http(s). */
function siteOf(url) {
  try {
    const u = new URL(url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return null;
    return u.hostname.toLowerCase().replace(/^www\./, "");
  } catch {
    return null;
  }
}

/** Réglage du domaine le plus précis qui couvre `host` (sous-domaines inclus). */
function settingFor(sites, host) {
  if (!host) return NEUTRAL;
  let best = null;
  for (const site of Object.keys(sites)) {
    const covers = host === site || host.endsWith("." + site);
    if (covers && (best === null || site.length > best.length)) best = site;
  }
  return best === null ? NEUTRAL : { volume: sites[best].volume ?? null, muted: !!sites[best].muted };
}

if (typeof module !== "undefined") module.exports = { siteOf, settingFor, NEUTRAL };
