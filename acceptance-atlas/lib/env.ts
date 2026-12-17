import { randomBytes } from 'node:crypto';
import path from 'node:path';

/** Racine de la suite (le dossier qui contient run.sh). */
export const SUITE_DIR = path.resolve(__dirname, '..');

/** Cible de la suite. */
export const BASE_URL = (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');

/** Dossier du jeu importé dans l'application (petit jeu par défaut ; grand jeu pour le groupe volume). */
export const DATA_DIR = path.resolve(
  SUITE_DIR,
  process.env.DATA_DIR || (process.env.VOLUME === '1' ? 'data/grand' : 'data/petit'),
);

export const ACTION_TIMEOUT = 10_000;
export const NAVIGATION_TIMEOUT = 15_000;

/** Largeurs d'écran : grand écran, et petit écran (sous 768 px). */
export const WIDE = { width: 1280, height: 900 };
export const NARROW = { width: 375, height: 740 };

/** Suffixe unique de 12 caractères : horodatage (8) et aléa (4), chiffres et lettres minuscules. */
export function uid(): string {
  return Date.now().toString(36).slice(-8) + (randomBytes(4).readUInt32BE() % 36 ** 4).toString(36).padStart(4, '0');
}

export const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;

export const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Date UTC du jour, décalée de `days` jours. */
export function today(days = 0): string {
  return new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);
}

/** Ordre des points de code (section 3.1) ; la comparaison native de JavaScript suit les unités UTF-16. */
export function cmpCodePoints(a: string, b: string): number {
  const x = Array.from(a), y = Array.from(b);
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    if (x[i] !== y[i]) return x[i].codePointAt(0)! - y[i].codePointAt(0)!;
  }
  return x.length - y.length;
}

/** Minuscules simples, caractère par caractère (section 3.1). */
export function lowerSimple(s: string): string {
  return Array.from(s).map((c) => {
    const l = c.toLowerCase();
    return Array.from(l).length === 1 ? l : c;
  }).join('');
}

/** Longueur au sens de 3.1 : points de code, après retrait des blancs de début et de fin. */
export function textLength(s: string): number {
  return Array.from(s.replace(/\r\n?/g, '\n').replace(/^[ \t\n]+|[ \t\n]+$/g, '')).length;
}

/** Séparateur de milliers admis : espace fine insécable (U+202F) ou insécable (U+00A0). */
export const THOUSANDS = '[\\u202f\\u00a0]';

/** Expression qui reconnaît l'entier `n` écrit en français (`1 234 567`), sans chiffre accolé. */
export function frenchInt(n: number): RegExp {
  const s = String(Math.trunc(Math.abs(n)));
  const groups: string[] = [];
  for (let i = s.length; i > 0; i -= 3) groups.unshift(s.slice(Math.max(0, i - 3), i));
  return new RegExp(`(?<![\\d.,])(?<!\\d[\\u202f\\u00a0 ])${n < 0 ? '[-−]' : ''}${groups.join(THOUSANDS)}(?![\\u202f\\u00a0 ]?\\d)(?![.,]\\d)`);
}
