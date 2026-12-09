// Un client minimal du protocole DevTools de Chrome, sans dépendance npm :
// le WebSocket de Node 22 suffit. Sert aux tests navigateur des composants
// (`run.mjs`).
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export async function launch() {
  const bin = process.env.CHROME || "google-chrome";
  const profile = mkdtempSync(join(tmpdir(), "lingot-chrome-"));
  const proc = spawn(
    bin,
    [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${profile}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-extensions",
      "--lang=en-US",
      "about:blank",
    ],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  const ws = await new Promise((resolve, reject) => {
    let err = "";
    const t = setTimeout(() => reject(new Error("Chrome did not start: " + err)), 15000);
    proc.stderr.on("data", (d) => {
      err += d;
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(err);
      if (m) {
        clearTimeout(t);
        resolve(m[1]);
      }
    });
    proc.on("exit", (c) => reject(new Error("Chrome exited " + c + ": " + err)));
  });
  const port = new URL(ws).port;
  return {
    port,
    async page() {
      const r = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: "PUT" });
      const info = await r.json();
      return Page.open(info.webSocketDebuggerUrl);
    },
    close() {
      proc.kill();
      try {
        rmSync(profile, { recursive: true, force: true });
      } catch {}
    },
  };
}

export class Page {
  static async open(url) {
    const p = new Page();
    p.ws = new WebSocket(url);
    p.id = 0;
    p.waiting = new Map();
    p.listeners = [];
    await new Promise((res, rej) => {
      p.ws.onopen = res;
      p.ws.onerror = rej;
    });
    p.ws.onmessage = (m) => {
      const msg = JSON.parse(m.data);
      if (msg.id && p.waiting.has(msg.id)) {
        const { resolve, reject } = p.waiting.get(msg.id);
        p.waiting.delete(msg.id);
        if (msg.error) reject(new Error(JSON.stringify(msg.error)));
        else resolve(msg.result);
      } else if (msg.method) {
        for (const l of p.listeners) l(msg);
      }
    };
    await p.send("Page.enable");
    await p.send("Runtime.enable");
    return p;
  }

  send(method, params = {}) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }

  once(method, timeout = 10000) {
    return new Promise((resolve, reject) => {
      const t = setTimeout(() => reject(new Error("timeout waiting for " + method)), timeout);
      const l = (msg) => {
        if (msg.method === method) {
          clearTimeout(t);
          this.listeners = this.listeners.filter((x) => x !== l);
          resolve(msg.params);
        }
      };
      this.listeners.push(l);
    });
  }

  async goto(url) {
    const loaded = this.once("Page.loadEventFired");
    await this.send("Page.navigate", { url });
    await loaded;
  }

  /// Évalue une expression (ou une fonction asynchrone écrite en texte) dans
  /// la page et rend sa valeur.
  async eval(expr) {
    const r = await this.send("Runtime.evaluate", {
      expression: expr,
      awaitPromise: true,
      returnByValue: true,
      userGesture: true,
    });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }

  async focus(selector) {
    await this.eval(`document.querySelector(${JSON.stringify(selector)}).focus()`);
  }

  async type(text) {
    for (const ch of text) {
      await this.send("Input.dispatchKeyEvent", { type: "keyDown", key: ch, text: ch, unmodifiedText: ch });
      await this.send("Input.dispatchKeyEvent", { type: "keyUp", key: ch });
    }
  }

  async key(key, extra = {}) {
    const codes = {
      Tab: 9,
      Enter: 13,
      Escape: 27,
      ArrowDown: 40,
      ArrowUp: 38,
      ArrowLeft: 37,
      ArrowRight: 39,
      PageDown: 34,
      PageUp: 33,
      Home: 36,
      End: 35,
      Backspace: 8,
    };
    const base = { key, code: key, windowsVirtualKeyCode: codes[key], nativeVirtualKeyCode: codes[key], ...extra };
    const text = key === "Enter" ? { text: "\r", unmodifiedText: "\r" } : {};
    await this.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
    if (text.text) await this.send("Input.dispatchKeyEvent", { type: "char", ...base, ...text });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  }

  async click(x, y) {
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  }

  async move(x, y) {
    await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
  }

  /// Centre de la boîte d'un élément.
  async center(selector) {
    return this.eval(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  }

  async clickOn(selector) {
    const [x, y] = await this.center(selector);
    await this.click(x, y);
  }

  /// Nom accessible calculé par Chrome.
  async name(selector) {
    const { root } = await this.send("DOM.getDocument", { depth: 0 });
    const { nodeId } = await this.send("DOM.querySelector", { nodeId: root.nodeId, selector });
    const { nodes } = await this.send("Accessibility.getPartialAXTree", { nodeId, fetchRelatives: false });
    const n = nodes.find((x) => !x.ignored) || nodes[0];
    return { role: n.role?.value, name: n.name?.value };
  }

  /// Attend que la page ait peint (deux images).
  async settle() {
    await this.eval("new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))");
  }

  close() {
    this.ws.close();
  }
}
