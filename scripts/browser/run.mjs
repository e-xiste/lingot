// Tests navigateur des composants d'interface (rapport n° 47) : la liste
// filtrée (module `combobox`), l'infobulle, les onglets. Reproductibles :
// Chrome sans tête piloté par le protocole DevTools (cdp.mjs), aucune
// dépendance npm.
//
//   cargo build --release -p lingot-cli
//   node scripts/browser/run.mjs [binaire] [--port 8104] [--only motif] [--shots dossier]
//
// Le script copie `scripts/browser/app` dans un dossier temporaire, y écrit
// la page de 5 000 options et l'option longue, lance `lingot serve` sur le
// port choisi, joue les tests, arrête le serveur par son PID et efface la
// copie. Code de sortie : 0 si tout passe.
import { spawn, spawnSync } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { launch } from "./cdp.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);
const opt = (n, d) => {
  const i = args.indexOf(n);
  return i >= 0 ? args.splice(i, 2)[1] : d;
};
const port = Number(opt("--port", "8104"));
const only = opt("--only", "");
// Captures des tests S (sélecteurs), si un dossier est donné.
const shots = opt("--shots", "");
const bin = resolve(args[0] || join(here, "../../target/release/lingot"));
const base = `http://127.0.0.1:${port}`;

// Rapport n° 54, m12 : le script sert sur `port` et la vitrine sur
// `port + 1`. Un port déjà pris ferait lire une autre application aux
// tests : refusé avant tout.
const taken = (p) =>
  new Promise((ok) => {
    const s = connect(p, "127.0.0.1");
    s.once("connect", () => (s.destroy(), ok(true)));
    s.once("error", () => ok(false));
  });
for (const p of [port, port + 1]) {
  if (await taken(p)) {
    console.error(`port ${p} is in use: this script serves on ${port} and ${port + 1}; stop what listens there or pass --port`);
    process.exit(2);
  }
}

// ---- L'application, copiée et complétée ----
const dir = mkdtempSync(join(tmpdir(), "lingot-browser-"));
cpSync(join(here, "app"), dir, { recursive: true });
const toml = join(dir, "lingot.toml");
// Port choisi, et la base dans le dossier temporaire (le chemin de `[data]`
// se lit depuis le dossier courant) : chaque passe repart de seed/.
writeFileSync(
  toml,
  readFileSync(toml, "utf8")
    .replace(/port = \d+/, `port = ${port}`)
    .replace(/path = "[^"]*"/, `path = ${JSON.stringify(join(dir, "browser.redb"))}`),
);
const forHtml = join(dir, "templates/for.html");
writeFileSync(forHtml, readFileSync(forHtml, "utf8").replace("LONG_OPTION", "W".repeat(5000)));
let big = '<h1>Big</h1>\n<form method="get" action="/big">\n<label ui="label">Value\n<select ui="select filter" name="v">\n<option value="">Pick one</option>\n';
for (let g = 0; g < 50; g++) {
  big += `<optgroup label="Group ${g}">`;
  for (let i = 0; i < 100; i++) big += `<option>Item ${g}-${i} alpha</option>`;
  big += "</optgroup>\n";
}
big += "</select>\n</label>\n<button ui=\"button\">Send</button>\n</form>\n";
writeFileSync(join(dir, "templates/big.html"), big);

// Les lignes du tableau de données (tranche 3).
const imported = spawnSync(bin, ["import", dir, "--dir", join(here, "seed")], { encoding: "utf8" });
if (imported.status !== 0) {
  console.error("import failed:\n" + imported.stdout + imported.stderr);
  process.exit(2);
}

const server = spawn(bin, ["serve", dir], { stdio: ["ignore", "pipe", "pipe"] });
// Un test qui plante le script n'y laisse aucun serveur (rapport n° 54).
const children = [server];
process.on("exit", () => children.forEach((c) => c.exitCode === null && c.kill()));
let serverLog = "";
server.stdout.on("data", (d) => (serverLog += d));
server.stderr.on("data", (d) => (serverLog += d));
for (let i = 0; ; i++) {
  try {
    await fetch(base + "/plain");
    break;
  } catch {
    if (i > 100 || server.exitCode !== null) {
      console.error("server did not start:\n" + serverLog);
      process.exit(2);
    }
    await new Promise((r) => setTimeout(r, 100));
  }
}

const chrome = await launch();
const page = await chrome.page();
await page.send("DOM.enable");
await page.send("Accessibility.enable");
await page.send("Emulation.setDeviceMetricsOverride", { width: 1024, height: 900, deviceScaleFactor: 1, mobile: false });

const results = [];
async function test(name, fn) {
  if (only && !name.includes(only)) return;
  try {
    await fn();
    results.push([name, true]);
    console.log("ok   " + name);
  } catch (e) {
    results.push([name, false]);
    console.log("FAIL " + name + "\n     " + (e && e.message ? e.message : e));
  }
}
function eq(got, want, what) {
  if (JSON.stringify(got) !== JSON.stringify(want)) {
    throw new Error(`${what}: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`);
  }
}
function ok(cond, what) {
  if (!cond) throw new Error(what);
}
const state = (sel = ".ui-combobox-input") =>
  page.eval(`(() => {
    const i = document.querySelector(${JSON.stringify(sel)});
    const box = i.closest(".ui-combobox");
    const s = box.nextElementSibling;
    return { input: i.value, select: s.value, expanded: i.getAttribute("aria-expanded"), valid: i.checkValidity(), url: location.pathname + location.search };
  })()`);
async function home() {
  await page.goto(base + "/");
  await page.focus(".ui-combobox-input");
}

// ---- H1 : Tab et la perte du focus valident ce qui nomme une option ----
await test("H1 an exact name then Tab chooses it", async () => {
  await home();
  await page.type("France");
  await page.key("Tab");
  const s = await state();
  eq([s.input, s.select], ["France", "France"], "input and select");
});
await test("H1 the highlighted option is chosen by Tab", async () => {
  await home();
  await page.type("Fra");
  await page.key("Tab");
  const s = await state();
  eq([s.input, s.select], ["France", "France"], "input and select");
});
await test("H1 a click elsewhere accepts an exact name, any case and accent", async () => {
  await home();
  await page.type("germany");
  await page.key("Escape"); // ferme la liste : plus d'option surlignée
  await page.clickOn("h1");
  const s = await state();
  eq([s.input, s.select], ["Germany", "Germany"], "input and select");
});
await test("H1 a text that names nothing goes back to the chosen value", async () => {
  await home();
  await page.type("Spain");
  await page.key("Tab");
  await page.focus(".ui-combobox-input");
  await page.eval("document.querySelector('.ui-combobox-input').select()");
  await page.type("zzz");
  await page.key("Tab");
  const s = await state();
  eq([s.input, s.select], ["Spain", "Spain"], "input and select");
});

// ---- H2 : `required` ne se contourne pas ----
await test("H2 Enter on a text that names nothing does not send the form", async () => {
  await home();
  await page.type("zzz");
  await page.key("Escape");
  await page.key("Enter");
  await new Promise((r) => setTimeout(r, 300));
  const s = await state();
  eq(s.url, "/", "no navigation");
  eq(s.valid, false, "the field is invalid");
});
await test("H2 Enter on an empty required field does not send the form", async () => {
  await home();
  await page.key("Enter");
  await new Promise((r) => setTimeout(r, 300));
  eq((await state()).url, "/", "no navigation");
});
await test("H2 Enter on an exact name sends that value", async () => {
  await home();
  await page.type("peru");
  await page.key("Escape");
  const nav = page.once("Page.loadEventFired");
  await page.key("Enter");
  await nav;
  eq(await page.eval("document.getElementById('got').textContent"), "Peru|Free", "sent values");
});

// ---- H3 : retour arrière sans bfcache, et `reset` ----
await test("H3 back without bfcache shows the restored value", async () => {
  const { identifier } = await page.send("Page.addScriptToEvaluateOnNewDocument", {
    source: "addEventListener('unload', () => {})",
  });
  try {
    await home();
    await page.type("Germ");
    await page.key("Enter");
    eq((await state()).select, "Germany", "chosen");
    await page.goto(base + "/plain");
    const back = page.once("Page.loadEventFired");
    await page.eval("history.back()");
    await back;
    await page.settle();
    const s = await state();
    eq([s.input, s.select], [s.select, s.select], "input follows the select");
    ok(s.valid, "the field is valid");
  } finally {
    await page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier });
  }
});
await test("H3 reset puts the field back", async () => {
  await home();
  await page.type("Canada");
  await page.key("Tab");
  await page.clickOn("#reset");
  await page.settle();
  const s = await state();
  eq([s.input, s.select], ["", ""], "after reset");
});

// ---- M1, M2 : liste dans un `<label>` ----
await test("M1 the name of the field does not change while typing", async () => {
  await home();
  await page.type("a");
  await page.settle();
  const n = await page.name(".ui-combobox-input");
  eq([n.role, n.name], ["combobox", "Country"], "role and name");
  const l = await page.name(".ui-combobox-list");
  eq([l.role, l.name], ["listbox", "Country"], "listbox name");
});
await test("M2 a click on an option chooses it and closes the list", async () => {
  await home();
  await page.type("Ger");
  await page.settle();
  await page.clickOn(".ui-combobox-list [role=option]");
  await page.settle();
  const s = await state();
  eq([s.input, s.select, s.expanded], ["Germany", "Germany", "false"], "chosen and closed");
});
await test("M2 a click on the label text does not open the list", async () => {
  await home();
  await page.eval("document.activeElement.blur()");
  const [x, y] = await page.eval("(() => { const r = document.querySelector('label.ui-label').getBoundingClientRect(); return [r.x + 10, r.y + 8]; })()");
  await page.click(x, y);
  await page.settle();
  eq((await state()).expanded, "false", "closed");
});

// ---- M3 : option longue ----
await test("M3 a long option wraps inside a bounded list", async () => {
  await page.goto(base + "/for");
  await page.focus("label .ui-combobox-input");
  await page.key("ArrowDown");
  await page.settle();
  const m = await page.eval(`(() => {
    const l = document.querySelectorAll('.ui-combobox-list')[1].getBoundingClientRect();
    return { w: l.width, vw: innerWidth, sx: scrollX, doc: document.documentElement.scrollWidth };
  })()`);
  ok(m.w <= m.vw, `list ${m.w}px wider than the window ${m.vw}px`);
  eq(m.sx, 0, "page scrolled sideways");
  ok(m.doc <= m.vw, `page ${m.doc}px wider than the window`);
});
await test("B12 an option keeps its direction", async () => {
  await page.goto(base + "/for");
  const b = await page.eval("getComputedStyle(document.querySelector('.ui-combobox-input')).unicodeBidi");
  eq(b, "plaintext", "unicode-bidi of the field");
});

// ---- B2, B3, B4, B5 ----
await test("B2 the arrows skip a disabled option", async () => {
  await home();
  await page.type("land");
  await page.settle();
  const s = await page.eval(`(() => {
    const i = document.querySelector('.ui-combobox-input');
    const a = i.getAttribute('aria-activedescendant');
    return a ? document.getElementById(a).textContent : null;
  })()`);
  eq(s, "Finland", "active option");
  await page.key("ArrowDown");
  const t = await page.eval(`(() => {
    const a = document.querySelector('.ui-combobox-input').getAttribute('aria-activedescendant');
    return a ? document.getElementById(a).getAttribute('aria-disabled') : 'none';
  })()`);
  ok(t !== "true", "a disabled option became active");
});
await test("B2 the exact name of a disabled option is not chosen", async () => {
  await home();
  await page.type("Disabled land");
  await page.key("Escape");
  await page.key("Tab");
  const s = await state();
  eq([s.input, s.select], ["", ""], "nothing chosen");
});
await test("B2 the same name in two groups keeps the chosen one", async () => {
  await page.goto(base + "/for");
  await page.focus("#c-filter, .ui-combobox-input");
  await page.eval("document.querySelector('.ui-combobox-input').focus()");
  await page.type("paris");
  await page.key("ArrowDown");
  await page.key("Enter");
  eq((await state()).select, "s-paris", "second Paris chosen");
  await page.key("Tab");
  eq((await state()).select, "s-paris", "still the second Paris");
});
await test("B3 the module does not take an id of the page", async () => {
  await page.goto(base + "/for");
  const ids = await page.eval(`(() => {
    const all = [...document.querySelectorAll('[id]')].map((e) => e.id);
    return { dup: all.filter((x, i) => all.indexOf(x) !== i), author: document.getElementById('c-filter').tagName };
  })()`);
  eq(ids.dup, [], "duplicate ids");
  eq(ids.author, "P", "the author's element keeps its id");
});
await test("B4 groups are groups, the listbox has a name", async () => {
  await home();
  await page.key("ArrowDown");
  await page.settle();
  const g = await page.eval(`(() => {
    const l = document.querySelector('.ui-combobox-list');
    const groups = [...l.querySelectorAll('[role=group]')];
    const loose = [...l.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim());
    return { groups: groups.length, named: groups.every((x) => x.getAttribute('aria-label')), loose: loose.length };
  })()`);
  eq(g, { groups: 2, named: true, loose: 0 }, "groups");
  const opt = await page.name(".ui-combobox-list [role=group]");
  eq([opt.role, opt.name], ["group", "Europe"], "group name");
});
await test("B5 Enter during an IME composition does not choose", async () => {
  await home();
  await page.type("Fra");
  await page.eval(`document.querySelector('.ui-combobox-input').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true, cancelable: true }))`);
  const s = await state();
  eq([s.select, s.expanded], ["", "true"], "nothing chosen, list open");
});

// ---- M5 : 5 000 options, processeur bridé ×4 ----
await test("M5 a keystroke costs less than 50 ms with 5,000 options, CPU x4", async () => {
  await page.goto(base + "/big");
  await page.send("Emulation.setCPUThrottlingRate", { rate: 4 });
  try {
    await page.focus(".ui-combobox-input");
    const times = [];
    for (const q of ["a", "al", "alp", "i", "it", "ite", "item", "item 1", "1-1"]) {
      const t = await page.eval(`(async () => {
        const i = document.querySelector('.ui-combobox-input');
        const t0 = performance.now();
        i.value = ${JSON.stringify(q)};
        i.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
        return performance.now() - t0;
      })()`);
      times.push(Math.round(t));
    }
    const open = await page.eval(`(async () => {
      const i = document.querySelector('.ui-combobox-input');
      i.value = ''; i.dispatchEvent(new Event('input', { bubbles: true }));
      i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      const t0 = performance.now();
      i.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }));
      await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
      return Math.round(performance.now() - t0);
    })()`);
    console.log(`     per keystroke (ms): ${times.join(", ")}; opening: ${open} ms`);
    ok(Math.max(...times) < 50, `slowest keystroke ${Math.max(...times)} ms`);
    ok(open < 50, `opening ${open} ms`);
  } finally {
    await page.send("Emulation.setCPUThrottlingRate", { rate: 1 });
  }
});

// ---- M6 : infobulle survolable ----
await test("M6 the tooltip stays while the pointer moves onto it", async () => {
  await home();
  const [bx, by] = await page.center("#tipped");
  await page.move(bx, by);
  await page.settle();
  await new Promise((r) => setTimeout(r, 250));
  const [tx, ty] = await page.center("#tipped .ui-tooltip");
  // Le pointeur passe du bouton à l'infobulle par l'écart entre eux.
  for (let k = 1; k <= 5; k++) await page.move(bx, by + ((ty - by) * k) / 5);
  await page.move(tx, ty);
  await page.settle();
  await new Promise((r) => setTimeout(r, 250));
  const v = await page.eval(`(() => {
    const t = document.querySelector('#tipped .ui-tooltip');
    const r = t.getBoundingClientRect();
    const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
    return { opacity: getComputedStyle(t).opacity, hit: t.contains(hit), w: r.width };
  })()`);
  eq(v, { opacity: "1", hit: true, w: v.w }, "tooltip under the pointer");
  ok(v.w > 20, "tooltip shown");
});

// ---- M7 : onglets ----
await test("M7 a click on the open tab keeps a panel open", async () => {
  await home();
  await page.clickOn(".ui-tabs summary");
  await page.settle();
  const v = await page.eval(`(() => [...document.querySelectorAll('.ui-tabs p')].map((p) => p.checkVisibility()))()`);
  eq(v.filter(Boolean).length, 1, "panels shown");
});
await test("M7 the tab bar scrolls instead of wrapping on a phone", async () => {
  await page.send("Emulation.setDeviceMetricsOverride", { width: 220, height: 700, deviceScaleFactor: 1, mobile: true });
  try {
    await home();
    const tops = await page.eval(`[...document.querySelectorAll('.ui-tabs summary')].map((s) => Math.round(s.getBoundingClientRect().top))`);
    eq(new Set(tops).size, 1, "tabs on one line");
    const w = await page.eval(`(() => { const p = document.getElementById('p1').getBoundingClientRect(); return [Math.round(p.width), document.documentElement.scrollWidth, innerWidth]; })()`);
    ok(w[1] <= w[2], `page ${w[1]}px wider than the window ${w[2]}px`);
  } finally {
    await page.send("Emulation.setDeviceMetricsOverride", { width: 1024, height: 900, deviceScaleFactor: 1, mobile: false });
  }
});
await test("M7 the desktop tab bar has no scrollbar", async () => {
  await home();
  const w = await page.eval(`(() => { const t = document.querySelector('.ui-tabs'); return [t.scrollWidth, t.clientWidth]; })()`);
  ok(w[0] <= w[1], `tabs ${w[0]}px wide in a box of ${w[1]}px`);
});

// ---- Banc n° 3 : onglets enfants d'une rangée `flex` ----
await test("B3 tabs inside a flex row keep a width", async () => {
  await page.goto(base + "/row");
  await page.settle();
  const v = await page.eval(`(() => {
    const box = (id) => document.getElementById(id).getBoundingClientRect();
    const links = [...document.querySelectorAll('#nav-tabs a')].map((a) => a.getBoundingClientRect());
    return {
      nav: Math.round(box('nav-tabs').width),
      links: Math.round(links.reduce((n, r) => n + r.width, 0)),
      seen: links.every((r) => r.width > 20 && r.height > 10),
      div: Math.round(box('div-tabs').width),
      panel: Math.round(box('rp1').width),
      row: Math.round(box('row-div').width),
      page: [document.documentElement.scrollWidth, innerWidth],
    };
  })()`);
  ok(v.seen, "each link of the nav is visible");
  ok(v.nav >= v.links && v.nav > 100, `nav ${v.nav}px wide for ${v.links}px of links`);
  ok(v.div > 200 && v.div < v.row, `tabs of details ${v.div}px wide in a row of ${v.row}px`);
  ok(v.panel > 100, `panel ${v.panel}px wide`);
  ok(v.page[0] <= v.page[1], `page ${v.page[0]}px wider than the window ${v.page[1]}px`);
});

// ---- B10 : focus des onglets ----
await test("B10 a focused tab has a 2 px ring, like the fields", async () => {
  await home();
  // Maj+Tab depuis le bouton qui suit les onglets : le focus vient du
  // clavier (`:focus-visible`) et tombe sur le dernier onglet.
  await page.focus("#tipped");
  await page.key("Tab", { modifiers: 8 });
  const r = await page.eval(`(() => { const s = document.activeElement; return [s.tagName, getComputedStyle(s).outlineWidth, getComputedStyle(s).outlineStyle]; })()`);
  eq(r[0], "SUMMARY", "focused element");
  eq(r[1], "2px", "outline width");
  eq(r[2], "solid", "outline style");
});

// ---- B13 : repli sans commandes ----
await test("B13 a dialog opened as a popover does not dim the page", async () => {
  await home();
  const r = await page.eval(`(() => {
    const d = document.getElementById('dlg');
    d.showPopover();
    const popover = getComputedStyle(d, '::backdrop').backgroundColor;
    d.hidePopover();
    d.showModal();
    const modal = getComputedStyle(d, '::backdrop').backgroundColor;
    d.close();
    return [popover, modal];
  })()`);
  eq(r[0], "rgba(0, 0, 0, 0)", "backdrop of the popover");
  ok(r[1] !== "rgba(0, 0, 0, 0)", "the modal dialog keeps its backdrop");
});

// ---- D : sélecteur de date (module `datepicker`) ----
// `#a` vaut 2026-03-15 (un dimanche) ; en anglais, bornes 2026-01-10 et
// 2027-02-20 ; en français, 2026-03-03 et 2026-04-20.
const dp = (sel = "#a") =>
  page.eval(`(() => {
    const i = document.querySelector(${JSON.stringify(sel)});
    const w = i.closest(".ui-datepicker-wrap");
    const p = w.querySelector("[role=dialog]");
    const a = document.activeElement;
    return {
      value: i.value,
      open: !p.hidden,
      expanded: w.querySelector(".ui-datepicker-button").getAttribute("aria-expanded"),
      on: a.tagName === "TD" ? p.querySelector("h2").textContent + "|" + a.textContent : a.className || a.tagName,
      button: a === w.querySelector(".ui-datepicker-button"),
      changes: window.dpChanges || [],
    };
  })()`);
async function dates(lang = "en", sel = "#a") {
  await page.goto(base + "/dates-" + lang);
  await page.eval(`(() => { window.dpChanges = []; for (const i of document.querySelectorAll("input[type=date]")) { i.addEventListener("input", (e) => dpChanges.push("input:" + e.target.value)); i.addEventListener("change", (e) => dpChanges.push("change:" + e.target.value)); } })()`);
  await page.clickOn(`.ui-datepicker-wrap:has(${sel}) .ui-datepicker-button`);
}
const space = async () => {
  for (const type of ["keyDown", "keyUp"]) await page.send("Input.dispatchKeyEvent", { type, key: " ", code: "Space", windowsVirtualKeyCode: 32, text: type === "keyDown" ? " " : undefined });
};

await test("D1 the button opens the calendar on the chosen day", async () => {
  await dates();
  const s = await dp();
  eq([s.open, s.expanded, s.on], [true, "true", "March 2026|15"], "open on the chosen day");
});
await test("D1 dialog, grid and headers carry their roles", async () => {
  await dates();
  const r = await page.eval(`(() => {
    const p = document.querySelector("[role=dialog]");
    const h = p.querySelector("h2");
    const g = p.querySelector("table");
    const ths = [...g.querySelectorAll("th")];
    const tabbable = [...g.querySelectorAll("td")].filter((td) => td.tabIndex === 0 && td.hasAttribute("tabindex"));
    return {
      modal: p.getAttribute("aria-modal"),
      named: p.getAttribute("aria-labelledby") === h.id,
      live: h.getAttribute("aria-live"),
      grid: g.getAttribute("role"),
      gridNamed: g.getAttribute("aria-labelledby") === h.id,
      cols: ths.length,
      scope: ths.every((t) => t.scope === "col"),
      abbr: ths[0].abbr,
      selected: [...g.querySelectorAll("[aria-selected=true]")].map((td) => td.textContent),
      tabbable: tabbable.length,
      haspopup: document.querySelector(".ui-datepicker-button").getAttribute("aria-haspopup"),
    };
  })()`);
  eq(r, { modal: "true", named: true, live: "polite", grid: "grid", gridNamed: true, cols: 7, scope: true, abbr: "Sunday", selected: ["15"], tabbable: 1, haspopup: "dialog" }, "ARIA");
  const a = await page.name("[role=dialog]");
  eq([a.role, a.name], ["dialog", "March 2026"], "dialog name");
});
await test("D2 arrows, Home and End move by day and week", async () => {
  await dates();
  const seen = [];
  for (const k of ["ArrowRight", "ArrowDown", "ArrowLeft", "ArrowUp", "End", "Home"]) {
    await page.key(k);
    seen.push((await dp()).on);
  }
  eq(seen, ["March 2026|16", "March 2026|23", "March 2026|22", "March 2026|15", "March 2026|21", "March 2026|15"], "focus");
});
await test("D2 Page Up and Down change the month, with Shift the year", async () => {
  await dates();
  await page.key("ArrowRight"); // le 16
  const seen = [];
  for (const [k, m] of [["PageDown", 0], ["PageUp", 0], ["PageUp", 8], ["PageDown", 8], ["PageDown", 8]]) {
    await page.key(k, m ? { modifiers: m } : {});
    seen.push((await dp()).on);
  }
  // L'année suivante passe `max` (2027-02-20) : le focus s'y arrête.
  eq(seen, ["April 2026|16", "March 2026|16", "January 2026|10", "January 2027|10", "February 2027|20"], "focus");
});
await test("D3 Enter chooses, writes YYYY-MM-DD and fires input then change", async () => {
  await dates();
  await page.key("ArrowRight");
  await page.key("Enter");
  const s = await dp();
  eq([s.value, s.open, s.button, s.changes], ["2026-03-16", false, true, ["input:2026-03-16", "change:2026-03-16"]], "chosen");
  const b = await page.name(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  // Tranche 4 (9 décembre 2026), changement délibéré : le bouton est nommé
  // par `data-calendar-label`, plus par le libellé du champ.
  eq(b.name, "Choose the check-in date, Monday, March 16, 2026", "button name");
  await page.clickOn("#send");
  await page.once("Page.loadEventFired");
  eq(await page.eval("document.getElementById('got').textContent"), "2026-03-16|", "sent value");
});
await test("D3 Space chooses too; a click on a day chooses it", async () => {
  await dates();
  await page.key("ArrowLeft");
  await space();
  eq((await dp()).value, "2026-03-14", "Space");
  await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  const td = await page.eval(`(() => { const td = [...document.querySelectorAll("td")].find((t) => t.textContent === "20"); td.id = "d20"; return 1; })()`);
  ok(td, "day 20");
  await page.clickOn("#d20");
  const s = await dp();
  eq([s.value, s.open], ["2026-03-20", false], "click");
});
await test("D4 Escape closes without change and gives the focus back", async () => {
  await dates();
  await page.key("ArrowRight");
  await page.key("Escape");
  const s = await dp();
  eq([s.value, s.open, s.expanded, s.button, s.changes], ["2026-03-15", false, "false", true, []], "closed");
});
await test("D4 a click outside closes the calendar", async () => {
  await dates();
  await page.clickOn("h1");
  const s = await dp();
  eq([s.open, s.value], [false, "2026-03-15"], "closed");
});
await test("D5 Tab stays in the dialog; one day only is tabbable", async () => {
  await dates();
  const seen = [];
  for (let k = 0; k < 6; k++) {
    await page.key("Tab");
    seen.push((await dp()).on);
  }
  await page.key("Tab", { modifiers: 8 });
  seen.push((await dp()).on);
  eq(seen, ["ui-datepicker-today", "ui-datepicker-nav ui-datepicker-prev ui-datepicker-year", "ui-datepicker-nav ui-datepicker-prev", "ui-datepicker-nav ui-datepicker-next", "ui-datepicker-nav ui-datepicker-next ui-datepicker-year", "March 2026|15", "ui-datepicker-nav ui-datepicker-next ui-datepicker-year"], "tab order");
});
await test("D5 an empty field opens on today, marked aria-current", async () => {
  await dates("en", "#b");
  const r = await page.eval(`(() => {
    const p = document.querySelector(".ui-datepicker-wrap:has(#b) [role=dialog]");
    const cur = p.querySelector("[aria-current=date]");
    return [cur === document.activeElement, cur.textContent, p.querySelector("h2").textContent, p.querySelectorAll("[aria-selected]").length];
  })()`);
  const now = new Date();
  eq(r, [true, String(now.getDate()), now.toLocaleString("en-US", { month: "long", year: "numeric" }), 0], "today");
});
await test("D6 days out of min and max cannot be chosen, nor reached", async () => {
  await dates("fr");
  const r = await page.eval(`(() => {
    const tds = [...document.querySelectorAll("td")];
    const d = (n) => tds.find((t) => t.textContent === String(n));
    d(1).id = "d1";
    return [d(1).getAttribute("aria-disabled"), d(1).hasAttribute("tabindex"), d(3).getAttribute("aria-disabled"), [...document.querySelectorAll(".ui-datepicker-prev")].map((b) => b.disabled)];
  })()`);
  eq(r, ["true", false, null, [true, true]], "March: 1 disabled, 3 allowed, no previous month");
  await page.key("Home"); // lundi 9
  await page.key("ArrowUp"); // le 2 est hors bornes : le 3
  eq((await dp()).on, "mars 2026|3", "clamped to min");
  await page.clickOn("#d1");
  let s = await dp();
  eq([s.value, s.open], ["2026-03-15", true], "a disabled day is not chosen");
  await page.key("PageDown");
  await page.key("PageDown");
  s = await dp();
  eq(s.on, "avril 2026|20", "clamped to max");
  const next = await page.eval(`[...document.querySelectorAll(".ui-datepicker-next")].map((b) => b.disabled)`);
  eq(next, [true, true], "no next month or year");
});
await test("D6 a click on next month keeps the focus on a day, a click on a gap too", async () => {
  await dates();
  await page.clickOn(".ui-datepicker-next:not(.ui-datepicker-year)");
  eq((await dp()).on, "April 2026|15", "next month");
  await page.clickOn("h2");
  const s = await dp();
  eq([s.on, s.open], ["April 2026|15", true], "title clicked");
});
await test("D7 French names and Monday first; Sunday first in en-US", async () => {
  await dates("fr");
  const fr = await page.eval(`(() => {
    const ths = [...document.querySelectorAll("th")];
    return [ths[0].abbr, ths[6].abbr, document.querySelector("h2").textContent, document.querySelector(".ui-datepicker-prev:not(.ui-datepicker-year)").getAttribute("aria-label"), document.querySelector(".ui-datepicker-next.ui-datepicker-year").getAttribute("aria-label"), document.querySelector(".ui-datepicker-today").textContent];
  })()`);
  // Rapport n° 48 (9 décembre 2026), changement délibéré : les flèches sont
  // nommées par le mois où elles mènent (« le mois dernier » se lisait par
  // rapport à aujourd'hui), bornés par `min` et `max` (2026-03-03 et
  // 2026-04-20) : le mois d'avant reste mars (flèche désactivée), l'année
  // suivante mène à avril.
  eq(fr, ["lundi", "dimanche", "mars 2026", "mars 2026", "avril 2026", "aujourd’hui"], "French");
  const b = await page.name(".ui-datepicker-button");
  // Tranche 4 (9 décembre 2026), changement délibéré : le bouton est nommé
  // par `data-calendar-label`, plus par le libellé du champ.
  eq(b.name, "Choisir la date d’arrivée, dimanche 15 mars 2026", "button name");
  await dates("en");
  const en = await page.eval(`[...document.querySelector("table").querySelectorAll("th")].map((t) => t.textContent)`);
  eq(en, ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"], "en-US headers");
  // Le 1er mars 2026 est un dimanche : première case en anglais.
  eq(await page.eval(`document.querySelector("td").textContent`), "1", "first cell");
});
await test("D8 a value typed in the field is the one the calendar shows", async () => {
  await page.goto(base + "/dates-en");
  await page.focus("#a");
  // L'ordre des segments du champ natif suit la langue du navigateur.
  const order = await page.eval(`new Intl.DateTimeFormat(navigator.language).formatToParts(0).filter((p) => p.type !== "literal").map((p) => p.type)`);
  await page.type(order.map((t) => ({ day: "02", month: "05", year: "2026" })[t]).join(""));
  eq(await page.eval("document.getElementById('a').value"), "2026-05-02", "typed");
  await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  eq((await dp()).on, "May 2026|2", "calendar");
});
await test("D8 reset brings the value and the button name back", async () => {
  await dates();
  await page.key("ArrowRight");
  await page.key("Enter");
  await page.clickOn("#reset");
  await new Promise((r) => setTimeout(r, 50));
  eq((await dp()).value, "2026-03-15", "value");
  const b = await page.name(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  // Tranche 4 (9 décembre 2026), changement délibéré : le bouton est nommé
  // par `data-calendar-label`, plus par le libellé du champ.
  eq(b.name, "Choose the check-in date, Sunday, March 15, 2026", "button name");
  await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  eq((await dp()).on, "March 2026|15", "calendar");
});
await test("D9 the field keeps its name; the native icon is hidden", async () => {
  await page.goto(base + "/dates-en");
  const i = await page.name("#a");
  eq(i.name, "Check-in", "field name");
  // `getComputedStyle` ne lit pas ce pseudo-élément : la règle est cherchée
  // dans la feuille, puis appliquée au seul champ amélioré.
  const r = await page.eval(`(() => {
    const all = (rules) => [...rules].flatMap((r) => (r.selectorText ? [r] : r.cssRules ? all(r.cssRules) : []));
    const rule = all([...document.styleSheets].flatMap((s) => [...s.cssRules])).find((r) => r.selectorText && r.selectorText.includes("::-webkit-calendar-picker-indicator") && r.style.display === "none");
    const sel = rule.selectorText.replace("::-webkit-calendar-picker-indicator", "");
    return [document.getElementById("a").matches(sel), document.createElement("input").matches(sel)];
  })()`);
  eq(r, [true, false], "native icon hidden on the enhanced field only");
});
await test("D9 a day focused by the keyboard has a 2 px ring; the chosen day is primary", async () => {
  await dates();
  await page.key("ArrowRight");
  const r = await page.eval(`(() => {
    const s = document.activeElement.firstChild;
    const sel = document.querySelector("[aria-selected=true] > span");
    return [getComputedStyle(s).outlineWidth, getComputedStyle(s).outlineStyle, getComputedStyle(sel).backgroundColor !== "rgba(0, 0, 0, 0)", getComputedStyle(sel).borderRadius];
  })()`);
  eq(r, ["2px", "solid", true, "50%"], "styles");
});
// Le panneau du champ `sel` est-il entier dans la fenêtre ? "in", ou ses
// bords et ceux de la fenêtre.
const inWindow = (sel) =>
  page.eval(`(() => {
    const p = document.querySelector(".ui-datepicker-wrap:has(${sel}) [role=dialog]");
    const r = p.getBoundingClientRect();
    const de = document.documentElement;
    return !p.hidden && r.left >= 0 && r.top >= 0 && r.right <= de.clientWidth + 0.5 && r.bottom <= de.clientHeight + 0.5
      ? "in"
      : JSON.stringify([p.hidden, r.left, r.top, r.right, r.bottom, de.clientWidth, de.clientHeight]);
  })()`);
const panelOf = (sel) =>
  page.eval(`(() => {
    const p = document.querySelector(".ui-datepicker-wrap:has(${sel}) [role=dialog]");
    const w = p.parentElement.getBoundingClientRect();
    const r = p.getBoundingClientRect();
    return { up: p.classList.contains("ui-datepicker-up"), end: p.classList.contains("ui-datepicker-end"), fixed: p.classList.contains("ui-datepicker-fixed"),
      below: r.top >= w.bottom, above: r.bottom <= w.top, startRight: Math.abs(r.right - w.right) < 1, startLeft: Math.abs(r.left - w.left) < 1,
      scrolls: p.scrollHeight > p.clientHeight };
  })()`);
const viewport = (width, height) => page.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
async function edge(width, height, fn) {
  await viewport(width, height);
  try {
    await fn();
  } finally {
    await viewport(1024, 900);
  }
}
await test("D12 RTL: the calendar opens from the start of the field, inside the window", async () => {
  await edge(1280, 800, async () => {
    await page.goto(base + "/dates-ar");
    await page.clickOn(".ui-datepicker-button");
    eq(await inWindow("#a"), "in", "in the window");
    const p = await panelOf("#a");
    eq([p.end, p.fixed, p.below, p.startRight], [false, false, true, true], "below, aligned on the right (start) edge");
    eq(await page.eval("document.documentElement.scrollWidth"), 1280, "no horizontal overflow");
  });
});
await test("D12 RTL near the left edge: the calendar ends at the end of the field", async () => {
  await edge(330, 800, async () => {
    await page.goto(base + "/dates-ar");
    await page.clickOn(".ui-datepicker-button");
    eq(await inWindow("#a"), "in", "in the window");
  });
});
await test("D13 small screen: a field in the middle opens a calendar wholly in the window, months reachable", async () => {
  await edge(360, 740, async () => {
    await page.goto(base + "/dates-edge");
    // Le champ à y = 374, comme « Departure » de la vitrine (rapport n° 48).
    await page.eval(`(() => { const w = document.querySelector("#b").parentElement; scrollBy(0, w.getBoundingClientRect().top - 374); })()`);
    await page.clickOn(".ui-datepicker-wrap:has(#b) .ui-datepicker-button");
    eq(await inWindow("#b"), "in", "in the window");
    const hit = await page.eval(`(() => {
      const b = document.querySelector(".ui-datepicker-wrap:has(#b) .ui-datepicker-prev:not(.ui-datepicker-year)");
      const r = b.getBoundingClientRect();
      return document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2) === b;
    })()`);
    eq(hit, true, "previous month button can be clicked");
    await page.clickOn(".ui-datepicker-wrap:has(#b) .ui-datepicker-prev:not(.ui-datepicker-year)");
    eq((await dp("#b")).on, "February 2026|15", "the month changed by the mouse");
  });
});
await test("D14 near the top edge the calendar opens below", async () => {
  await edge(1024, 700, async () => {
    await page.goto(base + "/dates-edge");
    await page.eval("scrollTo(0, 0)");
    await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
    eq(await inWindow("#a"), "in", "in the window");
    const p = await panelOf("#a");
    eq([p.up, p.fixed, p.below, p.startLeft], [false, false, true, true], "below, from the start");
  });
});
await test("D15 near the bottom edge the calendar opens above, when it fits there", async () => {
  await edge(1024, 600, async () => {
    await page.goto(base + "/dates-edge");
    // Le champ à 8 px du bas de la fenêtre.
    await page.eval(`(() => { const w = document.querySelector("#b").parentElement.getBoundingClientRect(); scrollBy(0, w.bottom - innerHeight + 8); })()`);
    await page.clickOn(".ui-datepicker-wrap:has(#b) .ui-datepicker-button");
    eq(await inWindow("#b"), "in", "in the window");
    const p = await panelOf("#b");
    eq([p.up, p.fixed, p.above], [true, false, true], "above");
  });
});
await test("D16 a window lower than the calendar: fixed in it, and it scrolls", async () => {
  await edge(360, 260, async () => {
    await page.goto(base + "/dates-edge");
    await page.eval("scrollTo(0, 0)");
    await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
    eq(await inWindow("#a"), "in", "in the window");
    const p = await panelOf("#a");
    eq([p.fixed, p.scrolls], [true, true], "fixed and scrollable");
    eq((await dp("#a")).on, "March 2026|15", "the focus is on the chosen day");
  });
});
await test("D17 years before 100 are read as written; arrows are named by their month", async () => {
  await page.goto(base + "/dates-edge");
  await page.eval(`document.querySelector("#c").scrollIntoView({ block: "center" })`);
  await page.clickOn(".ui-datepicker-wrap:has(#c) .ui-datepicker-button");
  const r = await page.eval(`(() => {
    const w = document.querySelector(".ui-datepicker-wrap:has(#c)");
    return [w.querySelector("h2").textContent, document.activeElement.textContent, w.querySelector(".ui-datepicker-prev:not(.ui-datepicker-year)").getAttribute("aria-label")];
  })()`);
  ok(/^March 0*50$/.test(r[0]) && r[1] === "15" && /^February 0*50$/.test(r[2]), "year 50: " + JSON.stringify(r));
});
await test("D18 the focus back in the field closes the calendar", async () => {
  await dates();
  await page.eval(`document.querySelector("#a").focus()`);
  eq((await dp()).open, false, "closed");
});
await test("D10 the calendar stays in the window near its bottom edge", async () => {
  await page.goto(base + "/dates-en");
  await page.send("Emulation.setDeviceMetricsOverride", { width: 1024, height: 330, deviceScaleFactor: 1, mobile: false });
  try {
    await page.eval("scrollTo(0, 0)");
    await page.clickOn(".ui-datepicker-wrap:has(#b) .ui-datepicker-button");
    // Rapport n° 48 (9 décembre 2026), changement délibéré : à 330 px de
    // haut, le panneau (388 px) ne tient ni dessous ni dessus ; « vers le
    // haut » le faisait sortir par le haut de la fenêtre. Il est maintenant
    // fixé dans la fenêtre : on vérifie qu'il y reste entier.
    eq(await inWindow("#b"), "in", "stays in the window");
  } finally {
    await page.send("Emulation.setDeviceMetricsOverride", { width: 1024, height: 900, deviceScaleFactor: 1, mobile: false });
  }
});
await test("D11 nothing is added for a coarse pointer", async () => {
  // `Emulation.setEmulatedMedia` ne change pas `pointer` (Chrome sans tête
  // répond `none`) : l'émulation tactile, elle, rend `pointer: coarse`.
  await page.send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 1 });
  try {
    await page.goto(base + "/dates-en");
    const r = await page.eval(`[matchMedia("(pointer: coarse)").matches, document.querySelectorAll(".ui-datepicker-wrap, [role=dialog]").length, !!document.querySelector('script[src*="datepicker"]')]`);
    eq(r, [true, 0, true], "native field only, module served");
  } finally {
    await page.send("Emulation.setTouchEmulationEnabled", { enabled: false });
  }
});

// ---- Rapport n° 49 : calendrier dans un dialogue, un tiroir, des onglets ----
// Le panneau est-il entier dans la fenêtre, et chacune de ses commandes
// est-elle celle que trouve un clic en son centre ? Un panneau rogné par
// un conteneur (`overflow`) ou décalé par un `transform` échoue ici.
const reachable = (sel) =>
  page.eval(`(() => {
    const p = document.querySelector(".ui-datepicker-wrap:has(${sel}) [role=dialog]");
    const hit = (e) => { const r = e.getBoundingClientRect(); const x = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2); return !!x && (x === e || e.contains(x)); };
    const days = [...p.querySelectorAll("td[tabindex]")];
    return {
      navs: [...p.querySelectorAll(".ui-datepicker-nav")].map(hit),
      title: hit(p.querySelector("h2")),
      today: hit(p.querySelector(".ui-datepicker-today")),
      days: days.filter(hit).length === days.length,
    };
  })()`);
const allReachable = { navs: [true, true, true, true], title: true, today: true, days: true };
async function boxed(sel, opener, { rtl = false } = {}) {
  await page.goto(base + "/dates-box");
  if (rtl) await page.eval(`document.documentElement.dir = "rtl"`);
  if (opener) {
    await page.clickOn(opener);
    // Le tiroir glisse depuis le bord : on attend la fin de son animation.
    await page.eval("Promise.allSettled(document.getAnimations().map((a) => a.finished)).then(() => 1)");
    await page.settle();
  }
  await page.clickOn(`.ui-datepicker-wrap:has(${sel}) .ui-datepicker-button`);
  await page.settle();
  eq(await inWindow(sel), "in", "in the window");
  eq(await reachable(sel), allReachable, "every control can be clicked");
  // Un clic sur « mois précédent » change le mois et laisse le calendrier
  // ouvert (avant : le clic touchait le dialogue et fermait le panneau).
  await page.clickOn(`.ui-datepicker-wrap:has(${sel}) .ui-datepicker-prev:not(.ui-datepicker-year)`);
  const s = await dp(sel);
  eq([s.open, s.on], [true, "February 2027|28"], "the previous month, by the mouse");
  eq(await inWindow(sel), "in", "still in the window");
}
for (const [w, h] of [
  [1280, 800],
  [360, 740],
  [320, 568],
]) {
  await test(`D19 a calendar in a modal dialog is whole and usable at ${w} px`, () =>
    edge(w, h, async () => {
      await boxed("#a", "#open-dialog");
      // Échap ferme le calendrier, pas le dialogue ; le focus revient au
      // bouton du calendrier.
      await page.key("Escape");
      const r = await page.eval(`[document.getElementById("dlg").open, document.activeElement === document.querySelector(".ui-datepicker-wrap:has(#a) .ui-datepicker-button")]`);
      eq(r, [true, true], "the dialog stays open, the focus is back on the button");
    }),
  );
  await test(`D20 a calendar in a drawer is whole and usable at ${w} px`, () => edge(w, h, () => boxed("#b", "#open-drawer")));
  await test(`D21 a calendar in a tab is whole and usable at ${w} px`, () => edge(w, h, () => boxed("#c", null)));
}
await test("D22 right to left, at 320 px: a calendar in a dialog, a drawer, a tab", async () => {
  await edge(320, 568, async () => {
    await boxed("#a", "#open-dialog", { rtl: true });
    await boxed("#b", "#open-drawer", { rtl: true });
    await boxed("#c", null, { rtl: true });
  });
});
await test("D23 keyboard only: a calendar in a modal dialog chooses a day; the dialog stays open", async () => {
  await edge(360, 740, async () => {
    await page.goto(base + "/dates-box");
    await page.eval(`document.querySelector("h1").tabIndex = -1, document.querySelector("h1").focus()`);
    // Après les onglets, le bouton du dialogue.
    for (let k = 0; k < 8 && (await page.eval("document.activeElement.id")) !== "open-dialog"; k++) await page.key("Tab");
    eq(await page.eval("document.activeElement.id"), "open-dialog", "the opener");
    await page.key("Enter");
    await page.settle();
    eq(await page.eval(`document.getElementById("dlg").matches(":modal")`), true, "modal");
    // Le champ prend le focus à l'ouverture du dialogue ; Tab mène au
    // bouton du calendrier.
    for (let k = 0; k < 4 && !(await page.eval(`document.activeElement.classList.contains("ui-datepicker-button")`)); k++) await page.key("Tab");
    await page.key("Enter");
    eq((await dp("#a")).on, "March 2027|28", "open on the chosen day");
    await page.key("PageUp");
    await page.key("ArrowLeft");
    eq((await dp("#a")).on, "February 2027|27", "moved");
    eq(await inWindow("#a"), "in", "in the window");
    await page.key("Enter");
    const s = await dp("#a");
    eq([s.value, s.open, s.button], ["2027-02-27", false, true], "chosen, focus on the button");
    eq(await page.eval(`document.getElementById("dlg").open`), true, "the dialog stays open");
    eq(await page.eval(`document.querySelectorAll("[inert]").length`), 0, "nothing left inert");
  });
});
await test("D24 a click on the calendar in a dialog leaves the page behind inert, then gives it back", async () => {
  await page.goto(base + "/dates-box");
  await page.clickOn("#open-dialog");
  await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  const r = await page.eval(`[document.querySelector("#close-dialog").closest("[inert]") !== null, document.querySelector("#a").closest("[inert]") !== null, document.activeElement.tagName]`);
  eq(r, [true, false, "TD"], "the dialog's other controls are inert, the field is not, a day has the focus");
  await page.clickOn("#dlg-t");
  const s = await dp("#a");
  eq([s.open, await page.eval(`document.getElementById("dlg").open`), await page.eval(`document.querySelectorAll("[inert]").length`)], [false, true, 0], "closed by a click in the dialog, which stays open");
});
await test("D26 after a resize to a low window, the focused day is still in view", async () => {
  await edge(1280, 800, async () => {
    await dates();
    await page.key("ArrowDown");
    await page.key("ArrowDown"); // le 29, dernière ligne
    await viewport(320, 300);
    await page.settle();
    const r = await page.eval(`(() => {
      const p = document.querySelector(".ui-datepicker-wrap:has(#a) [role=dialog]");
      const a = document.activeElement.getBoundingClientRect();
      const b = p.getBoundingClientRect();
      return [p.classList.contains("ui-datepicker-fixed"), a.top >= b.top - 0.5 && a.bottom <= b.bottom + 0.5, document.activeElement.textContent];
    })()`);
    eq(r, [true, true, "29"], "fixed, and the 29th visible in it");
  });
});
await test("D25 Persian and Hijri pages: title, arrows and button follow the Gregorian grid", async () => {
  await page.goto(base + "/dates-fa");
  await page.clickOn(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  const fa = await page.eval(`(() => {
    const w = document.querySelector(".ui-datepicker-wrap:has(#a)");
    return [w.querySelector("h2").textContent, w.querySelector(".ui-datepicker-prev:not(.ui-datepicker-year)").getAttribute("aria-label"), document.activeElement.textContent];
  })()`);
  const want = (o, t) => new Intl.DateTimeFormat("fa", { timeZone: "UTC", calendar: "gregory", ...o }).format(t);
  eq(fa, [want({ month: "long", year: "numeric" }, Date.UTC(2027, 2, 1)), want({ month: "long", year: "numeric" }, Date.UTC(2027, 1, 1)), new Intl.NumberFormat("fa").format(28)], "Persian: Gregorian month, Persian digits");
  ok(fa[0] !== new Intl.DateTimeFormat("fa", { month: "long", year: "numeric", timeZone: "UTC" }).format(Date.UTC(2027, 2, 1)), "not the Persian calendar month");
  await page.key("Escape");
  const name = await page.name(".ui-datepicker-wrap:has(#a) .ui-datepicker-button");
  ok(name.name.includes(want({ dateStyle: "full" }, Date.UTC(2027, 2, 28))), "button: " + name.name);
  await page.clickOn(".ui-datepicker-wrap:has(#b) .ui-datepicker-button");
  eq(await page.eval(`document.querySelector(".ui-datepicker-wrap:has(#b) h2").textContent`), "March 2027", "en-u-ca-islamic: March 2027");
});

// ---- T : tableau de données, tri et pagination par l'adresse (tranche 3) ----
const tableState = () =>
  page.eval(`(() => ({
    url: location.pathname + location.search,
    names: [...document.querySelectorAll("tbody tr td:first-child")].map((t) => t.textContent),
    sort: [...document.querySelectorAll("th[aria-sort]")].map((t) => t.textContent.trim() + ":" + t.getAttribute("aria-sort")),
  }))()`);
await test("T1 the table sorts by its written order; headers are links with aria-sort", async () => {
  await page.goto(base + "/table");
  const s = await tableState();
  eq(s.names, ["alpha", "bravo", "charlie", "delta", "echo"], "first page by name");
  eq(s.sort, ["Name:ascending"], "aria-sort");
  const r = await page.eval(`(() => {
    const ths = [...document.querySelectorAll("thead th")];
    return ths.map((t) => [t.getAttribute("scope"), !!t.querySelector("a.ui-datatable-sort"), t.querySelector("svg")?.getAttribute("aria-hidden") ?? null]);
  })()`);
  eq(r, [["col", true, "true"], ["col", true, "true"], [null, false, null]], "scope, link and hidden icon");
  eq((await page.name("th:nth-child(2) a")).name, "Size", "a sort link is named by its header");
});
await test("T2 the keyboard sorts: Tab to a header, Enter, then Enter again reverses", async () => {
  await page.goto(base + "/table");
  await page.focus("th:nth-child(2) a");
  let loaded = page.once("Page.loadEventFired");
  await page.key("Enter");
  await loaded;
  let s = await tableState();
  eq([s.url, s.sort, s.names[0]], ["/table?sort=size", ["Size:ascending"], "kilo"], "ascending by size");
  await page.focus("th:nth-child(2) a");
  loaded = page.once("Page.loadEventFired");
  await page.key("Enter");
  await loaded;
  s = await tableState();
  eq([s.url, s.sort, s.names[0]], ["/table?sort=-size", ["Size:descending"], "hotel"], "descending by size");
});
await test("T3 the paginator goes forward from a cursor and back to the first page, sort kept", async () => {
  await page.goto(base + "/table?sort=-size&limit=4");
  const first = await page.eval(`(() => { const a = document.querySelector("a[rel=first]"); a.focus(); return [a.hasAttribute("href"), a.getAttribute("aria-disabled"), document.activeElement === a]; })()`);
  eq(first, [false, "true", false], "first page: disabled, not focusable");
  let loaded = page.once("Page.loadEventFired");
  await page.clickOn("a[rel=next]");
  await loaded;
  let s = await tableState();
  ok(/^\/table\?sort=-size&limit=4&cursor=/.test(s.url), "next keeps sort and size: " + s.url);
  eq(s.names, ["golf", "delta", "lima", "alpha"], "second page by size, descending");
  loaded = page.once("Page.loadEventFired");
  await page.clickOn("a[rel=first]");
  await loaded;
  s = await tableState();
  eq([s.url, s.names[0]], ["/table?sort=-size&limit=4", "hotel"], "back to the first page");
  eq((await page.name("nav.ui-paginator")).name, "Pages of rows", "the paginator is a named navigation");
});
await test("T4 a hostile sort key is refused, never run", async () => {
  const r = await fetch(base + "/table?sort=" + encodeURIComponent("name; drop table rows"));
  eq(r.status, 400, "status");
  const r2 = await fetch(base + "/table?sort=id");
  eq(r2.status, 400, "undeclared column");
});
await test("T5 on a phone the table scrolls inside its box, not the page", async () => {
  await page.send("Emulation.setDeviceMetricsOverride", { width: 375, height: 700, deviceScaleFactor: 1, mobile: true });
  try {
    await page.goto(base + "/table");
    const r = await page.eval(`(() => { const w = document.querySelector(".ui-datatable-wrap"); return [document.documentElement.scrollWidth <= innerWidth, w.scrollWidth > w.clientWidth, getComputedStyle(w).overflowX]; })()`);
    eq(r, [true, true, "auto"], "page width, table scroll");
  } finally {
    await page.send("Emulation.setDeviceMetricsOverride", { width: 1024, height: 900, deviceScaleFactor: 1, mobile: false });
  }
});
await test("T6 sticky header, striped rows, a 2 px focus ring on a sort link", async () => {
  await page.goto(base + "/table");
  await page.focus("th:first-child a");
  const r = await page.eval(`(() => {
    const th = document.querySelector("thead th");
    const rows = document.querySelectorAll("tbody tr");
    const a = document.activeElement;
    return [getComputedStyle(th).position, getComputedStyle(rows[0]).backgroundColor !== getComputedStyle(rows[1]).backgroundColor, a.matches(":focus-visible") ? getComputedStyle(a).outlineWidth : "no focus-visible"];
  })()`);
  ok(r[0] === "sticky" && r[1], "sticky and striped: " + JSON.stringify(r));
  ok(r[2] === "1px" || r[2] === "2px", "focus ring: " + r[2]);
});

// ---- U : rapport n° 48, bouton de compte et état vide sur téléphone ----
await test("U1 a button with an avatar and a chevron keeps its width and clips nothing", async () => {
  await edge(360, 740, async () => {
    await page.goto(base + "/account");
    const r = await page.eval(`(() => {
      const b = document.querySelector("#me");
      const br = b.getBoundingClientRect();
      const a = b.querySelector(".ui-avatar").getBoundingClientRect();
      const all = [...document.querySelectorAll(".ui-button")].filter((x) => x.offsetParent).every((x) => x.scrollWidth <= x.clientWidth);
      return [b.classList.contains("ui-button-icon-only"), a.left >= br.left && a.right <= br.right, all];
    })()`);
    eq(r, [false, true, true], "not square, avatar inside, no button clips its content");
  });
});
await test("U2 on a phone the empty state of a wide table stays on screen", async () => {
  await edge(360, 740, async () => {
    await page.goto(base + "/account");
    const r = await page.eval(`(() => {
      const w = document.querySelector(".ui-datatable-wrap").getBoundingClientRect();
      const out = (sel) => { const e = document.querySelector("td.ui-empty " + sel).getBoundingClientRect(); return e.left >= w.left - 0.5 && e.right <= w.right + 0.5; };
      return [document.querySelector(".ui-datatable-wrap").scrollWidth > w.width, out("p"), out("a")];
    })()`);
    eq(r, [true, true, true], "the table scrolls, its message and action are visible");
    await page.eval(`document.querySelector(".ui-datatable-wrap").scrollLeft = 200`);
    const after = await page.eval(`(() => { const w = document.querySelector(".ui-datatable-wrap").getBoundingClientRect(); const e = document.querySelector("td.ui-empty a").getBoundingClientRect(); return e.left >= w.left - 0.5 && e.right <= w.right + 0.5; })()`);
    eq(after, true, "still visible when the table scrolls");
  });
});

// ---- V : tranche 4 (9 décembre 2026) ----
await test("V1 Escape hides the tooltip shown by focus; it comes back on the next focus", async () => {
  await page.goto(base + "/notice");
  await page.focus("#tip");
  const shown = () =>
    page.eval(`(() => { const t = document.querySelector("#tip .ui-tooltip"); return getComputedStyle(t).visibility !== "hidden" && getComputedStyle(t).opacity !== "0" && t.getBoundingClientRect().width > 20; })()`);
  // `page.focus` ne montre pas `:focus-visible` : la touche Tab, si.
  await page.eval(`document.activeElement.blur()`);
  await page.eval(`document.querySelector("h1").tabIndex = -1, document.querySelector("h1").focus()`);
  await page.key("Tab");
  eq(await page.eval(`document.activeElement.id`), "tip", "focused by Tab");
  await new Promise((r) => setTimeout(r, 250));
  eq(await shown(), true, "shown on focus");
  await page.key("Escape");
  await new Promise((r) => setTimeout(r, 250));
  eq([await shown(), await page.eval(`document.activeElement.id`)], [false, "tip"], "hidden, focus kept");
  eq((await page.name("#tip")).name, "Delete this item", "the button keeps its name");
  await page.key("Tab", { modifiers: 8 });
  await page.key("Tab");
  await new Promise((r) => setTimeout(r, 250));
  eq(await shown(), true, "back on the next focus");
});
await test("V2 a toast present at load is announced in a live region", async () => {
  await page.goto(base + "/notice");
  const before = await page.eval(`[...document.querySelectorAll(".ui-toast-announce")].map((r) => [r.getAttribute("role"), r.textContent])`);
  eq(before, [["status", ""]], "an empty status region first");
  await new Promise((r) => setTimeout(r, 450));
  const after = await page.eval(`(() => { const r = document.querySelector(".ui-toast-announce"); const b = r.getBoundingClientRect(); return [r.textContent, b.width <= 1 && b.height <= 1]; })()`);
  eq(after[1], true, "visually hidden");
  ok(/^Saved\.\s*Your settings are kept\.$/.test(after[0]), "announced text: " + after[0]);
});
await test("V3 the calendar button is named by data-calendar-label; the page is inert while it is open", async () => {
  await dates();
  const inert = () =>
    page.eval(`[document.querySelector("header").inert, document.querySelector("#send").closest("[inert]") !== null, document.querySelector("#a").closest("[inert]") !== null, document.querySelector(".ui-datepicker-wrap:has(#a) .ui-datepicker-button").closest("[inert]") !== null]`);
  eq(await inert(), [true, true, false, false], "open: the page is inert, the field and its button are not");
  await page.key("Escape");
  eq(await inert(), [false, false, false, false], "closed: nothing is inert");
  eq(await page.eval(`document.querySelectorAll("[inert]").length`), 0, "no inert left");
  eq((await page.name(".ui-datepicker-wrap:has(#b) .ui-datepicker-button")).name, "Choose a free day", "an empty field: the label alone");
});
await test("V4 the previous page link walks back without a gap or a duplicate", async () => {
  await page.goto(base + "/table?sort=-size&limit=4");
  const prev0 = await page.eval(`(() => { const a = document.querySelector("a[rel=prev]"); return [a.hasAttribute("href"), a.getAttribute("aria-disabled")]; })()`);
  eq(prev0, [false, "true"], "first page: no previous");
  const pages = [(await tableState()).names];
  for (;;) {
    const has = await page.eval(`document.querySelector("a[rel=next]").hasAttribute("href")`);
    if (!has) break;
    const loaded = page.once("Page.loadEventFired");
    await page.clickOn("a[rel=next]");
    await loaded;
    pages.push((await tableState()).names);
  }
  ok(pages.length >= 3, "at least three pages: " + pages.length);
  const all = pages.flat();
  eq(new Set(all).size, all.length, "no duplicate going forward");
  for (let i = pages.length - 2; i >= 0; i--) {
    const loaded = page.once("Page.loadEventFired");
    await page.clickOn("a[rel=prev]");
    await loaded;
    const s = await tableState();
    eq(s.names, pages[i], "page " + i + " going back");
    eq(s.sort, ["Size:descending"], "sort kept");
  }
  eq(await page.eval(`document.querySelector("a[rel=prev]").hasAttribute("href")`), false, "back at the start");
});
await test("V5 the theme is chosen on the server by a link, without script", async () => {
  await page.goto(base + "/notice");
  const sheet = () => page.eval(`[document.querySelector("link[rel=stylesheet]").getAttribute("href"), document.getElementById("theme").textContent, document.querySelectorAll("script:not([src])").length]`);
  const [aura, t0] = await sheet();
  eq(t0, "aura", "default theme");
  let loaded = page.once("Page.loadEventFired");
  await page.clickOn("#to-lara");
  await loaded;
  const [lara, t1] = await sheet();
  eq([t1, await page.eval("location.pathname")], ["lara", "/notice"], "lara, same page");
  ok(lara !== aura, "another stylesheet");
  const ok2 = await page.eval(`fetch(document.querySelector("link[rel=stylesheet]").href).then((r) => r.status)`);
  eq(ok2, 200, "lara stylesheet served");
  loaded = page.once("Page.loadEventFired");
  await page.clickOn("#to-aura");
  await loaded;
  eq((await sheet()).slice(0, 2), [aura, "aura"], "back to aura");
});

// ---- W : rapport n° 49, la vitrine `examples/ui` à 320 px ----
// Servie sur le port suivant, depuis une copie, avec ses pays.
const showcase = { dir: mkdtempSync(join(tmpdir(), "lingot-showcase-")), port: port + 1 };
let shown = null;
if (!only || "W1 W2 K1 K2 F E R S L X MAP MOD G".split(" ").some((n) => n.includes(only) || only.includes(n))) {
  cpSync(join(here, "../../examples/ui/app"), showcase.dir, { recursive: true });
  const stoml = join(showcase.dir, "lingot.toml");
  writeFileSync(
    stoml,
    readFileSync(stoml, "utf8")
      .replace(/port = \d+/, `port = ${showcase.port}`)
      .replace(/path = "[^"]*"/, `path = ${JSON.stringify(join(showcase.dir, "ui.redb"))}`),
  );
  const imp = spawnSync(bin, ["import", showcase.dir, "--dir", join(here, "../../examples/ui/seed")], { encoding: "utf8" });
  if (imp.status === 0) {
    shown = spawn(bin, ["serve", showcase.dir], { stdio: ["ignore", "ignore", "ignore"] });
    children.push(shown);
    for (let i = 0; i < 100; i++) {
      try {
        await fetch(`http://127.0.0.1:${showcase.port}/settings`);
        break;
      } catch {
        await new Promise((r) => setTimeout(r, 100));
      }
    }
  }
}
// Rapport n° 65, N4 : une application d'événements à l'heure de Paris, pour
// l'aller-retour d'un champ `datetime-local` (X20). Port suivant.
const events = { dir: mkdtempSync(join(tmpdir(), "lingot-events-")), port: port + 2, proc: null };
if (!only || "X20".includes(only) || only.includes("X")) {
  mkdirSync(join(events.dir, "templates"), { recursive: true });
  writeFileSync(join(events.dir, "lingot.toml"), `name = "events"\n[server]\nport = ${events.port}\ntimezone = "Europe/Paris"\n[auth]\nlogin_page = "/events"\n[data]\npath = ${JSON.stringify(join(events.dir, "events.redb"))}\n[ui]\ntheme = "aura"\n`);
  writeFileSync(
    join(events.dir, "app.lingot"),
    `table events (id id primary key, title text not null, at timestamp not null);
view events() as select e.id, e.title, e.at from events e order by e.id limit 100 scan (events);
policy events: public;
view event(id id) returns one as select e.id, e.title, e.at from events e where e.id = :id;
policy event: public;
view after(t timestamp) as select e.id, e.at from events e where e.at >= :t order by e.id limit 100 scan (events);
policy after: public;
action add_event(title text, at timestamp) as
begin
  insert into events (title, at) values (:title, :at);
end;
policy add_event: public;
action move_event(id id, at timestamp) as
begin
  update events set at = :at where id = :id;
end;
policy move_event: public unscoped (events);
expose view events as get "/api/events";
expose view after as get "/api/after";
expose action add_event as post "/api/events";
page "/events" () load events = events() render "events.html" layout "base.html";
page "/events/{id}" (id id) load event = event(id => :id) render "event.html" layout "base.html";
`,
  );
  writeFileSync(join(events.dir, "templates/base.html"), `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Events</title></head><body><main>{{> content}}</main></body></html>`);
  writeFileSync(
    join(events.dir, "templates/events.html"),
    `<h1>Events</h1>
<form id="new" lingot-action="add_event"><input type="hidden" name="title" value="e"><label ui="label">At <input ui="input" type="datetime-local" name="at"></label><button ui="button">Add</button></form>
<ul>{{#each events.rows as e}}<li><a href="/events/{{e.id}}">{{e.title}} {{e.at}}</a></li>{{/each}}</ul>`,
  );
  writeFileSync(
    join(events.dir, "templates/event.html"),
    `<h1>Event {{event.id}}</h1>
<form id="edit" lingot-action="move_event"><input type="hidden" name="id" value="{{event.id}}"><label ui="label">At <input ui="input" type="datetime-local" name="at" value="{{event.at}}"></label><button ui="button">Save</button></form>
<p><label ui="label">Day <input ui="input" id="day" type="date" value="{{event.at}}" readonly></label> <label ui="label">Hour <input ui="input" id="hour" type="time" value="{{event.at}}" readonly></label></p>`,
  );
  const checked = spawnSync(bin, ["check", events.dir], { encoding: "utf8" });
  if (checked.status === 0) {
    events.proc = spawn(bin, ["serve", events.dir], { stdio: ["ignore", "ignore", "ignore"] });
    children.push(events.proc);
    for (let i = 0; i < 100; i++) {
      try {
        await fetch(`http://127.0.0.1:${events.port}/events`);
        break;
      } catch {
        await new Promise((r) => setTimeout(r, 100));
      }
    }
  } else {
    console.error("events application refused:\n" + checked.stdout + checked.stderr);
  }
}
// 14 décembre 2026 : la page des graphiques en fait partie.
const pagesOfShowcase = ["/", "/countries", "/countries/1", "/navigation", "/layout", "/booking", "/settings", "/charts"];
await test("W1 at 320 px no page of the showcase scrolls sideways", async () => {
  ok(shown, "showcase served");
  await edge(320, 640, async () => {
    const wide = [];
    for (const p of pagesOfShowcase) {
      await page.goto(`http://127.0.0.1:${showcase.port}${p}`);
      const r = await page.eval(`[document.documentElement.scrollWidth, document.documentElement.clientWidth]`);
      if (r[0] > r[1]) wide.push(p + " " + r.join(">"));
    }
    eq(wide, [], "pages wider than the window");
  });
});
await test("W2 at 320 px the header buttons are at least 24 px and clip nothing", async () => {
  ok(shown, "showcase served");
  await edge(320, 640, async () => {
    await page.goto(`http://127.0.0.1:${showcase.port}/countries`);
    const r = await page.eval(`(() => [...document.querySelectorAll("header .ui-button")].filter((b) => b.offsetParent).map((b) => {
      const r = b.getBoundingClientRect();
      return { name: b.textContent.trim().split(/\\s+/).pop(), small: r.width < 24 || r.height < 24, clipped: b.scrollWidth > b.clientWidth + 1, out: r.left < 0 || r.right > document.documentElement.clientWidth };
    }).filter((x) => x.small || x.clipped || x.out))()`);
    eq(r, [], "small, clipped or outside buttons");
    const title = await page.eval(`(() => { const a = document.querySelector("header a[href='/']:not(.ui-button)"); return a.getBoundingClientRect().width > 24; })()`);
    eq(title, true, "the title keeps its icon in view");
  });
});

// ---- K : rapport n° 60, M6, M7, M9 (10 décembre 2026) ----
// Le focus clavier se voit sur tout élément focalisable de la vitrine, dans
// les quatre thèmes, en clair et en sombre : un contour d'au moins 1 px
// d'une couleur non transparente, ou une ombre que le focus fait naître, sur
// l'élément, son `<label>` ou son parent (une case cachée dans un bouton à
// choix), ou un enfant (l'épingle d'un marqueur de carte). Les transitions sont menées à leur fin avant la lecture.
const focusProbe = `(async () => {
  const alpha = (c) => { const m = /rgba?\\(([^)]+)\\)/.exec(c); if (!m) return c === "transparent" ? 0 : 1; const p = m[1].split(/[ ,\\/]+/); return p.length > 3 ? Number(p[3]) : 1; };
  const settle = () => { for (const a of document.getAnimations()) { try { if (a.constructor.name === "CSSTransition") a.finish(); } catch {} } };
  const ring = (x, off) => { const c = getComputedStyle(x); if (Number(c.opacity) === 0) return false; if (c.outlineStyle === "auto") return true; if (c.outlineStyle !== "none" && parseFloat(c.outlineWidth) >= 1 && alpha(c.outlineColor) > 0) return true; return c.boxShadow !== "none" && c.boxShadow !== off; };
  const d = (e) => { const cls = (x) => (typeof x.className === "string" ? x.className : "").trim().split(/\\s+/).filter((c) => c.startsWith("ui-")).map((c) => "." + c).join(""); const p = e.parentElement; return (p && cls(p) ? p.tagName.toLowerCase() + cls(p) + " > " : "") + e.tagName.toLowerCase() + (e.tagName === "INPUT" ? "[" + e.type + "]" : "") + cls(e); };
  const bad = new Set(); let n = 0;
  if (document.activeElement) document.activeElement.blur();
  settle();
  for (const e of document.querySelectorAll('a[href],button,input:not([type=hidden]),select,textarea,summary,[tabindex="0"],[contenteditable]')) {
    if (e.disabled || e.closest("[inert]") || !e.checkVisibility({ visibilityProperty: true })) continue;
    const chain = [e, e.closest("label"), e.parentElement, ...e.children].filter(Boolean);
    const off = chain.map((x) => getComputedStyle(x).boxShadow);
    e.focus({ preventScroll: true });
    if (document.activeElement !== e || !e.matches(":focus-visible")) continue;
    settle();
    n++;
    if (!chain.some((x, i) => ring(x, off[i]))) bad.add(d(e));
    e.blur();
    settle();
  }
  return { n, bad: [...bad] };
})()`;
const pagesOfFocus = [...pagesOfShowcase, "/map"];
await test("K1 the keyboard focus shows on every focusable element, four themes, light and dark", async () => {
  ok(shown, "showcase served");
  const sc0 = `http://127.0.0.1:${showcase.port}`;
  const faults = [];
  let total = 0;
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(`${sc0}/_lingot/theme/${theme}?then=/`);
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        for (const p of pagesOfFocus) {
          await page.goto(sc0 + p);
          // Le focus posé par script n'est « visible » qu'après une touche.
          await page.key("Tab");
          const r = await page.eval(focusProbe);
          total += r.n;
          for (const b of r.bad) faults.push(`${theme} ${dark ? "dark" : "light"} ${p}: ${b}`);
        }
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(`${sc0}/_lingot/theme/aura?then=/`);
  }
  eq(faults, [], "elements without a visible focus");
  ok(total > 800, `only ${total} elements probed`);
});
// M9 : des données longues, sans espace, ne font pas défiler la page à
// 360 px. Le texte de chaque composant qui en porte un est remplacé par un
// mot de 600 lettres, et un groupe de boutons reçoit deux longs libellés.
await test("K2 at 360 px a 600-letter word in any component does not widen the page", async () => {
  ok(shown, "showcase served");
  await edge(360, 800, async () => {
    const wide = [];
    for (const p of ["/layout", "/", "/countries/1"]) {
      await page.goto(`http://127.0.0.1:${showcase.port}${p}`);
      const before = await page.eval(`document.documentElement.scrollWidth`);
      const r = await page.eval(`(() => {
        const long = "W".repeat(600);
        const sel = ".ui-chip, .ui-badge, legend, .ui-selectbutton > label, .ui-togglebutton, .ui-panel > header > *, .ui-toolbar .ui-button, .ui-inputgroup > span, .ui-inputgroup > .ui-button, .ui-buttongroup .ui-button, .ui-divider, .ui-floatlabel > span, .ui-iftalabel > span, .ui-tree summary, .ui-tree a, .ui-timeline > li, .ui-label, .ui-datatable-stack td, .ui-card p, .ui-tag, .ui-message p";
        let n = 0;
        for (const e of document.querySelectorAll(sel)) {
          const w = document.createTreeWalker(e, NodeFilter.SHOW_TEXT);
          const texts = [];
          while (w.nextNode()) if (w.currentNode.nodeValue.trim()) texts.push(w.currentNode);
          if (texts.length) { texts[0].nodeValue = long; n++; }
        }
        for (const td of document.querySelectorAll(".ui-datatable-stack td[data-label]")) td.dataset.label = "Unbreakablecolumnlabel";
        for (const b of document.querySelectorAll(".ui-buttongroup .ui-button")) if (!b.classList.contains("ui-button-icon-only")) b.append(" with a rather long label");
        return [n, document.documentElement.scrollWidth, document.documentElement.clientWidth];
      })()`);
      if (before > 360 || r[1] > r[2]) wide.push(`${p}: ${before} then ${r[1]} > ${r[2]} (${r[0]} texts)`);
      if (p === "/layout") ok(r[0] > 20, `only ${r[0]} texts replaced on /layout`);
    }
    eq(wide, [], "pages wider than the window");
  });
});

// ---- F : interface riche, tranche 1 (9 décembre 2026) ----
// Formulaires sans rechargement (`ui="form"`), validation à la sortie des
// champs, sauvegarde automatique (`ui="form autosave"`), sur la vitrine.
const sc = (p) => `http://127.0.0.1:${showcase.port}${p}`;
async function until(expr, what, ms = 5000) {
  const end = Date.now() + ms;
  for (;;) {
    if (await page.eval(expr)) return;
    if (Date.now() > end) throw new Error("timeout: " + what);
    await new Promise((r) => setTimeout(r, 50));
  }
}
const sent = `(() => { window.__posts = 0; const f = window.fetch; window.fetch = (u, o) => { if (o && o.method === "POST") window.__posts++; return f(u, o); }; window.__mark = 1; })()`;
let draftUrl = null;
await test("F1 a form that names another page goes there, with its result", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/drafts"));
  await page.eval(sent);
  await page.focus("form.ui-form input[name=title]");
  await page.type("Winter notes");
  const nav = page.once("Page.loadEventFired");
  await page.clickOn("form.ui-form button");
  await nav;
  draftUrl = await page.eval("location.pathname");
  ok(/^\/drafts\/[A-Za-z0-9_-]{20,}$/.test(draftUrl), "draft address " + draftUrl);
  eq(await page.eval(`document.querySelector("form.ui-form-autosave input[name=title]").value`), "Winter notes", "title");
});
await test("F2 a form is sent without reloading, emptied, its zones and toast refreshed", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("A good start");
  await page.clickOn("form[action='/_action/add_remark'] button");
  await until(`document.querySelector("[lingot-live]").textContent.includes("A good start")`, "the remark in the live list");
  const r = await page.eval(`(() => ({ mark: window.__mark, posts: window.__posts,
    text: document.querySelector("form[action='/_action/add_remark'] textarea").value,
    focus: document.activeElement.name || document.activeElement.tagName,
    toast: document.querySelector(".ui-toast")?.textContent.trim(),
    busy: document.querySelector("form[action='/_action/add_remark']").getAttribute("aria-busy") }))()`);
  eq(r, { mark: 1, posts: 1, text: "", focus: "body", toast: "Remark added.", busy: null }, "after the sending");
  await until(`document.querySelector(".ui-toast-announce")?.textContent === "Remark added."`, "the toast announced");
});
await test("F3 an error appears at its field, which takes the focus", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  // Le navigateur ne juge pas ce champ : le serveur répond.
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("x");
  await page.eval(`document.querySelector("form[action='/_action/add_remark']").requestSubmit()`);
  await until(`document.querySelector("form[action='/_action/add_remark'] textarea").getAttribute("aria-invalid") === "true"`, "the field marked");
  const r = await page.eval(`(() => { const t = document.querySelector("form[action='/_action/add_remark'] textarea");
    const m = document.getElementById(t.getAttribute("aria-describedby"));
    return { mark: window.__mark, focused: document.activeElement === t, message: m && !m.hidden ? m.textContent : null, kept: t.value }; })()`);
  eq(r, { mark: 1, focused: true, message: "Between 2 and 200 characters.", kept: "x" }, "field, focus, message and typed text");
  // Le champ quitté par un clic sur le bouton : le message n'écarte pas le
  // bouton du pointeur, l'envoi part.
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("z");
  await page.clickOn("form[action='/_action/add_remark'] button");
  await until(`window.__posts === 1 && document.activeElement === document.querySelector("form[action='/_action/add_remark'] textarea")`, "sent by the click, focus back on the field");
});
await test("F4 a field is checked when left, with the message of the server", async () => {
  await page.goto(sc("/drafts"));
  await page.eval(sent);
  await page.focus("form.ui-form input[name=title]");
  await page.key("Tab");
  const r = await page.eval(`(() => { const t = document.querySelector("form.ui-form input[name=title]");
    const m = document.getElementById(t.getAttribute("aria-describedby") || "none");
    return { invalid: t.getAttribute("aria-invalid"), message: m && !m.hidden ? m.textContent : null, posts: window.__posts }; })()`);
  eq(r, { invalid: "true", message: "Between 1 and 80 characters.", posts: 0 }, "checked on leaving, nothing sent");
  await page.focus("form.ui-form input[name=title]");
  await page.type("Ok");
  const c = await page.eval(`(() => { const t = document.querySelector("form.ui-form input[name=title]"); return [t.getAttribute("aria-invalid"), t.getAttribute("aria-describedby"), document.querySelector("form.ui-form .ui-error").hidden]; })()`);
  eq(c, [null, null, true], "cleared once valid");
  // Typé : le nombre de mots est un entier entre 50 et 5 000.
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(`document.querySelector("input[name=words]").value = ""`);
  await page.focus("input[name=words]");
  await page.type("12a");
  await page.key("Tab");
  eq(await page.eval(`document.querySelector("input[name=words]").getAttribute("aria-invalid")`), "true", "words");
});
await test("F5 a second sending while the first runs is not sent", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  const r = await page.eval(`(async () => {
    const f = document.querySelector("form[action='/_action/add_remark']");
    f.querySelector("textarea").value = "Twice";
    const b = f.querySelector("button");
    f.requestSubmit(b);
    const during = [b.disabled, f.getAttribute("aria-busy")];
    f.requestSubmit();
    b.click();
    await new Promise((r) => { const t = setInterval(() => { if (!f.isConnected) { clearInterval(t); r(); } }, 20); });
    return { posts: window.__posts, during };
  })()`);
  eq(r, { posts: 1, during: [true, "true"] }, "one sending, busy and disabled meanwhile");
  await until(`[...document.querySelectorAll("[lingot-live] li")].filter((l) => l.textContent === "Twice").length === 1`, "one remark");
});
await test("F6 offline: a clear message, nothing typed is lost", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.send("Network.enable");
  await page.send("Network.emulateNetworkConditions", { offline: true, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
  try {
    await page.focus("form[action='/_action/add_remark'] textarea");
    await page.type("Kept");
    await page.clickOn("form[action='/_action/add_remark'] button");
    await until(`document.querySelector("form[action='/_action/add_remark'] .ui-form-alert").textContent !== ""`, "the alert");
    const r = await page.eval(`(() => { const f = document.querySelector("form[action='/_action/add_remark']");
      const a = f.querySelector(".ui-form-alert");
      return { alert: a.textContent, role: a.getAttribute("role"), kept: f.querySelector("textarea").value, enabled: !f.querySelector("button").disabled, busy: f.getAttribute("aria-busy") }; })()`);
    eq(r, { alert: "Not sent: you seem to be offline. Your remark is kept; try again.", role: "alert", kept: "Kept", enabled: true, busy: null }, "offline");
  } finally {
    await page.send("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
  }
});
await test("F7 autosave: saved after a pause, announced politely, the version moves on", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  const v0 = await page.eval(`document.querySelector("form.ui-form-autosave input[name=version]").value`);
  await page.focus("form.ui-form-autosave textarea[name=summary]");
  await page.type("Cold days");
  await until(`document.querySelector("form.ui-form-autosave .ui-form-status").textContent === "All changes saved."`, "saved");
  const r = await page.eval(`(() => { const f = document.querySelector("form.ui-form-autosave"); const s = f.querySelector(".ui-form-status");
    return { role: s.getAttribute("role"), posts: window.__posts, mark: window.__mark, version: f.querySelector("input[name=version]").value, focus: document.activeElement.name }; })()`);
  eq(r, { role: "status", posts: 1, mark: 1, version: String(Number(v0) + 1), focus: "summary" }, "after the pause");
  // Relue à neuf : la ligne a la nouvelle valeur.
  await page.goto(sc(draftUrl));
  eq(await page.eval(`document.querySelector("textarea[name=summary]").value`), "Cold days", "saved value");
  // Sortie du champ : enregistré tout de suite.
  await page.eval(sent);
  await page.eval(`(() => { const t = document.querySelector("form.ui-form-autosave input[name=title]"); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()`);
  await page.type("!");
  await page.key("Tab");
  await until(`window.__posts === 1 && document.querySelector("form.ui-form-autosave .ui-form-status").textContent === "All changes saved."`, "saved on leaving", 900);
});
await test("F8 autosave: a change made elsewhere is reported, never overwritten", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(sent);
  // Une autre fenêtre enregistre la même version (envoi ordinaire).
  const other = await page.eval(`(async () => {
    const f = document.querySelector("form.ui-form-autosave");
    const d = new URLSearchParams(new FormData(f));
    d.set("title", "From elsewhere");
    const r = await fetch(f.action, { method: "POST", body: d, credentials: "same-origin" });
    return r.redirected && r.ok;
  })()`);
  ok(other, "the other window saved");
  await page.eval(`(() => { const t = document.querySelector("form.ui-form-autosave input[name=title]"); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()`);
  await page.type(" here");
  await until(`document.querySelector("form.ui-form-autosave .ui-form-kept")`, "the conflict");
  // Rapport n° 54, m10 (changement délibéré) : la version actuelle dans le
  // champ, la saisie gardée à côté, en lecture seule ; rien d'écrasé.
  const r = await page.eval(`(() => { const f = document.querySelector("form.ui-form-autosave"); const k = f.querySelector(".ui-form-kept textarea");
    return { alert: f.querySelector(".ui-form-alert").textContent === f.dataset.formConflict, role: f.querySelector(".ui-form-alert").getAttribute("role"),
      field: f.querySelector("input[name=title]").value, kept: k.value, readOnly: k.readOnly, label: document.getElementById(k.getAttribute("aria-labelledby")).textContent === f.dataset.formKept }; })()`);
  eq(r, { alert: true, role: "alert", field: "From elsewhere", kept: "Winter notes! here", readOnly: true, label: true }, "conflict");
  // Une nouvelle frappe enregistre, sur la version relue.
  await page.type("!");
  await until(`document.querySelector("form.ui-form-autosave .ui-form-status").textContent === "All changes saved."`, "saved on the latest version");
  await page.goto(sc(draftUrl));
  eq(await page.eval(`document.querySelector("input[name=title]").value`), "From elsewhere!", "the other change kept, then edited");
});
await test("F9 without JavaScript the same forms post and come back", async () => {
  ok(draftUrl, "a draft");
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  try {
    await page.goto(sc(draftUrl));
    const scripts = await page.eval(`document.querySelectorAll("script[src*='/form.']").length`);
    eq(scripts, 1, "the module is linked");
    await page.focus("form[action='/_action/add_remark'] textarea");
    await page.type("No script");
    const nav = page.once("Page.loadEventFired");
    await page.clickOn("form[action='/_action/add_remark'] button");
    await nav;
    const r = await page.eval(`(() => ({ path: location.pathname, listed: document.querySelector("[lingot-live]").textContent.includes("No script"), toast: document.querySelector(".ui-toast")?.textContent.trim(), status: document.querySelectorAll(".ui-form-status").length }))()`);
    eq(r, { path: draftUrl, listed: true, toast: "Remark added.", status: 0 }, "posted and back");
    // Une erreur : le message du serveur, à sa place.
    await page.focus("form[action='/_action/add_remark'] textarea");
    await page.type("y");
    const back = page.once("Page.loadEventFired");
    await page.clickOn("form[action='/_action/add_remark'] button");
    await back;
    const e = await page.eval(`(() => { const t = document.querySelector("form[action='/_action/add_remark'] textarea"); return [t.getAttribute("aria-invalid"), document.getElementById(t.getAttribute("aria-describedby"))?.textContent]; })()`);
    eq(e, ["true", "Between 2 and 200 characters."], "error without script");
  } finally {
    await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  }
});

// ---- A : bouton d'action dans une zone `lingot-live` (11 décembre 2026) ----
// `/picks` : un formulaire `ui="form"` par ligne, sans champ à remplir ni
// texte, écrit dans un gabarit inclus dans la zone.
const pick = (n) => `document.querySelector("[lingot-live] li:nth-child(${n}) button")`;
const pickState = (n) => `(() => { const b = ${pick(n)}; return [b.getAttribute("aria-pressed"), b.textContent.trim(), b.form.getAttribute("action")]; })()`;
await test("A1 an action button in a live zone is sent without reloading; the zone is rewritten", async () => {
  await page.goto(base + "/picks");
  await page.eval(sent);
  eq(await page.eval(pickState(1)), ["false", "0", "/_action/like_pick"], "before");
  await page.clickOn("[lingot-live] li:nth-child(1) button");
  await until(`${pick(1)}.getAttribute("aria-pressed") === "true"`, "the button pressed");
  eq(await page.eval(pickState(1)), ["true", "1", "/_action/unlike_pick"], "after");
  eq(await page.eval(`[window.__mark, window.__posts, location.pathname]`), [1, 1, "/picks"], "no reload, one POST");
  eq(await page.eval(`document.activeElement === ${pick(1)}`), true, "the focus is on the button that replaced it");
});
await test("A2 the keyboard toggles it again and again, the focus stays on the button", async () => {
  await page.goto(base + "/picks");
  await page.eval(sent);
  await page.eval(`${pick(2)}.focus()`);
  const likes = Number(await page.eval(`${pick(2)}.textContent.trim()`));
  const pressed = (await page.eval(`${pick(2)}.getAttribute("aria-pressed")`)) === "true";
  await page.key("Enter");
  await until(`${pick(2)}.getAttribute("aria-pressed") === "${!pressed}"`, "toggled once");
  eq(await page.eval(`document.activeElement === ${pick(2)}`), true, "focus after the first toggle");
  // Le flux du direct relit la zone après l'écriture : le focus y survit.
  await new Promise((r) => setTimeout(r, 1500));
  eq(await page.eval(`document.activeElement === ${pick(2)}`), true, "focus after the live refresh");
  await page.key("Enter");
  await until(`${pick(2)}.getAttribute("aria-pressed") === "${pressed}"`, "toggled back");
  eq(await page.eval(`[document.activeElement === ${pick(2)}, Number(${pick(2)}.textContent.trim()), window.__mark, window.__posts]`), [true, likes, 1, 2], "back, focused, no reload");
});
await test("A3 a writing made elsewhere rewrites the zone under a focused button, which keeps the focus", async () => {
  await page.goto(base + "/picks");
  await page.eval(sent);
  await page.eval(`${pick(1)}.focus()`);
  const before = await page.eval(pickState(2));
  const act = before[0] === "true" ? "unlike_pick" : "like_pick";
  eq(await page.eval(`(async () => { const f = ${pick(2)}.form; const d = new URLSearchParams(); d.set("_csrf", f._csrf.value); d.set("id", "2");
    return (await fetch("/_action/${act}", { method: "POST", body: d, redirect: "manual" })).type; })()`), "opaqueredirect", "the other writing");
  await until(`${pick(2)}.getAttribute("aria-pressed") === "${before[0] === "true" ? "false" : "true"}"`, "the zone refreshed by the stream", 8000);
  eq(await page.eval(`[document.activeElement === ${pick(1)}, window.__mark]`), [true, 1], "focus kept, no reload");
});
await test("A4 a refusal is shown by the page's own message, without reloading; offline, the ordinary sending", async () => {
  await page.goto(base + "/picks");
  await page.eval(sent);
  await page.clickOn("[lingot-live] li:nth-child(3) button");
  await until(`document.querySelector(".ui-toast")?.textContent.trim() === "Refused: locked."`, "the message of the page");
  eq(await page.eval(`[window.__mark, window.__posts, ${pick(3)}.getAttribute("aria-pressed")]`), [1, 1, "false"], "refused, no reload");
  // Sans texte `data-form-offline` : hors ligne, le formulaire part comme
  // sans script (ici arrêté avant l'envoi, pour le constater).
  const plain = await page.eval(`(async () => {
    Object.defineProperty(navigator, "onLine", { get: () => false, configurable: true });
    let native = 0;
    addEventListener("submit", (e) => { if (!e.defaultPrevented) { native++; e.preventDefault(); } });
    ${pick(1)}.click();
    await new Promise((r) => setTimeout(r, 200));
    return [native, window.__posts, document.querySelectorAll(".ui-form-alert:not(:empty)").length];
  })()`);
  eq(plain, [1, 1, 0], "one ordinary sending, no fetch, no empty alert");
});
await test("A5 without JavaScript the same button posts and comes back", async () => {
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  try {
    await page.goto(base + "/picks");
    const before = await page.eval(pickState(1));
    const nav = page.once("Page.loadEventFired");
    await page.clickOn("[lingot-live] li:nth-child(1) button");
    await nav;
    const after = await page.eval(pickState(1));
    eq([await page.eval("location.pathname"), after[0] !== before[0]], ["/picks", true], "posted and back, toggled");
  } finally {
    await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  }
});

// ---- F10 à F20 : rapport n° 54 (9 décembre 2026) ----
// Les reproductions du testeur n° 54, dans le navigateur. Vitrine
// (`/drafts/{token}`) et `/memos` de l'application des tests.
const tap = `(() => { window.__posts = 0; window.__reads = 0; window.__mark = 1; const f = window.fetch;
  window.__real = f;
  window.fetch = async (u, o) => {
    const post = o && o.method === "POST";
    if (post) window.__posts++;
    else if (o && o.headers && o.headers["X-Lingot-Form"]) window.__reads++;
    if (post && window.__before) await window.__before(u, o);
    const r = await f(u, o);
    return post && window.__after ? window.__after(r, u, o) : r;
  }; })()`;
// Une autre fenêtre enregistre le brouillon (envoi ordinaire, 303) avec
// cette version et ce titre.
const otherSave = (version, title) => `(async () => {
  const f = document.querySelector("form.ui-form-autosave");
  const d = new URLSearchParams(new FormData(f));
  d.set("version", ${version}); d.set("title", ${JSON.stringify(title)});
  const r = await window.__real(f.action, { method: "POST", body: d, credentials: "same-origin" });
  return r.redirected && r.ok;
})()`;
const autoForm = `document.querySelector("form.ui-form-autosave")`;
// Une saisie non enregistrée fait demander le navigateur avant de quitter
// (`beforeunload`) : compté, puis accepté.
let asked = 0;
page.listeners.push((m) => {
  if (m.method === "Page.javascriptDialogOpening" && m.params.type === "beforeunload") {
    asked++;
    page.send("Page.handleJavaScriptDialog", { accept: true });
  }
});
const titleEnd = `(() => { const t = document.querySelector("form.ui-form-autosave input[name=title]"); t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()`;

await test("F10 M1: a tab adopts the version its own save wrote, never one written meanwhile", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  const v0 = Number(await page.eval(`${autoForm}.version.value`));
  // Entre la validation de A et l'arrivée de sa réponse, B lit la page
  // (version v0 + 1) et enregistre.
  await page.eval(`window.__after = async (r) => { window.__after = null; await ${otherSave("String(" + (v0 + 1) + ")", "Text of B")}; return r; }`);
  await page.eval(titleEnd);
  await page.type("A");
  await until(`${autoForm}.querySelector(".ui-form-status").textContent === "All changes saved."`, "A saved");
  eq(await page.eval(`[${autoForm}.version.value, window.__reads]`), [String(v0 + 1), 0], "the version A wrote, no second reading");
  await page.type("B");
  await until(`${autoForm}.querySelector(".ui-form-kept")`, "the conflict");
  await page.goto(sc(draftUrl));
  eq(await page.eval(`document.querySelector("input[name=title]").value`), "Text of B", "B kept");
});

await test("F11 M1: a refusal other than 409 keeps the version of origin", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  const v0 = Number(await page.eval(`${autoForm}.version.value`));
  ok(await page.eval(otherSave(`String(${v0})`, "Saved by B")), "B saved");
  // Le navigateur ne juge rien : le serveur refuse (400, titre vide).
  await page.eval(`${autoForm}.dataset.rules = "{}"`);
  await page.eval(`(() => { const t = ${autoForm}.title; t.focus(); t.select(); })()`);
  await page.key("Backspace");
  await until(`${autoForm}.title.getAttribute("aria-invalid") === "true"`, "the field marked");
  eq(await page.eval(`${autoForm}.version.value`), String(v0), "version of origin");
  await page.type("A again");
  await until(`${autoForm}.querySelector(".ui-form-kept")`, "a conflict, not an overwrite");
  await page.goto(sc(draftUrl));
  eq(await page.eval(`document.querySelector("input[name=title]").value`), "Saved by B", "B kept");
});

await test("F12 M2: an expired session stops the autosave with its own message, the text stays", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  await page.eval(`${autoForm}._csrf.value = "expired"`);
  await page.eval(titleEnd);
  await page.type(" x");
  await until(`${autoForm}.querySelector(".ui-form-alert").textContent !== ""`, "the message");
  await new Promise((r) => setTimeout(r, 3500));
  const r = await page.eval(`(() => { const f = ${autoForm}; return { alert: f.querySelector(".ui-form-alert").textContent === f.dataset.formExpired, posts: window.__posts, kept: f.title.value.endsWith(" x") }; })()`);
  eq(r, { alert: true, posts: 1, kept: true }, "one sending, then stopped");
  // La saisie n'est pas enregistrée : quitter la page demande d'abord.
  const before = asked;
  await page.goto(sc(draftUrl));
  eq(asked, before + 1, "leaving asked first");
});

await test("F13 M2: too long a text stops with its own message", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  await page.eval(`${autoForm}.dataset.rules = "{}"`);
  await page.eval(`(() => { const t = ${autoForm}.body; t.value = "w".repeat(70000); t.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await until(`${autoForm}.querySelector(".ui-form-alert").textContent !== ""`, "the message");
  await new Promise((r) => setTimeout(r, 3000));
  const r = await page.eval(`(() => { const f = ${autoForm}; return { alert: f.querySelector(".ui-form-alert").textContent === f.dataset.formTooLarge, posts: window.__posts, kept: f.body.value.length }; })()`);
  eq(r, { alert: true, posts: 1, kept: 70000 }, "413");
});

let memo = null;
await test("F14 M2: a row deleted meanwhile stops with its own message, nothing resent", async () => {
  await page.goto(base + "/memos");
  const made = await page.eval(`(async () => {
    const f = document.querySelector("form[action='/_action/add_memo']");
    const d = new URLSearchParams(new FormData(f)); d.set("body", "To delete");
    const r = await fetch(f.action, { method: "POST", body: d, credentials: "same-origin", headers: { "X-Lingot-Form": "add_memo 1" } });
    return r.status;
  })()`);
  eq(made, 200, "memo made");
  await page.goto(base + "/memos");
  memo = await page.eval(`[...document.querySelectorAll("form[action='/_action/edit_memo'] input[name=id]")].pop().value`);
  await page.goto(base + "/memos/" + memo);
  await page.eval(tap);
  const dropped = await page.eval(`(async () => {
    const d = new URLSearchParams(); d.set("_csrf", ${autoForm}._csrf.value); d.set("_back", "/memos"); d.set("id", ${autoForm}.id.value);
    const r = await window.__real("/_action/drop_memo", { method: "POST", body: d, credentials: "same-origin" });
    return r.ok || r.status + " " + r.headers.get("x-lingot-error");
  })()`);
  eq(dropped, true, "deleted elsewhere");
  await page.eval(`(() => { const t = ${autoForm}.body; t.focus(); t.setSelectionRange(t.value.length, t.value.length); })()`);
  await page.type(" more");
  await until(`${autoForm}.querySelector(".ui-form-alert").textContent !== ""`, "the message");
  await new Promise((r) => setTimeout(r, 3000));
  const r = await page.eval(`(() => { const f = ${autoForm}; return { alert: f.querySelector(".ui-form-alert").textContent, posts: window.__posts, kept: f.body.value }; })()`);
  eq(r, { alert: "This memo no longer exists.", posts: 1, kept: "To delete more" }, "404");
});

await test("F15 m1, M2: a server failure is never resent; a gateway failure retries, later and bounded", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  // L'action passe, la réponse est perdue (504 d'un mandataire).
  await page.eval(`window.__after = () => new Response("", { status: 504 })`);
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("Lost answer");
  await page.clickOn("form[action='/_action/add_remark'] button");
  await until(`document.querySelector("form[action='/_action/add_remark'] .ui-form-alert").textContent !== ""`, "the message");
  await new Promise((r) => setTimeout(r, 1500));
  const r = await page.eval(`(() => { const f = document.querySelector("form[action='/_action/add_remark']"); return { alert: f.querySelector(".ui-form-alert").textContent === f.dataset.formFailed, posts: window.__posts, kept: f.body.value }; })()`);
  eq(r, { alert: true, posts: 1, kept: "Lost answer" }, "not resent");
  await page.goto(sc(draftUrl));
  eq(await page.eval(`[...document.querySelectorAll("[lingot-live] li")].filter((l) => l.textContent === "Lost answer").length`), 1, "the action ran once");
  // Sauvegarde automatique derrière une passerelle en panne : réessayée
  // après 2 s, puis 4 s, jamais toutes les secondes.
  await page.eval(tap);
  await page.eval(`window.__before = () => { throw new TypeError("no network"); }`);
  await page.eval(titleEnd);
  await page.type("?");
  await until(`window.__posts === 1 && ${autoForm}.querySelector(".ui-form-alert").textContent !== ""`, "offline");
  await new Promise((r) => setTimeout(r, 1500));
  eq(await page.eval(`window.__posts`), 1, "no retry before 2 s");
  await until(`window.__posts === 2`, "a retry after 2 s", 2500);
  eq(await page.eval(`${autoForm}.querySelector(".ui-form-alert").textContent === ${autoForm}.dataset.formOffline`), true, "offline message");
  await page.eval(`window.__before = null`);
  await until(`${autoForm}.querySelector(".ui-form-status").textContent === "All changes saved."`, "saved once the network is back", 6000);
});

// ---- A6 à A8 : rapport n° 62 (11 décembre 2026), M1 et m4 ----
// Un bouton d'action dont la requête est partie n'est jamais renvoyé :
// l'action a pu s'exécuter. La zone est relue, l'échec dit.
const pickOf = (pressed) => `[...document.querySelectorAll("[lingot-live] li")].findIndex((l) => l.querySelector("button").getAttribute("aria-pressed") === "${pressed}" && !l.textContent.includes("Locked")) + 1`;
const natives = `window.__native = 0; addEventListener("submit", (e) => { if (!e.defaultPrevented) { window.__native++; e.preventDefault(); } })`;
await test("A6 M1: an action button whose answer is lost is not sent again; the zone is read again", async () => {
  await page.goto(base + "/picks");
  await page.eval(tap);
  await page.eval(natives);
  const n = await page.eval(pickOf("false"));
  ok(n > 0, "a pick to like");
  const likes = Number(await page.eval(`${pick(n)}.textContent.trim()`));
  // Le serveur a validé ; la réponse se perd en route.
  await page.eval(`window.__after = () => { throw new TypeError("lost"); }`);
  await page.clickOn(`[lingot-live] li:nth-child(${n}) button`);
  await until(`window.__reads > 0 && ${pick(n)}.getAttribute("aria-pressed") === "true"`, "the zone read again");
  await new Promise((r) => setTimeout(r, 1500));
  eq(await page.eval(`[window.__posts, window.__native, window.__mark, Number(${pick(n)}.textContent.trim()), location.pathname]`), [1, 0, 1, likes + 1, "/picks"], "one POST, no ordinary sending, no reload, counted once");
});
await test("A7 M1: a gateway failure after the writing is told by the text of the form, which survives the rewriting of the zone", async () => {
  await page.goto(base + "/picks");
  await page.eval(tap);
  await page.eval(natives);
  let n = await page.eval(pickOf("true"));
  if (!n) {
    // Joué seul (`--only`) : aucune ligne aimée encore.
    n = await page.eval(pickOf("false"));
    await page.clickOn(`[lingot-live] li:nth-child(${n}) button`);
    await until(`${pick(n)}.getAttribute("aria-pressed") === "true"`, "liked first");
    await page.eval(`window.__posts = 0`);
  }
  const likes = Number(await page.eval(`${pick(n)}.textContent.trim()`));
  await page.eval(`window.__after = () => new Response("", { status: 504 })`);
  await page.clickOn(`[lingot-live] li:nth-child(${n}) button`);
  const alert = `document.querySelector("[lingot-live] li:nth-child(${n}) .ui-form-alert")`;
  await until(`${alert}?.textContent === "Not confirmed: check the count." && ${pick(n)}.getAttribute("aria-pressed") === "false"`, "the message, on the form that replaced the sender");
  // Le flux du direct relit la zone après l'écriture : le message y reste.
  await new Promise((r) => setTimeout(r, 2000));
  eq(await page.eval(`[window.__posts, window.__native, window.__mark, Number(${pick(n)}.textContent.trim()), ${alert}.textContent, ${alert}.getAttribute("role")]`), [1, 0, 1, likes - 1, "Not confirmed: check the count.", "alert"], "one POST, told, counted once");
  // Le prochain envoi de ce bouton efface le message.
  await page.eval(`window.__after = null`);
  await page.clickOn(`[lingot-live] li:nth-child(${n}) button`);
  await until(`${pick(n)}.getAttribute("aria-pressed") === "true"`, "liked again");
  eq(await page.eval(`[window.__posts, document.querySelectorAll("[lingot-live] .ui-form-alert:not(:empty)").length]`), [2, 0], "sent once more, the message is gone");
});
await test("A8 m4: after a sending without message of the page, the button that replaced the sender is announced unless it has the focus", async () => {
  await page.goto(base + "/picks");
  await page.eval(tap);
  // Un choix aimé ou non, selon ce que les essais d'avant ont laissé : le
  // nom annoncé est celui du bouton d'après.
  const was = (await page.eval(pickOf("false"))) ? "false" : "true";
  const n = await page.eval(pickOf(was));
  const label = await page.eval(`${pick(n)}.getAttribute("aria-label")`);
  const name = was === "false" ? label.replace("Like", "Unlike") : label.replace("Unlike", "Like");
  // Envoyé sans que le bouton ait le focus (un clic sous Safari).
  await page.eval(`document.activeElement.blur(); ${pick(n)}.form.requestSubmit()`);
  await until(`document.querySelector("body > .ui-toast-announce")?.textContent === ${JSON.stringify(name)}`, "announced in the status region");
  eq(await page.eval(`document.querySelector("body > .ui-toast-announce").getAttribute("role")`), "status", "a status region");
  // Avec le focus : le lecteur d'écran lit le bouton, rien n'est répété.
  await new Promise((r) => setTimeout(r, 400));
  await page.eval(`document.querySelector("body > .ui-toast-announce").textContent = ""; ${pick(n)}.focus(); ${pick(n)}.click()`);
  await until(`${pick(n)}.getAttribute("aria-pressed") === "${was}"`, "toggled back");
  await new Promise((r) => setTimeout(r, 600));
  eq(await page.eval(`[document.activeElement === ${pick(n)}, document.querySelector("body > .ui-toast-announce").textContent]`), [true, ""], "focused, not repeated");
});

await test("F16 M3: when the number of forms changes, nothing reloads and nothing is lost", async () => {
  await page.goto(base + "/memos");
  for (const body of ["First memo", "Second memo"]) {
    await page.eval(`(async () => { const f = document.querySelector("form[action='/_action/add_memo']"); const d = new URLSearchParams(new FormData(f)); d.set("body", ${JSON.stringify(body)});
      await fetch(f.action, { method: "POST", body: d, credentials: "same-origin" }); })()`);
  }
  await page.goto(base + "/memos");
  await page.eval(tap);
  const forms = `[...document.querySelectorAll("form[action='/_action/edit_memo']")]`;
  const n = await page.eval(`${forms}.length`);
  ok(n >= 2, "two forms or more");
  // Un autre visiteur supprime la première ligne : la page du serveur a un
  // formulaire de moins.
  ok(await page.eval(`(async () => { const f = ${forms}[0]; const d = new URLSearchParams(); d.set("_csrf", f._csrf.value); d.set("_back", "/memos"); d.set("id", f.id.value);
    return (await window.__real("/_action/drop_memo", { method: "POST", body: d, credentials: "same-origin" })).ok; })()`), "deleted elsewhere");
  const last = `${forms}[${n - 1}]`;
  await page.eval(`(() => { const t = ${last}.body; t.focus(); t.select(); })()`);
  await page.type("y");
  await page.eval(`${last}.requestSubmit()`);
  await until(`${last}.body.getAttribute("aria-invalid") === "true"`, "the error at its field");
  const r = await page.eval(`(() => ({ mark: window.__mark, kept: ${last}.body.value, focus: document.activeElement === ${last}.body }))()`);
  eq(r, { mark: 1, kept: "y", focus: true }, "no reload, text and message kept");
  await page.eval(`${last}.body.value = "Second, renamed"`);
  await page.eval(`${last}.requestSubmit()`);
  await until(`document.querySelector("[lingot-live]").textContent.includes("Second, renamed")`, "renamed");
  eq(await page.eval(`[window.__mark, ${last}.body.value]`), [1, "Second, renamed"], "the same row, no reload");
});

await test("F17 m4, m5: what is typed during a sending is kept, and only a full save says so", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  await page.eval(`window.__before = () => new Promise((r) => setTimeout(r, 800))`);
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("Slow one");
  await page.clickOn("form[action='/_action/add_remark'] button");
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type(" + typed meanwhile");
  await until(`document.querySelector("[lingot-live]").textContent.includes("Slow one")`, "sent");
  eq(await page.eval(`document.querySelector("form[action='/_action/add_remark'] textarea").value`), "+ typed meanwhile", "the addition kept");
  // Sauvegarde automatique : une frappe pendant l'envoi, « enregistré »
  // seulement après la sauvegarde qui la contient.
  await page.eval(`window.__seen = []; new MutationObserver(() => window.__seen.push([window.__posts, ${autoForm}.querySelector(".ui-form-status").textContent])).observe(${autoForm}.querySelector(".ui-form-status"), { childList: true, characterData: true, subtree: true })`);
  await page.focus("form.ui-form-autosave textarea[name=summary]");
  await page.eval(`(() => { const t = ${autoForm}.summary; t.setSelectionRange(t.value.length, t.value.length); })()`);
  await page.type(" v1");
  await until(`window.__posts === 2`, "first save sent");
  await page.type(" v2");
  await until(`${autoForm}.querySelector(".ui-form-status").textContent === "All changes saved." && window.__posts === 3`, "second save", 8000);
  const seen = await page.eval(`window.__seen.filter((s) => s[1] === "All changes saved.").map((s) => s[0])`);
  eq(seen, [3], "saved shown only after the last save");
  await page.eval(`window.__before = null`);
});

await test("F18 m6: the emptied field of a sent form is not judged when left", async () => {
  ok(draftUrl, "a draft");
  await page.goto(sc(draftUrl));
  await page.eval(tap);
  await page.focus("form[action='/_action/add_remark'] textarea");
  await page.type("Fine remark");
  await page.clickOn("form[action='/_action/add_remark'] button");
  await until(`document.querySelector("[lingot-live]").textContent.includes("Fine remark") && document.activeElement.name === "body"`, "sent, focus back");
  await page.key("Tab");
  eq(await page.eval(`document.querySelector("form[action='/_action/add_remark'] textarea").getAttribute("aria-invalid")`), null, "not marked");
});

await test("F19 m7: a form in a modal dialog closes it on success; the toast is visible and announced", async () => {
  await page.goto(base + "/memos");
  await page.eval(tap);
  await page.eval(`document.getElementById("new").showModal()`);
  await page.focus("#new textarea");
  await page.type("From the dialog");
  await page.clickOn("#new form button");
  await until(`!document.getElementById("new").open`, "the dialog closed");
  await until(`document.querySelector(".ui-toast-announce")?.textContent === "Memo added."`, "announced");
  const r = await page.eval(`(() => { const t = [...document.querySelectorAll(".ui-toast")].pop(); return { inert: !!t.closest("[inert]"), inDialog: !!t.closest("dialog"), listed: document.querySelector("[lingot-live]").textContent.includes("From the dialog") }; })()`);
  eq(r, { inert: false, inDialog: false, listed: true }, "toast in the page");
  // Un dialogue resté ouvert (refus) : la saisie et le message dedans.
  await page.eval(`document.getElementById("new").showModal()`);
  await page.focus("#new textarea");
  await page.type("z");
  await page.clickOn("#new form button");
  await until(`document.querySelector("#new textarea").getAttribute("aria-invalid") === "true"`, "the error in the dialog");
  eq(await page.eval(`document.getElementById("new").open`), true, "still open on a refusal");
});

// ---- E : interface riche, tranche 2 (10 décembre 2026), tableau éditable ----
// `ui="datatable editable"` : le plan d'un brouillon de la vitrine
// (`/drafts/{token}/outline`), une cellule = un `ui="form"`.
async function newDraft(title) {
  await page.goto(sc("/drafts"));
  await page.focus("form.ui-form input[name=title]");
  await page.type(title);
  const nav = page.once("Page.loadEventFired");
  await page.clickOn("form.ui-form button");
  await nav;
  return page.eval("location.pathname");
}
let outline = null;
const active = `(() => { const a = document.activeElement; const c = a.closest("td,th"); return { tag: a.tagName, name: a.name || null, col: c ? c.cellIndex : -1, row: c ? c.parentElement.rowIndex : -1, editing: !!c?.classList.contains("ui-datatable-editing") }; })()`;
const rowValues = (r = 1) =>
  `[...document.querySelector("table").rows[${r}].querySelectorAll("input:not([type=hidden])")].map((i) => (i.type === "checkbox" ? i.checked : i.value))`;
const rowVersions = (r = 1) => `[...document.querySelector("table").rows[${r}].querySelectorAll("input[name=version]")].map((i) => i.value)`;
await test("E1 an editable table is a grid with one tab stop, named cells and read-only ones", async () => {
  ok(shown, "showcase served");
  outline = (await newDraft("Grid draft")) + "/outline";
  await page.goto(sc(outline));
  const r = await page.eval(`(() => { const g = document.querySelector("table.ui-datatable-editable");
    return { role: g.getAttribute("role"), stops: [...g.querySelectorAll("[tabindex='0']")].length,
      buttons: [...g.querySelectorAll("td form button")].every((b) => b.hidden),
      readonly: [...g.querySelectorAll("td[aria-readonly=true]")].length,
      first: g.querySelector("[tabindex='0']").cellIndex, posts: document.querySelectorAll("table form[action^='/_action/']").length }; })()`);
  eq(r, { role: "grid", stops: 1, buttons: true, readonly: 0, first: 1, posts: 9 }, "grid");
  eq(await page.name("table"), { role: "grid", name: "Sections" }, "the grid and its name");
  eq((await page.name("tbody tr td")).role, "gridcell", "a cell");
  eq(await page.name("tbody tr td input[name=heading]"), { role: "textbox", name: "Heading" }, "a field named by its column");
  eq((await page.name("tbody tr td input[name=done]")).name, "Done", "a checkbox named by its column");
});
await test("E2 the arrow, Home, End and Ctrl keys move from cell to cell", async () => {
  ok(outline, "an outline");
  await page.goto(sc(outline));
  await page.eval(`document.querySelector("table [tabindex='0']").focus()`);
  const seen = [];
  for (const k of ["ArrowRight", "ArrowRight", "ArrowDown", "ArrowLeft", "Home", "End"]) {
    await page.key(k);
    const a = await page.eval(active);
    seen.push([a.row, a.col]);
  }
  eq(seen, [[1, 2], [1, 3], [2, 3], [2, 2], [2, 0], [2, 3]], "moves");
  await page.key("Home", { modifiers: 2 });
  const a = await page.eval(active);
  eq([a.row, a.col, a.tag], [0, 0, "TH"], "Ctrl+Home: the first cell");
  await page.key("End", { modifiers: 2 });
  const b = await page.eval(active);
  eq([b.row, b.col], [3, 3], "Ctrl+End: the last cell");
  eq(await page.eval(`document.querySelectorAll("table [tabindex='0']").length`), 1, "still one tab stop");
});
await test("E3 Enter edits, Enter saves without reloading, the row takes the new version", async () => {
  ok(outline, "an outline");
  await page.goto(sc(outline));
  await page.eval(sent);
  await page.eval(`document.querySelector("tbody td").focus()`);
  await page.key("Enter");
  eq(await page.eval(active), { tag: "INPUT", name: "heading", col: 1, row: 1, editing: true }, "editing");
  await page.eval(`document.activeElement.select()`);
  await page.type("Opening");
  await page.key("Enter");
  await until(`${rowVersions()}.every((v) => v === "1")`, "the version of the row");
  const r = await page.eval(`(() => ({ mark: window.__mark, posts: window.__posts, values: ${rowValues()} }))()`);
  eq(r, { mark: 1, posts: 1, values: ["Opening", "150", false] }, "saved");
  eq(await page.eval(active), { tag: "TD", name: null, col: 1, row: 1, editing: false }, "back on the cell");
  // Une lettre tapée édite en remplaçant ; Tab enregistre et passe à la suivante.
  await page.key("ArrowRight");
  await page.type("42");
  await page.key("Tab");
  await until(`${rowVersions()}.every((v) => v === "2")`, "the second save");
  eq(await page.eval(active), { tag: "TD", name: null, col: 3, row: 1, editing: false }, "on the next cell");
  // Espace coche et enregistre.
  await page.key(" ");
  await until(`${rowVersions()}.every((v) => v === "3")`, "the third save");
  eq(await page.eval(`window.__posts`), 3, "one sending per change");
  await page.goto(sc(outline));
  eq(await page.eval(rowValues()), ["Opening", "42", true], "after a reload");
});
await test("E4 Escape cancels; an unchanged cell is not sent", async () => {
  ok(outline, "an outline");
  await page.goto(sc(outline));
  await page.eval(sent);
  await page.eval(`document.querySelector("tbody tr:nth-child(2) td").focus()`);
  await page.key("Enter");
  await page.type(" more");
  await page.key("Escape");
  eq(await page.eval(rowValues(2)), ["The idea", "300", false], "restored");
  eq(await page.eval(active), { tag: "TD", name: null, col: 1, row: 2, editing: false }, "back on the cell");
  await page.key("Enter");
  await page.key("Enter");
  await new Promise((r) => setTimeout(r, 300));
  eq(await page.eval(`window.__posts`), 0, "nothing sent");
});
await test("E5 a refusal stays in its cell: the message, the field invalid, the text kept", async () => {
  ok(outline, "an outline");
  await page.goto(sc(outline));
  await page.eval(`document.querySelector("tbody tr:nth-child(2) td:nth-child(3)").focus()`);
  await page.type("x");
  await page.key("Enter");
  await until(`document.querySelector("tbody tr:nth-child(2) input[name=words]").getAttribute("aria-invalid") === "true"`, "the error");
  const r = await page.eval(`(() => { const i = document.querySelector("tbody tr:nth-child(2) input[name=words]"); const m = document.getElementById(i.getAttribute("aria-describedby")); return { value: i.value, focus: document.activeElement === i, message: m?.textContent, hidden: m?.hidden, inCell: i.closest("td").contains(m) }; })()`);
  eq(r, { value: "x", focus: true, message: "A whole number from 0 to 5,000.", hidden: false, inCell: true }, "in the cell");
  await page.key("Escape");
  const e = await page.eval(`(() => { const i = document.querySelector("tbody tr:nth-child(2) input[name=words]"); return [i.value, i.getAttribute("aria-invalid")]; })()`);
  eq(e, ["300", null], "Escape clears the refusal");
});
await test("E6 a cell saved elsewhere meanwhile says so and keeps the text", async () => {
  ok(outline, "an outline");
  await page.goto(sc(outline));
  // Une version périmée : une autre fenêtre a écrit la ligne.
  await page.eval(`document.querySelector("tbody tr:nth-child(3) td:nth-child(2) input[name=version]").value = "7"`);
  await page.eval(`document.querySelector("tbody tr:nth-child(3) td").focus()`);
  await page.key("Enter");
  await page.type("!");
  await page.key("Enter");
  await until(`document.querySelector("tbody tr:nth-child(3) .ui-form-alert")?.textContent`, "the conflict");
  const r = await page.eval(`(() => { const c = document.querySelector("tbody tr:nth-child(3) td:nth-child(2)"); return { alert: c.querySelector(".ui-form-alert").textContent, editing: c.classList.contains("ui-datatable-editing") }; })()`);
  eq(r, { alert: "Changed in another window: reload the page.", editing: true }, "conflict in the cell");
});
await test("E7 without JavaScript each cell is a small form with its button", async () => {
  ok(outline, "an outline");
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  try {
    await page.goto(sc(outline));
    const shown = await page.eval(`[...document.querySelectorAll("tbody td form button")].filter((b) => b.offsetParent).length`);
    eq(shown, 9, "visible buttons");
    await page.eval(`document.querySelector("tbody tr:nth-child(2) input[name=heading]").value = "Plain post"`);
    const nav = page.once("Page.loadEventFired");
    await page.clickOn("tbody tr:nth-child(2) td form button");
    await nav;
    eq(await page.eval(`[location.pathname, document.querySelector("tbody tr:nth-child(2) input[name=heading]").value]`), [outline, "Plain post"], "posted and back");
  } finally {
    await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  }
});

// ---- Rapport n° 57 : tableau éditable trié par une colonne éditable ----
// `/grid` du script : six lignes, toutes à la version 0, trois par page.
// Ce que le serveur a, lu hors de la page : `id` → [titre, quantité].
const stored = `(async () => { const out = {}; for (const s of ["title", "-title"]) {
  const d = new DOMParser().parseFromString(await (await window.fetch("/grid?sort=" + s)).text(), "text/html");
  for (const r of d.querySelectorAll("tbody tr")) out[r.querySelector("[name=id]").value] = [r.querySelector("[name=title]").value, r.querySelector("[name=qty]").value]; }
  return out; })()`;
// Chaque ligne affichée : ses identifiants cachés (tous égaux) et ses valeurs.
const gridRows = `[...document.querySelectorAll("tbody tr")].map((r) => [[...new Set([...r.querySelectorAll("[name=id]")].map((i) => i.value))].join("|"), ...[...r.querySelectorAll("input:not([type=hidden])")].map((i) => i.value)])`;
await test("E8 a row renamed out of the sorted page never lends its cells to another row (n° 57, G2)", async () => {
  await page.goto(base + "/grid?sort=title");
  eq(await page.eval(gridRows), [["1", "Alpha", "10"], ["2", "Bravo", "20"], ["3", "Charlie", "30"]], "page 1 by title");
  await page.eval(`document.querySelector("tbody tr td").focus()`);
  await page.key("Enter");
  await page.eval(`document.activeElement.select()`);
  await page.type("Zulu");
  const reload = page.once("Page.loadEventFired");
  await page.key("Enter");
  // La ligne a quitté la page : la grille est relue, rien n'est recopié.
  await reload;
  eq(await page.eval(gridRows), [["2", "Bravo", "20"], ["3", "Charlie", "30"], ["4", "Delta", "40"]], "the grid as stored");
  // La quantité tapée dans la première ligne va à la ligne qu'elle montre.
  await page.eval(`document.querySelector("tbody tr td:nth-child(2)").focus()`);
  await page.type("777");
  await page.key("Enter");
  await until(`document.querySelector("tbody tr [name=version]").value === "1"`, "the second save");
  const s = await page.eval(stored);
  eq([s["1"], s["2"], s["3"], s["4"]], [["Zulu", "10"], ["Bravo", "777"], ["Charlie", "30"], ["Delta", "40"]], "stored");
});
await test("E9 two cells of a row saved in a row wait for each other, without a false conflict (n° 57, M1)", async () => {
  await page.goto(base + "/grid");
  await page.send("Network.enable");
  const codes = [];
  const seen = (m) => m.method === "Network.responseReceived" && m.params.response.url.includes("/_action/") && codes.push(m.params.response.status);
  page.listeners.push(seen);
  await page.send("Network.emulateNetworkConditions", { offline: false, latency: 600, downloadThroughput: -1, uploadThroughput: -1 });
  try {
    // Ligne 5 (Echo) : sur la page 2 ; la ligne 6 sur la page 1 n'est pas
    // touchée par E8. On prend la deuxième ligne de la page 1 (id 2).
    await page.eval(`document.querySelector("tbody tr:nth-child(2) td").focus()`);
    await page.key("Enter");
    await page.eval(`document.activeElement.select()`);
    await page.type("Bravo2");
    await page.key("Tab");
    await page.type("5");
    await page.key("Enter");
    await until(`[...document.querySelectorAll("tbody tr:nth-child(2) [name=version]")].every((v) => v.value === "3")`, "both saves", 10000);
  } finally {
    await page.send("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
    page.listeners.splice(page.listeners.indexOf(seen), 1);
  }
  eq(codes, [200, 200], "two saves, no 409");
  eq(await page.eval(`[...document.querySelectorAll(".ui-form-alert")].map((a) => a.textContent).filter(Boolean)`), [], "no alert");
  eq((await page.eval(stored))["2"], ["Bravo2", "5"], "stored");
});

// ---- R : interface riche, tranche 2, champ Markdown ----
// `ui="textarea markdown"` sur la page d'un brouillon ; `{{markdown}}`
// dans une zone `lingot-live`.
let mdDraft = null;
const body = `document.querySelector("textarea[name=body]")`;
await test("R1 the toolbar is named, reachable by one tab stop, moved by the arrows", async () => {
  ok(shown, "showcase served");
  mdDraft = await newDraft("Rich draft");
  await page.goto(sc(mdDraft));
  eq(await page.name(".ui-markdown-toolbar"), { role: "toolbar", name: "Formatting" }, "the toolbar");
  eq(await page.name("textarea[name=body]"), { role: "textbox", name: "Text" }, "the field keeps its own name");
  const names = await page.eval(`[...document.querySelectorAll(".ui-markdown-tool")].map((b) => b.getAttribute("aria-label") + (b.tabIndex === 0 ? "*" : ""))`);
  eq(names, ["Bold*", "Italic", "Link", "Heading", "Bulleted list", "Numbered list", "Quote", "Code", "Preview"], "tools");
  eq(await page.eval(`document.querySelector(".ui-markdown-tool").getAttribute("aria-keyshortcuts")`), "Control+B", "shortcut");
  await page.focus(".ui-markdown-tool");
  await page.key("ArrowRight");
  await page.key("ArrowRight");
  eq(await page.eval(`document.activeElement.getAttribute("aria-label")`), "Link", "arrows");
  await page.key("End");
  eq(await page.eval(`document.activeElement.getAttribute("aria-label")`), "Preview", "End");
  eq(await page.eval(`document.querySelectorAll(".ui-markdown-tool[tabindex='0']").length`), 1, "one tab stop");
  eq((await page.name(".ui-markdown-preview-tool")).role, "button", "a toggle button");
});
await test("R2 the tools and Ctrl+B write the syntax around the selection", async () => {
  ok(mdDraft, "a draft");
  await page.goto(sc(mdDraft));
  await page.focus("textarea[name=body]");
  await page.type("Hello world");
  await page.eval(`${body}.setSelectionRange(6, 11)`);
  await page.key("b", { modifiers: 2, code: "KeyB", windowsVirtualKeyCode: 66 });
  eq(await page.eval(`${body}.value`), "Hello **world**", "Ctrl+B");
  await page.eval(`${body}.setSelectionRange(0, 5)`);
  await page.clickOn(".ui-markdown-tool:nth-child(2)");
  eq(await page.eval(`${body}.value`), "*Hello* **world**", "Italic");
  eq(await page.eval(`document.activeElement === ${body}`), true, "the focus stays in the field");
  await page.clickOn(".ui-markdown-tool:nth-child(5)");
  eq(await page.eval(`${body}.value`), "- *Hello* **world**", "a list item");
});
await test("R3 the preview is rendered by the server, escaped, and gives the field back", async () => {
  ok(mdDraft, "a draft");
  await page.goto(sc(mdDraft));
  await page.eval(`${body}.value = "## Plan\\n\\n**bold** <img src=x onerror=alert(1)> [x](javascript:alert(1))"`);
  await page.clickOn(".ui-markdown-preview-tool");
  await until(`document.querySelector(".ui-markdown-preview h2")`, "the preview");
  const r = await page.eval(`(() => { const v = document.querySelector(".ui-markdown-preview"); return { pressed: document.querySelector(".ui-markdown-preview-tool").getAttribute("aria-pressed"), field: ${body}.hidden, h2: v.querySelector("h2").textContent, img: v.querySelectorAll("img,script,[onerror]").length, links: v.querySelectorAll("a").length, text: v.textContent.includes("<img") }; })()`);
  eq(r, { pressed: "true", field: true, h2: "Plan", img: 0, links: 0, text: true }, "preview");
  eq(await page.name(".ui-markdown-preview"), { role: "region", name: "Preview" }, "the region");
  eq(await page.eval(`[...document.querySelectorAll(".ui-markdown-tool")].filter((b) => b.disabled).length`), 8, "the other tools wait");
  await page.clickOn(".ui-markdown-preview-tool");
  eq(await page.eval(`[${body}.hidden, document.activeElement === ${body}]`), [false, true], "back to the field");
});
await test("R4 the saved text is shown as readers see it, in the live zone", async () => {
  ok(mdDraft, "a draft");
  await page.goto(sc(mdDraft));
  await page.focus("textarea[name=body]");
  await page.eval(`${body}.select()`);
  await page.type("**Strong** start");
  await until(`document.querySelector("article[lingot-live] .markdown strong")?.textContent === "Strong"`, "rendered after the autosave", 8000);
});

// Thèmes et mode sombre : la barre, l'aperçu et la cellule active lisibles.
const lum = `((c) => { const m = c.match(/[\\d.]+/g).map(Number); const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(m[0]) + 0.7152 * f(m[1]) + 0.0722 * f(m[2]); })`;
const ratio = (fg, bgSel) => `(() => { const L = ${lum}; const bg = (e) => { for (; e; e = e.parentElement) { const c = getComputedStyle(e).backgroundColor; if (!/rgba\\(.*, 0\\)|transparent/.test(c)) return c; } return "rgb(255,255,255)"; };
  const a = L(getComputedStyle(${fg}).color), b = L(bg(${bgSel})); return Math.round(((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)) * 10) / 10; })()`;
await test("R5 E8 in the four themes, light and dark, the tools and the grid stay readable", async () => {
  ok(mdDraft, "a draft");
  outline ||= (await newDraft("Theme draft")) + "/outline";
  const low = [];
  try {
    for (const dark of [false, true]) {
      await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
      for (const theme of ["aura", "lara", "material", "nora"]) {
        await page.goto(sc(`/_lingot/theme/${theme}?then=${encodeURIComponent(mdDraft)}`));
        const tool = await page.eval(ratio(`document.querySelector(".ui-markdown-tool")`, `document.querySelector(".ui-markdown-tool")`));
        if (tool < 4.5) low.push(`${theme}${dark ? " dark" : ""} tool ${tool}`);
        await page.clickOn(".ui-markdown-preview-tool");
        await new Promise((r) => setTimeout(r, 300)); // la transition du fond
        const pressed = await page.eval(ratio(`document.querySelector(".ui-markdown-preview-tool")`, `document.querySelector(".ui-markdown-preview-tool")`));
        if (pressed < 4.5) low.push(`${theme}${dark ? " dark" : ""} pressed ${pressed}`);
        await page.goto(sc(outline));
        await page.eval(`document.querySelector("tbody td").focus()`);
        const ring = await page.eval(`getComputedStyle(document.querySelector("tbody td")).outlineStyle`);
        if (ring === "none") low.push(`${theme}${dark ? " dark" : ""} no focus ring`);
        const cell = await page.eval(ratio(`document.querySelector("tbody input[name=heading]")`, `document.querySelector("tbody input[name=heading]")`));
        if (cell < 4.5) low.push(`${theme}${dark ? " dark" : ""} cell ${cell}`);
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "contrasts under 4.5 or missing ring");
});

// ---- S : interface riche, tranche 3 (10 décembre 2026), sélecteurs ----
// `ui="multiselect"` et `ui="reference find_country"` sur la page « Places »
// d'un brouillon de la vitrine (`/drafts/{token}/places`). `--shots <dossier>`
// y enregistre les captures.
let places = null;
const multi = `document.querySelector("#visits-filter")`;
const refInput = `document.querySelector("#home-filter")`;
const shot = async (file) => {
  if (!shots) return;
  // Pas `page.settle()` : sans JavaScript, la page ne rappelle pas
  // `requestAnimationFrame`.
  await new Promise((r) => setTimeout(r, 150));
  const { data } = await page.send("Page.captureScreenshot", { format: "png" });
  mkdirSync(shots, { recursive: true });
  writeFileSync(join(shots, file), Buffer.from(data, "base64"));
};
await test("S1 a multiple choice is one combobox with a multi-selectable list, the native list hidden", async () => {
  ok(shown, "showcase served");
  places = (await newDraft("Places draft")) + "/places";
  await page.goto(sc(places));
  const r = await page.eval(`(() => { const s = document.querySelector("select[name=codes]"); const i = ${multi}; const l = document.getElementById(i.getAttribute("aria-controls"));
    return { hidden: s.hidden, tab: s.tabIndex, role: i.getAttribute("role"), expanded: i.getAttribute("aria-expanded"), multi: l.getAttribute("aria-multiselectable"), lrole: l.getAttribute("role"), chips: document.querySelector(".ui-picker-chips").hidden, label: document.querySelector("label[for]").htmlFor }; })()`);
  eq(r, { hidden: true, tab: -1, role: "combobox", expanded: "false", multi: "true", lrole: "listbox", chips: true, label: "home-filter" }, "structure");
  eq(await page.name("#visits-filter"), { role: "combobox", name: "Countries" }, "the combobox is named by its label");
  eq(await page.eval(`document.querySelectorAll("script[src*='/_lingot/ui/picker.']").length`), 1, "one module");
});
await test("S2 typing filters, the count is announced, Enter adds a chip and keeps the list open", async () => {
  ok(places, "a places page");
  await page.goto(sc(places));
  await page.focus("#visits-filter");
  await page.type("fran");
  await until(`document.querySelector(".ui-picker-box:has(#visits-filter) .ui-picker-status").textContent !== ""`, "announced");
  const st = await page.eval(`document.querySelector(".ui-picker-box:has(#visits-filter) .ui-picker-status").textContent`);
  eq(st, "1 country", "the count");
  eq(await page.eval(`${multi}.getAttribute("aria-expanded")`), "true", "open");
  await shot("S2-filtre.png");
  await page.key("Enter");
  const r = await page.eval(`(() => { const o = document.querySelector(".ui-picker-box:has(#visits-filter) [role=option]"); return { sel: o.getAttribute("aria-selected"), chips: [...document.querySelectorAll(".ui-picker-chip span")].map((s) => s.textContent), native: [...document.querySelector("select[name=codes]").selectedOptions].map((o) => o.value), open: ${multi}.getAttribute("aria-expanded") }; })()`);
  eq(r, { sel: "true", chips: ["🇫🇷 France"], native: ["250"], open: "true" }, "France chosen");
  eq(await page.name(".ui-picker-remove"), { role: "button", name: "Remove 🇫🇷 France" }, "the remove button is named");
  await page.eval(`${multi}.select()`);
  await page.type("land");
  await until(`document.querySelector(".ui-picker-box:has(#visits-filter) .ui-picker-status").textContent.endsWith("countries")`, "a count of several");
  await page.key("ArrowDown");
  await page.key("Enter");
  eq(await page.eval(`document.querySelectorAll(".ui-picker-chip").length`), 2, "two chips");
  await shot("S2-etiquettes.png");
});
await test("S3 chips are removed by the keyboard and the focus stays in the field", async () => {
  ok(places, "a places page");
  // La page garde le choix du test précédent tant qu'il n'est pas envoyé :
  // on repart de deux pays choisis à la main.
  await page.goto(sc(places));
  await page.eval(`(() => { const s = document.querySelector("select[name=codes]"); for (const o of s.options) o.selected = ["250", "276", "380"].includes(o.value); s.dispatchEvent(new Event("change")); })()`);
  eq(await page.eval(`document.querySelectorAll(".ui-picker-chip").length`), 3, "three chips");
  await page.focus("#visits-filter");
  await page.key("Backspace");
  eq(await page.eval(`[document.querySelectorAll(".ui-picker-chip").length, document.activeElement.id]`), [2, "visits-filter"], "Backspace removes the last");
  await page.key("ArrowLeft");
  const f = await page.eval(`[document.activeElement.className, document.activeElement.getAttribute("aria-label")]`);
  eq(f[0], "ui-picker-remove", "ArrowLeft goes to the last chip");
  await page.key("ArrowLeft");
  await page.key("Delete", { code: "Delete", windowsVirtualKeyCode: 46, nativeVirtualKeyCode: 46 });
  const r = await page.eval(`[document.querySelectorAll(".ui-picker-chip").length, document.activeElement.className, [...document.querySelector("select[name=codes]").selectedOptions].length]`);
  eq(r, [1, "ui-picker-remove", 1], "Delete removes it and the focus goes to the next chip");
  await page.key("ArrowRight");
  eq(await page.eval(`document.activeElement.id`), "visits-filter", "ArrowRight goes back to the field");
});
await test("S4 the chosen countries are sent as a list and shown after the reload", async () => {
  ok(places, "a places page");
  await page.goto(sc(places));
  await page.eval(`(() => { const s = document.querySelector("select[name=codes]"); for (const o of s.options) o.selected = ["250", "380"].includes(o.value); s.dispatchEvent(new Event("change")); })()`);
  const nav = page.once("Page.loadEventFired");
  await page.eval(`document.querySelector("form[action$='set_visits'] button:not([type=button])").scrollIntoView({ block: "center" })`);
  await page.clickOn("form[action$='set_visits'] button:not([type=button])");
  await nav;
  const r = await page.eval(`[[...document.querySelectorAll("ul[aria-label='Saved countries'] .ui-tag")].map((t) => t.textContent), [...document.querySelectorAll(".ui-picker-chip span")].map((s) => s.textContent)]`);
  eq(r, [["🇫🇷 France", "🇮🇹 Italy"], ["🇫🇷 France", "🇮🇹 Italy"]], "saved and chosen again");
});
await test("S5 a reference searches the view as you type and sends the id of the row", async () => {
  ok(places, "a places page");
  await page.goto(sc(places));
  eq(await page.name("#home-filter"), { role: "combobox", name: "Country" }, "named by its label");
  await page.eval(`window.__refs = []; const f = window.fetch; window.fetch = (u, o) => { window.__refs.push([String(u), o && o.headers && o.headers["X-Lingot-Reference"]]); return f(u, o); };`);
  await page.focus("#home-filter");
  await page.type("j");
  await new Promise((r) => setTimeout(r, 400));
  eq(await page.eval(`window.__refs.length`), 0, "one letter does not search");
  await page.type("apa");
  await until(`${refInput}.getAttribute("aria-expanded") === "true"`, "results");
  const r = await page.eval(`[window.__refs, [...document.querySelectorAll(".ui-picker-box:has(#home-filter) [role=option]")].map((o) => o.textContent)]`);
  eq(r[0], [["/_lingot/ui/reference/find_country?q=japa", "1"]], "one request after the pause, with the header");
  eq(r[1], ["🇯🇵 Japan"], "the options");
  await until(`document.querySelector(".ui-picker-box:has(#home-filter) .ui-picker-status").textContent === "1 country"`, "the count");
  eq(await page.eval(`${refInput}.getAttribute("aria-activedescendant") === document.querySelector(".ui-picker-box:has(#home-filter) [role=option]").id`), true, "the first is active");
  await shot("S5-reference.png");
  await page.key("Enter");
  eq(await page.eval(`[${refInput}.value, document.querySelector("select[name=country_id]").value, document.querySelector("select[name=country_id]").selectedOptions[0].text]`), ["🇯🇵 Japan", "112", "🇯🇵 Japan"], "chosen");
  const nav = page.once("Page.loadEventFired");
  await page.eval(`document.querySelector("form[action$='set_home'] button:not([type=button])").scrollIntoView({ block: "center" })`);
  await page.clickOn("form[action$='set_home'] button:not([type=button])");
  await nav;
  eq(await page.eval(`[document.querySelector("section .ui-tag").textContent, ${refInput}.value]`), ["🇯🇵 Japan", "🇯🇵 Japan"], "saved, shown again");
});
await test("S6 a typed text that names no row is not sent, Escape restores the choice", async () => {
  ok(places, "a places page");
  await page.goto(sc(places));
  await page.focus("#home-filter");
  await page.eval(`${refInput}.select()`);
  await page.type("zzqq");
  await until(`document.querySelector(".ui-picker-box:has(#home-filter) .ui-picker-status").textContent === "No country found"`, "nothing found");
  eq(await page.eval(`[${refInput}.checkValidity(), ${refInput}.getAttribute("aria-expanded")]`), [false, "false"], "invalid while it names nothing");
  await page.key("Escape");
  eq(await page.eval(`[${refInput}.value, ${refInput}.checkValidity()]`), ["🇯🇵 Japan", true], "back to the choice");
  // La route : l'en-tête du module, une vue nommée par un champ.
  const codes = await page.eval(`Promise.all([fetch("/_lingot/ui/reference/find_country?q=ja").then((r) => r.status), fetch("/_lingot/ui/reference/countries_list?q=ja", { headers: { "X-Lingot-Reference": "1" } }).then((r) => r.status), fetch("/_lingot/ui/reference/find_country?q=ja&x=1", { headers: { "X-Lingot-Reference": "1" } }).then((r) => r.status)])`);
  eq(codes, [400, 404, 400], "header, unknown view, extra parameter");
});
await test("S7 without JavaScript both are native lists that send their values", async () => {
  ok(places, "a places page");
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  try {
    await page.goto(sc(places));
    const r = await page.eval(`[!!document.querySelector("select[name=codes]").offsetParent, !!document.querySelector("select[name=country_id]").offsetParent, document.querySelectorAll(".ui-picker-box").length, document.querySelector("select[name=codes]").getBoundingClientRect().height > 80]`);
    eq(r, [true, true, 0, true], "native lists, tall enough");
    await shot("S7-sans-javascript.png");
    await page.eval(`(() => { const s = document.querySelector("select[name=codes]"); for (const o of s.options) o.selected = ["392", "724"].includes(o.value); })()`);
    const nav = page.once("Page.loadEventFired");
    await page.eval(`document.querySelector("form[action$='set_visits'] button:not([type=button])").scrollIntoView({ block: "center" })`);
  await page.clickOn("form[action$='set_visits'] button:not([type=button])");
    await nav;
    eq(await page.eval(`[...document.querySelectorAll("ul[aria-label='Saved countries'] .ui-tag")].map((t) => t.textContent)`), ["🇯🇵 Japan", "🇪🇸 Spain"], "posted");
  } finally {
    await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  }
});
await test("S8 in the four themes, light and dark, chips, options and fields stay readable", async () => {
  ok(places, "a places page");
  const low = [];
  try {
    for (const dark of [false, true]) {
      await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
      for (const theme of ["aura", "lara", "material", "nora"]) {
        const t = `${theme}${dark ? " dark" : ""}`;
        await page.goto(sc(`/_lingot/theme/${theme}?then=${encodeURIComponent(places)}`));
        const chip = await page.eval(ratio(`document.querySelector(".ui-picker-chip span")`, `document.querySelector(".ui-picker-chip")`));
        if (chip < 4.5) low.push(`${t} chip ${chip}`);
        const field = await page.eval(ratio(refInput, refInput));
        if (field < 4.5) low.push(`${t} field ${field}`);
        await page.focus("#visits-filter");
        await page.type("an");
        await until(`${multi}.getAttribute("aria-expanded") === "true"`, "open");
        await page.key("ArrowDown");
        const act = await page.eval(ratio(`document.querySelector(".ui-picker-active")`, `document.querySelector(".ui-picker-active")`));
        if (act < 4.5) low.push(`${t} active option ${act}`);
        const opt = await page.eval(ratio(`document.querySelector(".ui-picker-option:not(.ui-picker-active)")`, `document.querySelector(".ui-picker-option:not(.ui-picker-active)")`));
        if (opt < 4.5) low.push(`${t} option ${opt}`);
        await page.key("Escape");
        await page.eval(`document.querySelector(".ui-picker-remove").focus()`);
        const ring = await page.eval(`getComputedStyle(document.querySelector(".ui-picker-remove")).outlineStyle`);
        if (ring === "none") low.push(`${t} no focus ring on remove`);
        const size = await page.eval(`(() => { const r = document.querySelector(".ui-picker-remove").getBoundingClientRect(); return Math.min(r.width, r.height); })()`);
        if (size < 24) low.push(`${t} remove ${size} px`);
        if (theme === "aura" || theme === "material") {
          await page.eval(`${multi}.select()`);
          await page.type("an");
          await until(`${multi}.getAttribute("aria-expanded") === "true"`, "open");
          await shot(`S8-${theme}${dark ? "-sombre" : ""}.png`);
          await page.key("Escape");
        }
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "contrasts under 4.5, missing ring or small targets");
});
// Rapport n° 58, m2 : une frappe suivie aussitôt de la sortie du champ ne
// laisse partir aucune recherche, et la liste reste fermée.
await test("S9 leaving a reference right after typing searches nothing and keeps the list closed", async () => {
  ok(places, "a places page");
  await page.goto(sc(places));
  await page.eval(`window.__refs = []; const f = window.fetch; window.fetch = (u, o) => { window.__refs.push(String(u)); return f(u, o); };`);
  await page.focus("#home-filter");
  await page.eval(`${refInput}.select()`);
  await page.type("ital");
  await page.eval(`document.querySelector("form[action$='set_home'] button:not([type=button])").focus()`);
  await new Promise((r) => setTimeout(r, 600));
  const r = await page.eval(`[window.__refs.length, ${refInput}.getAttribute("aria-expanded"), document.getElementById(${refInput}.getAttribute("aria-controls")).hidden, ${refInput}.hasAttribute("aria-activedescendant")]`);
  eq(r, [0, "false", true, false], "no search, list closed");
});

// ---- L : composants, tranche 5 (10 décembre 2026) ----
// Page « Layout » de la vitrine : libellé flottant, boutons à choix au
// clavier, arbre, zones défilantes, tableau empilé, contrastes.
await test("L1 a float label sits in the empty field and rises when it takes the focus", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/layout"));
  const top = `(() => { const l = document.querySelector(".ui-floatlabel"); const s = l.querySelector(":scope > span").getBoundingClientRect(); const i = l.querySelector("input").getBoundingClientRect(); return Math.round(s.top - i.top); })()`;
  const before = await page.eval(top);
  ok(before > 0, `the text is inside the empty field (${before})`);
  await page.focus(".ui-floatlabel input");
  await new Promise((r) => setTimeout(r, 400));
  const after = await page.eval(top);
  ok(after < before, `the text rises on focus (${before} then ${after})`);
  await page.type("Ada");
  await page.eval(`document.activeElement.blur()`);
  await new Promise((r) => setTimeout(r, 400));
  eq(await page.eval(top), after, "a filled field keeps the text above");
  eq(await page.eval(`document.querySelector(".ui-floatlabel input").getAttribute("placeholder")`), " ", "placeholder set by Lingot");
});
await test("L2 toggle and select buttons work with the keyboard and show their state", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/layout"));
  const tb = `document.querySelector(".ui-togglebutton input")`;
  const bg = `getComputedStyle(document.querySelector(".ui-togglebutton")).backgroundColor`;
  const off = await page.eval(bg);
  await page.focus(".ui-togglebutton input");
  eq(await page.eval(`getComputedStyle(document.querySelector(".ui-togglebutton")).outlineStyle`), "solid", "focus ring on the button");
  await page.key(" ", { code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32 });
  eq(await page.eval(`${tb}.checked`), true, "Space checks it");
  await new Promise((r) => setTimeout(r, 400));
  ok((await page.eval(bg)) !== off, "the checked button looks pressed");
  await page.focus(".ui-selectbutton input[value=list]");
  await page.key("ArrowRight");
  eq(await page.eval(`document.querySelector(".ui-selectbutton input:checked").value`), "grid", "an arrow moves the choice");
  const name = await page.eval(`document.querySelector(".ui-selectbutton legend").textContent.trim()`);
  eq(name, "View", "the group is named by its legend");
});
await test("L3 a tree branch opens with Enter, regions and carousels take the focus and scroll", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/layout"));
  const proj = `[...document.querySelectorAll(".ui-tree summary")].find((s) => s.textContent.trim() === "Projects")`;
  await page.eval(`${proj}.focus()`);
  await page.key("Enter");
  eq(await page.eval(`${proj}.parentElement.open`), true, "Enter opens the branch");
  eq(await page.eval(`document.querySelector(".ui-tree [aria-current=page]").textContent`), "Invoices", "the current leaf");
  const sp = `document.querySelector(".ui-scrollpanel")`;
  eq(await page.eval(`[${sp}.tabIndex, ${sp}.getAttribute("role"), ${sp}.scrollHeight > ${sp}.clientHeight]`), [0, "region", true], "a focusable region that overflows");
  await page.focus(".ui-scrollpanel");
  await page.key("PageDown");
  await until(`${sp}.scrollTop > 0`, "PageDown scrolls the panel");
  const car = `document.querySelector(".ui-carousel")`;
  await page.focus(".ui-carousel");
  await page.key("ArrowRight");
  await until(`${car}.scrollLeft > 0`, "an arrow scrolls the carousel");
  eq(await page.eval(`document.querySelector(".ui-scrolltop").getAttribute("href")`), "#top", "back to the top");
});
await test("L4 at 360 px the stacked table shows rows as cards, each cell with its column", async () => {
  ok(shown, "showcase served");
  await edge(360, 740, async () => {
    await page.goto(sc("/layout"));
    const r = await page.eval(`(() => {
      const t = document.querySelector(".ui-datatable-stack");
      const td = t.querySelector("tbody td[data-label='Time zones']");
      return [getComputedStyle(t.tHead).position, getComputedStyle(t.querySelector("tbody tr")).display, getComputedStyle(td, "::before").content.startsWith('"Time zones"') || getComputedStyle(td, "::before").content.includes("attr"), getComputedStyle(td).textAlign, document.documentElement.scrollWidth <= document.documentElement.clientWidth];
    })()`);
    eq(r, ["absolute", "block", true, "start", true], "hidden header, block rows, labelled cells, start aligned, no sideways scroll");
  });
  await page.goto(sc("/layout"));
  eq(await page.eval(`getComputedStyle(document.querySelector(".ui-datatable-stack")).display`), "table", "a table on a wide screen");
});
// Contraste lu par un canevas : les fonds translucides (`color-mix`, rendus
// en `color(srgb ...)`) se composent sur ceux de leurs parents.
const ratioPainted = (el) => `(() => {
  const e0 = ${el}; const cv = document.createElement("canvas"); cv.width = cv.height = 1; const g = cv.getContext("2d", { willReadFrequently: true });
  const layers = []; for (let e = e0; e; e = e.parentElement) layers.push(getComputedStyle(e).backgroundColor);
  g.fillStyle = "#fff"; g.fillRect(0, 0, 1, 1); for (const c of layers.reverse()) { g.fillStyle = c; g.fillRect(0, 0, 1, 1); }
  const bg = [...g.getImageData(0, 0, 1, 1).data];
  g.fillStyle = getComputedStyle(e0).color; g.fillRect(0, 0, 1, 1); const fg = [...g.getImageData(0, 0, 1, 1).data];
  const L = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const a = L(fg), b = L(bg); return Math.round(((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)) * 10) / 10; })()`;
await test("L5 in the four themes, light and dark, the new components stay readable", async () => {
  ok(shown, "showcase served");
  const low = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/layout`));
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        await page.goto(sc("/layout"));
        const t = `${theme}${dark ? " dark" : ""}`;
        const pairs = [
          ["checked choice", `document.querySelector(".ui-selectbutton label:has(input:checked)")`],
          ["other choice", `document.querySelector(".ui-selectbutton label:has(input:not(:checked))")`],
          ["toggle", `document.querySelector(".ui-togglebutton")`],
          ["chip", `document.querySelector(".ui-chip")`],
          ["addon", `document.querySelector(".ui-inputgroup > span")`],
          ["float label", `document.querySelector(".ui-floatlabel > span")`],
          ["ifta label", `document.querySelector(".ui-iftalabel > span")`],
          ["timeline date", `document.querySelector(".ui-timeline time")`],
          ["tree leaf", `document.querySelector(".ui-tree [aria-current=page]")`],
          ["divider text", `document.querySelector("div.ui-divider")`],
        ];
        for (const [what, el] of pairs) {
          const r = await page.eval(ratioPainted(el));
          if (r < 4.5) low.push(`${t} ${what} ${r}`);
        }
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "contrasts under 4.5");
});

// ---- X : composants, tranche 6 (12 décembre 2026) ----
// Pages « Settings » (bannière de profil, mot de passe, code, note) et
// « Dates » (agenda) de la vitrine, étapes de « Navigation ».
const spaceKey = { code: "Space", windowsVirtualKeyCode: 32, nativeVirtualKeyCode: 32, text: " " };
await test("X1 a password shows and hides with the keyboard, and its meter says the strength", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`!!document.querySelector(".ui-password-toggle")`, "the module drew the button");
  const st = `(() => { const i = document.querySelector("input.ui-password"); const b = document.querySelector(".ui-password-toggle"); return [i.type, b.getAttribute("aria-pressed"), b.type, i.autocomplete]; })()`;
  eq(await page.eval(st), ["password", "false", "button", "new-password"], "hidden at first, a button that submits nothing");
  eq(await page.name(".ui-password-toggle"), { role: "button", name: "Show password" }, "the button is named");
  eq((await page.name("input.ui-password")).name, "New password", "the bar is not in the name of the field");
  await page.focus("input.ui-password");
  await page.type("abc");
  eq(await page.eval(`[document.querySelector(".ui-password-strength").textContent, document.querySelector(".ui-password-status").textContent, document.querySelector(".ui-password-status").getAttribute("role")]`), ["Weak", "Weak", "status"], "weak, said in a status");
  // Rapport n° 64, m7 (changement délibéré du 12 décembre 2026) : la
  // longueur d'abord. Avant, « abcdef1 » était Medium et « abcdef1Z »
  // Strong ; huit caractères ne font plus un mot de passe fort.
  await page.type("def1");
  eq(await page.eval(`document.querySelector(".ui-password-strength").textContent`), "Weak", "7 characters");
  await page.type("Z");
  eq(await page.eval(`document.querySelector(".ui-password-strength").textContent`), "Medium", "8 characters of two kinds");
  // Rapport n° 65, n7 (changement délibéré du 12 décembre 2026) : une suite
  // (« abcdef ») ne compte plus pour la force. Avant, « abcdef1Z-long »
  // était Strong.
  await page.type("-long");
  eq(await page.eval(`document.querySelector(".ui-password-strength").textContent`), "Medium", "13 characters, six of them in a row of the alphabet");
  await page.type("-way");
  eq(await page.eval(`[document.querySelector(".ui-password-strength").textContent, document.querySelector(".ui-password-strength").classList.contains("ui-password-strong")]`), ["Strong", true], "17 characters of two kinds");
  await page.key("Tab");
  eq(await page.eval(`document.activeElement.className`), "ui-password-toggle", "Tab reaches the button");
  eq(await page.eval(`getComputedStyle(document.activeElement).outlineStyle`), "solid", "its focus shows");
  await page.key("Enter");
  eq(await page.eval(st), ["text", "true", "button", "new-password"], "Enter shows the password");
  eq(await page.eval(`document.querySelector("input.ui-password").value`), "abcdef1Z-long-way", "the value is kept");
  await page.key(" ", spaceKey);
  eq((await page.eval(st))[0], "password", "Space hides it again");
});
await test("X2 a refused password keeps its button, shows its message and is hidden again", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`!!document.querySelector(".ui-password-toggle")`, "the module drew the button");
  await page.focus("input.ui-password");
  await page.type("abc");
  await page.clickOn(".ui-password-toggle");
  eq(await page.eval(`document.querySelector("input.ui-password").type`), "text", "shown");
  await page.focus("input.ui-password");
  await page.key("Enter");
  await until(`document.querySelector("input.ui-password").getAttribute("aria-invalid") === "true"`, "the field is marked invalid");
  const r = await page.eval(`(() => { const i = document.querySelector("input.ui-password"); const e = document.getElementById(i.getAttribute("aria-describedby")); return [i.type, document.querySelectorAll(".ui-password-toggle").length, document.querySelectorAll(".ui-password-wrap").length, e && e.textContent.trim(), e && e.checkVisibility()]; })()`);
  eq(r, ["password", 1, 1, "8 characters at least.", true], "hidden again, one button, the message of the field");
});
await test("X3 a one-time code is one field drawn as boxes: typing, Backspace, paste, sending", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`document.querySelectorAll(".ui-inputotp-slot").length === 6`, "six boxes");
  const i = `document.querySelector("input.ui-inputotp")`;
  eq(await page.eval(`[${i}.getAttribute("autocomplete"), ${i}.inputMode, ${i}.maxLength, document.querySelectorAll("input.ui-inputotp").length, [...document.querySelectorAll(".ui-inputotp-slot")].every((s) => s.getAttribute("aria-hidden") === "true")]`), ["one-time-code", "numeric", 6, 1, true], "one field, set for a code; the boxes are a drawing");
  eq((await page.name("input.ui-inputotp")).name, "Code sent to your phone", "named by its label");
  const boxes = `[...document.querySelectorAll(".ui-inputotp-slot")].map((s) => s.textContent).join("|")`;
  const active = `[...document.querySelectorAll(".ui-inputotp-slot")].findIndex((s) => s.classList.contains("ui-inputotp-active"))`;
  await page.focus("input.ui-inputotp");
  await page.settle();
  eq(await page.eval(active), 0, "the first box is active");
  eq(await page.eval(`getComputedStyle(document.querySelector(".ui-inputotp-wrap")).outlineStyle`), "solid", "the focus shows around the boxes");
  await page.type("12a3");
  eq(await page.eval(`[${i}.value, ${boxes}, ${active}]`), ["123", "1|2|3|||", 3], "digits only, one per box");
  await page.key("Backspace");
  eq(await page.eval(`[${i}.value, ${active}]`), ["12", 2], "Backspace removes the last one");
  await page.eval(`(() => { const d = new DataTransfer(); d.setData("text", " 987-654 "); ${i}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); })()`);
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["987654", "9|8|7|6|5|4"], "a pasted code loses its separators");
  await page.key("Enter");
  await until(`${i}.getAttribute("aria-invalid") === "true"`, "a wrong code is refused on its field");
  eq(await page.eval(`[document.querySelectorAll(".ui-inputotp-wrap").length, document.querySelectorAll(".ui-inputotp-slot").length, getComputedStyle(document.querySelector(".ui-inputotp-slot")).borderColor !== getComputedStyle(document.querySelector("input[name=author]")).borderColor]`), [1, 6, true], "the boxes are drawn once and show the refusal");
});
await test("X4 a rating is chosen with the arrows and read as an image, to the half star", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  const on = `(() => { const act = getComputedStyle(document.querySelector(".ui-rating-read"), "::after").backgroundImage.match(/rgba?\\([^)]+\\)|oklch\\([^)]+\\)|color\\([^)]+\\)/)[0]; return [...document.querySelectorAll("fieldset.ui-rating > label")].filter((l) => getComputedStyle(l, "::before").backgroundColor === act).length; })()`;
  eq(await page.eval(on), 0, "no star at first");
  await page.focus("fieldset.ui-rating input[value='1']");
  await page.key("ArrowRight");
  await page.key("ArrowRight");
  eq(await page.eval(`document.querySelector("fieldset.ui-rating input:checked").value`), "3", "the arrows move the choice");
  await new Promise((r) => setTimeout(r, 400));
  eq(await page.eval(on), 3, "three stars are filled");
  eq(await page.eval(`getComputedStyle(document.querySelector("fieldset.ui-rating label:has(input:checked)")).outlineStyle`), "solid", "the focus shows on the star");
  eq(await page.name("fieldset.ui-rating input[value='3']"), { role: "radio", name: "3 stars" }, "each star is a named radio button");
  eq(await page.eval(`document.querySelector("fieldset.ui-rating legend").textContent`), "Your rating", "the group is named");
  eq(await page.name("p > .ui-rating-read"), { role: "image", name: "4.5 out of 5" }, "a read rating is a named image");
  eq(await page.eval(`[document.querySelector("p > .ui-rating-read").dataset.stars, getComputedStyle(document.querySelector("p > .ui-rating-read")).getPropertyValue("--ui-r").trim(), [...document.querySelectorAll("li .ui-rating-read")].map((s) => s.dataset.stars + ":" + s.getAttribute("aria-label")).join(" ")]`), ["9", "90%", "6:3 out of 5 8:4 out of 5 10:5 out of 5"], "half stars, from a literal and from the rows");
});
await test("X5 without JavaScript: the rating posts its radio button, the code and the password are native fields", async () => {
  ok(shown, "showcase served");
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  try {
    await page.goto(sc("/settings"));
    const r = await page.eval(`[document.querySelectorAll(".ui-password-toggle, .ui-inputotp-slot").length, document.querySelector("input.ui-password").type, getComputedStyle(document.querySelector("input.ui-inputotp")).opacity, document.querySelector("input.ui-inputotp").offsetWidth > 100]`);
    eq(r, [0, "password", "1", true], "plain fields, visible");
    await page.eval(`document.querySelector("fieldset.ui-rating").scrollIntoView({ block: "center" })`);
    await page.clickOn("fieldset.ui-rating label:nth-of-type(4)");
    eq(await page.eval(`document.querySelector("fieldset.ui-rating input:checked").value`), "4", "a click on the fourth star checks its radio button");
    await page.focus("input[name=author]");
    await page.type("Ada");
    const nav = page.once("Page.loadEventFired");
    await page.key("Enter");
    await nav;
    const top = await page.eval(`(() => { const li = document.querySelector("ul[lingot-live] li"); return [li.querySelector("strong").textContent, li.querySelector(".ui-rating-read").dataset.stars]; })()`);
    eq(top, ["Ada", "8"], "the review is added with 4 stars");
  } finally {
    await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  }
});
await test("X6 a profile banner: the avatar over the cover, the name, the actions and the counters", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  const r = await page.eval(`(() => { const p = document.querySelector(".ui-profile"); const c = p.querySelector(":scope > img").getBoundingClientRect(); const a = p.querySelector(":scope > .ui-avatar").getBoundingClientRect(); const pr = p.getBoundingClientRect();
    return [Math.round(c.width) === Math.round(pr.width - 2), a.top < c.bottom && a.bottom > c.bottom, Math.round(a.width), p.querySelector("h2").textContent, p.querySelectorAll("dl > div").length, p.querySelectorAll(":scope > div a.ui-button").length]; })()`);
  eq(r, [true, true, 96, "Ada Lovelace", 3, 2], "cover edge to edge, avatar across its lower edge");
  await edge(360, 740, async () => {
    await page.goto(sc("/settings"));
    const m = await page.eval(`(() => { const p = document.querySelector(".ui-profile").getBoundingClientRect(); const b = [...document.querySelectorAll(".ui-profile a.ui-button, .ui-profile dd")].every((x) => { const r = x.getBoundingClientRect(); return r.left >= p.left && r.right <= p.right; }); return [document.documentElement.scrollWidth <= document.documentElement.clientWidth, b]; })()`);
    eq(m, [true, true], "at 360 px nothing leaves the banner");
  });
});
await test("X7 an agenda is drawn by the server: a week, today, links to move and to change the view", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/booking"));
  const today = await page.eval(`new Intl.DateTimeFormat("en-CA", { timeZone: "UTC" }).format(new Date())`);
  const r = await page.eval(`(() => { const s = document.querySelector(".ui-scheduler"); const cur = s.querySelectorAll("[aria-current=date]");
    return [s.className, s.getAttribute("role"), s.querySelectorAll(".ui-scheduler-col").length, cur.length, cur[0] && cur[0].querySelector("time").dateTime, s.querySelector(".ui-scheduler-views [aria-current]").textContent, getComputedStyle(s.querySelector(".ui-scheduler-grid")).display, [...document.scripts].some((x) => /scheduler/.test(x.src))]; })()`);
  eq(r, ["ui-scheduler ui-scheduler-week", "group", 7, 1, today, "Week", "grid", false], "seven days, today marked, no script");
  eq(await page.name(".ui-scheduler"), { role: "group", name: "Agenda" }, "the agenda is a named group");
  eq(await page.name(".ui-scheduler-nav a[rel=next]"), { role: "link", name: "Next" }, "the arrows are named links");
  const title = await page.eval(`document.querySelector(".ui-scheduler-title").textContent`);
  await page.focus(".ui-scheduler-nav a:not([rel])");
  await page.key("Tab");
  eq(await page.eval(`[document.activeElement.rel, getComputedStyle(document.activeElement).outlineStyle]`), ["next", "solid"], "Tab goes from link to link of the header, and the focus shows");
  let nav = page.once("Page.loadEventFired");
  await page.key("Enter");
  await nav;
  const next = await page.eval(`[document.querySelector(".ui-scheduler-title").textContent, new URLSearchParams(location.search).get("day"), document.querySelectorAll("[aria-current=date]").length]`);
  ok(next[0] !== title && /^\d{4}-\d{2}-\d{2}$/.test(next[1]) && next[2] === 0, "Enter goes to the next week: " + next.join(" "));
  nav = page.once("Page.loadEventFired");
  await page.clickOn(".ui-scheduler-views a:nth-child(3)");
  await nav;
  const month = await page.eval(`(() => { const s = document.querySelector(".ui-scheduler"); return [s.classList.contains("ui-scheduler-month"), s.querySelectorAll(".ui-scheduler-col").length % 7, s.querySelectorAll(".ui-scheduler-hours").length, new URLSearchParams(location.search).get("day") === ${JSON.stringify(next[1])}]; })()`);
  eq(month, [true, 0, 0, true], "the month keeps the day, in whole weeks");
  nav = page.once("Page.loadEventFired");
  await page.clickOn(".ui-scheduler-nav a:not([rel])");
  await nav;
  eq(await page.eval(`[new URLSearchParams(location.search).get("day"), new URLSearchParams(location.search).get("view"), document.querySelectorAll("[aria-current=date]").length]`), [null, "month", 1], "Today drops the day and keeps the view");
});
await test("X8 events that overlap sit side by side; an event is a link the keyboard reaches", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/booking?view=day"));
  const box = (t) => `[...document.querySelectorAll(".ui-scheduler-events .ui-scheduler-event")].find((e) => e.textContent.includes(${JSON.stringify(t)})).getBoundingClientRect()`;
  const r = await page.eval(`(() => { const a = ${box("Design review")}, b = ${box("Write the release notes")}, c = ${box("Lunch with Grace")}, d = ${box("Team stand-up")};
    return [a.right <= b.left + 1, a.top < b.bottom && b.top < a.bottom, Math.round(b.top - a.top), Math.round(a.height), c.width > a.width * 1.8, d.bottom <= a.top + 1]; })()`);
  eq(r, [true, true, 24, 72, true, true], "side by side, half an hour apart, an hour and a half tall; an event alone takes the width");
  const link = `[...document.querySelectorAll(".ui-scheduler-event a")].find((a) => a.textContent === "Design review")`;
  await page.eval(`${link}.focus()`);
  await page.key("Tab", { modifiers: 8 });
  await page.key("Tab");
  eq(await page.eval(`[document.activeElement === ${link}, getComputedStyle(${link}.parentElement).outlineStyle, ${link}.parentElement.querySelector("time").textContent]`), [true, "solid", "10:00 AM – 11:30 AM"], "the focus shows on the event, which says its hours");
  // Rapport n° 64, m6 (changement délibéré du 12 décembre 2026) : avant,
  // chaque jour portait une liste « jour entier », vide le plus souvent, et
  // ce test l'exigeait ; un jour sans événement de jour entier n'en a plus.
  eq(await page.eval(`document.querySelector(".ui-scheduler-col .ui-scheduler-allday") === null && [...document.querySelectorAll(".ui-scheduler-event")].every((e) => /ui-scheduler-c[1-6]/.test(e.className))`), true, "a color per category, and no empty list of whole days");
});
await test("X9 at 360 px the week and the month are lists per day, the day keeps its grid; nothing scrolls sideways", async () => {
  ok(shown, "showcase served");
  await edge(360, 740, async () => {
    const seen = [];
    for (const v of ["week", "month", "day"]) {
      await page.goto(sc("/booking?view=" + v));
      seen.push(await page.eval(`(() => { const s = document.querySelector(".ui-scheduler"); const h = s.querySelector(".ui-scheduler-hours"); const e = s.querySelector(".ui-scheduler-events .ui-scheduler-event");
        return [getComputedStyle(s.querySelector(".ui-scheduler-grid")).display, h ? getComputedStyle(h).display : "none", e.getBoundingClientRect().width > 200, document.documentElement.scrollWidth <= document.documentElement.clientWidth].join(" "); })()`));
    }
    eq(seen, ["block none true true", "block none true true", "grid block true true"], "week, month, day");
  });
});
await test("X10 in the four themes, light and dark, the new components stay readable", async () => {
  ok(shown, "showcase served");
  const low = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/settings`));
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        const t = `${theme}${dark ? " dark" : ""}`;
        await page.goto(sc("/settings"));
        await until(`document.querySelectorAll(".ui-inputotp-slot").length === 6 && !!document.querySelector(".ui-password-toggle")`, "modules in " + t);
        await page.focus("input.ui-password");
        await page.type("abcdef1Z");
        await page.focus("input.ui-inputotp");
        await page.type("42");
        for (const [what, el] of [
          ["profile name", `document.querySelector(".ui-profile h2")`],
          ["profile line", `document.querySelector(".ui-profile p")`],
          ["counter", `document.querySelector(".ui-profile dd")`],
          ["counter name", `document.querySelector(".ui-profile dt")`],
          ["password toggle", `document.querySelector(".ui-password-toggle")`],
          ["strength", `document.querySelector(".ui-password-strength")`],
          ["code digit", `document.querySelector(".ui-inputotp-slot")`],
        ]) {
          const r = await page.eval(ratioPainted(el));
          if (r < 4.5) low.push(`${t} ${what} ${r}`);
        }
        await page.goto(sc("/booking"));
        for (const [what, el] of [
          ["agenda title", `document.querySelector(".ui-scheduler-title")`],
          ["view link", `document.querySelector(".ui-scheduler-views a:not([aria-current])")`],
          ["current view", `document.querySelector(".ui-scheduler-views a[aria-current]")`],
          ["day name", `document.querySelector(".ui-scheduler-date abbr")`],
          ["today", `document.querySelector(".ui-scheduler-today b")`],
          ["hour", `document.querySelector(".ui-scheduler-hours li:nth-child(2)")`],
          ...[1, 2, 3, 4].flatMap((c) => [
            [`event c${c}`, `document.querySelector(".ui-scheduler-c${c} a")`],
            [`event c${c} hours`, `document.querySelector(".ui-scheduler-c${c} time")`],
          ]),
        ]) {
          const r = await page.eval(`${el} ? ${ratioPainted(el)} : 99`);
          if (r < 4.5) low.push(`${t} ${what} ${r}`);
        }
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "contrasts under 4.5");
});
await test("X11 steps: a written current step is the only one; steps made of links are marked by Lingot", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/navigation"));
  const r = await page.eval(`(() => { const [a, links] = [document.querySelector(".ui-steps"), document.getElementById("link-steps")];
    const cur = links.querySelector("[aria-current]"); const done = getComputedStyle(links.children[0], "::before").backgroundColor; const todo = getComputedStyle(links.children[2], "::before").backgroundColor;
    return [a.querySelectorAll("[aria-current]").length, a.querySelector("[aria-current]").textContent.trim(), links.querySelectorAll("[aria-current]").length, cur.tagName, cur.getAttribute("aria-current"), cur.textContent, done !== todo]; })()`);
  eq(r, [1, "Payment", 1, "A", "step", "Navigation", true], "one current step each; the steps before it show as done");
});

// ---- X12 à X18 : rapport du testeur n° 64 (12 décembre 2026) ----
const dayAt = (n) => `new Intl.DateTimeFormat("en-CA", { timeZone: "UTC" }).format(new Date(Date.now() + ${n} * 86400000))`;
await test("X12 six events abreast: three lanes and a +3 link to the day, which lists them; nothing overflows, wide or at 360 px", async () => {
  ok(shown, "showcase served");
  const busy = await page.eval(dayAt(4));
  const col = `[...document.querySelectorAll(".ui-scheduler-col")].find((c) => c.querySelector("time[datetime='${busy}']"))`;
  const inside = `(() => { const c = ${col}; const box = c.getBoundingClientRect(); const ev = [...c.querySelectorAll(".ui-scheduler-events .ui-scheduler-event")].filter((e) => e.checkVisibility());
    const more = c.querySelector(".ui-scheduler-more");
    return [ev.filter((e) => !e.classList.contains("ui-scheduler-more")).length, more && more.checkVisibility() ? more.textContent : null, ev.every((e) => { const r = e.getBoundingClientRect(); return r.left >= box.left - 1 && r.right <= box.right + 1 && r.width >= 20; }),
      ev.every((e) => e.scrollWidth <= e.clientWidth + 1), document.documentElement.scrollWidth <= document.documentElement.clientWidth]; })()`;
  for (const width of [1024, 1600]) {
    await edge(width, 900, async () => {
      await page.goto(sc(`/booking?day=${busy}&view=week`));
      eq(await page.eval(inside), [3, "+3", true, true, true], `at ${width} px: three events, the link, each inside its day`);
    });
  }
  // Rapport n° 65, n3 (changement délibéré) : le lien dit aussi son jour.
  const named = await page.name(".ui-scheduler-more a");
  eq([named.role, /^\+3, \w+ \d+, \d{4}$/.test(named.name)], ["link", true], "a link named by its number and its day, no script: " + named.name);
  await page.eval(`document.querySelector(".ui-scheduler-more a").scrollIntoView({ block: "center" })`);
  const nav = page.once("Page.loadEventFired");
  await page.clickOn(".ui-scheduler-more a");
  await nav;
  eq(await page.eval(`[new URLSearchParams(location.search).get("view"), new URLSearchParams(location.search).get("day"), document.querySelector(".ui-scheduler").classList.contains("ui-scheduler-list")]`), ["day", busy, true], "the day, as a list");
  eq(await page.eval(inside), [6, null, true, true, true], "the six events, one under the other");
  eq(await page.eval(`(() => { const e = [...${col}.querySelectorAll(".ui-scheduler-events .ui-scheduler-event")].map((x) => x.getBoundingClientRect()); return e.every((r, i) => !i || r.top >= e[i - 1].bottom - 1); })()`), true, "none over another");
  await edge(360, 740, async () => {
    await page.goto(sc(`/booking?day=${busy}&view=week`));
    eq(await page.eval(inside), [6, null, true, true, true], "at 360 px the week lists the six, without the link");
    await page.goto(sc(`/booking?day=${busy}&view=day`));
    eq(await page.eval(inside), [6, null, true, true, true], "at 360 px the day lists the six");
  });
});
await test("X13 from 768 to 1279 px the header of the showcase fits, in the four themes", async () => {
  ok(shown, "showcase served");
  const wide = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/settings`));
      for (const width of [768, 1023, 1024, 1100, 1279]) {
        await viewport(width, 800);
        for (const path of ["/settings", "/booking", "/"]) {
          await page.goto(sc(path));
          const r = await page.eval(`(() => { const d = document.documentElement; const h = document.querySelector("header > div").getBoundingClientRect(); const last = [...document.querySelectorAll("header > div > *")].filter((e) => e.checkVisibility()).map((e) => e.getBoundingClientRect().right);
            return [d.scrollWidth, d.clientWidth, Math.round(Math.max(...last)), Math.round(h.right)]; })()`);
          if (r[0] > r[1] || r[2] > r[3] + 1) wide.push(`${theme} ${width} ${path} ${r.join("/")}`);
        }
      }
    }
  } finally {
    await viewport(1024, 900);
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(wide, [], "pages that scroll sideways, or a header wider than its frame");
});
await test("X14 the meter of a password reads length first, in any script, and follows a value set by a script", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`!!document.querySelector(".ui-password-toggle")`, "the module drew the button");
  const seen = await page.eval(`(() => { const i = document.querySelector("input.ui-password"); const out = {};
    for (const v of ["Password1", "Tr0ub4dor&3", "correct horse battery staple", "${"a".repeat(40)}", "пароль-Очень-Длинный-2026", "密码短语很长的一个例子", "abc", ""]) { i.value = v; out[v] = document.querySelector(".ui-password-strength").textContent; }
    return out; })()`);
  eq(
    seen,
    { Password1: "Medium", "Tr0ub4dor&3": "Medium", "correct horse battery staple": "Strong", ["a".repeat(40)]: "Weak", "пароль-Очень-Длинный-2026": "Strong", 密码短语很长的一个例子: "Strong", abc: "Weak", "": "" },
    "a value set without an `input` event is read; a long phrase is strong, a short mix is not",
  );
});
await test("X15 a one-time code: digits of other scripts, a text inserted at once, a whole message, a value set by a script, Ctrl+A", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`document.querySelectorAll(".ui-inputotp-slot").length === 6`, "six boxes");
  const i = `document.querySelector("input.ui-inputotp")`;
  const boxes = `[...document.querySelectorAll(".ui-inputotp-slot")].map((s) => s.textContent).join("")`;
  const clear = `(() => { ${i}.value = ""; ${i}.focus(); })()`;
  await page.eval(clear);
  await page.send("Input.insertText", { text: "１２３" });
  await page.send("Input.insertText", { text: "٤٥٦" });
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["123456", "123456"], "full-width and Arabic digits become ASCII digits");
  await page.eval(clear);
  await page.send("Input.insertText", { text: " 123 456 " });
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["123456", "123456"], "a text inserted without a paste event is cleaned before it is cut");
  await page.eval(clear);
  await page.eval(`(() => { const d = new DataTransfer(); d.setData("text", "Votre code 2026 : 123456"); ${i}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); })()`);
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["123456", "123456"], "of a whole message, the run of six digits is the code");
  await page.eval(`${i}.value = "424242"`);
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["424242", "424242"], "a value set without an `input` event is drawn");
  await page.eval(`(() => { ${i}.focus(); ${i}.select(); })()`);
  await page.settle();
  eq(await page.eval(`document.querySelectorAll(".ui-inputotp-active").length`), 6, "the whole code is selected: every box says so");
  await page.type("7");
  eq(await page.eval(`[${i}.value, ${boxes}]`), ["7", "7"], "a digit typed over the selection replaces the code");
  await page.type("12a3");
  eq(await page.eval(`${i}.value`), "7123", "then typing goes on");
});
// Le contraste d'une couleur peinte sur le fond de l'élément.
const ratioOf = (color, el) => `(() => { const cv = document.createElement("canvas"); cv.width = cv.height = 1; const g = cv.getContext("2d", { willReadFrequently: true });
  const layers = []; for (let e = ${el}; e; e = e.parentElement) layers.push(getComputedStyle(e).backgroundColor);
  g.fillStyle = "#fff"; g.fillRect(0, 0, 1, 1); for (const c of layers.reverse()) { g.fillStyle = c; g.fillRect(0, 0, 1, 1); }
  const bg = [...g.getImageData(0, 0, 1, 1).data]; g.fillStyle = ${color}; g.fillRect(0, 0, 1, 1); const fg = [...g.getImageData(0, 0, 1, 1).data];
  const L = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const a = L(fg), b = L(bg); return Math.round(((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)) * 100) / 100; })()`;
await test("X16 the empty stars of a rating are seen (3:1) in the four themes, light and dark; a missing rating is struck through, not dimmed", async () => {
  ok(shown, "showcase served");
  const low = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/settings`));
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        await page.goto(sc("/settings"));
        const star = `[...document.querySelectorAll("fieldset.ui-rating > label")].at(-1)`;
        const r = await page.eval(ratioOf(`getComputedStyle(${star}, "::before").backgroundColor`, star));
        if (r < 3) low.push(`${theme}${dark ? " dark" : ""} ${r}`);
      }
    }
    // Rapport n° 65, n9 (changement délibéré) : l'opacité de 0,4 rendait
    // la note absente illisible (1,67:1). Elle garde sa couleur, et un
    // trait la barre : la forme la distingue d'un zéro.
    eq(await page.eval(`(() => { const e = document.querySelector(".ui-rating-read").cloneNode(); e.dataset.stars = ""; document.querySelector(".ui-rating-read").after(e); const a = getComputedStyle(e, "::after"); const z = getComputedStyle(document.querySelector(".ui-rating-read"), "::after");
      const r = [getComputedStyle(e).opacity, a.clipPath, /gradient/.test(a.backgroundImage), a.backgroundSize, z.clipPath.startsWith("polygon(")]; e.remove(); return r; })()`), ["1", "none", true, "100% 2px", true], "no rating is not a zero: a line through the outlines");
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "empty stars under 3:1");
});
await test("X17 at 360 px a long counter of a profile wraps inside the banner", async () => {
  ok(shown, "showcase served");
  await edge(360, 740, async () => {
    await page.goto(sc("/settings"));
    const r = await page.eval(`(() => { const p = document.querySelector(".ui-profile"); p.querySelector("dd").textContent = "${"9".repeat(30)}"; p.querySelector("dl > div:nth-child(2) dt").textContent = "${"Followers".repeat(6)}";
      const box = p.getBoundingClientRect(); return [[...p.querySelectorAll("dt, dd")].every((e) => { const b = e.getBoundingClientRect(); return b.left >= box.left - 1 && b.right <= box.right + 1; }), p.scrollWidth <= p.clientWidth + 1, document.documentElement.scrollWidth <= document.documentElement.clientWidth]; })()`);
    eq(r, [true, true, true], "thirty digits and a long name stay in the frame");
  });
});
await test("X18 steps whose links differ by their query: one current step, the one of the address", async () => {
  ok(shown, "showcase served");
  const seen = [];
  for (const q of ["", "?step=2", "?step=3"]) {
    await page.goto(sc("/navigation" + q));
    seen.push(await page.eval(`(() => { const s = document.getElementById("query-steps"); const c = s.querySelectorAll("[aria-current]"); return c.length + " " + (c[0] ? c[0].textContent.trim() : ""); })()`));
  }
  eq(seen, ["1 Cart", "1 Payment", "1 Done"], "by the query; without it, the default of the parameter");
});

// ---- M, C : carte et modules client (10 décembre 2026) ----
// La page `/map` de la vitrine : une carte Leaflet au-dessus de la liste des
// villes, et un module de l'application (`client/poll.js`).
const cspWatch = await page.send("Page.addScriptToEvaluateOnNewDocument", {
  source: `window.__csp = []; document.addEventListener("securitypolicyviolation", (e) => window.__csp.push(e.violatedDirective + " " + e.blockedURI));`,
});
const mapState = `(() => { const h = document.querySelector(".ui-map"); const v = h.querySelector(".ui-map-viewport"); return {
  leaflet: v.classList.contains("leaflet-container"), role: v.getAttribute("role"), name: v.getAttribute("aria-label"), hostName: h.getAttribute("aria-label"),
  markers: h.querySelectorAll(".ui-map-marker").length, links: h.querySelectorAll(":scope > ul a[data-lat]").length,
  status: h.querySelector(".ui-map-status").textContent, credit: h.querySelector(".leaflet-control-attribution").textContent.trim(),
  zoom: [...h.querySelectorAll(".leaflet-control-zoom a")].map((a) => a.title), tiles: h.querySelector("img.leaflet-tile")?.src.split("/")[2] || null }; })()`;
await test("MAP1 a map draws one marker per place of the list, named, and breaks no content policy", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/map"));
  await until(`!!document.querySelector(".ui-map-marker")`, "markers");
  const r = await page.eval(mapState);
  ok(r.links > 20 && r.markers === r.links, `markers ${r.markers}, links ${r.links}`);
  eq({ ...r, markers: 0, links: 0, status: "" }, { leaflet: true, role: "region", name: "Cities on the map", hostName: null, markers: 0, links: 0, status: "",
    credit: "© OpenStreetMap contributors", zoom: ["Zoom in", "Zoom out"], tiles: "tiles.example.org" }, "the map");
  eq(r.status, `${r.links} cities shown`, "status");
  eq(await page.eval(`window.__csp`), [], "content policy violations");
  const scripts = await page.eval(`[...document.scripts].map((s) => s.getAttribute("src")?.replace(/\\.[0-9a-f]{16}/, "")).filter((s) => /leaflet|map|client/.test(s))`);
  eq(scripts, ["/_lingot/ui/leaflet.js", "/_lingot/ui/map.js", "/_lingot/client.js"], "scripts of the page");
  await page.goto(sc("/countries"));
  eq(await page.eval(`[...document.scripts].filter((s) => /leaflet|map\\.|client/.test(s.src)).length`), 0, "no map script elsewhere");
});
await test("MAP2 a marker opens with Enter, names its place, and Escape gives the focus back", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/map"));
  await until(`!!document.querySelector(".ui-map-marker")`, "markers");
  const before = await page.eval(`(() => { const m = document.querySelector(".ui-map-marker"); m.focus(); return [m.getAttribute("role"), m.tabIndex, m.getAttribute("aria-expanded"), !!m.getAttribute("aria-label"), document.activeElement === m]; })()`);
  eq(before, ["button", 0, "false", true, true], "a marker");
  await page.key("Enter");
  await until(`!!document.querySelector(".ui-map-popup a")`, "the bubble");
  const open = await page.eval(`(() => { const m = document.querySelector(".ui-map-marker[aria-expanded=true]"); const a = document.querySelector(".ui-map-popup a");
    return [!!m, document.activeElement === a, a.textContent.trim() === m.getAttribute("aria-label").trim() || a.textContent.includes(m.getAttribute("aria-label")), a.getAttribute("href").startsWith("/countries?q="),
      document.querySelector(".leaflet-popup-close-button").getAttribute("aria-label"), document.querySelectorAll(".ui-map > ul a.ui-map-current").length]; })()`);
  eq(open, [true, true, true, true, "Close", 1], "the open bubble");
  await page.key("Escape");
  await until(`!document.querySelector(".ui-map-popup")`, "the bubble closed");
  eq(await page.eval(`[document.activeElement.classList.contains("ui-map-marker"), document.activeElement.getAttribute("aria-expanded")]`), [true, "false"], "focus back on the marker");
});
await test("MAP3 moving a `search` map reads the places of the new rectangle and keeps the address", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/map"));
  await until(`!!document.querySelector(".ui-map-marker")`, "markers");
  const all = await page.eval(`document.querySelectorAll(".ui-map > ul a[data-lat]").length`);
  await page.eval(`window.__mark = 1`);
  for (let i = 0; i < 3; i++) {
    await page.clickOn(".leaflet-control-zoom-in");
    await new Promise((r) => setTimeout(r, 350));
  }
  await until(`/south=.*west=.*north=.*east=/.test(location.search) && document.querySelectorAll(".ui-map > ul a[data-lat]").length < ${all}`, "fewer places, bounds in the address");
  const r = await page.eval(`(() => { const h = document.querySelector(".ui-map"); const n = h.querySelectorAll(":scope > ul a[data-lat]").length;
    return [window.__mark, h.querySelectorAll(".ui-map-marker").length === n, h.querySelector(".ui-map-status").textContent === n + " cities shown", h.querySelectorAll(".ui-map-viewport").length]; })()`);
  eq(r, [1, true, true, 1], "no reload, markers and status follow the list");
  eq(await page.eval(`window.__csp`), [], "content policy violations");
  // L'adresse se recharge sur le même rectangle.
  const n = await page.eval(`document.querySelectorAll(".ui-map > ul a[data-lat]").length`);
  await page.goto(await page.eval("location.href"));
  await until(`!!document.querySelector(".ui-map-viewport.leaflet-container")`, "the map again");
  eq(await page.eval(`document.querySelectorAll(".ui-map > ul a[data-lat]").length`), n, "the same places after a reload");
});
await test("MAP4 at 320 px the map page does not scroll sideways, in the four themes and in dark", async () => {
  ok(shown, "showcase served");
  await edge(320, 640, async () => {
    const bad = [];
    for (const theme of ["lara", "material", "nora", "aura"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/map`));
      await until(`!!document.querySelector(".ui-map-marker")`, "markers in " + theme);
      const r = await page.eval(`(() => { const v = document.querySelector(".ui-map-viewport").getBoundingClientRect(); const z = document.querySelector(".leaflet-control-zoom-in").getBoundingClientRect();
        return [document.documentElement.scrollWidth > document.documentElement.clientWidth, v.height < 200, z.width < 24 || z.height < 24, getComputedStyle(document.querySelector(".ui-map-pin path")).fill === "rgb(0, 0, 0)"]; })()`);
      if (r.some(Boolean)) bad.push(theme + " " + r.join(","));
    }
    eq(bad, [], "wide page, flat map, small button or unstyled pin");
  });
  await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
  await page.goto(sc("/map"));
  await until(`!!document.querySelector(".ui-map-marker")`, "markers in dark");
  const filter = await page.eval(`getComputedStyle(document.querySelector(".ui-map img.leaflet-tile")).filter`);
  await page.send("Emulation.setEmulatedMedia", { features: [] });
  ok(filter.includes("brightness"), "tiles dimmed in dark: " + filter);
});
const pollRows = `[...document.querySelectorAll("[lingot-module=poll] button")].map((b) => b.textContent.trim())`;
await test("MOD1 a client module receives its rows, calls its action and reads the view again", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/map"));
  await until(`document.querySelectorAll("[lingot-module=poll] button").length === 4`, "the module drew its buttons");
  const before = await page.eval(pollRows);
  const votes = (rows, label) => Number(rows.find((r) => r.startsWith(label + ":")).split(": ")[1]);
  await page.eval(`window.__mark = 1; window.__calls = []; const f = window.fetch; window.fetch = (u, o) => { window.__calls.push((o?.method || "GET") + " " + String(u).split("?")[0] + " " + Object.keys(o?.headers || {}).join(",")); return f(u, o); };`);
  await page.eval(`[...document.querySelectorAll("[lingot-module=poll] button")].find((b) => b.textContent.includes("Lara")).click()`);
  await until(`document.querySelector("[lingot-module=poll] [role=status]").textContent === "Voted for Lara."`, "the vote told");
  await until(`${pollRows}.some((r) => r === "Lara: ${votes(before, "Lara") + 1}")`, "one more vote");
  const calls = await page.eval(`window.__calls.filter((c) => !c.includes("X-Lingot-Live"))`);
  eq(calls.slice(0, 2), ["POST /_action/vote X-Lingot-Module", "GET /map X-Lingot-Data"], "the calls of the module");
  eq(await page.eval(`[window.__mark, window.__csp.length]`), [1, 0], "no reload, no policy violation");
});
await test("MOD2 a module host with `lingot-live` is called back with fresh rows, not rewritten", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/map"));
  await until(`document.querySelectorAll("[lingot-module=poll] button").length === 4`, "the module drew its buttons");
  const nora = Number((await page.eval(pollRows)).find((r) => r.startsWith("Nora:")).split(": ")[1]);
  // Un autre visiteur vote : le même appel, hors du module.
  const status = await page.eval(`(async () => { const h = document.querySelector("[lingot-module=poll]"); h.__kept = h.firstElementChild;
    const r = await fetch("/_action/vote", { method: "POST", headers: { "X-Lingot-Module": "1" }, body: new URLSearchParams({ _csrf: h.dataset.lingotCsrf, id: "4" }) }); return r.status; })()`);
  eq(status, 200, "the vote");
  await until(`${pollRows}.some((r) => r === "Nora: ${nora + 1}")`, "the module redrew from the fresh rows", 8000);
  eq(await page.eval(`(() => { const h = document.querySelector("[lingot-module=poll]"); return [h.firstElementChild === h.__kept, h.querySelectorAll("ul").length]; })()`), [true, 0], "the host kept its own content");
  const refused = await page.eval(`(async () => { const h = document.querySelector("[lingot-module=poll]");
    const r = await fetch("/_action/vote", { method: "POST", headers: { "X-Lingot-Module": "1" }, body: new URLSearchParams({ _csrf: h.dataset.lingotCsrf, id: "999" }) }); return [r.status, await r.json()]; })()`);
  eq(refused, [404, { error: { code: "not_found", field: "id" } }], "a refusal is JSON with its status");
});
// ---- X19 à X24 : rapport du testeur n° 65 (12 décembre 2026) ----
await test("X19 an empty star is an outline and a full star a solid shape, in the four themes, light and dark", async () => {
  ok(shown, "showcase served");
  const low = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/settings`));
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        await page.goto(sc("/settings"));
        const t = `${theme}${dark ? " dark" : ""}`;
        await page.eval(`document.querySelector("fieldset.ui-rating input[value='3']").click()`);
        // La forme : un contour (deux tracés, règle pair-impair) contre un aplat.
        const shapes = await page.eval(`(() => { const l = [...document.querySelectorAll("fieldset.ui-rating > label")]; const c = (e, p) => getComputedStyle(e, p).clipPath; const read = document.querySelector("p > .ui-rating-read");
          return [l.slice(0, 3).every((x) => !c(x, "::before").includes("evenodd")), l.slice(3).every((x) => c(x, "::before").includes("evenodd")), c(read, "::before").includes("evenodd"), c(read, "::after").startsWith("polygon(") && !c(read, "::after").includes("evenodd"), getComputedStyle(read).backgroundImage]; })()`);
        eq(shapes, [true, true, true, true, "none"], `${t}: chosen stars are solid, the others outlined; a read rating draws outlines under solid stars`);
        // Le contour se voit sur le fond : 3:1 au moins, mesuré sur ce qui est peint.
        const star = `[...document.querySelectorAll("fieldset.ui-rating > label")].at(-1)`;
        const read = `document.querySelector("p > .ui-rating-read")`;
        for (const [what, r] of [
          ["empty star to choose", await page.eval(ratioOf(`getComputedStyle(${star}, "::before").backgroundColor`, star))],
          ["empty star read", await page.eval(ratioOf(`getComputedStyle(${read}, "::before").backgroundColor`, read))],
          ["full star", await page.eval(ratioOf(`getComputedStyle(${star.replace("at(-1)", "at(0)")}, "::before").backgroundColor`, star))],
        ]) {
          if (r < 3) low.push(`${t} ${what} ${r}`);
        }
      }
    }
    // Sans la couleur (niveaux de gris), trois étoiles sur cinq ne sont pas cinq sur cinq : les pixels peints diffèrent.
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "dark" }] });
    await page.goto(sc(`/_lingot/theme/material?then=/settings`));
    const painted = async (n) => {
      await page.eval(`(() => { const e = document.querySelector("p > .ui-rating-read"); e.dataset.stars = "${n}"; e.scrollIntoView({ block: "center" }); })()`);
      const b = await page.eval(`(() => { const r = document.querySelector("p > .ui-rating-read").getBoundingClientRect(); return [r.x + scrollX, r.y + scrollY, r.width, r.height]; })()`);
      const shot = await page.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: b[0], y: b[1], width: b[2], height: b[3], scale: 1 } });
      return shot.data;
    };
    const [six, ten, none] = [await painted(6), await painted(10), await painted("")];
    ok(six !== ten && six !== none && ten !== none, "3 of 5, 5 of 5 and no rating are three drawings");
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "stars under 3:1");
});
await test("X20 a datetime-local field: created, reopened prefilled, changed, and the instant stored is right (Europe/Paris)", async () => {
  ok(events.proc, "events application served");
  const ev = (p) => `http://127.0.0.1:${events.port}${p}`;
  const stored = async () => (await (await fetch(ev("/api/events"))).json()).rows.map((r) => r.at);
  const send = async (form, value) => {
    const nav = page.once("Page.loadEventFired");
    await page.eval(`(() => { const f = document.querySelector("${form}"); const i = f.querySelector("[name=at]"); i.value = "${value}"; f.requestSubmit(); return i.value; })()`);
    await nav;
  };
  // (saisie, instant enregistré) : hiver, été, la veille et le jour de l'avance d'heure, la première des deux 02:30 d'octobre.
  const cases = [
    ["2027-01-12T10:00", "2027-01-12T09:00:00Z"],
    ["2027-07-14T21:30", "2027-07-14T19:30:00Z"],
    ["2027-03-28T01:59", "2027-03-28T00:59:00Z"],
    ["2027-03-28T03:00", "2027-03-28T01:00:00Z"],
    ["2027-10-31T02:30", "2027-10-31T00:30:00Z"],
    ["2027-10-31T03:15", "2027-10-31T02:15:00Z"],
  ];
  for (const [k, [typed, instant]] of cases.entries()) {
    await page.goto(ev("/events"));
    await send("#new", typed);
    eq((await stored()).at(-1), instant, `${typed} is stored as ${instant}`);
    await page.goto(ev(`/events/${k + 1}`));
    // Chrome vide un champ dont la valeur n'est pas de sa forme : une valeur lue est une valeur acceptée.
    eq(await page.eval(`["#edit [name=at]", "#day", "#hour"].map((q) => document.querySelector(q).value)`), [typed, typed.slice(0, 10), typed.slice(11)], `${typed}: the three fields are prefilled`);
    eq(await page.eval(`document.querySelector("#edit [name=at]").validity.valid`), true, "the prefilled value is valid");
    // Envoyé sans y toucher : le même instant.
    await send("#edit", typed);
    eq((await stored()).at(-1), instant, `${typed}: sent back untouched, the same instant`);
  }
  // Modifié : une heure et quart plus tard, lu dans le fuseau de l'application.
  await page.goto(ev("/events/2"));
  await page.focus("#edit [name=at]");
  await send("#edit", "2027-07-14T22:45");
  eq((await stored())[1], "2027-07-14T20:45:00Z", "the changed value is stored");
  await page.goto(ev("/events/2"));
  eq(await page.eval(`document.querySelector("#edit [name=at]").value`), "2027-07-14T22:45", "and shown again");
  // Des secondes enregistrées restent dans le champ.
  const made = await fetch(ev("/api/events"), { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ title: "s", at: "2027-01-12T09:00:30Z" }) });
  eq(made.status, 200, "an event with seconds, by the API");
  await page.goto(ev(`/events/${cases.length + 1}`));
  eq(await page.eval(`document.querySelector("#edit [name=at]").value`), "2027-01-12T10:00:30", "seconds are kept");
  // L'API reste stricte : la forme sans fuseau y est refusée, requête comme corps.
  eq([(await fetch(ev("/api/after?t=2027-01-12T10:00"))).status, (await fetch(ev("/api/after?t=2027-01-12T09:00:00Z"))).status], [400, 200], "the query of an API route reads RFC 3339 only");
  const body = await fetch(ev("/api/events"), { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ title: "s", at: "2027-01-12T10:00" }) });
  eq(body.status, 400, "and so does its JSON body");
});
await test("X21 from 641 to 900 px a +N link reads on one line, whole, and is named", async () => {
  ok(shown, "showcase served");
  const busy = await page.eval(dayAt(4));
  for (const width of [700, 768, 900, 1024]) {
    await edge(width, 900, async () => {
      await page.goto(sc(`/booking?day=${busy}&view=week`));
      const r = await page.eval(`(() => { const a = document.querySelector(".ui-scheduler-more > a"); a.scrollIntoView({ block: "center" }); const b = a.getBoundingClientRect(); const s = document.querySelector(".ui-scheduler").getBoundingClientRect();
        const range = document.createRange(); range.selectNodeContents(a); const lines = range.getClientRects().length; const text = range.getBoundingClientRect();
        return [getComputedStyle(document.querySelector(".ui-scheduler-grid")).display, a.textContent, lines, a.scrollWidth <= a.clientWidth + 1, text.left >= b.left - 1 && text.right <= b.right + 1, b.left >= s.left && b.right <= s.right, document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2) === a, /^\\+3, /.test(a.getAttribute("aria-label")), document.documentElement.scrollWidth <= document.documentElement.clientWidth]; })()`);
      eq(r, ["grid", "+3", 1, true, true, true, true, true, true], `at ${width} px: one line, not cut, inside the agenda, on top, named`);
    });
  }
});
await test("X22 a password meter follows a form reset; rows of the keyboard and runs are not strong", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`!!document.querySelector(".ui-password-strength")`, "the module drew the meter");
  const meter = `document.querySelector(".ui-password-strength").textContent`;
  const set = (v) => page.eval(`(() => { document.querySelector("input.ui-password").value = ${JSON.stringify(v)}; return ${meter}; })()`);
  eq(await set("correct horse battery staple"), "Strong", "a long sentence");
  for (const weak of ["12345678901234567890", "qwertyuiopasdfghjklz", "abcdefghijk1", "Password1234", "aaaaaaaaaaaaaaaaaaaaaaaa", "azertyuiop123456"]) {
    ok((await set(weak)) !== "Strong", `${weak} is not strong`);
  }
  eq(await set("kX9#mPq2vL7w"), "Strong", "twelve mixed characters, one pair in a row, stay strong");
  await page.eval(`document.querySelector("input.ui-password").form.reset()`);
  await until(`${meter} === ""`, "the meter is emptied by a form reset");
});
await test("X23 a one-time code reads the digits of any script, and no fraction", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/settings"));
  await until(`document.querySelectorAll(".ui-inputotp-slot").length === 6`, "six boxes");
  const i = `document.querySelector("input.ui-inputotp")`;
  const paste = (t) => page.eval(`(() => { const d = new DataTransfer(); d.setData("text", ${JSON.stringify(t)}); ${i}.dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); return ${i}.value; })()`);
  for (const [text, code] of [["१२३४५६", "123456"], ["๑๒๓๔๕๖", "123456"], ["１２３４５６", "123456"], ["١٢٣٤٥٦", "123456"], ["۱۲۳۴۵۶", "123456"], ["½¾", ""], ["Code १२३४५६ valid 10 min", "123456"]]) {
    eq(await paste(text), code, `${text} gives ${code || "nothing"}`);
  }
});
await test("X24 the header of the showcase: its title is whole at 320 px, and the link of the page is marked, in the four themes", async () => {
  ok(shown, "showcase served");
  const cut = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/settings`));
      for (const width of [320, 360, 480]) {
        await edge(width, 740, async () => {
          await page.goto(sc("/settings"));
          const r = await page.eval(`(() => { const s = document.querySelector("header a .truncate"); return [s.scrollWidth <= s.clientWidth, document.documentElement.scrollWidth <= document.documentElement.clientWidth]; })()`);
          if (!r[0] || !r[1]) cut.push(`${theme} ${width} ${r}`);
        });
      }
    }
  } finally {
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(cut, [], "titles cut or pages wider than the window");
  await edge(1280, 800, async () => {
    for (const [path, name] of [["/", "Overview"], ["/settings", "Settings"], ["/booking", "Dates"]]) {
      await page.goto(sc(path));
      eq(await page.eval(`["header nav", "dialog nav"].map((n) => [...document.querySelectorAll(n + " a[aria-current]")].map((a) => a.getAttribute("aria-current") + " " + a.textContent.trim()).join("|"))`), [`page ${name}`, `page ${name}`], `${path}: one current link in the header and one in the drawer`);
    }
    eq(await page.eval(`(() => { const [cur, other] = [document.querySelector("header nav a[aria-current]"), document.querySelector("header nav a:not([aria-current])")]; return Number(getComputedStyle(cur).fontWeight) > Number(getComputedStyle(other).fontWeight); })()`), true, "the current link is seen, by its weight");
  });
});
// ---- G : graphiques (`ui="chart"`, 14 décembre 2026), page `/charts` ----
// Le contraste d'une couleur peinte (`fill` ou `stroke`) contre le fond de
// la carte qui la porte.
const paintRatio = (el, prop) => `(() => {
  const lum = (c) => { const [r, g, b] = c.match(/[\\d.]+/g).slice(0, 3).map((v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const e = ${el};
  let bg = e.closest(".ui-card") || document.body;
  let back = getComputedStyle(bg).backgroundColor;
  if (/, 0\\)$/.test(back)) back = getComputedStyle(document.body).backgroundColor;
  const [a, b] = [lum(getComputedStyle(e)[${JSON.stringify(prop)}]), lum(back)];
  return Math.round(((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)) * 100) / 100;
})()`;
const chartOf = (id) => `document.querySelector("[aria-labelledby=${id}].ui-chart")`;
await test("G1 every chart of the showcase is drawn by the server: marks, legend, table, no script and no policy violation", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/charts"));
  const r = await page.eval(`(() => {
    const charts = [...document.querySelectorAll("figure.ui-chart")];
    return {
      charts: charts.length,
      drawn: charts.filter((c) => c.querySelector("svg rect, svg path")).length,
      tables: charts.filter((c) => c.querySelector("details.ui-chart-data table tbody tr")).length,
      empty: charts.filter((c) => c.querySelector(".ui-chart-empty")).map((c) => c.textContent.trim()),
      points: document.querySelectorAll("data").length,
      inline: document.querySelectorAll(".ui-chart [style], .ui-chart script, .ui-chart a").length,
      scripts: [...document.scripts].map((x) => x.src.split("/").pop().split(".")[0].replace(/-[0-9a-f]+$/, "")).join(","),
      sparks: [...document.querySelectorAll("span.ui-chart-sparkline")].map((x) => [x.getAttribute("role"), x.getBoundingClientRect().width > 30, x.querySelectorAll("path").length]),
      legends: [...document.querySelectorAll("[aria-labelledby=c-regions] .ui-chart-legend li")].map((l) => l.textContent),
      bars: document.querySelectorAll("[aria-labelledby=c-revenue] rect").length,
      thousand: document.querySelectorAll("[aria-labelledby=c-long] .ui-chart-dot").length,
      other: [...document.querySelectorAll("[aria-labelledby=c-langs] .ui-chart-legend li")].pop().textContent.trim(),
    };
  })()`);
  eq([r.charts, r.drawn, r.tables], [23, 22, 22], "23 charts, 22 drawn with their table");
  eq(r.empty, ["No sale recorded yet"], "the chart without row says so");
  eq([r.points, r.inline], [0, 0], "no <data> left, no inline style, script or link in a chart");
  ok(!/chart/.test(r.scripts), "no module for charts: " + r.scripts);
  eq(r.sparks, [["img", true, 2], ["img", true, 2]], "two sparklines, each a line and its last point");
  eq(r.legends, ["North", "South", "West"], "one legend entry per series");
  eq([r.bars, r.thousand], [12, 1000], "twelve bars; a thousand points where the bound is declared");
  eq(r.other, "Other 140 11%", "past the seventh part, the rest is grouped and named");
  eq(await page.eval(`window.__csp`), [], "content policy violations");
});
await test("G2 from 320 to 1600 px no label of a chart overlaps another, nothing leaves its card, the page does not scroll sideways", async () => {
  ok(shown, "showcase served");
  const faults = `(() => {
    const out = [];
    const vis = (t) => t.checkVisibility() && getComputedStyle(t).display !== "none";
    for (const c of document.querySelectorAll("figure.ui-chart")) {
      const name = c.getAttribute("aria-labelledby");
      const box = (c.closest(".ui-card") || c).getBoundingClientRect();
      const xs = [...c.querySelectorAll("text.ui-chart-x")].filter(vis).map((t) => t.getBoundingClientRect()).sort((a, b) => a.left - b.left);
      xs.forEach((r, i) => { if (i && r.left < xs[i - 1].right + 2) out.push(name + " x labels touch at " + Math.round(r.left)); });
      const plot = c.querySelector(".ui-chart-body .ui-chart-plot");
      if (plot && !xs.length) out.push(name + " has no x label");
      const ys = [...c.querySelectorAll(".ui-chart-axis text")].map((t) => t.getBoundingClientRect()).sort((a, b) => a.top - b.top);
      ys.forEach((r, i) => { if (i && r.top < ys[i - 1].bottom - 1) out.push(name + " y labels touch"); });
      for (const t of [...c.querySelectorAll("text, rect, .ui-chart-legend li")].filter(vis)) {
        const r = t.getBoundingClientRect();
        if (r.width && (r.left < box.left - 1 || r.right > box.right + 1)) { out.push(name + " " + t.tagName + " leaves its card: " + Math.round(r.left) + ".." + Math.round(r.right) + " of " + Math.round(box.left) + ".." + Math.round(box.right)); break; }
      }
      const rows = [...c.querySelectorAll("text.ui-chart-label")].map((t) => [t.getBoundingClientRect(), t.nextElementSibling]).filter((p) => p[1] && p[1].classList.contains("ui-chart-value"));
      for (const [l, v] of rows) if (l.right > v.getBoundingClientRect().left - 2) { out.push(name + " label over its value"); break; }
    }
    if (document.documentElement.scrollWidth > document.documentElement.clientWidth) out.push("page scrolls sideways");
    return out;
  })()`;
  const shownLabels = `document.querySelectorAll("[aria-labelledby=c-revenue] text.ui-chart-x").length - [...document.querySelectorAll("[aria-labelledby=c-revenue] text.ui-chart-x")].filter((t) => getComputedStyle(t).display === "none").length`;
  const counts = [];
  for (const width of [320, 360, 480, 768, 1024, 1280, 1600]) {
    await edge(width, 900, async () => {
      await page.goto(sc("/charts"));
      eq(await page.eval(faults), [], `at ${width} px`);
      counts.push(await page.eval(shownLabels));
    });
  }
  ok(counts[0] >= 3 && counts[0] < 12 && Math.max(...counts) === 12, "more labels where there is room: " + counts.join(","));
});
await test("G3 a chart is named, its drawing is hidden from a screen reader and its table is read and opened with the keyboard", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/charts"));
  eq(await page.name("[aria-labelledby=c-result].ui-chart"), { role: "figure", name: "Result by quarter" }, "a figure, named by its heading");
  eq(await page.eval(`${chartOf("c-result")}.getAttribute("aria-describedby")`), "c-result-about", "its description is kept");
  eq(await page.name("span.ui-chart-sparkline"), { role: "image", name: "Revenue over twelve months, rising" }, "a sparkline is an image with a text");
  eq(await page.eval(`[...document.querySelectorAll(".ui-chart svg")].every((s) => s.closest("[aria-hidden=true]"))`), true, "every drawing is hidden: the table says the same");
  const t = `${chartOf("c-result")}.querySelector("details")`;
  eq(await page.eval(`[${t}.open, ${t}.querySelector("summary").textContent]`), [false, "Data"], "closed at first");
  await page.eval(`${t}.querySelector("summary").focus()`);
  eq(await page.eval(`getComputedStyle(document.activeElement).outlineStyle`), "solid", "the focus of the summary shows");
  await page.key("Enter");
  const table = await page.eval(`(() => { const d = ${t}; const rows = [...d.querySelectorAll("tbody tr")].map((r) => [...r.cells].map((c) => c.textContent).join("|"));
    return { open: d.open, caption: d.querySelector("caption").textContent, head: [...d.querySelectorAll("thead th")].map((h) => h.textContent + ":" + h.scope).join(" "), rows, scoped: [...d.querySelectorAll("tbody th")].every((h) => h.scope === "row") }; })()`);
  eq([table.open, table.caption, table.head, table.scoped], [true, "Result", "Quarter:col Products:col Services:col Licences:col", true], "Enter opens a table with headers");
  eq(table.rows, ["Q1|1,200.00|-450.00|300.00", "Q2|900.00|-800.00|150.00", "Q3|-300.00|-200.00|500.00", "Q4|1,600.00|250.00|-120.00"], "every value, negative ones too");
  // Le texte venu des données est du texte, sur l'axe, dans l'infobulle et
  // dans la table.
  const esc = await page.eval(`(() => { const c = ${chartOf("c-pages")}; return [c.querySelectorAll("b, img, script").length, [...c.querySelectorAll("text.ui-chart-label")].pop().textContent, [...c.querySelectorAll("title")].pop().textContent, [...c.querySelectorAll("tbody th")].pop().textContent]; })()`);
  eq(esc, [0, 'Écart <b>&amp; "quotes"', 'Écart <b>&amp; "quotes": 12', 'Écart <b>&amp; "quotes"'], "markup in the data is shown, not run");
});
await test("G4 a mark says its value on hover without script, and grows under the pointer", async () => {
  ok(shown, "showcase served");
  await edge(1280, 900, async () => {
    await page.goto(sc("/charts"));
    const titles = await page.eval(`(() => { const q = (id, sel) => ${"document.querySelector(`[aria-labelledby=${id}].ui-chart ${sel}`)"}; return [q("c-revenue", "rect title").textContent, q("c-regions", "rect title").textContent, q("c-load", ".ui-chart-dot title").textContent, q("c-browsers", ".ui-chart-slices path title").textContent, q("c-huge", "rect title").textContent, q("c-tiny", ".ui-chart-dot title").textContent, q("c-fr", "rect title").textContent.replace(/[  ]/g, " ")]; })()`);
    ok(/^January 1, 2026: \d\d,\d{3}\.\d\d$/.test(titles[0]), "a bar: " + titles[0]);
    ok(/^North · January 1, 2026: \d+$/.test(titles[1]), "a bar of a series: " + titles[1]);
    ok(/^December 12, 2026 at 12:00 AM: 0\.\d{6}$/.test(titles[2]), "a point at an hour: " + titles[2]);
    eq(titles[3], "Chrome: 6,510 (69%)", "a part of a pie");
    eq([titles[4], titles[5]], ["2022: 812,000,000,000", "T1: 0.000012"], "very large and very small numbers, exact");
    ok(/^1 janvier 2026: \d\d \d{3},\d\d$/.test(titles[6]), "in French: " + titles[6]);
    const axes = await page.eval(`["c-huge", "c-tiny", "c-fr", "c-result"].map((id) => [...document.querySelectorAll("[aria-labelledby=" + id + "] .ui-chart-axis text")].map((t) => t.textContent.replace(/ /g, " ")).join(" "))`);
    eq(axes, ["0 1T 2T 3T", "0.000010 0.000015 0.000020 0.000025", "0 20 k 40 k 60 k", "-1,000 0 1,000 2,000"], "round ticks, short on a large scale, with a zero line under negative values");
    const hover = async (dot, prop) => {
      await page.eval(`${dot}.scrollIntoView({ block: "center" })`);
      await page.move(1, 1);
      const before = await page.eval(`getComputedStyle(${dot})[${JSON.stringify(prop)}]`);
      const [x, y] = await page.eval(`(() => { const r = ${dot}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      await page.move(x, y);
      const over = await page.eval(`[getComputedStyle(${dot})[${JSON.stringify(prop)}], ${dot}.matches(":hover")]`);
      await page.move(1, 1);
      return [before, ...over];
    };
    const dot = `${chartOf("c-tiny")}.querySelector(".ui-chart-dot")`;
    eq(await hover(dot, "strokeWidth"), ["6px", "12px", true], "a shown point grows under the pointer");
    // Au-delà de trente points, aucun n'est montré : chacun paraît au survol.
    const hit = `${chartOf("c-load")}.querySelectorAll(".ui-chart-dot")[5]`;
    eq(await page.eval(`[getComputedStyle(${hit}).strokeWidth, getComputedStyle(${hit}).pointerEvents]`), ["12px", "stroke"], "a hidden point keeps a hover target of 12 px");
    eq(await hover(hit, "strokeOpacity"), ["0", "1", true], "a hidden point shows under the pointer");
    // Un point reste rond dans un dessin étiré : un trait de longueur nulle,
    // à bout rond, dont l'épaisseur ne suit pas l'étirement.
    eq(await page.eval(`[getComputedStyle(${dot}).strokeLinecap, getComputedStyle(${dot}).vectorEffect, ${dot}.getTotalLength()]`), ["round", "non-scaling-stroke", 0], "a round point");
  });
});
await test("G5 in the four themes, light and dark: axis texts at 4.5:1, every series color at 3:1, lines told apart by their dashes", async () => {
  ok(shown, "showcase served");
  const low = [];
  try {
    for (const theme of ["aura", "lara", "material", "nora"]) {
      await page.goto(sc(`/_lingot/theme/${theme}?then=/charts`));
      for (const dark of [false, true]) {
        await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
        const t = `${theme}${dark ? " dark" : ""}`;
        await page.goto(sc("/charts"));
        for (const [what, el, prop, min] of [
          ["axis value", `document.querySelector(".ui-chart-axis text")`, "fill", 4.5],
          ["axis label", `document.querySelector("text.ui-chart-x")`, "fill", 4.5],
          ["bar label", `document.querySelector("text.ui-chart-label")`, "fill", 4.5],
          ["bar value", `document.querySelector("text.ui-chart-value")`, "fill", 4.5],
          ["legend", `document.querySelector(".ui-chart-legend li")`, "color", 4.5],
          ["legend share", `document.querySelector(".ui-chart-legend small")`, "color", 4.5],
          ["table title", `document.querySelector(".ui-chart-data summary")`, "color", 4.5],
          ["empty text", `document.querySelector(".ui-chart-empty")`, "color", 4.5],
          ["total", `document.querySelector("text.ui-chart-total")`, "fill", 4.5],
          ["one series", `document.querySelector("[aria-labelledby=c-revenue] rect")`, "fill", 3],
          ["baseline", `document.querySelector(".ui-chart-base")`, "stroke", 3],
          ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) => [`series ${n}`, `document.querySelector("[aria-labelledby=c-langs] .ui-chart-slices .ui-chart-s${n}")`, "fill", 3]),
          ...[1, 2, 3].map((n) => [`line ${n}`, `document.querySelector("[aria-labelledby=c-visits] .ui-chart-path.ui-chart-s${n}")`, "stroke", 3]),
        ]) {
          const r = await page.eval(paintRatio(el, prop));
          if (r < min) low.push(`${t} ${what} ${r}`);
        }
        const dashes = await page.eval(`[1, 2, 3].map((n) => getComputedStyle(document.querySelector("[aria-labelledby=c-visits] .ui-chart-path.ui-chart-s" + n)).strokeDasharray)`);
        if (new Set(dashes).size !== 3) low.push(`${t} dashes ${dashes.join("/")}`);
        const fills = await page.eval(`[1, 2, 3, 4, 5, 6, 7, 8].map((n) => getComputedStyle(document.querySelector("[aria-labelledby=c-langs] .ui-chart-slices .ui-chart-s" + n)).fill)`);
        if (new Set(fills).size !== 8) low.push(`${t} colors ${fills.join("/")}`);
      }
    }
  } finally {
    await page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await page.goto(sc(`/_lingot/theme/aura?then=/`));
  }
  eq(low, [], "contrasts too low, or series that look the same");
});
await test("G6 a chart in a lingot-live zone is redrawn when another visitor writes, without reloading the page", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/charts"));
  const live = `document.querySelector("[lingot-live] .ui-chart")`;
  const votes = `(() => { const c = ${live}; const l = [...c.querySelectorAll("text.ui-chart-label")].find((t) => t.textContent === "Nora"); return [Number(l.nextElementSibling.textContent), c.querySelectorAll("rect").length, [...c.querySelectorAll("tbody tr")].find((r) => r.cells[0].textContent === "Nora").cells[1].textContent]; })()`;
  const before = await page.eval(votes);
  eq([before[1], String(before[0])], [4, before[2]], "four bars; the table says the same number");
  await page.eval(`window.__mark = 1; ${live}.querySelector("details").open = true`);
  // Un autre visiteur vote : la même requête que le formulaire, hors de la page.
  const form = `[...document.querySelectorAll("form[action='/_action/vote'], form")].find((f) => f.textContent.includes("Vote Nora"))`;
  const status = await page.eval(`fetch(${form}.action, { method: "POST", body: new URLSearchParams(new FormData(${form})), redirect: "manual" }).then((r) => r.status || r.type)`);
  ok([200, 303, "opaqueredirect"].includes(status), "the vote is taken: " + status);
  await until(`${votes}[0] === ${before[0] + 1}`, "the bar of Nora grew", 8000);
  const after = await page.eval(votes);
  eq([after[1], after[2]], [4, String(before[0] + 1)], "redrawn whole: bars and table");
  eq(await page.eval(`[window.__mark, window.__csp.length]`), [1, 0], "no reload, no policy violation");
});
await test("G7 printed, a chart keeps its colors and stays in one piece; forced colors outline its marks", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/charts"));
  try {
    await page.send("Emulation.setEmulatedMedia", { media: "print" });
    const c = chartOf("c-regions");
    eq(await page.eval(`[getComputedStyle(${c}).printColorAdjust, getComputedStyle(${c}).breakInside, getComputedStyle(${c}.querySelector("summary")).display, getComputedStyle(${c}.querySelector("rect")).fill !== "none", ${c}.querySelector("svg.ui-chart-plot").getBoundingClientRect().width > 100]`), ["exact", "avoid", "none", true, true], "print: exact colors, no break inside, no closed table title");
    await page.send("Emulation.setEmulatedMedia", { media: "", features: [{ name: "forced-colors", value: "active" }] });
    eq(await page.eval(`getComputedStyle(${c}.querySelector("rect")).strokeWidth`), "1px", "forced colors: each bar has an outline");
  } finally {
    await page.send("Emulation.setEmulatedMedia", { media: "", features: [{ name: "forced-colors", value: "none" }, { name: "prefers-color-scheme", value: "light" }] });
  }
});
// Rapport n° 69 (A-M1) : un graphique a une largeur à lui là où son parent
// ne lui en donne pas. Avant, un conteneur de requêtes (`container-type`)
// lui donnait une largeur propre nulle : 0 px dans une rangée, 12 px dans
// une cellule.
await test("G8 a chart keeps a width of its own in a flex row, in a table cell and in an inline block, and never widens the page", async () => {
  ok(shown, "showcase served");
  const side = `(() => {
    const card = document.querySelector("[aria-labelledby=c-side]");
    const w = (e) => Math.round(e.getBoundingClientRect().width);
    const [a, b] = [...card.querySelectorAll(".flex-wrap > .ui-chart")];
    const cell = card.querySelector("td .ui-chart");
    // Le même graphique, posé un instant dans un bloc en ligne et dans une
    // rangée qui ne passe pas à la ligne : sa largeur propre, sans la page.
    const probe = (display, n) => { const d = document.createElement("div"); d.style.display = display; for (let i = 0; i < n; i++) d.append(a.cloneNode(true)); const block = document.createElement("div"); block.append(d); card.append(block); const r = [...d.children].map(w); block.remove(); return r; };
    return {
      row: [w(a), w(b)], same: Math.abs(a.getBoundingClientRect().top - b.getBoundingClientRect().top) < 2,
      cell: w(cell), plot: w(cell.querySelector(".ui-chart-plot")),
      inline: probe("inline-block", 1), nowrap: probe("flex", 2),
      bars: [...a.querySelectorAll("rect")].filter((r) => r.getBoundingClientRect().width >= 2).length,
      inner: w(card) - 2 * parseFloat(getComputedStyle(card).paddingLeft),
      wide: document.documentElement.scrollWidth > document.documentElement.clientWidth,
    };
  })()`;
  await edge(1280, 900, async () => {
    await page.goto(sc("/charts"));
    const r = await page.eval(side);
    ok(r.same && r.row[0] > 320 && r.row[1] > 320, "two charts share the row: " + r.row);
    ok(Math.abs(r.row[0] - r.row[1]) <= 1, "in equal parts: " + r.row);
    eq([r.cell, r.inline], [320, [320]], "20rem in a cell of an auto table and in an inline block");
    ok(r.plot > 250, "the drawing has the width of its chart: " + r.plot);
    ok(r.nowrap[0] > 320 && r.nowrap[0] === r.nowrap[1] && r.nowrap[0] + r.nowrap[1] <= r.inner + 1, "a row that does not wrap shares its width too: " + r.nowrap);
    eq([r.bars, r.wide], [12, false], "twelve bars one can see; the page is not wider than the window");
  });
  for (const width of [320, 768]) {
    await edge(width, 900, async () => {
      await page.goto(sc("/charts"));
      const r = await page.eval(side);
      ok(!r.wide, `at ${width} px the page does not scroll sideways`);
      ok(r.row.every((x) => x >= Math.min(r.inner, 320) - 1 && x <= r.inner + 1), `at ${width} px each chart of the row fits its card: ${r.row} in ${r.inner}`);
      ok(r.inline[0] <= r.inner + 1 && r.inline[0] >= Math.min(r.inner, 320) - 1, `at ${width} px the inline block shrinks to its card: ${r.inline} in ${r.inner}`);
      if (width === 320) ok(!r.same, "on a narrow screen the second chart wraps under the first");
    });
  }
});
// Rapport n° 70 (B-m1, B-m2) : quatre graphiques dans une rangée sans
// retour à la ligne, sur un écran de 320 px. Avant, le disque d'un camembert
// gardait ses 176 px et sortait de la page, et un sparkline posé dans une
// rangée `flex` s'étirait sur toute la place libre.
await test("G10 four charts in a row that does not wrap fit a 320 px screen, pie included, and a sparkline keeps its shape in a flex row", async () => {
  ok(shown, "showcase served");
  const row = `(() => {
    const pick = (c) => document.querySelector("figure.ui-chart." + c);
    const kinds = ["ui-chart-bar", "ui-chart-line", "ui-chart-area", "ui-chart-pie"].map(pick);
    const spark = document.querySelector("span.ui-chart-sparkline");
    if (kinds.some((k) => !k) || !spark) return { missing: true };
    const d = document.createElement("div");
    d.style.cssText = "display:flex;flex-wrap:nowrap;gap:0.5rem";
    for (const k of kinds) d.append(k.cloneNode(true));
    const mix = document.createElement("div");
    mix.style.cssText = "display:flex;gap:1rem;align-items:center";
    const p = document.createElement("p"); p.textContent = "Label"; p.style.flex = "none";
    mix.append(p, spark.cloneNode(true));
    document.body.append(d, mix);
    const box = (e) => e.getBoundingClientRect();
    const figs = [...d.children].map(box);
    const inside = (f, e) => { const r = box(e); return r.width === 0 || (r.left >= f.left - 1 && r.right <= f.right + 1); };
    const r = {
      wide: document.documentElement.scrollWidth > document.documentElement.clientWidth,
      widths: figs.map((f) => Math.round(f.width)),
      apart: figs.every((f, i) => i === 0 || f.left >= figs[i - 1].right - 1),
      held: [...d.children].every((fig, i) => [...fig.querySelectorAll("svg, .ui-chart-legend, .ui-chart-legend > li, .ui-chart-data > summary")].every((e) => inside(figs[i], e))),
      disc: (() => { const s = box(d.lastElementChild.querySelector(".ui-chart-round > svg")); return [Math.round(s.width), Math.round(s.height)]; })(),
      spark: (() => { const s = box(mix.lastElementChild); return [Math.round(s.width), Math.round(s.height)]; })(),
    };
    d.remove(); mix.remove();
    return r;
  })()`;
  await edge(320, 900, async () => {
    await page.goto(sc("/charts"));
    const r = await page.eval(row);
    ok(!r.missing, "the showcase has a bar, a line, an area, a pie and a sparkline");
    ok(!r.wide, "at 320 px the page does not scroll sideways");
    ok(r.apart && r.held, "no chart, legend or disc leaves its figure: " + r.widths);
    ok(Math.max(...r.widths) - Math.min(...r.widths) <= 1, "the four figures share the row in equal parts: " + r.widths);
    ok(r.disc[0] === r.disc[1] && r.disc[0] <= r.widths[3], "the disc shrinks with its figure and stays round: " + r.disc);
  });
  await edge(1280, 900, async () => {
    await page.goto(sc("/charts"));
    const r = await page.eval(row);
    eq(r.spark[0], 80, "a sparkline keeps its 5rem in a flex row");
    eq(r.disc, [176, 176], "with room, the disc has its 11rem");
  });
});
// Rapport n° 69 (A-m12) : la zone tenue à jour est réécrite entière ; la
// table qu'un lecteur a ouverte reste ouverte, et le focus reste sur son
// titre.
await test("G9 a chart redrawn in a lingot-live zone keeps its data table open and the focus on its title", async () => {
  ok(shown, "showcase served");
  await page.goto(sc("/charts"));
  const live = `document.querySelector("[lingot-live] .ui-chart")`;
  const nora = `Number([...${live}.querySelectorAll("tbody tr")].find((r) => r.cells[0].textContent === "Nora").cells[1].textContent)`;
  const before = await page.eval(nora);
  await page.eval(`(() => { const d = ${live}.querySelector("details"); d.open = true; d.querySelector("summary").focus(); d.__old = 1; })()`);
  eq(await page.eval(`document.activeElement.tagName`), "SUMMARY", "the title of the table has the focus");
  const form = `[...document.querySelectorAll("form")].find((f) => f.textContent.includes("Vote Nora"))`;
  await page.eval(`fetch(${form}.action, { method: "POST", body: new URLSearchParams(new FormData(${form})), redirect: "manual" }).then((r) => r.status)`);
  await until(`${nora} === ${before + 1}`, "the table of the chart is rewritten", 8000);
  const r = await page.eval(`(() => { const d = ${live}.querySelector("details"); return [d.__old === undefined, d.open, document.activeElement === d.querySelector("summary"), d.querySelector("table").getBoundingClientRect().height > 20]; })()`);
  eq(r, [true, true, true, true], "a new element, still open, focus on its title, table shown");
});
await page.send("Page.removeScriptToEvaluateOnNewDocument", { identifier: cspWatch.identifier });

if (events.proc) {
  events.proc.kill();
  await new Promise((r) => (events.proc.exitCode !== null ? r() : events.proc.on("exit", r)));
}
rmSync(events.dir, { recursive: true, force: true });
if (shown) {
  shown.kill();
  await new Promise((r) => (shown.exitCode !== null ? r() : shown.on("exit", r)));
}
rmSync(showcase.dir, { recursive: true, force: true });

page.close();
chrome.close();
server.kill();
await new Promise((r) => (server.exitCode !== null ? r() : server.on("exit", r)));
rmSync(dir, { recursive: true, force: true });
const failed = results.filter((r) => !r[1]);
console.log(`\n${results.length - failed.length} passed, ${failed.length} failed`);
process.exit(failed.length ? 1 : 0);
