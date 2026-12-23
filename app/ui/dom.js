// Petits constructeurs d'éléments.

/** `h("button.main", { onclick }, "Texte")` ; les enfants `null` et `false` sont ignorés. */
export function h(spec, props, ...children) {
  const [tag, ...classes] = spec.split(".");
  const el = document.createElement(tag);
  if (classes.length) el.className = classes.join(" ");
  for (const [k, v] of Object.entries(props ?? {})) {
    if (k in el && k !== "list") el[k] = v;
    else if (v !== null && v !== false) el.setAttribute(k, v);
  }
  el.append(...children.flat().filter((c) => c !== null && c !== undefined && c !== false));
  return el;
}

export function svg(tag, props, ...children) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(props ?? {})) {
    if (k.startsWith("on")) el[k] = v;
    else el.setAttribute(k, v);
  }
  el.append(...children.filter(Boolean));
  return el;
}

export const field = (label, ...control) => h("label.field", null, h("span", null, label), ...control);

export const button = (text, onclick, cls = "") => {
  const b = h("button", { type: "button", onclick }, text);
  if (cls) b.className = cls;
  return b;
};

/** Demande une seconde pression avant d'agir. */
export function confirmButton(text, action) {
  let armed = null;
  const b = button(text, () => {
    if (armed) {
      clearTimeout(armed);
      action();
      return;
    }
    b.textContent = "Confirmer ?";
    b.classList.add("danger");
    armed = setTimeout(() => {
      armed = null;
      b.textContent = text;
      b.classList.remove("danger");
    }, 3000);
  });
  return b;
}

/** `options` : `[valeur, libellé]`. Une valeur absente de la liste reste affichée. */
export function select(value, options, onpick) {
  const all = options.some(([v]) => v === value) ? options : [[value, value ? `${value} (introuvable)` : "Choisir…"], ...options];
  const el = h(
    "select",
    { onchange: () => onpick(all[el.selectedIndex][0]) },
    ...all.map(([, label]) => h("option", null, label)),
  );
  el.selectedIndex = all.findIndex(([v]) => v === value);
  return el;
}

export function text(value, onpick, props = {}) {
  const el = h("input", { type: "text", spellcheck: false, ...props, onchange: () => onpick(el.value.trim(), el) });
  el.value = value ?? "";
  return el;
}

export function number(value, min, max, onpick) {
  const el = h("input", {
    type: "number",
    min,
    max,
    onchange: () => {
      const n = Math.min(max, Math.max(min, Math.round(Number(el.value) || 0)));
      el.value = n;
      onpick(n);
    },
  });
  el.value = value;
  return el;
}

export function range(value, min, max, onpick) {
  const out = h("output", null, String(value));
  const el = h("input", {
    type: "range",
    min,
    max,
    oninput: () => {
      out.textContent = el.value;
      onpick(Number(el.value));
    },
  });
  el.value = value;
  return h("span.range", null, el, out);
}

export function color(value, onpick) {
  const el = h("input", { type: "color", oninput: () => onpick(el.value) });
  el.value = value;
  return el;
}

export function check(label, value, onpick) {
  const el = h("input", { type: "checkbox", onchange: () => onpick(el.checked) });
  el.checked = value;
  return h("label.check", null, el, h("span", null, label));
}
