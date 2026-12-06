import { randomBytes } from 'node:crypto';
import path from 'node:path';

/** Racine de la suite (le dossier qui contient run.sh). */
export const SUITE_DIR = path.resolve(__dirname, '..');

/** Cible de la suite. */
export const BASE_URL = (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');

/** Valeur de l'en-tête X-Test-Token : la variable TEST_TOKEN avec laquelle l'application a démarré. */
export const TEST_TOKEN = process.env.TEST_TOKEN || '';

/** Dossier du jeu importé dans l'application (petit jeu par défaut ; grand jeu pour le groupe volume). */
export const DATA_DIR = path.resolve(
  SUITE_DIR,
  process.env.DATA_DIR || (process.env.VOLUME === '1' ? 'data/grand' : 'data/petit'),
);

/**
 * Le contrat dit que les pages fonctionnent sans JavaScript : la suite navigue donc
 * JavaScript coupé (chaque formulaire soumis est une vraie navigation). JS=1 le rallume.
 * Le test S1 ouvre toujours ses pages avec JavaScript actif, pour voir un script s'exécuter.
 */
export const JS_ENABLED = process.env.JS === '1';

export const ACTION_TIMEOUT = 5_000;
export const NAVIGATION_TIMEOUT = 15_000;

/** Suffixe unique : horodatage + aléa (chiffres et lettres minuscules). */
export function uid(): string {
  return `${Date.now().toString(36)}${randomBytes(4).toString('hex')}`;
}

export function uniqueEmail(prefix = 'acc'): string {
  return `${prefix}-${uid()}@example.test`;
}

/* ---------- Temps : tout est relatif à la date de référence des jeux de données ---------- */

export const MIN = 60_000;
export const HOUR = 3_600_000;
export const DAY = 86_400_000;

/**
 * Date de référence des jeux (tools/gen-data) : lundi 1er mars 2027, 08:00 UTC, une heure
 * avant l'ouverture. Chaque test commence avec l'horloge de l'application fixée à cet instant.
 */
export const REF = '2027-03-01T08:00:00Z';
export const REF_MS = Date.parse(REF);
const REF_DAY_MS = Date.parse('2027-03-01T00:00:00Z');

/** Instant au format du contrat : AAAA-MM-JJTHH:MM:SSZ. */
export function iso(ms: number): string {
  return new Date(ms).toISOString().slice(0, 19) + 'Z';
}

export const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;

/** Date AAAA-MM-JJ d'un instant. */
export function dateOf(ms: number | string): string {
  return typeof ms === 'string' ? ms.slice(0, 10) : new Date(ms).toISOString().slice(0, 10);
}

/** Date décalée de `days` jours par rapport au jour de référence. */
export function day(days = 0): string {
  return dateOf(REF_DAY_MS + days * DAY);
}

/** Instant (millisecondes) du jour de référence + `days`, à l'heure « HH:MM » ou « HH:MM:SS ». */
export function at(days: number, time: string): number {
  const [h, m, s = 0] = time.split(':').map(Number);
  return REF_DAY_MS + days * DAY + h * HOUR + m * MIN + s * 1000;
}

/** Instant (millisecondes) d'une date AAAA-MM-JJ à l'heure donnée. */
export function on(date: string, time: string): number {
  const [h, m, s = 0] = time.split(':').map(Number);
  return Date.parse(`${date}T00:00:00Z`) + h * HOUR + m * MIN + s * 1000;
}

/** Section 3.3 : à l'entier le plus proche, le demi vers le haut. Entiers positifs seulement. */
export function roundDiv(numerator: number, denominator: number): number {
  return Math.floor((2 * numerator + denominator) / (2 * denominator));
}
