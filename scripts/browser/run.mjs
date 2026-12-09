// Tests navigateur des composants d'interface (rapport n° 47) : la liste
// filtrée (module `combobox`), l'infobulle, les onglets. Reproductibles :
// Chrome sans tête piloté par le protocole DevTools (cdp.mjs), aucune
// dépendance npm.
//
//   cargo build --release -p lingot-cli
//   node scripts/browser/run.mjs [binaire] [--port 8104] [--only motif]
//
// Le script copie `scripts/browser/app` dans un dossier temporaire, y écrit
// la page de 5 000 options et l'option longue, lance `lingot serve` sur le
// port choisi, joue les tests, arrête le serveur par son PID et efface la
// copie. Code de sortie : 0 si tout passe.
import { spawn } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
const bin = resolve(args[0] || join(here, "../../target/release/lingot"));
const base = `http://127.0.0.1:${port}`;

// ---- L'application, copiée et complétée ----
const dir = mkdtempSync(join(tmpdir(), "lingot-browser-"));
cpSync(join(here, "app"), dir, { recursive: true });
const toml = join(dir, "lingot.toml");
writeFileSync(toml, readFileSync(toml, "utf8").replace(/port = \d+/, `port = ${port}`));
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

const server = spawn(bin, ["serve", dir], { stdio: ["ignore", "pipe", "pipe"] });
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

page.close();
chrome.close();
server.kill();
await new Promise((r) => (server.exitCode !== null ? r() : server.on("exit", r)));
rmSync(dir, { recursive: true, force: true });
const failed = results.filter((r) => !r[1]);
console.log(`\n${results.length - failed.length} passed, ${failed.length} failed`);
process.exit(failed.length ? 1 : 0);
