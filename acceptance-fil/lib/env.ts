import { randomBytes } from 'node:crypto';
import os from 'node:os';
import path from 'node:path';

/** Racine de la suite (le dossier qui contient run.sh). */
export const SUITE_DIR = path.resolve(__dirname, '..');

/** Cible de la suite. */
export const BASE_URL = (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');

/** La clé du service e-mail, telle que donnée à l'application à son démarrage. */
export const MAIL_KEY = process.env.MAIL_KEY || '';
export const MAIL_PORT = Number(process.env.MAIL_PORT || 8099);
export const MAIL_URL = `http://127.0.0.1:${MAIL_PORT}/mail`;
/** Socket de contrôle du bouchon (chemin court : une socket Unix est limitée à 108 octets). */
export const MAIL_CONTROL = path.join(os.tmpdir(), `fil-bouchon-${process.getuid?.() ?? 0}-${MAIL_PORT}.sock`);

/** Dossier d'une livraison que la suite peut importer, démarrer et arrêter (groupe slow). */
export const LIVRAISON = process.env.LIVRAISON ? path.resolve(process.env.LIVRAISON) : '';

/** Dossier du jeu importé dans l'application (petit jeu par défaut ; grand jeu pour le groupe volume). */
export const DATA_DIR = path.resolve(
  SUITE_DIR,
  process.env.DATA_DIR || (process.env.VOLUME === '1' ? 'data/grand' : 'data/petit'),
);

/**
 * Le contrat dit que toutes les actions fonctionnent sans JavaScript : la suite navigue donc JavaScript
 * coupé. JS=1 le rallume. Le fil en direct (F6) et S1 ouvrent toujours leurs pages avec JavaScript.
 */
export const JS_ENABLED = process.env.JS === '1';

export const ACTION_TIMEOUT = 10_000;
export const NAVIGATION_TIMEOUT = 15_000;

/** Suffixe unique de 12 caractères : horodatage (8) et aléa (4), chiffres et lettres minuscules. */
export function uid(): string {
  return Date.now().toString(36).slice(-8) + (randomBytes(4).readUInt32BE() % 36 ** 4).toString(36).padStart(4, '0');
}

export const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/;

export const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
