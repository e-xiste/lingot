// Import des utilitaires de Tailwind CSS 4 dans Lingot (8 décembre 2026).
//
// Lingot produit lui-même, en Rust et sans Node, la feuille de style d'une
// application. Il reprend les noms et les valeurs de Tailwind 4, mais
// seulement un sous-ensemble fermé. Ce script, lancé une fois à la main,
// demande au vrai compilateur de Tailwind les règles de chaque classe de ce
// sous-ensemble, dans son ordre, et les écrit en tables compactes que la
// crate `lingot-ui` embarque (`include_str!`). Le binaire Lingot n'a jamais
// besoin de Node.
//
// Tailwind CSS : MIT License, Copyright (c) Tailwind Labs, Inc.
// https://tailwindcss.com — version lue : celle du paquet `tailwindcss`
// installé (4.3.5 au 8 décembre 2026).
//
// Usage :
//   node scripts/import-tailwind.mjs <dossier du paquet tailwindcss>
// Exemple :
//   node scripts/import-tailwind.mjs ../exhaustive-ui/node_modules/tailwindcss
//
// Sorties, dans crates/lingot-ui/data/ :
//   tailwind-utilities.txt  une ligne par classe, dans l'ordre de Tailwind :
//                           `nom<TAB>règle<TAB>variables --tw-*` ; dans la
//                           règle, `&` tient la place du sélecteur de la
//                           classe. Lignes `@tw<TAB>--tw-x<TAB>initiale` :
//                           valeurs initiales des `@property` de Tailwind.
//   tailwind-theme.txt      `--variable<TAB>valeur` : le thème de Tailwind
//                           hors couleurs de palette.
//   tailwind-preflight.css  la couche `base` de Tailwind, compactée.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const pkg = path.resolve(process.argv[2] ?? '');
if (!fs.existsSync(path.join(pkg, 'package.json'))) {
    console.error('usage: node scripts/import-tailwind.mjs <tailwindcss package folder>');
    process.exit(2);
}
const version = JSON.parse(fs.readFileSync(path.join(pkg, 'package.json'), 'utf8')).version;
const { compile } = await import(pathToFileURL(path.join(pkg, 'dist/lib.mjs')).href);
const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(here, '..', 'crates', 'lingot-ui', 'data');

async function tailwind(css) {
    return compile(css, {
        base: pkg,
        loadStylesheet: async (id) => {
            const p = path.join(pkg, id.replace(/^tailwindcss\//, ''));
            return { path: p, base: pkg, content: fs.readFileSync(p, 'utf8') };
        },
    });
}

// --- Le sous-ensemble fermé -------------------------------------------------

const spacing = ['0', 'px', '0.5', '1', '1.5', '2', '2.5', '3', '3.5', '4', '5', '6', '7', '8', '9', '10', '11', '12',
    '14', '16', '20', '24', '28', '32', '36', '40', '44', '48', '52', '56', '60', '64', '72', '80', '96'];
const fractions = ['1/2', '1/3', '2/3', '1/4', '3/4', '1/5', '2/5', '3/5', '4/5', '1/6', '5/6'];
const palettes = ['emerald', 'green', 'lime', 'red', 'orange', 'amber', 'yellow', 'teal', 'cyan', 'sky', 'blue',
    'indigo', 'violet', 'purple', 'fuchsia', 'pink', 'rose', 'slate', 'gray', 'zinc', 'neutral', 'stone'];
const shades = ['50', '100', '200', '300', '400', '500', '600', '700', '800', '900', '950'];
// Couleurs d'ExhaustiveUI (paquet tailwindcss, v4/theme/colors.css).
const exhaustive = ['primary', 'primary-emphasis', 'primary-emphasis-alt', 'primary-contrast',
    ...shades.map((s) => `primary-${s}`), 'surface-0', ...shades.map((s) => `surface-${s}`)];
const colors = ['white', 'black', 'transparent', 'current', 'inherit',
    ...palettes.flatMap((p) => shades.map((s) => `${p}-${s}`)), ...exhaustive];

const c = [];
const each = (prefixes, values) => {
    for (const p of prefixes) for (const v of values) c.push(v === '' ? p : `${p}-${v}`);
};

// Mise en page.
c.push('block', 'inline-block', 'inline', 'flex', 'inline-flex', 'grid', 'inline-grid', 'hidden', 'contents',
    'flow-root', 'box-border', 'box-content');
c.push('flex-row', 'flex-row-reverse', 'flex-col', 'flex-col-reverse', 'flex-wrap', 'flex-wrap-reverse', 'flex-nowrap',
    'flex-1', 'flex-auto', 'flex-initial', 'flex-none', 'grow', 'grow-0', 'shrink', 'shrink-0');
each(['items'], ['start', 'end', 'center', 'baseline', 'stretch']);
each(['justify'], ['start', 'end', 'center', 'between', 'around', 'evenly', 'stretch']);
each(['justify-items'], ['start', 'end', 'center', 'stretch']);
each(['self'], ['auto', 'start', 'end', 'center', 'stretch', 'baseline']);
each(['content'], ['start', 'end', 'center', 'between', 'around', 'evenly']);
c.push('place-items-center', 'place-content-center');
each(['grid-cols'], [...Array.from({ length: 12 }, (_, i) => `${i + 1}`), 'none']);
each(['col-span'], [...Array.from({ length: 12 }, (_, i) => `${i + 1}`), 'full']);
each(['gap', 'gap-x', 'gap-y', 'space-x', 'space-y'], spacing);
each(['p', 'px', 'py', 'pt', 'pr', 'pb', 'pl'], spacing);
each(['m', 'mx', 'my', 'mt', 'mr', 'mb', 'ml'], [...spacing, 'auto']);
each(['w'], [...spacing, 'auto', 'full', 'screen', 'fit', 'min', 'max', ...fractions]);
each(['h'], [...spacing, 'auto', 'full', 'screen', 'dvh', 'fit', 'min', 'max', ...fractions]);
each(['size'], [...spacing, 'auto', 'full', 'fit']);
each(['min-w'], [...spacing, 'full', 'fit', 'min', 'max']);
each(['min-h'], [...spacing, 'full', 'screen', 'dvh', 'fit']);
each(['max-w'], ['3xs', '2xs', 'xs', 'sm', 'md', 'lg', 'xl', '2xl', '3xl', '4xl', '5xl', '6xl', '7xl',
    'prose', 'none', 'full', 'fit', 'min', 'max', 'screen']);
each(['max-h'], [...spacing, 'full', 'screen', 'dvh', 'fit', 'none']);
c.push('static', 'fixed', 'absolute', 'relative', 'sticky');
each(['inset', 'inset-x', 'inset-y', 'top', 'right', 'bottom', 'left'], ['0', 'auto']);
each(['z'], ['0', '10', '20', '30', '40', '50', 'auto']);
each(['overflow', 'overflow-x', 'overflow-y'], ['auto', 'hidden', 'visible', 'scroll', 'clip']);

// Typographie.
each(['text'], ['xs', 'sm', 'base', 'lg', 'xl', '2xl', '3xl', '4xl', '5xl', '6xl']);
each(['font'], ['thin', 'extralight', 'light', 'normal', 'medium', 'semibold', 'bold', 'extrabold', 'black',
    'sans', 'serif', 'mono']);
each(['leading'], ['none', 'tight', 'snug', 'normal', 'relaxed', 'loose', '3', '4', '5', '6', '7', '8', '9', '10']);
each(['tracking'], ['tighter', 'tight', 'normal', 'wide', 'wider', 'widest']);
each(['text'], ['left', 'center', 'right', 'justify', 'start', 'end', 'balance', 'pretty', 'wrap', 'nowrap',
    'ellipsis', 'clip']);
c.push('uppercase', 'lowercase', 'capitalize', 'normal-case', 'italic', 'not-italic',
    'underline', 'overline', 'line-through', 'no-underline', 'truncate');
each(['underline-offset'], ['1', '2', '4', '8']);
each(['whitespace'], ['normal', 'nowrap', 'pre', 'pre-line', 'pre-wrap', 'break-spaces']);
each(['break'], ['normal', 'words', 'all', 'keep']);
each(['wrap'], ['break-word', 'anywhere', 'normal']);
each(['line-clamp'], ['1', '2', '3', '4', '5', '6', 'none']);
each(['list'], ['none', 'disc', 'decimal', 'inside', 'outside']);
each(['align'], ['baseline', 'top', 'middle', 'bottom', 'text-top', 'text-bottom']);
c.push('tabular-nums', 'normal-nums', 'antialiased', 'subpixel-antialiased');

// Couleurs.
each(['text', 'bg', 'border', 'ring'], colors);

// Bordures, rayons, ombres.
each(['border', 'border-x', 'border-y', 'border-t', 'border-r', 'border-b', 'border-l'], ['', '0', '2', '4', '8']);
each(['border'], ['solid', 'dashed', 'dotted', 'double', 'none', 'hidden']);
each(['divide-x', 'divide-y'], ['', '0', '2', '4']);
const radii = ['', 'none', 'xs', 'sm', 'md', 'lg', 'xl', '2xl', '3xl', '4xl', 'full'];
each(['rounded', 'rounded-t', 'rounded-r', 'rounded-b', 'rounded-l'], radii);
each(['shadow'], ['', '2xs', 'xs', 'sm', 'md', 'lg', 'xl', '2xl', 'none']);
each(['ring'], ['', '0', '1', '2', '4', '8', 'inset']);
each(['opacity'], Array.from({ length: 21 }, (_, i) => `${i * 5}`));

// Transitions.
each(['transition'], ['', 'colors', 'opacity', 'all', 'shadow', 'transform', 'none']);
each(['duration'], ['75', '100', '150', '200', '300', '500', '700', '1000']);
each(['ease'], ['linear', 'in', 'out', 'in-out']);

// Divers.
each(['cursor'], ['pointer', 'default', 'not-allowed', 'text', 'wait', 'move']);
each(['select'], ['none', 'text', 'all', 'auto']);
each(['pointer-events'], ['none', 'auto']);
c.push('sr-only', 'not-sr-only', 'visible', 'invisible', 'outline-hidden', 'outline-none', 'appearance-none',
    'isolate');
each(['object'], ['cover', 'contain', 'fill', 'none', 'center', 'top']);
each(['aspect'], ['square', 'video', 'auto']);

const candidates = [...new Set(c)];

// --- Compilation ------------------------------------------------------------

// Les couleurs d'ExhaustiveUI, déclarées pour que Tailwind écrive
// `var(--color-primary)` : leurs valeurs viennent du thème de Lingot.
const theme = `@theme {\n${exhaustive.map((n) => `  --color-${n}: #000;`).join('\n')}\n}`;
const compiler = await tailwind(`@import "tailwindcss/theme.css" layer(theme);\n${theme}\n@import "tailwindcss/utilities.css" layer(utilities);`);
const css = compiler.build(candidates);

// Lecteur minimal de blocs CSS : (prélude, corps) au premier niveau.
function blocks(source) {
    const text = source.replace(/\/\*[\s\S]*?\*\//g, '');
    const res = [];
    let i = 0;
    while (i < text.length) {
        const open = text.indexOf('{', i);
        if (open < 0) break;
        const semi = text.indexOf(';', i);
        if (semi >= 0 && semi < open) {
            // Instruction sans bloc (`@layer properties;`).
            i = semi + 1;
            continue;
        }
        let depth = 1;
        let j = open + 1;
        while (j < text.length && depth > 0) {
            if (text[j] === '{') depth++;
            else if (text[j] === '}') depth--;
            j++;
        }
        res.push([text.slice(i, open).trim(), text.slice(open + 1, j - 1)]);
        i = j;
    }
    return res;
}

// Compactage sûr : blancs réduits, rien autour de `{};,`, ni après le `:`
// d'une déclaration.
function compact(s) {
    return s
        .replace(/\/\*[\s\S]*?\*\//g, '')
        .replace(/\s+/g, ' ')
        .replace(/\s*([{};,])\s*/g, '$1')
        .replace(/;}/g, '}')
        .replace(/([{;])([\w-]+): /g, '$1$2:')
        .trim();
}

// Tailwind rend parfois une règle imbriquée (`.x{a:b;@media q{c:d}}`,
// `outline-hidden`) ; Lingot n'émet pas d'imbrication CSS : la règle
// devient `.x{a:b}@media q{.x{c:d}}`.
function unnest(rule) {
    const [[sel, body]] = blocks(rule);
    let own = body;
    let tail = '';
    for (const [q, inner] of blocks(body)) {
        own = own.replace(`${q}{${inner}}`, '');
        tail += `${q}{${sel}{${inner}}}`;
    }
    own = own.replace(/;+$/, '');
    return `${sel}{${own}}${tail}`;
}

const escape = (n) => n.replace(/[^a-zA-Z0-9_-]/g, (ch) => `\\${ch}`);

const layer = blocks(css).find(([p]) => p === '@layer utilities');
if (!layer) throw new Error('no utilities layer');
const rules = new Map(); // classe -> [règles]
const order = [];
for (const [prelude, body] of blocks(layer[1])) {
    const whole = `${prelude}{${body}}`;
    const m = prelude.match(/\.((?:\\.|[a-zA-Z0-9_-])+)/) ?? body.match(/\.((?:\\.|[a-zA-Z0-9_-])+)/);
    if (!m) throw new Error(`no class in ${prelude}`);
    const name = m[1].replace(/\\(.)/g, '$1');
    if (!rules.has(name)) {
        rules.set(name, []);
        order.push(name);
    }
    const sel = `.${escape(name)}`;
    rules.get(name).push(unnest(compact(whole)).split(sel).join('&'));
}

// Valeurs initiales des variables `--tw-*` (`@property`).
const props = new Map();
for (const [prelude, body] of blocks(css)) {
    const m = prelude.match(/^@property (--tw-[\w-]+)$/);
    if (!m) continue;
    const init = body.match(/initial-value:\s*([^;]+);/);
    props.set(m[1], init ? init[1].trim() : 'initial');
}

const missing = candidates.filter((n) => !rules.has(n));
if (missing.length) console.error(`not produced by Tailwind ${version}, left out: ${missing.join(' ')}`);

const lines = [`# Tailwind CSS ${version} (MIT, Tailwind Labs, Inc.) : produit par scripts/import-tailwind.mjs, ne pas modifier.`];
const usedProps = new Set();
for (const name of order) {
    const rule = rules.get(name).join('');
    const tw = [...new Set(rule.match(/--tw-[\w-]+/g) ?? [])].filter((v) => props.has(v)).sort();
    tw.forEach((v) => usedProps.add(v));
    lines.push(`${name}\t${rule}\t${tw.join(' ')}`);
}
for (const v of [...usedProps].sort()) lines.push(`@tw\t${v}\t${props.get(v)}`);
fs.writeFileSync(path.join(out, 'tailwind-utilities.txt'), `${lines.join('\n')}\n`);

// --- Thème et preflight -----------------------------------------------------

const full = await tailwind('@import "tailwindcss/theme.css" layer(theme) theme(static);\n@import "tailwindcss/preflight.css" layer(base);');
const all = full.build([]);
const top = blocks(all);
const themeLayer = top.find(([p]) => p === '@layer theme');
const root = blocks(themeLayer[1]).find(([p]) => p.startsWith(':root'));
const vars = [`# Tailwind CSS ${version} (MIT, Tailwind Labs, Inc.) : thème hors couleurs de palette, produit par scripts/import-tailwind.mjs.`];
for (const decl of root[1].split(/;\s*(?=--)/)) {
    const m = decl.trim().replace(/;$/, '').match(/^(--[\w-]+):\s*([\s\S]+)$/);
    if (!m) continue;
    const [, name, value] = m;
    if (name.startsWith('--color-') && name !== '--color-white' && name !== '--color-black') continue;
    if (name.startsWith('--animate-') || name.startsWith('--blur') || name.startsWith('--perspective')) continue;
    vars.push(`${name}\t${value.replace(/\s+/g, ' ').trim()}`);
}
fs.writeFileSync(path.join(out, 'tailwind-theme.txt'), `${vars.join('\n')}\n`);

const baseLayer = top.find(([p]) => p === '@layer base');
fs.writeFileSync(
    path.join(out, 'tailwind-preflight.css'),
    `/*! tailwindcss v${version} | MIT License | https://tailwindcss.com */\n${compact(baseLayer[1])}\n`,
);

console.error(`${order.length} classes, ${usedProps.size} --tw-* variables, ${vars.length - 1} theme variables`);
