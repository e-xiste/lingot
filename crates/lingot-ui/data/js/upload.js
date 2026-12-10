// Lingot, envoi direct au seau : le fichier d'un formulaire part vers le
// seau par une adresse signée, le formulaire ne porte plus qu'un jeton.
// Tout échec rend la main à l'envoi ordinaire, que le serveur relaie.
const H = "X-Lingot-Upload";
const busy = new WeakSet();
const pass = new WeakSet();

function bar(x, file) {
  const p = document.createElement("progress");
  p.max = 1;
  p.value = 0;
  p.setAttribute("aria-label", file.name);
  x.after(p);
  return p;
}

const put = (url, file, p) =>
  new Promise((ok, ko) => {
    const r = new XMLHttpRequest();
    r.open("PUT", url);
    r.setRequestHeader("Content-Type", "application/octet-stream");
    r.upload.onprogress = (e) => (p.value = e.total ? e.loaded / e.total : 0);
    r.onload = () => (r.status >= 200 && r.status < 300 ? ok() : ko());
    r.onerror = r.onabort = ko;
    r.send(file);
  });

// Admission par le serveur (règle, taille, quota), envoi, puis jeton.
async function direct(f, x) {
  const file = x.files[0];
  const body = new URLSearchParams();
  for (const [k, v] of new FormData(f)) if (typeof v === "string") body.append(k, v);
  body.set("_upload", x.name);
  body.set("_upload_size", file.size);
  body.set("_upload_name", file.name);
  const r = await fetch(f.action, { method: "POST", headers: { [H]: "1" }, body, credentials: "same-origin" });
  if (!r.ok) return;
  const a = await r.json();
  if (a.url) {
    const p = bar(x, file);
    try {
      await put(a.url, file, p);
    } finally {
      p.remove();
    }
  }
  const h = document.createElement("input");
  h.type = "hidden";
  h.name = x.name;
  h.value = a.token;
  x.disabled = true;
  x.after(h);
}

document.addEventListener(
  "submit",
  (e) => {
    const f = e.target;
    if (pass.delete(f)) return;
    const stop = () => (e.preventDefault(), e.stopImmediatePropagation());
    if (busy.has(f)) return stop();
    if (f.enctype !== "multipart/form-data" || !(f.getAttribute("action") || "").startsWith("/_action/")) return;
    const files = [...f.querySelectorAll("input[type=file][name]")].filter((x) => !x.disabled && x.files.length === 1);
    if (!files.length) return;
    stop();
    busy.add(f);
    f.setAttribute("aria-busy", "true");
    const sub = e.submitter;
    Promise.all(files.map((x) => direct(f, x).catch(() => {}))).then(() => {
      busy.delete(f);
      f.removeAttribute("aria-busy");
      pass.add(f);
      f.requestSubmit(sub);
      pass.delete(f);
    });
  },
  true,
);
