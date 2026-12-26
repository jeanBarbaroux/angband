// Onglet Clavier : le Moonlander dessiné à gauche, ce qu'on règle à droite.

import { button, check, color, confirmButton, field, h, number, range, select, text } from "./dom.js";
import * as k from "./keys.js";
import * as m from "./model.js";

const BEPO = "0002040C";

export function keyboardTab(app) {
  const { edit, draw, toast, invoke, pressed, checkRow, suggest } = app;

  /** Ce qui est ouvert à droite : `kind`, et un numéro ou un nom. */
  let open = { kind: "key", at: 16 };
  let layer = 0;
  /** Clics sur le dessin détournés : "color" pour colorier, "combo" pour choisir des touches. */
  let brush = null;
  let paint = "#ff8000";
  /** Choix de touche déplié. */
  let picking = null;
  let layouts = [];
  const legendsOf = {};

  // --- Lecture de l'état -------------------------------------------------------

  const kb = () => app.config().keyboard;
  const status = () => app.state().keyboard;
  const profile = () => kb().profiles.find((p) => p.name === kb().currentProfile) ?? kb().profiles[0];
  const mode = () => kb().modes.find((x) => x.name === app.state().keyboardMode) ?? kb().modes[0];
  /** Mode dont on montre les lettres : celui de la couche affichée s'il y en a un, sinon le mode en cours. */
  const shown = () => (mode()?.layer === layer ? mode() : (kb().modes.find((x) => x.layout && x.layer === layer) ?? mode()));
  const layoutId = () => shown()?.layout ?? BEPO;
  const legends = () => legendsOf[layoutId()];
  const context = () => ({ legends: legends(), layers: profile()?.layers, tapDances: profile()?.tapDances, macros: profile()?.macros, actions: kb().actions });

  function loadLegends() {
    const id = layoutId();
    if (legendsOf[id]) return;
    legendsOf[id] = {};
    invoke("key_legends", { id })
      .then((l) => {
        legendsOf[id] = l;
        draw();
      })
      .catch(toast);
  }

  const show = (kind, at) => {
    open = { kind, at };
    brush = null;
    picking = null;
    draw();
  };

  // --- Dessin ------------------------------------------------------------------

  const comboKeys = () => (open.kind === "combo" ? (profile().combos[open.at]?.keys ?? []).filter(Boolean) : []);

  function clickKey(i) {
    const l = profile().layers[layer];
    if (brush === "color") {
      edit(() => (l.colors[i] = l.colors[i] === paint ? null : paint));
      return;
    }
    if (brush === "combo") {
      const code = l.keys[i];
      if (code < 2) {
        toast("Cette touche est vide : elle ne peut pas faire partie d'un combo.");
        return;
      }
      edit(() => {
        const c = profile().combos[open.at];
        const used = c.keys.filter(Boolean);
        const next = used.includes(code) ? used.filter((x) => x !== code) : [...used, code].slice(0, 4);
        c.keys = [0, 1, 2, 3].map((n) => next[n] ?? 0);
      }, true);
      return;
    }
    show("key", i);
    document.querySelector('.key[aria-pressed="true"]')?.focus();
  }

  function key(i, ctx) {
    const l = profile().layers[layer];
    const code = l.keys[i];
    const c = k.cap(code, ctx);
    const [x, y, w, height] = k.GEOMETRY[i];
    const chosen = open.kind === "key" ? open.at === i && !brush : comboKeys().includes(code);
    const el = pressed(
      h(
        "button.key",
        { type: "button", "aria-label": k.keyName(code, ctx), onclick: () => clickKey(i) },
        c.top && h("small.top", null, c.top),
        h("b", null, c.main),
        c.alt && h("small.alt", null, c.alt),
        c.hold && h("small.hold", null, c.hold),
      ),
      chosen,
    );
    if (c.quiet) el.classList.add("quiet");
    if (c.main.length > 2) el.classList.add("word");
    if (status().unlocking && status().unlockKeys.includes(i)) el.classList.add("hold-me");
    for (const [name, v] of [["--x", x], ["--y", y], ["--w", w], ["--h", height]]) el.style.setProperty(name, v);
    if (l.colors[i]) el.style.setProperty("--led", l.colors[i]);
    return el;
  }

  function board() {
    const ctx = context();
    return h("div.keys", { id: "keys" }, h(`div${brush ? ".brush" : ""}`, null, ...k.GEOMETRY.map((_, i) => key(i, ctx))));
  }

  function drawBoard() {
    const old = document.getElementById("keys");
    if (!old || !profile()) return;
    const at = [...old.querySelectorAll(".key")].indexOf(document.activeElement);
    old.replaceWith(board());
    if (at >= 0) document.querySelectorAll(".key")[at]?.focus();
  }

  // --- Barres au-dessus du dessin ----------------------------------------------

  function profilesBar() {
    const current = profile().name;
    const pick = (name) => edit(() => (kb().currentProfile = name), true);
    const add = (p) =>
      edit(() => {
        kb().profiles.push(p);
        kb().currentProfile = p.name;
        layer = 0;
      }, true);
    const names = () => kb().profiles.map((p) => p.name);
    return h(
      "div.profiles",
      null,
      ...kb().profiles.map((p) => {
        const b = pressed(button(p.name, () => p.name !== current && pick(p.name)), p.name === current);
        b.ondblclick = () => show("profile");
        return b;
      }),
      h(
        "details.menu",
        null,
        h("summary", null, "Profil"),
        h(
          "div",
          null,
          button("Nouveau", () => add(k.starterProfile(m.uniqueName("Nouveau profil", names())))),
          button("Dupliquer", () => add({ ...JSON.parse(JSON.stringify(profile())), name: m.uniqueName(`${current} (copie)`, names()) })),
          button("Renommer", () => show("profile")),
          button("Ouvrir un fichier", openFile),
          button("Enregistrer dans un fichier", saveFile),
          button("Reprendre d'Oryx", () => show("oryx")),
          kb().profiles.length > 1 &&
            confirmButton("Supprimer", () =>
              edit(() => {
                kb().profiles = kb().profiles.filter((p) => p.name !== current);
                kb().currentProfile = kb().profiles[0].name;
                layer = 0;
              }, true),
            ),
        ),
      ),
    );
  }

  const activate = (name) => app.flush().then(() => invoke("keyboard_mode", { name })).catch(toast);

  function modesBar() {
    return h(
      "div.modes",
      { role: "group", "aria-label": "Mode de frappe" },
      h("span.soft", null, "Je tape en"),
      ...kb().modes.map((x) => pressed(button(x.name, () => activate(x.name)), x === mode())),
    );
  }

  function layersBar() {
    const layers = profile().layers;
    return h(
      "div.layers",
      { role: "group", "aria-label": "Couches" },
      ...layers.map((l, i) => {
        const b = pressed(
          button(l.name || `Couche ${i}`, () => {
            layer = i;
            if (open.kind === "key" || open.kind === "combo") draw();
            else show("layer");
          }),
          i === layer,
        );
        if (status().state === "ready" && status().layer === i) b.classList.add("live");
        return b;
      }),
      layers.length < k.LAYER_MAX &&
        button("Ajouter une couche", () =>
          edit(() => {
            layer = k.addLayer(profile());
            open = { kind: "layer" };
          }, true),
        ),
      button("Régler la couche", () => show("layer")),
    );
  }

  function notice() {
    const s = status();
    const say = (words, action) => h("div.notice", { role: "status" }, h("p", null, words), action);
    if (s.error) return say(`Le clavier n'a pas tout accepté : ${s.error}.`);
    if (s.unlocking) return say("Maintiens les deux touches qui clignotent jusqu'à ce que ce message disparaisse. Pour renoncer, débranche le clavier.");
    if (s.macrosWaiting) return say("Tes macros attendent une autorisation, donnée sur le clavier lui-même.", button("Autoriser", () => invoke("keyboard_unlock").catch(toast), "main"));
    switch (s.state) {
      case "stock":
      case "vial":
        return say("Ton Moonlander n'a pas encore le firmware d'Angband.", button("Voir comment l'installer", () => show("install"), "main"));
      case "revB":
        return say("Ce Moonlander est une révision B. Le firmware d'Angband ne va que sur la révision A : ne l'installe pas.");
      case "busy":
        return say("Échange avec le clavier…");
      case "absent":
        return profile() && say("Clavier débranché. Tes changements y seront écrits dès qu'il revient.");
      default:
        return null;
    }
  }

  // --- Choix d'une touche --------------------------------------------------------

  /** Champ qui se déplie en palette. `simple` : une touche seule, sans modificateur. */
  function keyField(label, id, code, onpick, simple = false) {
    const ctx = context();
    const isOpen = picking === id;
    const toggle = button(code ? k.keyName(code, ctx) : "Aucune", () => {
      picking = isOpen ? null : id;
      draw();
      document.querySelector(".picker input")?.focus();
    });
    toggle.setAttribute("aria-expanded", isOpen);
    toggle.classList.add("pick");
    if (!isOpen) return [field(label, toggle)];

    const pick = (c) => {
      picking = null;
      onpick(c);
    };
    const one = (c) => {
      const b = button(k.cap(c, ctx).main || k.keyName(c, ctx), () => pick(c));
      b.title = k.keyName(c, ctx);
      return b;
    };
    const everything = () => [
      h("h3", null, "Caractères"),
      h("div.palette", null, ...k.characterKeys(legends()).map(one)),
      ...Object.entries(k.GROUPS).flatMap(([title, keys]) => [h("h3", null, title), h("div.palette", null, ...keys.map(([, c]) => one(c)))]),
    ];
    const results = h("div.results", null, ...everything());
    const find = h("input", {
      type: "text",
      spellcheck: false,
      placeholder: "Tape un caractère ou un nom",
      "aria-label": "Chercher une touche",
      oninput: () => {
        const found = k.searchKeys(find.value, legends(), simple);
        results.replaceChildren(
          ...(find.value.trim()
            ? [found.length ? h("div.palette.wide", null, ...found.map((c) => button(k.keyName(c, ctx), () => pick(c)))) : h("p.hint", null, "Aucune touche ne donne ça dans ce mode de frappe.")]
            : everything()),
        );
      },
      onkeydown: (e) => {
        const [first] = k.searchKeys(find.value, legends(), simple);
        if (e.key === "Enter" && first !== undefined) pick(first);
        if (e.key === "Escape") {
          picking = null;
          draw();
        }
      },
    });
    return [field(label, toggle), h("div.picker", null, find, results)];
  }

  function modChecks(value, onpick, sides = true) {
    return h(
      "span.mods",
      null,
      ...k.MODS.map(([name, bit]) => check(name === "Alt" && value & k.RIGHT && sides ? "AltGr" : name, Boolean(value & bit), (on) => onpick(on ? value | bit : value & ~bit))),
      sides && check("côté droit", Boolean(value & k.RIGHT), (on) => onpick(on ? value | k.RIGHT : value & ~k.RIGHT)),
    );
  }

  const layerOptions = () => (profile()?.layers ?? []).map((l, i) => [i, l.name || `Couche ${i}`]);

  /** Tous les champs qui décrivent une touche. `roles` limite les choix. */
  function codeFields(id, code, put, roles = Object.keys(k.ROLES)) {
    const now = k.decode(code);
    const save = (code) => edit(() => put(code), true);
    const set = (change) => save(k.encode({ ...now, ...change }));
    const item = (list, kind, what, make) =>
      list.length
        ? field(what, select(now.index, list.map((x, i) => [i, x.name || `${what} ${i + 1}`]), (index) => set({ index })))
        : field(what, button("Créer", () => edit(() => {
            list.push(make());
            put(k.encode({ role: now.role, index: list.length - 1 }));
            open = { kind, at: list.length - 1 };
          }, true)));
    const edits = (kind, list) => list[now.index] && h("div.under", null, button("Ouvrir", () => show(kind, now.index)));
    const p = profile();
    const fields = {
      key: () => [...keyField("Touche", id, now.key, (c) => save(c <= 0xff ? (now.mods << 8) | c : c)), field("Avec", modChecks(now.mods, (mods) => set({ mods })))],
      holdMod: () => [...keyField("Appui court", id, now.key, (key) => set({ key }), true), field("Maintien", modChecks(now.mods, (mods) => set({ mods })))],
      holdLayer: () => [...keyField("Appui court", id, now.key, (key) => set({ key }), true), field("Maintien", select(now.layer, layerOptions(), (l) => set({ layer: l })))],
      layer: () => [
        field("Couche", select(now.layer, layerOptions(), (l) => set({ layer: l }))),
        field("Comment", select(now.move, Object.entries(k.LAYER_MOVES).map(([v, [label]]) => [v, label]), (move) => set({ move, mods: now.mods ?? 0 }))),
        now.move === "lm" && field("Avec", modChecks(now.mods, (mods) => set({ mods }))),
      ],
      oneShot: () => [field("Modificateur", modChecks(now.mods, (mods) => set({ mods })))],
      dance: () => [item(p.tapDances, "dance", "Gestes", newDance), edits("dance", p.tapDances)],
      macro: () => [item(p.macros, "macro", "Macro", newMacro), edits("macro", p.macros)],
      app: () => [item(kb().actions, "action", "Action", newAction), edits("action", kb().actions)],
      special: () => [field("Commande", select(now.code, k.SPECIALS.map(([, c, name]) => [c, name]), (c) => set({ code: c })))],
    };
    return [
      field("Rôle", select(now.role, roles.map((r) => [r, k.ROLES[r]]), (role) => save(k.withRole(code, role)))),
      ...(fields[now.role]?.() ?? []),
    ].filter(Boolean);
  }

  const INNER = ["none", "key", "holdMod", "layer", "oneShot", "macro", "app", "special"];

  // --- Volets de droite ----------------------------------------------------------

  const newDance = () => ({ name: m.uniqueName("Gestes", profile().tapDances.map((d) => d.name)), tap: 0x04, hold: 0, doubleTap: 0, tapHold: 0, term: 200 });
  const newMacro = () => ({ name: m.uniqueName("Macro", profile().macros.map((x) => x.name)), steps: [] });
  const newAction = () => ({ name: m.uniqueName("Action", kb().actions.map((a) => a.name)), action: null });

  const head = (title, ...tools) => h("div.head", null, h("h1", null, title), tools.length > 0 && h("span.inline", null, ...tools.filter(Boolean)));
  const section = (title, ...children) => h("section", null, title && h("h2", null, title), ...children.flat().filter(Boolean));
  const remove = (action) =>
    confirmButton("Supprimer", () =>
      edit(() => {
        action();
        open = { kind: "layer" };
      }, true),
    );
  const nameOf = (get) => field("Nom", text(get().name, (v) => edit(() => (get().name = v), true)));

  function keyDetail() {
    const i = open.at;
    const l = () => profile().layers[layer];
    const code = l().keys[i];
    const c = l().colors[i];
    return [
      head(k.keyName(code, context())),
      section(null, codeFields("key", code, (v) => (l().keys[i] = v))),
      section(
        "Lumière",
        checkRow("Une couleur sur cette couche", Boolean(c), (on) => edit(() => (l().colors[i] = on ? paint : null), true)),
        c && field("Couleur", color(c, (v) => edit(() => {
          l().colors[i] = v;
          paint = v;
        }))),
      ),
    ];
  }

  function layerDetail() {
    const l = () => profile().layers[layer];
    const painting = pressed(button(brush === "color" ? "Finir" : "Colorier des touches", () => {
      brush = brush === "color" ? null : "color";
      draw();
    }, brush === "color" ? "" : "main"), brush === "color");
    const fill = (c) => edit(() => (l().colors = Array(k.KEY_COUNT).fill(c)), true);
    return [
      head(l().name || `Couche ${layer}`, layer > 0 && remove(() => {
        k.removeLayer(kb(), profile(), layer);
        layer -= 1;
      })),
      section(
        null,
        nameOf(l),
        layer > 0 && h("p.hint", null, "Une touche ▽ fait la même chose que sur la couche du dessous."),
        status().state === "ready" && h("div.under", null, button("Afficher sur le clavier", () => invoke("keyboard_layer", { layer }).catch(toast))),
      ),
      section(
        "Lumière",
        field("Couleur", color(paint, (v) => (paint = v))),
        h("div.inline", null, painting, button("Toutes les touches", () => fill(paint)), button("Aucune", () => fill(null))),
        h("p.hint", null, brush === "color" ? "Clique sur les touches du dessin. Un second clic retire la couleur." : "Sans couleur, une touche montre l'animation de fond."),
      ),
    ];
  }

  function profileDetail() {
    const current = profile().name;
    return [
      head(current),
      section(null, field("Nom", text(current, (v) => v !== current && edit(() => k.renameKeyboardProfile(app.config(), current, v) || toast("Ce nom est vide ou déjà pris."), true)))),
    ];
  }

  function modeDetail() {
    const x = kb().modes.find((y) => y.name === open.at);
    const get = () => kb().modes.find((y) => y.name === x.name);
    const options = [[null, "Ne pas changer"], ...layouts.map((l) => [l.id, l.installed ? l.name : `${l.name} (à ajouter dans Windows)`])];
    return [
      head(x.name, button("Activer", () => activate(x.name), "main"), kb().modes.length > 1 && remove(() => k.removeMode(kb(), x.name))),
      section(
        null,
        field("Nom", text(x.name, (v) => v !== x.name && edit(() => {
          if (k.renameMode(app.config(), x.name, v)) open.at = v.trim();
          else toast("Ce nom est vide ou déjà pris.");
        }, true))),
        field("Disposition Windows", select(x.layout, options, (v) => edit(() => (get().layout = v), true))),
        field("Couche du clavier", select(x.layer, [[null, "Ne pas changer"], ...layerOptions()], (v) => edit(() => (get().layer = v)))),
        checkRow("Teinter le clavier", Boolean(x.color), (on) => edit(() => (get().color = on ? "#ff8000" : null), true)),
        x.color && field("Teinte", color(x.color, (v) => edit(() => (get().color = v)))),
      ),
      h("p.hint", null, "Les lettres du dessin sont celles que Windows écrira dans ce mode. Un programme lancé en administrateur garde sa disposition."),
    ];
  }

  function ruleDetail() {
    const get = () => kb().rules[open.at];
    const apps = get().apps;
    return [
      head("Mode par application", remove(() => kb().rules.splice(open.at, 1))),
      section(
        null,
        ...[...apps, ""].map((exe, i) =>
          field(i ? "Et aussi" : "Quand j'utilise", suggest(exe, app.apps(), (v) => edit(() => {
            const next = [...get().apps];
            next[i] = v;
            get().apps = next.filter(Boolean);
          }, true), { placeholder: "jeu.exe" })),
        ),
        field("Passer en", select(get().mode, kb().modes.map((x) => [x.name, x.name]), (v) => edit(() => (get().mode = v), true))),
      ),
      h("p.hint", null, "Le mode d'avant revient quand tu quittes l'application."),
    ];
  }

  function danceDetail() {
    const get = () => profile().tapDances[open.at];
    const part = (title, key) => section(title, codeFields(`dance-${key}`, get()[key], (v) => (get()[key] = v), INNER));
    return [
      head(get().name || `Gestes ${open.at + 1}`, remove(() => k.removeDance(profile(), open.at))),
      section(null, nameOf(get), field("Délai", h("span.inline", null, number(get().term, 50, 2000, (v) => edit(() => (get().term = v))), "ms"))),
      part("Un appui", "tap"),
      part("Un appui maintenu", "hold"),
      part("Deux appuis", "doubleTap"),
      part("Deux appuis, le second maintenu", "tapHold"),
    ];
  }

  function comboDetail() {
    const get = () => profile().combos[open.at];
    const used = get().keys.filter(Boolean);
    const choosing = brush === "combo";
    return [
      head("Combo", remove(() => profile().combos.splice(open.at, 1))),
      section(
        "Ensemble",
        h("p", null, used.length ? used.map((c) => k.keyName(c, context())).join(" + ") : "Aucune touche choisie"),
        pressed(button(choosing ? "Finir" : "Choisir sur le dessin", () => {
          brush = choosing ? null : "combo";
          draw();
        }, choosing || used.length > 1 ? "" : "main"), choosing),
        h("p.hint", null, choosing ? "Clique sur deux à quatre touches. Un second clic retire une touche." : "De deux à quatre touches, frappées en même temps."),
      ),
      section("Donnent", codeFields("combo", get().output, (v) => (get().output = v), INNER.concat("dance"))),
    ];
  }

  const STEPS = [["tap", "Frapper"], ["down", "Enfoncer"], ["up", "Relâcher"], ["delay", "Attendre"]];

  function macroDetail() {
    const get = () => profile().macros[open.at];
    const area = h("textarea", { rows: 3, spellcheck: false, placeholder: "Un texte à écrire d'un coup", "aria-label": "Texte à ajouter" });
    const addText = () => {
      const { steps, missing } = k.typeText(area.value, legends());
      if (missing.length) toast(`Impossible à taper dans ce mode : ${missing.join(" ")}`);
      edit(() => get().steps.push(...steps), true);
    };
    const add = (step) => edit(() => get().steps.push(step), true);
    return [
      head(get().name || `Macro ${open.at + 1}`, remove(() => k.removeMacro(profile(), open.at))),
      section(null, nameOf(get), h("p.hint", null, "N'y mets pas de mot de passe : une macro se relit depuis n'importe quel PC.")),
      section(
        "Ajouter",
        area,
        h("div.inline", null, button("Ajouter ce texte", addText), button("Une touche", () => add({ kind: "tap", key: 0x28 })), button("Une attente", () => add({ kind: "delay", ms: 100 }))),
        h("p.hint", null, `Un texte est converti pour le mode « ${shown()?.name ?? "actuel"} » et ne s'écrira bien que dans celui-ci.`),
      ),
      get().steps.length > 0 &&
        section(
          "Déroulé",
          h(
            "ol.steps",
            null,
            ...get().steps.map((s, i) => {
              const step = () => get().steps[i];
              const id = `step-${i}`;
              const typed = s.kind !== "delay" && k.typed(s.key, legends());
              const [what, palette] = s.kind === "delay" ? [h("span.inline", null, number(s.ms, 1, 10000, (v) => edit(() => (step().ms = v))), "ms")] : keyField("", id, s.key, (c) => edit(() => (step().key = c), true));
              if (typed && what.lastElementChild) what.lastElementChild.textContent = typed;
              return h(
                "li",
                null,
                select(s.kind, STEPS, (kind) => edit(() => (get().steps[i] = kind === "delay" ? { kind, ms: 100 } : { kind, key: s.key ?? 0x28 }), true)),
                s.kind === "delay" ? what : what.lastElementChild,
                button("Retirer", () => edit(() => get().steps.splice(i, 1), true)),
                palette,
              );
            }),
          ),
        ),
    ];
  }

  /** Les remplacements distinguent gauche et droite : ici, les deux côtés vont ensemble. */
  const bothSides = (value, onpick) => modChecks(value & 0x0f, (v) => onpick(v | (v << 4)), false);

  function overrideDetail() {
    const get = () => profile().overrides[open.at];
    const o = get();
    const all = o.layers === 0xffff;
    return [
      head("Remplacement", remove(() => profile().overrides.splice(open.at, 1))),
      section(
        "Quand je frappe",
        keyField("Touche", "from", o.trigger, (c) => edit(() => (get().trigger = c), true), true),
        field("Avec", bothSides(o.mods, (v) => edit(() => {
          if (get().suppressedMods === get().mods) get().suppressedMods = v;
          get().mods = v;
        }, true))),
        field("Mais pas avec", bothSides(o.negativeMods, (v) => edit(() => (get().negativeMods = v), true))),
        checkRow("Sur toutes les couches", all, (on) => edit(() => (get().layers = on ? 0xffff : 1 << layer), true)),
        !all && field("Couches", h("span.group", null, ...layerOptions().map(([i, name]) => check(name, Boolean(o.layers & (1 << i)), (on) => edit(() => (get().layers = on ? get().layers | (1 << i) : get().layers & ~(1 << i))))))),
      ),
      section(
        "Obtenir",
        keyField("Touche", "to", o.replacement, (c) => edit(() => (get().replacement = c), true)),
        checkRow("Sans les modificateurs tenus", o.suppressedMods === o.mods, (on) => edit(() => (get().suppressedMods = on ? get().mods : 0))),
      ),
      h("p.hint", null, "Exemple : Maj avec Retour arrière donne Supprimer."),
    ];
  }

  function repeatDetail() {
    const get = () => profile().altRepeats[open.at];
    const r = get();
    return [
      head("Répétition autrement", remove(() => profile().altRepeats.splice(open.at, 1))),
      section(
        null,
        keyField("Après", "after", r.key, (c) => edit(() => (get().key = c), true)),
        keyField("Donner", "give", r.alt, (c) => edit(() => (get().alt = c), true)),
        checkRow("Et l'inverse", Boolean(r.options & 2), (on) => edit(() => (get().options = on ? get().options | 2 : get().options & ~2))),
      ),
      h("p.hint", null, "Sert à la touche « Répéter autrement ». Exemple : après flèche gauche, donner flèche droite."),
    ];
  }

  function actionDetail() {
    const get = () => kb().actions[open.at];
    return [
      head(get().name || `Action ${open.at + 1}`, remove(() => k.removeAction(kb(), open.at))),
      section(null, nameOf(get)),
      app.actionEditor("Quand j'appuie", () => get().action, (a) => (get().action = a), m.BUTTON_TYPES),
      h("p.hint", null, "Donne ensuite à une touche le rôle « Action Angband ». Elle ne fonctionne que si Angband tourne."),
    ];
  }

  function lightDetail() {
    const get = () => profile().light;
    const l = get();
    if (!l) {
      return [
        head("Animation de fond"),
        h("p.hint", null, "Ce profil garde l'animation déjà réglée dans le clavier."),
        h("div.inline", null, button("Choisir une animation", () => edit(() => (profile().light = { effect: 2, speed: 128, hue: 28, sat: 255, val: 160 }), true), "main")),
      ];
    }
    return [
      head("Animation de fond"),
      section(
        null,
        field("Effet", select(l.effect, k.EFFECTS, (v) => edit(() => (get().effect = v)))),
        field("Couleur", color(k.hsvToHex({ ...l, val: 255 }), (v) => edit(() => Object.assign(get(), k.hexToHueSat(v))))),
        field("Intensité", range(l.val, 0, 255, (v) => edit(() => (get().val = v)))),
        field("Vitesse", range(l.speed, 0, 255, (v) => edit(() => (get().speed = v)))),
      ),
      h("p.hint", null, "Les couleurs données aux touches passent par-dessus."),
    ];
  }

  function settingsDetail() {
    const s = () => profile().settings;
    return [
      head("Frappe"),
      h("p.hint", null, "Un champ vide garde la valeur déjà dans le clavier."),
      ...k.SETTINGS.map(([title, list]) => {
        const box = section(
          title,
          list.map(([id, label, unit, max, bit]) => {
            if (bit !== undefined) {
              return check(label, Boolean((s()[id] ?? 0) & (1 << bit)), (on) => edit(() => (s()[id] = on ? (s()[id] ?? 0) | (1 << bit) : (s()[id] ?? 0) & ~(1 << bit))));
            }
            return field(label, h("span.inline", null, number(s()[id] ?? "", 0, max, (v) => edit(() => (s()[id] = v))), unit));
          }),
        );
        box.classList.add("long-labels");
        return box;
      }),
    ];
  }

  function installDetail() {
    const get = button("Télécharger le firmware", () => {
      get.disabled = true;
      invoke("download_firmware")
        .then((path) => toast(`Firmware enregistré : ${path}`))
        .catch(toast)
        .finally(() => (get.disabled = false));
    }, "main");
    return [
      head("Installer le firmware"),
      section(
        null,
        h("p.hint", null, "À faire une seule fois. Ensuite, tout ce que tu changes ici est écrit dans le clavier aussitôt, sans flasher."),
        h(
          "ol",
          null,
          h("li", null, "Dans Oryx, télécharge ton firmware actuel et garde-le : il permet de revenir en arrière."),
          h("li", null, h("div.inline", null, "Télécharge le firmware d'Angband.", status().state !== "revB" && get)),
          h("li", null, "Dans Keymapp, choisis ", h("code", null, "angband-moonlander.bin"), ", dans tes téléchargements, puis appuie avec un trombone sur le bouton de réinitialisation du clavier."),
          h("li", null, "Ferme Keymapp, qui peut gêner Angband, puis rebranche le clavier. La diode Moonlander, en haut à droite, passe au vert."),
        ),
        h("p.hint", null, "Seule la révision A convient. Angband la reconnaît quand le clavier est branché ; attends sa réponse avant de flasher."),
      ),
      section("État", h("p", null, { absent: "Aucun Moonlander branché.", revB: "Révision B : n'installe pas ce firmware.", stock: "Révision A avec le firmware d'origine : tu peux l'installer.", vial: "Révision A avec un autre firmware Vial : tu peux l'installer.", busy: "Échange en cours avec le clavier.", ready: "Le firmware d'Angband est installé." }[status().state])),
    ];
  }

  function openFile() {
    const pick = h("input", { type: "file", accept: ".json" });
    pick.onchange = async () => {
      try {
        const file = JSON.parse(await pick.files[0].text());
        edit(() => {
          k.importProfile(kb(), file);
          layer = 0;
        }, true);
        toast("Profil ajouté.");
      } catch (e) {
        toast(e instanceof SyntaxError ? "Ce fichier n'est pas un profil de clavier Angband." : e.message);
      }
    };
    pick.click();
  }

  function saveFile() {
    const url = URL.createObjectURL(new Blob([JSON.stringify(k.exportProfile(kb(), profile()), null, 1)], { type: "application/json" }));
    h("a", { href: url, download: `${profile().name}.json` }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }

  function oryxDetail() {
    const link = text("", () => {}, { placeholder: "https://configure.zsa.io/moonlander/layouts/…" });
    const go = button("Reprendre ce layout", () => {
      go.disabled = true;
      app
        .flush()
        .then(() => invoke("import_oryx", { link: link.value }))
        .then((w) => app.report("Layout repris dans un nouveau profil.", w))
        .catch(toast)
        .finally(() => (go.disabled = false));
    }, "main");
    return [
      head("Reprendre un layout d'Oryx"),
      section(
        null,
        h("p.hint", null, "Une copie, une fois pour toutes : Oryx ne sert plus ensuite. Le layout doit être public le temps de la reprise."),
        field("Lien du layout", link),
        h("div.under", null, go),
      ),
    ];
  }

  function home() {
    const create = () =>
      edit(() => {
        kb().profiles.push(k.starterProfile("Moonlander"));
        kb().currentProfile = "Moonlander";
      }, true);
    return [
      h("h1", null, "Ton premier profil de clavier"),
      h("p.hint", null, "Si le Moonlander a déjà le firmware d'Angband, branche-le : ce qu'il contient devient ton premier profil. Sinon, prépare-le dès maintenant, il y sera écrit au branchement."),
      h("div.inline", null, button("Partir d'un modèle", create, "main"), button("Ouvrir un fichier", openFile), button("Reprendre d'Oryx", () => show("oryx")), button("Installer le firmware", () => show("install"))),
    ];
  }

  const DETAILS = {
    key: keyDetail, layer: layerDetail, profile: profileDetail, mode: modeDetail, rule: ruleDetail, dance: danceDetail, combo: comboDetail, macro: macroDetail,
    override: overrideDetail, repeat: repeatDetail, action: actionDetail, light: lightDetail, settings: settingsDetail, install: installDetail, oryx: oryxDetail,
  };
  const FREE = ["mode", "rule", "action", "install", "oryx"];

  // --- Listes sous le dessin -------------------------------------------------------

  function lists() {
    const ctx = context();
    const p = profile();
    const name = (code) => k.keyName(code, ctx);
    const numbered = (list, label) => list.map((x, i) => [i, label(x, i)]);
    const groups = [
      ["Modes de frappe", "mode", kb().modes.map((x) => [x.name, x.name]), () => {
        const made = m.uniqueName("Mode", kb().modes.map((x) => x.name));
        kb().modes.push({ name: made, layout: null, layer: null, color: null });
        return made;
      }],
      ["Par application", "rule", numbered(kb().rules, (r) => `${r.apps.join(", ") || "Aucune"} : ${r.mode}`), () => kb().rules.push({ apps: [], mode: kb().modes[0]?.name ?? "" }) - 1],
      ["Actions Angband", "action", numbered(kb().actions, (a, i) => a.name || `Action ${i + 1}`), () => kb().actions.push(newAction()) - 1],
      p && ["Macros", "macro", numbered(p.macros, (x, i) => x.name || `Macro ${i + 1}`), () => p.macros.push(newMacro()) - 1],
      p && ["Gestes", "dance", numbered(p.tapDances, (x, i) => x.name || `Gestes ${i + 1}`), () => p.tapDances.push(newDance()) - 1],
      p && ["Combos", "combo", numbered(p.combos, (c) => `${c.keys.filter(Boolean).map(name).join(" + ") || "Vide"} : ${name(c.output)}`), () => p.combos.push({ keys: [0, 0, 0, 0], output: 0 }) - 1],
      p && ["Remplacements", "override", numbered(p.overrides, (o) => `${k.modsText(o.mods & 0x0f)} ${name(o.trigger)} : ${name(o.replacement)}`), () =>
        p.overrides.push({ trigger: 0x2a, replacement: 0x4c, layers: 0xffff, mods: 0x22, negativeMods: 0, suppressedMods: 0x22, options: 0x87 }) - 1],
      p && ["Répétitions", "repeat", numbered(p.altRepeats, (r) => `${name(r.key)} : ${name(r.alt)}`), () => p.altRepeats.push({ key: 0x50, alt: 0x4f, mods: 0, options: 0x0a }) - 1],
    ].filter(Boolean);
    const item = (kind, at, label) => pressed(h("button.item", { type: "button", onclick: () => show(kind, at) }, h("span.name", null, label)), open.kind === kind && open.at === at);
    return h(
      "div.shelves",
      null,
      ...groups.map(([title, kind, items, make]) =>
        h(
          "div.list",
          null,
          h(
            "header",
            null,
            h("h2", null, title),
            items.length < k.LIST_MAX &&
              button("Ajouter", () => edit(() => {
                open = { kind, at: make() };
                brush = null;
                picking = null;
              }, true)),
          ),
          ...items.map(([at, label]) => item(kind, at, label)),
        ),
      ),
      h("div.list", null, h("header", null, h("h2", null, "Clavier")), p && item("light", undefined, "Animation de fond"), p && item("settings", undefined, "Frappe"), item("install", undefined, "Firmware")),
    );
  }

  function valid() {
    const p = profile();
    if (!p) return FREE.includes(open.kind) && (open.kind !== "mode" || kb().modes.some((x) => x.name === open.at)) && exists();
    return exists();
  }
  function exists() {
    const p = profile();
    const lists = { rule: kb().rules, action: kb().actions, macro: p?.macros, dance: p?.tapDances, combo: p?.combos, override: p?.overrides, repeat: p?.altRepeats };
    if (open.kind === "mode") return kb().modes.some((x) => x.name === open.at);
    return open.kind in lists ? Boolean(lists[open.kind]?.[open.at]) : true;
  }

  function view() {
    loadLegends();
    const p = profile();
    if (p) layer = Math.min(layer, p.layers.length - 1);
    // La config a pu changer ailleurs : rien d'ouvert ne doit viser dans le vide.
    if (!valid()) open = { kind: "key", at: 16 };
    // Sans profil, aucune touche à choisir sur le dessin ne ramène à l'accueil : il faut un bouton.
    const back = !p && h("div.inline", null, button("Retour", () => show("key", 16)));
    const right = p ? DETAILS[open.kind]() : FREE.includes(open.kind) ? [back, ...DETAILS[open.kind]()] : home();
    return app.split("keyboard", [p && profilesBar(), notice(), modesBar(), p && layersBar(), p && board(), lists()], right);
  }

  return {
    view,
    drawBoard,
    layerOptions,
    ready: () => ["ready", "busy"].includes(status().state),
    load: () =>
      invoke("key_layouts")
        .then((l) => (layouts = l))
        .catch(toast),
  };
}
