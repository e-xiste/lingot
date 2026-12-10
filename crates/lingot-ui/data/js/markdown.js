// Lingot, `ui="textarea markdown"` : barre d'outils (APG Toolbar) ; aperçu
// rendu par le serveur (`{{markdown x}}`). Sans script, le champ.
const P = "/_lingot/ui/markdown";
// Outil, tracé (24 × 24, trait), raccourci.
const TOOLS = [
  ["bold", "M7 5h6a3.5 3.5 0 0 1 0 7H7zm0 7h7a3.5 3.5 0 0 1 0 7H7z", "b"],
  ["italic", "M10 5h8M6 19h8M14 5l-4 14", "i"],
  ["link", "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1", "k"],
  ["heading", "M6 5v14M18 5v14M6 12h12"],
  ["list", "M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01"],
  ["numbered", "M10 6h10M10 12h10M10 18h10M4 4h1v4M4 8h2M4 14.5a1 1 0 0 1 2 0c0 1-2 1.5-2 3.5h2"],
  ["quote", "M8 11H4V7h4v4l-2 6M18 11h-4V7h4v4l-2 6"],
  ["code", "M8 7l-5 5 5 5M16 7l5 5-5 5"],
  ["preview", "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z"],
];
const MARK = /^(#{2,3} |[-*+] |\d{1,9}[.)] |> ?)/;
const RE = { heading: /^#{2,3} /, list: /^[-*+] /, numbered: /^\d{1,9}[.)] /, quote: /^> ?/ };
let n = 0;

// `a..b` devient `text` (annulable), puis `s0..s1` est sélectionné.
function put(t, text, a, b, s0, s1) {
  t.focus();
  t.setSelectionRange(a, b);
  if (!document.execCommand("insertText", false, text)) {
    t.setRangeText(text, a, b, "end");
    t.dispatchEvent(new Event("input", { bubbles: true }));
  }
  t.setSelectionRange(a + s0, a + s1);
}

function wrap(t, m) {
  const { selectionStart: a, selectionEnd: b, value: v } = t;
  const s = v.slice(a, b);
  if (m === "`" && s.includes("\n")) return put(t, "```\n" + s + "\n```", a, b, 4, 4 + s.length);
  // Déjà entouré : la marque est retirée.
  if (v.slice(a - m.length, a) === m && v.slice(b, b + m.length) === m) return put(t, s, a - m.length, b + m.length, 0, s.length);
  put(t, m + s + m, a, b, m.length, m.length + s.length);
}

// Début de ligne : titre (## → ### → rien), puces, numéros, citation.
function prefix(t, k) {
  const v = t.value;
  const a = v.lastIndexOf("\n", t.selectionStart - 1) + 1;
  let b = v.indexOf("\n", Math.max(t.selectionStart, t.selectionEnd - 1));
  if (b < 0) b = v.length;
  const ls = v.slice(a, b).split("\n");
  const all = ls.every((l) => RE[k].test(l));
  const out = ls
    .map((l, i) =>
      k === "heading"
        ? /^## /.test(l)
          ? "#" + l
          : /^### /.test(l)
            ? l.slice(4)
            : "## " + l.replace(MARK, "")
        : all
          ? l.replace(RE[k], "")
          : (k === "list" ? "- " : k === "numbered" ? i + 1 + ". " : "> ") + l.replace(MARK, ""),
    )
    .join("\n");
  put(t, out, a, b, out.length, out.length);
}

function act(t, k) {
  if (k === "bold") wrap(t, "**");
  else if (k === "italic") wrap(t, "*");
  else if (k === "code") wrap(t, "`");
  else if (k === "link") {
    const { selectionStart: a, selectionEnd: b } = t;
    const s = t.value.slice(a, b);
    put(t, "[" + s + "](https://)", a, b, s ? s.length + 3 : 1, s ? s.length + 11 : 1);
  } else prefix(t, k);
}

async function show(t, on, view, btn, bar) {
  btn.setAttribute("aria-pressed", on);
  for (const b of bar.querySelectorAll("button")) if (b !== btn) b.disabled = on;
  view.hidden = !on;
  t.hidden = on;
  if (!on) return t.focus();
  view.replaceChildren();
  view.setAttribute("aria-busy", "true");
  try {
    const r = await fetch(P, {
      method: "POST",
      body: t.value,
      headers: { "X-Lingot-Markdown": "1", "Content-Type": "text/plain;charset=UTF-8" },
      credentials: "same-origin",
    });
    if (!r.ok) throw r;
    view.replaceChildren(...new DOMParser().parseFromString(await r.text(), "text/html").body.childNodes);
  } catch (r) {
    // Refus (413 au-delà de 64 Kio) ou réseau : les textes du formulaire.
    const d = t.form?.dataset || {};
    const p = document.createElement("p");
    p.setAttribute("role", "alert");
    p.textContent = (r.status === 413 ? d.formTooLarge : r.status ? "" : d.formOffline) || d.formFailed || "";
    view.append(p);
  }
  view.removeAttribute("aria-busy");
}

function init(t) {
  const labels = (t.dataset.markdownLabels || "").split("|").map((s) => s.trim());
  if (t.dataset.markdownOn || labels.length !== TOOLS.length + 1 || labels.some((l) => !l)) return;
  t.dataset.markdownOn = "1";
  t.id ||= "ui-markdown-" + ++n;
  const bar = document.createElement("div");
  bar.className = "ui-markdown-toolbar";
  bar.setAttribute("role", "toolbar");
  bar.setAttribute("aria-label", labels[0]);
  bar.setAttribute("aria-controls", t.id);
  const view = document.createElement("div");
  view.className = "ui-markdown-preview markdown";
  view.setAttribute("role", "region");
  view.setAttribute("aria-label", labels[TOOLS.length]);
  view.tabIndex = 0;
  view.hidden = true;
  TOOLS.forEach(([k, d, key], i) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "ui-markdown-tool" + (k === "preview" ? " ui-markdown-preview-tool" : "");
    b.tabIndex = i ? -1 : 0;
    b.setAttribute("aria-label", labels[i + 1]);
    b.title = labels[i + 1] + (key ? " (Ctrl+" + key.toUpperCase() + ")" : "");
    if (key) b.setAttribute("aria-keyshortcuts", "Control+" + key.toUpperCase());
    if (k === "preview") b.setAttribute("aria-pressed", "false");
    // Tracé constant de `TOOLS`, jamais une valeur de la page.
    b.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true" class="ui-icon" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
    b.addEventListener("click", () => (k === "preview" ? show(t, b.getAttribute("aria-pressed") !== "true", view, b, bar) : act(t, k)));
    bar.append(b);
  });
  // Le champ sort de son `<label>` (nommé par `for`) : barre, champ, aperçu.
  const l = t.closest("label");
  const w = document.createElement("div");
  if (l) l.htmlFor = t.id;
  (l || t).after(w);
  w.append(bar, t, view);
  // Clavier de la barre : flèches, Début, Fin (APG Toolbar).
  bar.addEventListener("keydown", (e) => {
    const bs = [...bar.querySelectorAll("button:not(:disabled)")];
    let i = bs.indexOf(document.activeElement);
    const dir = getComputedStyle(bar).direction === "rtl" ? -1 : 1;
    if (e.key === "ArrowRight") i += dir;
    else if (e.key === "ArrowLeft") i -= dir;
    else if (e.key === "Home") i = 0;
    else if (e.key === "End") i = bs.length - 1;
    else return;
    e.preventDefault();
    const to = bs[(i + bs.length) % bs.length];
    for (const b of bar.querySelectorAll("button")) b.tabIndex = b === to ? 0 : -1;
    to.focus();
  });
  t.addEventListener("keydown", (e) => {
    const tool = (e.ctrlKey || e.metaKey) && !e.altKey && TOOLS.find((x) => x[2] === e.key.toLowerCase());
    if (!tool) return;
    e.preventDefault();
    act(t, tool[0]);
  });
}

const scan = (root) => root.querySelectorAll("textarea.ui-textarea-markdown").forEach(init);
scan(document);
document.addEventListener("lingot:swap", (e) => scan(e.target));
