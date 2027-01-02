'use strict';
/*
 * Taille du livrable : lignes écrites par type de fichier (fichiers suivis par git, hors
 * documents de livraison, hors fichiers générés par un outil), dépendances (nombre, taille).
 */
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

const TYPES = [
  [/\.lingot$/, 'Lingot (.lingot)'],
  [/\.php$|(^|\/)bin\/console$/, 'PHP'],
  [/\.py$/, 'Python'],
  [/\.go$/, 'Go'],
  [/\.tsx?$/, 'TypeScript'],
  [/\.twig$/, 'Gabarits (Twig)'],
  [/\.html$/, 'Gabarits (HTML)'],
  [/\.sql$/, 'SQL'],
  [/\.css$/, 'CSS'],
  [/\.(jsx?|mjs|cjs)$/, 'JavaScript'],
  [/\.sh$/, 'Shell (run.sh)'],
  [/\.(ya?ml|toml|json)$|(^|\/)Caddyfile$/, 'Configuration (YAML, TOML, Caddyfile)'],
];

const lines = (file) => {
  const text = fs.readFileSync(file, 'utf8');
  return text === '' ? 0 : text.split('\n').length - (text.endsWith('\n') ? 1 : 0);
};

function livrable(dir, spec, resolve) {
  const tracked = execFileSync('git', ['ls-files'], { cwd: dir, encoding: 'utf8' }).split('\n').filter(Boolean);
  const excluded = new Set(spec.exclure || []);
  const generated = new Set(spec.genere || []);
  const written = {};
  const gen = { files: 0, lines: 0, list: [] };
  let total = { files: 0, lines: 0, bytes: 0 };
  for (const f of tracked) {
    if (excluded.has(f)) continue;
    const n = lines(path.join(dir, f));
    if (generated.has(f)) {
      gen.files++;
      gen.lines += n;
      gen.list.push(f);
      continue;
    }
    const type = (TYPES.find(([re]) => re.test(f)) || [null, 'Autre'])[1];
    written[type] = written[type] || { files: 0, lines: 0 };
    written[type].files++;
    written[type].lines += n;
    total.files++;
    total.lines += n;
    total.bytes += fs.statSync(path.join(dir, f)).size;
  }
  const deps = [];
  for (const d of spec.dependances || []) {
    const dep = { nom: d.nom, bytes: null, mb: null };
    try {
      if (d.fichier) dep.bytes = fs.statSync(path.resolve(dir, resolve(d.fichier))).size;
      else if (d.dossier) {
        dep.bytes = Number(execFileSync('du', ['-sb', path.resolve(dir, d.dossier)], { encoding: 'utf8' }).split('\t')[0]);
        dep.files = Number(execFileSync('sh', ['-c', 'find "$1" -type f | wc -l', 'sh', path.resolve(dir, d.dossier)], { encoding: 'utf8' }).trim());
      } else if (d.image) {
        // Taille de l'image selon `docker image inspect` (retenue), et taille affichée par `docker images`
        // (avec le magasin containerd : contenu compressé plus couches dépliées).
        dep.bytes = Number(execFileSync('docker', ['image', 'inspect', d.image, '--format', '{{.Size}}'], { encoding: 'utf8' }).trim());
        dep.docker_images = execFileSync('docker', ['images', '--format', '{{.Size}}', d.image], { encoding: 'utf8' }).trim().split('\n')[0];
      }
      if (d.paquets) {
        const verrou = path.resolve(dir, d.paquets);
        if (d.paquets.endsWith('site-packages')) {
          // Python : un dossier `*.dist-info` par paquet installé (le fichier verrouillé nomme aussi ceux
          // d'autres systèmes). `*` dans le chemin : la version de Python.
          const [avant, apres] = verrou.split('/*/');
          const dossiers = fs.readdirSync(avant).map((v) => path.join(avant, v, apres)).filter((x) => fs.existsSync(x));
          dep.paquets = dossiers.flatMap((x) => fs.readdirSync(x)).filter((n) => n.endsWith('.dist-info')).length;
          if (!dep.paquets) throw new Error(`aucun paquet installé dans ${d.paquets}`);
        } else {
          const j = JSON.parse(fs.readFileSync(verrou, 'utf8'));
          // npm range ses paquets par chemin, composer en liste.
          const p = j.packages || j;
          dep.paquets = Array.isArray(p) ? p.length : Object.keys(p).filter(Boolean).length;
        }
      }
    } catch (e) {
      dep.erreur = e.message.split('\n')[0];
    }
    if (dep.bytes !== null) dep.mb = Math.round((dep.bytes / 1048576) * 10) / 10;
    deps.push(dep);
  }
  const depBytes = deps.reduce((a, d) => a + (d.bytes || 0), 0);
  return {
    ecrit: { total, par_type: written },
    genere: gen,
    exclus: [...excluded],
    dependances: deps,
    dependances_nombre: deps.reduce((a, d) => a + (d.paquets || 1), 0),
    dependances_mb: Math.round((depBytes / 1048576) * 10) / 10,
    prerequis: spec.prerequis || null,
  };
}

module.exports = { livrable };
