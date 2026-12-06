import fs from 'node:fs';
import path from 'node:path';
import { MIN, SUITE_DIR, at, day, iso } from './env';
import { dataset } from './dataset';

/**
 * Attribution des créneaux aux tests.
 *
 * Le petit jeu laisse entièrement libres les jours +15 à +60 après la date de référence. Chaque
 * test y prend ses propres créneaux, jamais rendus : deux tests ne visent jamais le même
 * intervalle, et rien de ce qu'un test réserve ne gêne un autre. L'unité est la journée d'un
 * membre du personnel (« jour-personne ») ; un test en prend une entière, ou seulement un bloc
 * de quelques minutes dans une journée partagée.
 *
 * Le compteur vit dans un fichier, remis à zéro au début de chaque lancement : il survit au
 * redémarrage du processus de test que Playwright fait après un échec. La suite tourne sur un
 * seul processus : pas d'accès concurrent. Conséquence : le jeu se réimporte avant chaque
 * lancement (voir README.md).
 */

export type Group = 'functional' | 'security';

// Jours réservés à chaque groupe, pour enchaîner « functional » puis « security » sans réimporter.
// Le jour +60, dernier de la fenêtre de réservation, sert aux tests de borne : rien n'y est pris ici.
const RANGES: Record<Group, { first: number; last: number }> = {
  functional: { first: 15, last: 51 },
  security: { first: 52, last: 59 },
};

const STATE_FILE = path.join(SUITE_DIR, 'test-results', 'slots.json');

type Pool = { nextCell: number; block: { cell: number; minute: number } | null };
type State = Record<Group, Pool>;

const fresh = (): State => ({
  functional: { nextCell: 0, block: null },
  security: { nextCell: 0, block: null },
});

/** Remet le compteur à zéro (début de lancement). */
export function resetSlots(): void {
  fs.mkdirSync(path.dirname(STATE_FILE), { recursive: true });
  fs.writeFileSync(STATE_FILE, JSON.stringify(fresh()));
}

function update<T>(group: Group, fn: (pool: Pool) => T): T {
  const state: State = fs.existsSync(STATE_FILE) ? (JSON.parse(fs.readFileSync(STATE_FILE, 'utf8')) as State) : fresh();
  const out = fn(state[group]);
  fs.mkdirSync(path.dirname(STATE_FILE), { recursive: true });
  fs.writeFileSync(STATE_FILE, JSON.stringify(state));
  return out;
}

/** Une journée entière d'un membre du personnel, vide au départ. */
export type StaffDay = {
  staffId: number;
  /** Décalage en jours depuis la date de référence. */
  offset: number;
  /** AAAA-MM-JJ. */
  date: string;
  /** Instant (millisecondes) de ce jour à « HH:MM » ou « HH:MM:SS ». */
  ms(time: string): number;
  /** Instant au format du contrat. */
  at(time: string): string;
};

/** Un jour entier, vide au départ pour tout le personnel. */
export type CalendarDay = { offset: number; date: string; staffIds: number[]; ms(time: string): number; at(time: string): string };

/** Un bloc de minutes consécutives chez un membre du personnel, dans une journée partagée. */
export type Block = {
  staffId: number;
  date: string;
  /** Début du bloc, en millisecondes. */
  start: number;
  /** Instant à `minutes` du début du bloc, en millisecondes. */
  ms(minutes?: number): number;
  /** Même instant au format du contrat. */
  at(minutes?: number): string;
};

export class Slots {
  constructor(readonly group: Group) {}

  private staffIds(): number[] {
    return dataset().staff.map((u) => u.id);
  }

  private cell(index: number): { staffId: number; offset: number } {
    const staff = this.staffIds();
    const range = RANGES[this.group];
    const offset = range.first + Math.floor(index / staff.length);
    if (offset > range.last) {
      throw new Error(`Plus de créneau libre pour le groupe ${this.group} : réimporter le jeu avant de relancer la suite`);
    }
    return { staffId: staff[index % staff.length], offset };
  }

  /** Une journée entière d'un membre du personnel. */
  day(): StaffDay {
    const { staffId, offset } = this.cell(update(this.group, (p) => p.nextCell++));
    return { staffId, offset, date: day(offset), ms: (t) => at(offset, t), at: (t) => iso(at(offset, t)) };
  }

  /** Un jour entier, pour tout le personnel (chiffre d'affaires d'un jour, par exemple). */
  calendarDay(): CalendarDay {
    const n = this.staffIds().length;
    const first = update(this.group, (p) => {
      p.nextCell = Math.ceil(p.nextCell / n) * n;
      const c = p.nextCell;
      p.nextCell += n;
      return c;
    });
    const { offset } = this.cell(first);
    return { offset, date: day(offset), staffIds: this.staffIds(), ms: (t) => at(offset, t), at: (t) => iso(at(offset, t)) };
  }

  /** Un bloc de `minutes` (multiple de 15) dans une journée partagée, entre 09:00 et 18:00. */
  block(minutes: number): Block {
    if (minutes % 15 !== 0 || minutes <= 0 || minutes > 540) throw new Error(`bloc de ${minutes} minutes`);
    const taken = update(this.group, (p) => {
      if (p.block === null || p.block.minute + minutes > 540) p.block = { cell: p.nextCell++, minute: 0 };
      const t = { cell: p.block.cell, minute: p.block.minute };
      p.block.minute += minutes;
      return t;
    });
    const { staffId, offset } = this.cell(taken.cell);
    const start = at(offset, '09:00') + taken.minute * MIN;
    return { staffId, date: day(offset), start, ms: (m = 0) => start + m * MIN, at: (m = 0) => iso(start + m * MIN) };
  }
}
