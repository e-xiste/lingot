// Import des jetons et des styles d'ExhaustiveUI dans Lingot (8 décembre 2026).
//
// ExhaustiveUI est MIT : Copyright (c) 2026 e-xiste, (c) 2026 OpenNG,
// (c) 2016-2026 PrimeTek. Accord du propriétaire, le 8 décembre 2026, pour en
// reprendre les thèmes et les styles (docs/08-decisions.md).
//
// Lancé une fois, à la main, par qui met à jour le thème ; le binaire Lingot
// n'a jamais besoin de Node. Il lit le dépôt d'ExhaustiveUI sans y écrire.
//
//   node --experimental-strip-types scripts/import-exhaustive-ui.mjs \
//        /chemin/vers/exhaustive-ui
//
// Sorties (dans crates/lingot-ui/data/) :
//   <préréglage>.tokens    aura, lara, material, nora (tranche 4,
//                          9 décembre 2026) : une ligne par jeton : `<portée> <clé> <valeur>`.
//                          Portée : `p` primitive, `c` commun aux deux modes,
//                          `l` mode clair, `d` mode sombre. Les clés suivent
//                          la convention d'ExhaustiveUI : `formField.paddingX`
//                          devient `form.field.padding.x` ; un jeton de
//                          composant est préfixé par son nom (`button.gap`),
//                          la section `root` disparaît, les autres restent
//                          (`checkbox.icon.size`).
//   exhaustive/<nom>.css   le CSS du composant tel qu'ExhaustiveUI l'écrit,
//                          avec `dt('...')`, préfixe `.p-` renommé `.ui-`.
//
// Ne reprend que ce que Lingot emploie : la base de chaque préréglage et les
// composants ci-dessous. Relancer ensuite scripts/prune-ui-tokens.py.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = process.argv[2];
if (!root) {
    console.error('usage: node --experimental-strip-types scripts/import-exhaustive-ui.mjs <exhaustive-ui>');
    process.exit(2);
}
const here = path.dirname(fileURLToPath(import.meta.url));
const out = path.join(here, '..', 'crates', 'lingot-ui', 'data');
const presets = path.join(root, 'packages', 'themes', 'src', 'presets');
// Préréglages importés (tranche 4 : Lara, Material, Nora après Aura).
const PRESETS = ['aura', 'lara', 'material', 'nora'];
const styles = path.join(root, 'packages', 'styles', 'src');

// Jetons des composants que Lingot rend.
const TOKENS = ['button', 'inputtext', 'textarea', 'select', 'checkbox', 'radiobutton', 'toggleswitch', 'message', 'card', 'tag', 'badge', 'avatar',
    // Tranche 2 (9 décembre 2026).
    'accordion', 'tabs', 'dialog', 'drawer', 'popover', 'menu', 'tooltip', 'toast', 'autocomplete',
    // Tranche 3 (9 décembre 2026).
    'datatable', 'paginator', 'breadcrumb', 'steps', 'progressbar', 'skeleton', 'panelmenu', 'datepicker',
    // Tranche 5 (10 décembre 2026).
    'divider', 'fieldset', 'panel', 'chip', 'inputgroup', 'iconfield', 'floatlabel', 'iftalabel', 'slider', 'selectbutton',
    'togglebutton', 'listbox', 'timeline', 'overlaybadge', 'scrollpanel', 'toolbar', 'tree', 'carousel',
    // Tranche 6 (12 décembre 2026).
    'password', 'inputotp', 'rating', 'scheduler'];
// CSS repris tel quel : la structure HTML de Lingot est celle d'ExhaustiveUI
// (un seul élément). Les autres composants sont adaptés aux éléments natifs
// dans crates/lingot-ui/data/native.css.
const STYLES = ['button', 'inputtext', 'textarea', 'tag', 'badge', 'avatar'];

// `paddingX` → `padding.x`, `formField` → `form.field`.
const split = (k) => k.replace(/([a-z0-9])([A-Z])/g, '$1.$2').toLowerCase();

const importPreset = async (preset) => {
    const dir = path.join(presets, preset);
    const lines = [];
    const seen = new Set();
    const emit = (scope, key, value) => {
        if (typeof value !== 'string' && typeof value !== 'number') {
            throw new Error(`${key}: valeur inattendue ${JSON.stringify(value)}`);
        }
        const v = String(value).replace(/\s+/g, ' ').trim();
        const id = `${scope} ${key}`;
        if (seen.has(id)) throw new Error(`jeton en double : ${id}`);
        seen.add(id);
        lines.push(`${scope} ${key} ${v}`);
    };

    // Aplatit un objet de jetons sous `prefix`.
    const flatten = (scope, prefix, obj) => {
        for (const [k, v] of Object.entries(obj)) {
            // Une section `root` imbriquée (`outlined.root.borderWidth`) se lit
            // sans son nom, comme au premier niveau : `message.outlined.border.width`.
            const key = k === 'root' && prefix ? prefix : prefix ? `${prefix}.${split(k)}` : split(k);
            if (v && typeof v === 'object') flatten(scope, key, v);
            else emit(scope, key, v);
        }
    };

    const base = await import(path.join(dir, 'base', 'index.ts'));
    flatten('p', '', base.primitive);
    const { colorScheme, ...semantic } = base.semantic;
    flatten('c', '', semantic);
    flatten('l', '', colorScheme.light);
    flatten('d', '', colorScheme.dark);

    // Sections d'un composant : `root` → `nom.*`, une autre section `s` →
    // `nom.s.*` ; de même dans `colorScheme.light` et `colorScheme.dark`.
    const sections = (scope, name, obj) => {
        for (const [section, v] of Object.entries(obj)) {
            if (section === 'css') continue; // CSS libre d'un préréglage : non repris.
            const prefix = section === 'root' ? name : `${name}.${split(section)}`;
            if (v && typeof v === 'object') flatten(scope, prefix, v);
            else emit(scope, prefix, v);
        }
    };
    for (const name of TOKENS) {
        const mod = await import(path.join(dir, name, 'index.ts'));
        const { colorScheme: cs, ...rest } = mod.default;
        sections('c', name, rest);
        if (cs) {
            sections('l', name, cs.light ?? {});
            sections('d', name, cs.dark ?? {});
        }
    }

    const header = [
        `# Jetons du préréglage ${preset[0].toUpperCase()}${preset.slice(1)} d'ExhaustiveUI, importés par scripts/import-exhaustive-ui.mjs.`,
        '# MIT : Copyright (c) 2026 e-xiste, (c) 2026 OpenNG, (c) 2016-2026 PrimeTek.',
        '# Ne pas modifier à la main : relancer le script.',
    ];
    fs.writeFileSync(path.join(out, `${preset}.tokens`), header.concat(lines).join('\n') + '\n');
    console.log(`${preset} : ${lines.length} jetons`);
};
for (const preset of PRESETS) await importPreset(preset);

fs.mkdirSync(path.join(out, 'exhaustive'), { recursive: true });

for (const name of STYLES) {
    const src = fs.readFileSync(path.join(styles, name, 'index.ts'), 'utf8');
    const start = src.indexOf('`');
    const end = src.lastIndexOf('`');
    let css = src.slice(start + 1, end);
    if (css.includes('${')) throw new Error(`${name} : interpolation dans le CSS`);
    css = css.replace(/\\u00A0/g, '\\00a0').replace(/\.p-/g, '.ui-');
    const head = `/* ExhaustiveUI, composant ${name} (styles/src/${name}/index.ts), préfixe .p- renommé .ui-.\n   MIT : Copyright (c) 2026 e-xiste, (c) 2026 OpenNG, (c) 2016-2026 PrimeTek. */\n`;
    fs.writeFileSync(path.join(out, 'exhaustive', `${name}.css`), head + css.trim() + '\n');
}
console.log(`${STYLES.length} feuilles`);
