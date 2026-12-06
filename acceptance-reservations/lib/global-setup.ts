import { BASE_URL } from './env';
import { resetSlots } from './slots';

/**
 * Vérifie une fois que la cible répond, et remet à zéro l'attribution des créneaux. Si rien
 * n'écoute, on ne lève pas d'erreur ici (le rapport serait vide) : on pose un drapeau, et
 * chaque test échoue aussitôt.
 */
export default async function globalSetup(): Promise<void> {
  resetSlots();
  const deadline = Date.now() + Number(process.env.TARGET_WAIT_MS || 2_000);
  let reason = '';
  for (;;) {
    try {
      await fetch(`${BASE_URL}/login`, { redirect: 'manual', signal: AbortSignal.timeout(3_000) });
      delete process.env.ACCEPTANCE_TARGET_DOWN;
      return;
    } catch (e) {
      const err = e as Error & { cause?: { code?: string; message?: string } };
      reason = err.cause?.code || err.cause?.message || err.message;
    }
    if (Date.now() >= deadline) break;
    await new Promise((r) => setTimeout(r, 250));
  }
  process.env.ACCEPTANCE_TARGET_DOWN = reason || 'aucune réponse';
  process.stderr.write(`[acceptance] cible injoignable : ${BASE_URL} (${process.env.ACCEPTANCE_TARGET_DOWN})\n`);
}
