'use strict';
/*
 * Relevés hors charge : machine, charge de la machine, mémoire et nombre de processus,
 * taille sur disque, import, démarrage à froid.
 *
 * Copie adaptée de acceptance/tools/load/releves (protocole du POC d'origine). Ce qui change :
 *  - une livraison est décrite par un fichier (commandes, port, motifs), plus par des options ;
 *  - la mémoire est rendue par groupe (application, base), avec la mémoire du conteneur lue
 *    dans son cgroup quand le Pss de ses processus n'est pas lisible ;
 *  - la sortie de l'import est gardée (décomposition affichée par la livraison) ;
 *  - le démarrage à froid interroge une URL donnée par la description, et s'arrête par PID.
 */
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync, spawn, spawnSync } = require('child_process');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mb = (kb) => Math.round((kb / 1024) * 10) / 10;

function machine() {
  const cpus = os.cpus();
  let distro = null;
  try {
    distro = /^PRETTY_NAME="?([^"\n]*)"?/m.exec(fs.readFileSync('/etc/os-release', 'utf8'))?.[1] ?? null;
  } catch {}
  return {
    hostname: os.hostname(),
    cpu: cpus[0]?.model ?? null,
    logical_cores: cpus.length,
    memory_mb: Math.round(os.totalmem() / 1048576),
    kernel: os.release(),
    os: distro,
    node: process.version,
  };
}

function cpuTimes() {
  const f = fs.readFileSync('/proc/stat', 'utf8').split('\n')[0].trim().split(/\s+/).slice(1).map(Number);
  const idle = f[3] + f[4];
  return { idle, total: f.reduce((a, b) => a + b, 0) };
}

/** Charge de la machine : moyenne de charge, part de processeur occupée sur `ms`, processus les plus actifs. */
async function load(ms = 3000) {
  const a = cpuTimes();
  const before = processCpu();
  await sleep(ms);
  const b = cpuTimes();
  const after = processCpu();
  const hz = 100;
  const top = [];
  for (const [pid, p] of after) {
    const prev = before.get(pid);
    if (!prev) continue;
    const pct = ((p.ticks - prev.ticks) / hz / (ms / 1000)) * 100;
    if (pct >= 2) top.push({ pid, cpu_pct: Math.round(pct * 10) / 10, cmd: p.cmd.slice(0, 80) });
  }
  top.sort((x, y) => y.cpu_pct - x.cpu_pct);
  const busy = 1 - (b.idle - a.idle) / Math.max(1, b.total - a.total);
  return {
    at: new Date().toISOString(),
    loadavg: os.loadavg().map((x) => Math.round(x * 100) / 100),
    cpu_busy_pct: Math.round(busy * 1000) / 10,
    window_ms: ms,
    busiest: top.slice(0, 5),
  };
}

function processCpu() {
  const m = new Map();
  for (const name of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(name) || Number(name) === process.pid) continue;
    try {
      const stat = fs.readFileSync(`/proc/${name}/stat`, 'utf8');
      const rest = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
      const cmd = fs.readFileSync(`/proc/${name}/cmdline`, 'utf8').replace(/\0/g, ' ').trim();
      m.set(Number(name), { ticks: Number(rest[11]) + Number(rest[12]), cmd: cmd || stat.slice(stat.indexOf('(') + 1, stat.lastIndexOf(')')), noyau: !cmd });
    } catch {}
  }
  return m;
}

/**
 * Suit les processus étrangers à la mesure (ni la pile mesurée, ni k6, ni cet outil, ni le noyau).
 * Rend une fonction d'arrêt : { cpu_pct (100 = un cœur, moyenne de la période), pire }.
 * Un processus né et mort entre deux relevés (2 s) échappe au compte.
 */
function etrangers(groups, propres = () => []) {
  const total = new Map();
  const debut = Date.now();
  let avant = processCpu();
  const relever = () => {
    const apres = processCpu();
    const nous = new Set(propres());
    for (const s of Object.values(groups)) for (const pid of resolvePids(s)) nous.add(pid);
    for (const [pid, p] of apres) {
      if (nous.has(pid) || p.noyau) continue;
      const d = p.ticks - (avant.get(pid)?.ticks ?? 0);
      if (d > 0) total.set(p.cmd, (total.get(p.cmd) || 0) + d);
    }
    avant = apres;
  };
  const timer = setInterval(relever, 2000);
  return () => {
    clearInterval(timer);
    relever();
    const s = (Date.now() - debut) / 1000;
    const [pire] = [...total].sort((a, b) => b[1] - a[1]);
    return { cpu_pct: Math.round(([...total.values()].reduce((a, b) => a + b, 0) / s) * 10) / 10, pire: pire ? pire[0].slice(0, 80) : null };
  };
}

/** Table pid -> { ppid, cmdline } de tous les processus visibles. */
function processTable() {
  const table = new Map();
  for (const name of fs.readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue;
    try {
      const stat = fs.readFileSync(`/proc/${name}/stat`, 'utf8');
      const ppid = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1]);
      const cmdline = fs.readFileSync(`/proc/${name}/cmdline`, 'utf8').replace(/\0/g, ' ').trim();
      table.set(Number(name), { ppid, cmdline });
    } catch {}
  }
  return table;
}

/** Les pid donnés et leurs descendants, plus les processus dont la ligne de commande suit un motif (et leurs descendants). */
function resolvePids({ pids = [], patterns = [] }, table = processTable()) {
  const ancestors = new Set();
  for (let p = process.pid; p && table.has(p); p = table.get(p).ppid) ancestors.add(p);
  const found = new Set();
  const addTree = (pid) => {
    if (found.has(pid) || !table.has(pid)) return;
    found.add(pid);
    for (const [child, info] of table) if (info.ppid === pid) addTree(child);
  };
  for (const pid of pids) addTree(Number(pid));
  for (const pattern of patterns) {
    const re = new RegExp(pattern);
    for (const [pid, info] of table) if (!ancestors.has(pid) && info.cmdline !== '' && re.test(info.cmdline)) addTree(pid);
  }
  return [...found].sort((a, b) => a - b);
}

function cgroupOf(pid) {
  try {
    const line = fs.readFileSync(`/proc/${pid}/cgroup`, 'utf8').split('\n').find((l) => l.startsWith('0::'));
    return line ? line.slice(3) : null;
  } catch {
    return null;
  }
}

/** Mémoire d'un cgroup (v2) : anonyme, partagée (shmem), cache de fichiers. Null si illisible. */
function cgroupMemory(cg) {
  try {
    const stat = fs.readFileSync(path.join('/sys/fs/cgroup', cg, 'memory.stat'), 'utf8');
    const get = (k) => Number(new RegExp(`^${k} (\\d+)`, 'm').exec(stat)[1]) / 1024;
    const anon = get('anon');
    const shmem = get('shmem');
    const file = get('file');
    // `file` compte shmem : le cache de fichiers seul est file - shmem.
    return { anon_mb: mb(anon), shmem_mb: mb(shmem), file_cache_mb: mb(Math.max(0, file - shmem)), anon_plus_shmem_mb: mb(anon + shmem) };
  } catch {
    return null;
  }
}

function measureGroup(pids) {
  let rssKb = 0;
  let pssKb = 0;
  let pssOk = pids.length > 0;
  let alive = 0;
  const cgroups = new Set();
  for (const pid of pids) {
    try {
      const status = fs.readFileSync(`/proc/${pid}/status`, 'utf8');
      const rss = /^VmRSS:\s+(\d+) kB/m.exec(status);
      if (!rss) continue; // fil du noyau ou processus terminé
      rssKb += Number(rss[1]);
      alive++;
    } catch {
      continue;
    }
    try {
      pssKb += Number(/^Pss:\s+(\d+) kB/m.exec(fs.readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8'))[1]);
    } catch {
      pssOk = false;
      const cg = cgroupOf(pid);
      if (cg) cgroups.add(cg);
    }
  }
  const g = { processes: alive, rss_mb: mb(rssKb), pss_mb: pssOk ? mb(pssKb) : null };
  if (!pssOk && cgroups.size === 1) {
    const cg = [...cgroups][0];
    // Seulement pour un cgroup propre aux processus mesurés (conteneur), jamais pour une tranche partagée.
    if (/docker|libpod|containerd/.test(cg)) g.cgroup = cgroupMemory(cg);
  }
  // Mémoire sans double compte : Pss si lisible ; sinon anonyme + partagée du conteneur ; sinon, pour un
  // processus seul (rien à compter deux fois), sa mémoire résidente. Un processus qui se déclare non
  // inspectable (« non dumpable ») ne laisse pas lire son Pss : c'est ce qu'on observe pour `lingot serve`.
  if (g.pss_mb !== null) [g.unique_mb, g.unique_source] = [g.pss_mb, 'pss'];
  else if (g.cgroup) [g.unique_mb, g.unique_source] = [g.cgroup.anon_plus_shmem_mb, 'cgroup (anon + shmem)'];
  else if (alive === 1) [g.unique_mb, g.unique_source] = [g.rss_mb, 'rss (processus seul, Pss illisible)'];
  else [g.unique_mb, g.unique_source] = [null, null];
  return g;
}

/**
 * Mémoire de la pile. `groups` : { nom: { pids, patterns } }.
 * `rss_mb` : somme des VmRSS (protocole du POC ; compte plusieurs fois la mémoire partagée entre processus).
 * `unique_mb` : sans double compte (Pss, ou anonyme + partagée du conteneur quand le Pss n'est pas lisible).
 */
function memory(groups) {
  const table = processTable();
  const seen = new Set();
  const out = { processes: 0, rss_mb: 0, unique_mb: 0, groups: {} };
  for (const [name, selector] of Object.entries(groups)) {
    const pids = resolvePids(selector, table).filter((p) => !seen.has(p));
    pids.forEach((p) => seen.add(p));
    const g = measureGroup(pids);
    out.groups[name] = g;
    out.processes += g.processes;
    out.rss_mb += g.rss_mb;
    if (out.unique_mb !== null) out.unique_mb = g.unique_mb === null ? (g.processes ? null : out.unique_mb) : out.unique_mb + g.unique_mb;
  }
  out.rss_mb = Math.round(out.rss_mb * 10) / 10;
  if (out.unique_mb !== null) out.unique_mb = Math.round(out.unique_mb * 10) / 10;
  return out;
}

/** Liste des processus d'un groupe, pour le compte rendu (nom court et nombre). */
function processList(groups) {
  const table = processTable();
  const names = {};
  for (const selector of Object.values(groups)) {
    for (const pid of resolvePids(selector, table)) {
      const cmd = table.get(pid)?.cmdline ?? '';
      if (!cmd) continue;
      const first = cmd.split(' ')[0];
      const short = /^postgres:/.test(cmd) ? cmd.split(' ').slice(0, 2).join(' ').replace(/:$/, '') : path.basename(first);
      names[short] = (names[short] || 0) + 1;
    }
  }
  return names;
}

/** Remplace {data}, {port}, {dossier} dans une commande de la description. */
function fill(argv, vars) {
  return argv.map((a) => a.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)));
}

/** Lance une commande de la description dans le dossier de la livraison. Rend { status, seconds, output }. */
function run(argv, { cwd, env, vars = {}, quiet = false }) {
  const [cmd, ...args] = fill(argv, vars);
  const t0 = process.hrtime.bigint();
  const r = spawnSync(cmd, args, { cwd, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 64 * 1048576 });
  const seconds = Number(process.hrtime.bigint() - t0) / 1e9;
  const output = `${r.stdout || ''}${r.stderr || ''}`;
  if (!quiet && output.trim()) process.stderr.write(output.endsWith('\n') ? output : `${output}\n`);
  if (r.error) throw new Error(`${argv.join(' ')} : ${r.error.message}`);
  return { status: r.status, seconds: Math.round(seconds * 1000) / 1000, output };
}

/** Taille sur disque. `specs` : [{ chemin }] (du -sb, relatif à la livraison) ou [{ commande, nom }] (rend des octets en premier champ). */
function disk(specs, ctx) {
  const parts = [];
  for (const s of specs) {
    let bytes;
    if (s.chemin) bytes = Number(execFileSync('du', ['-sb', path.resolve(ctx.cwd, s.chemin)], { encoding: 'utf8' }).split('\t')[0]);
    else {
      const [cmd, ...args] = fill(s.commande, ctx.vars);
      bytes = Number(execFileSync(cmd, args, { cwd: ctx.cwd, env: ctx.env, encoding: 'utf8' }).trim().split(/\s+/)[0]);
    }
    if (!Number.isFinite(bytes)) throw new Error(`taille illisible pour ${s.nom || s.chemin}`);
    parts.push({ nom: s.nom || s.chemin, bytes, mb: Math.round((bytes / 1048576) * 10) / 10, compte: s.compte !== false });
  }
  const total = parts.filter((p) => p.compte).reduce((a, p) => a + p.bytes, 0);
  return { mb: Math.round((total / 1048576) * 10) / 10, parts };
}

async function status(url, timeoutMs) {
  try {
    const res = await fetch(url, { redirect: 'manual', signal: AbortSignal.timeout(timeoutMs) });
    await res.arrayBuffer().catch(() => {});
    return res.status;
  } catch {
    return 0;
  }
}

/**
 * Lance la commande de démarrage (groupe de processus à part) et mesure le délai jusqu'à la
 * première réponse 200 sur `url`. Rend { ms, child, stop } ; stop() arrête le groupe par son PID
 * et attend que le port ne réponde plus.
 */
async function start(argv, { cwd, env, vars, url, timeoutMs = 180000, logFile }) {
  if ((await status(url, 1000)) !== 0) throw new Error(`une application répond déjà sur ${url}`);
  const log = logFile ? fs.openSync(logFile, 'a') : 'ignore';
  const [cmd, ...args] = fill(argv, vars);
  const t0 = process.hrtime.bigint();
  const child = spawn(cmd, args, { cwd, env, detached: true, stdio: ['ignore', log, log] });
  let exited = null;
  child.on('exit', (code, sig) => (exited = code ?? sig ?? -1));
  child.on('error', (e) => (exited = e.message));
  const stop = async () => {
    try {
      process.kill(-child.pid, 'SIGTERM');
    } catch {}
    for (let i = 0; i < 200 && exited === null; i++) await sleep(50);
    if (exited === null) {
      try {
        process.kill(-child.pid, 'SIGKILL');
      } catch {}
    }
    for (let i = 0; i < 100 && (await status(url, 300)) !== 0; i++) await sleep(50);
    await sleep(300);
  };
  for (;;) {
    if ((await status(url, 500)) === 200) break;
    const elapsed = Number(process.hrtime.bigint() - t0) / 1e6;
    if (exited !== null) throw new Error(`${argv.join(' ')} s'est arrêté (${exited}) avant de répondre`);
    if (elapsed > timeoutMs) {
      await stop();
      throw new Error(`aucune réponse 200 sur ${url} après ${timeoutMs} ms`);
    }
    await sleep(5);
  }
  const ms = Math.round(Number(process.hrtime.bigint() - t0) / 1e6);
  if (typeof log === 'number') fs.closeSync(log);
  return { ms, child, stop };
}

module.exports = { machine, load, etrangers, memory, processList, resolvePids, disk, run, start, status, fill, sleep };
