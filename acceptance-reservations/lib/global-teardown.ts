import { TEST_TOKEN } from './env';
import { testCall } from './testapi';

/** Fin de lancement : l'horloge de l'application redevient réelle, quoi qu'il se soit passé. */
export default async function globalTeardown(): Promise<void> {
  if (process.env.ACCEPTANCE_TARGET_DOWN || TEST_TOKEN === '') return;
  try {
    await testCall('PUT', '/_test/clock', { body: { now: null } });
  } catch {
    // La cible ne répond plus : rien à remettre.
  }
}
