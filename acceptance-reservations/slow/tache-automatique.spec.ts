import { test, expect, realClock } from '../lib/fixtures';
import type { ApiBooking } from '../lib/app';
import { SVC } from '../lib/dataset';
import { HOUR, dateOf } from '../lib/env';
import { clearOutbox, getClock, outbox, setClock } from '../lib/testapi';

test.afterAll(realClock);

/**
 * Seul test en horloge réelle : il attend que l'application lance elle-même la tâche planifiée
 * (annexe C.3 : toutes les 60 secondes, constat possible sous 90 secondes). Lancé à part :
 * ./run.sh slow.
 */
test('L en horloge réelle, la tâche planifiée tourne d\'elle-même en moins de 90 secondes', async ({ client, data }) => {
  test.setTimeout(240_000);
  const me = await client('lent');
  const api = await me.api();

  // Horloge fixée un peu plus de deux heures avant l'heure réelle : la réservation créée
  // maintenant sera « vieille de 2 heures » dès que l'horloge redeviendra réelle.
  const real = Date.parse((await setClock(null)).now);
  await setClock(real - 2 * HOUR - 60_000);

  // Un créneau libre dans les jours qui suivent l'heure réelle (hors de la zone des autres tests).
  let booking: ApiBooking | null = null;
  for (let d = 2; d <= 20 && booking === null; d++) {
    const date = dateOf(real + d * 24 * HOUR);
    for (const member of data.staff) {
      const free = await api.mustSlots(SVC.diagnostic, date, member.id);
      if (free.length === 0) continue;
      booking = await api.mustBook({ service_id: SVC.diagnostic, staff_id: member.id, start: free[free.length - 1] });
      break;
    }
  }
  expect(booking, 'un créneau libre').not.toBeNull();
  const created = booking as ApiBooking;
  await clearOutbox();

  // Horloge fixée : les exécutions automatiques sont suspendues. Horloge rendue : elles reprennent.
  expect((await setClock(null)).fixed).toBe(false);
  const deadline = Date.now() + 90_000;
  let status = 'pending';
  while (Date.now() < deadline && status === 'pending') {
    await new Promise((r) => setTimeout(r, 3_000));
    status = (await api.mustGet(created.id)).status;
  }
  expect((await getClock()).fixed, 'l\'horloge est restée réelle pendant l\'attente').toBe(false);
  expect(await api.mustGet(created.id)).toMatchObject({ status: 'cancelled', cancel_reason: 'expired' });
  const mails = (await outbox()).filter((m) => m.booking_id === created.id);
  expect(mails.map((m) => [m.kind, m.to])).toEqual([['booking_cancelled', me.email]]);
});
