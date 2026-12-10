// Test navigateur de l'envoi direct au seau (refonte du stockage, 10
// décembre 2026) : le module `upload` dans un vrai Chrome, contre un seau
// MinIO local. Sans dépendance npm (cdp.mjs).
//
//   docker run -d --rm --name lingot-s3 -p 127.0.0.1:8102:9000 \
//     -e MINIO_ROOT_USER=lingottest -e MINIO_ROOT_PASSWORD=lingottestsecret \
//     cgr.dev/chainguard/minio server /data
//   node scripts/browser/upload.mjs [binaire] [--port 8104] [--s3 http://localhost:8102]
//
// Le script écrit une application dans un dossier temporaire, la sert sur
// le port choisi, s'inscrit, choisit un fichier de 3 Mo dans le formulaire
// et l'envoie ; puis il coupe JavaScript et recommence (repli par le
// serveur). Le seau `lingot-test` doit exister (les essais Rust le créent :
// `LINGOT_TEST_S3=... cargo test -p lingot-web --test storage_direct`).
// Arrête le serveur par son PID. Code de sortie : 0 si tout passe.
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createHash, randomBytes } from "node:crypto";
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
const s3 = opt("--s3", "http://localhost:8102");
const bin = resolve(args[0] || join(here, "../../target/release/lingot"));
const base = `http://localhost:${port}`;

const dir = mkdtempSync(join(tmpdir(), "lingot-upload-"));
mkdirSync(join(dir, "app/templates"), { recursive: true });
writeFileSync(
  join(dir, "app/lingot.toml"),
  `name = "upload"
[server]
port = ${port}
[auth]
login_page = "/login"
password_min_length = 8
[data]
path = "data/u.redb"
[uploads]
max_file_bytes = 16777216
[storage]
backend = "s3"
endpoint = "${s3}"
region = "us-east-1"
bucket = "lingot-test"
prefix = "browser-${process.pid}/"
access_key = "S3_ACCESS"
secret_key = "S3_SECRET"
`,
);
writeFileSync(
  join(dir, "app/app.lingot"),
  `table docs (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  doc file not null
);
action add(title text, doc file) as begin insert into docs (owner, title, doc) values (session.user_id, :title, :doc); end;
policy add: authenticated;
view mine() as select d.id, d.title, file_name(d.doc) as name, file_size(d.doc) as size from docs d where d.owner = session.user_id order by d.id limit 100;
policy mine: authenticated;
view doc_file(id id) returns one as select d.doc from docs d where d.id = :id;
policy doc_file: exists (select 1 from docs d where d.id = :id and d.owner = session.user_id);
download "/docs/{id}" (id id) from doc_file(id => :id);
page "/login" () render "login.html";
page "/signup" () render "signup.html";
page "/" () authenticated load docs = mine() render "home.html";
`,
);
const form = (action) =>
  `<html lang="en"><head><title>t</title></head><body><form lingot-action="${action}"><input name="email"><input name="password" type="password"><button>ok</button></form></body></html>`;
writeFileSync(join(dir, "app/templates/login.html"), form("auth_login"));
writeFileSync(join(dir, "app/templates/signup.html"), form("auth_signup"));
writeFileSync(
  join(dir, "app/templates/home.html"),
  `<html lang="en"><head><title>t</title></head><body><p id="err">{{request.error}}</p><ul>{{#each docs.rows as d}}<li data-id="{{d.id}}">{{d.title}} {{d.name}} {{d.size}}</li>{{/each}}</ul><form lingot-action="add"><input name="title"><input type="file" name="doc"><button id="go">send</button></form></body></html>`,
);
const content = randomBytes(3_000_000);
const file = join(dir, "photo.bin");
writeFileSync(file, content);
const sha = createHash("sha256").update(content).digest("hex");

const server = spawn(bin, ["serve", "app"], {
  cwd: dir,
  env: { ...process.env, LINGOT_SECRET_S3_ACCESS: "lingottest", LINGOT_SECRET_S3_SECRET: "lingottestsecret" },
  stdio: ["ignore", "pipe", "pipe"],
});
let log = "";
server.stdout.on("data", (d) => (log += d));
server.stderr.on("data", (d) => (log += d));
let failed = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : " " + detail}`);
};
let chrome;
try {
  for (let i = 0; i < 100 && !/serving|error/.test(log); i++) await new Promise((r) => setTimeout(r, 100));
  if (!/serving/.test(log)) throw new Error("server did not start: " + log);
  chrome = await launch();
  const page = await chrome.page();
  await page.send("Network.enable");
  const requests = [];
  page.listeners.push((m) => {
    if (m.method === "Network.requestWillBeSent") {
      const r = m.params.request;
      requests.push({ method: r.method, url: r.url, bytes: Number(r.headers["Content-Length"] || 0), body: r.postData?.length });
    }
  });
  await page.goto(`${base}/signup`);
  await page.eval(
    `(() => { const f = document.querySelector("form"); f.email.value = "a@example.org"; f.password.value = "motdepasse"; f.requestSubmit(); })()`,
  );
  await page.once("Page.loadEventFired");
  await page.goto(`${base}/`);
  check("the page loads the upload module", await page.eval(`!!document.querySelector('script[src^="/_lingot/upload."]')`));

  const send = async (title) => {
    const { root } = await page.send("DOM.getDocument");
    const { nodeId } = await page.send("DOM.querySelector", { nodeId: root.nodeId, selector: "input[type=file]" });
    await page.send("DOM.setFileInputFiles", { nodeId, files: [file] });
    await page.eval(`document.querySelector("input[name=title]").value = ${JSON.stringify(title)}`);
    requests.length = 0;
    const loaded = page.once("Page.loadEventFired", 30000);
    await page.eval(`document.querySelector("#go").click()`);
    await loaded;
    // La redirection après l'action.
    if (!(await page.eval(`location.pathname`)).startsWith("/")) await page.once("Page.loadEventFired");
  };

  // 1. Avec JavaScript : admission, envoi au seau, puis le formulaire.
  await send("direct");
  const put = requests.find((r) => r.method === "PUT");
  const posts = requests.filter((r) => r.method === "POST");
  check("the file goes to the bucket by PUT", !!put && put.url.startsWith(`${s3}/lingot-test/browser-${process.pid}/tmp/`), JSON.stringify(requests.map((r) => [r.method, r.url.slice(0, 60)])));
  check("the server receives two small posts (admission, form)", posts.length === 2 && posts.every((r) => r.url === `${base}/_action/add`), JSON.stringify(posts));
  check("no error on the page", (await page.eval(`document.querySelector("#err").textContent`)) === "");
  check("the row holds the name and the size", (await page.eval(`document.querySelector("li")?.textContent`)) === "direct photo.bin 3000000");
  const got = await page.eval(
    `fetch("/docs/1").then(async (r) => { const b = new Uint8Array(await r.arrayBuffer()); const h = await crypto.subtle.digest("SHA-256", b); return { url: r.url, n: b.length, sha: [...new Uint8Array(h)].map((x) => x.toString(16).padStart(2, "0")).join("") }; })`,
  );
  check("the download comes from the bucket, same bytes", got.url.startsWith(`${s3}/lingot-test/`) && got.n === 3_000_000 && got.sha === sha, JSON.stringify(got));
  check("the object has a name drawn by the server", /\/[0-9a-f]{32}0{32}\?/.test(got.url), got.url);
  check("no violation of the content policy", !/Content Security Policy/.test(log));

  // 2. Sans JavaScript : le formulaire part comme avant, le serveur relaie.
  await page.send("Emulation.setScriptExecutionDisabled", { value: true });
  await page.goto(`${base}/`);
  {
    const { root } = await page.send("DOM.getDocument");
    const { nodeId } = await page.send("DOM.querySelector", { nodeId: root.nodeId, selector: "input[type=file]" });
    await page.send("DOM.setFileInputFiles", { nodeId, files: [file] });
    const { nodeId: title } = await page.send("DOM.querySelector", { nodeId: root.nodeId, selector: "input[name=title]" });
    await page.send("DOM.focus", { nodeId: title });
    await page.send("Input.insertText", { text: "relay" });
    requests.length = 0;
    const loaded = page.once("Page.loadEventFired", 30000);
    await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
    await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
    await loaded;
  }
  await page.send("Emulation.setScriptExecutionDisabled", { value: false });
  await page.goto(`${base}/`);
  check("without JavaScript nothing goes to the bucket from the browser", !requests.some((r) => r.method === "PUT"));
  check(
    "without JavaScript the server relays the file",
    (await page.eval(`[...document.querySelectorAll("li")].map((l) => l.textContent).join("|")`)) === "direct photo.bin 3000000|relay photo.bin 3000000",
    await page.eval(`document.body.textContent`),
  );
  const relayed = await page.eval(`fetch("/docs/2").then(async (r) => ({ url: r.url, n: (await r.arrayBuffer()).byteLength }))`);
  check("the relayed file is stored under its fingerprint", relayed.url.includes(`/${sha.slice(0, 2)}/${sha}?`) && relayed.n === 3_000_000, JSON.stringify(relayed));
} catch (e) {
  failed++;
  console.error(e);
  console.error(log.slice(-2000));
} finally {
  chrome?.close();
  server.kill("SIGTERM");
  if (server.exitCode === null) await new Promise((r) => server.once("exit", r));
  rmSync(dir, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : "all passed");
process.exit(failed ? 1 : 0);
