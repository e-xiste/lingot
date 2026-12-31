import { randomBytes } from 'node:crypto';

/** Cible de la suite. */
export const BASE_URL = (process.env.BASE_URL || 'http://localhost:8080').replace(/\/+$/, '');

/**
 * Le contrat dit que les pages fonctionnent sans JavaScript : la suite navigue donc
 * JavaScript coupé (chaque formulaire soumis est une vraie navigation). JS=1 le rallume.
 * Le test S1 ouvre toujours ses pages avec JavaScript actif, pour voir un script s'exécuter.
 */
export const JS_ENABLED = process.env.JS === '1';

export const ACTION_TIMEOUT = 5_000;
export const NAVIGATION_TIMEOUT = 15_000;

/** Suffixe unique : horodatage + aléa. */
export function uid(): string {
  return `${Date.now().toString(36)}${randomBytes(4).toString('hex')}`;
}

export function uniqueEmail(prefix = 'acc'): string {
  // Sans accent : le cahier n'exige pas d'accepter une adresse internationalisée (31 décembre 2026).
  const ascii = prefix.normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  return `${ascii}-${uid()}@example.test`;
}

/** Date UTC décalée de `days` jours par rapport à aujourd'hui, au format AAAA-MM-JJ. */
export function day(days = 0): string {
  return new Date(Date.now() + days * 86_400_000).toISOString().slice(0, 10);
}
