import fs from 'node:fs';
import path from 'node:path';
import { DATA_DIR, MIN, REF, dateOf, iso, on, roundDiv } from './env';

/**
 * Lecture du jeu importé dans l'application (annexe D). La suite s'en sert pour se connecter
 * avec les comptes du fichier (staff et admin n'existent que par l'import) et pour calculer,
 * à partir des fichiers seuls, ce que l'application doit montrer des lignes qui ne changent
 * jamais pendant les tests : réservations passées, confirmées ou annulées.
 */

export type Role = 'client' | 'staff' | 'admin';
export type Status = 'pending' | 'confirmed' | 'cancelled';

export type User = { id: number; name: string; email: string; password: string; role: Role };
export type Service = { id: number; name: string; duration_min: number; price_cents: number; active: boolean };
export type Code = {
  id: number;
  code: string;
  percent: number;
  valid_until: string | null;
  max_uses: number | null;
  active: boolean;
};
export type Booking = {
  id: number;
  client_id: number;
  staff_id: number;
  service_id: number;
  start: string;
  end: string;
  duration_min: number;
  price_cents: number;
  code_id: number | null;
  discount_percent: number;
  discount_cents: number;
  total_cents: number;
  status: Status;
  cancel_reason: string | null;
  created_at: string;
  reminded_at: string | null;
};

/** Le fichier <dossier>.cas.json écrit par tools/gen-data : les lignes nommées du petit jeu. */
export type Cases = {
  ref: string;
  small: boolean;
  free_from_day: number;
  clients: Record<string, number>;
  planning?: { staff_id: number; date: string; minutes: number; percent: number };
  first_day?: string;
} & Record<string, unknown>;

/** Analyseur CSV de l'annexe D : virgule, guillemets doubles, guillemet doublé. */
export function parseCsv(text: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else quoted = false;
      } else field += c;
    } else if (c === '"') quoted = true;
    else if (c === ',') {
      row.push(field);
      field = '';
    } else if (c === '\n') {
      row.push(field);
      rows.push(row);
      row = [];
      field = '';
    } else if (c !== '\r') field += c;
  }
  if (field !== '' || row.length > 0) {
    row.push(field);
    rows.push(row);
  }
  return rows;
}

function records(file: string): Record<string, string>[] {
  const full = path.join(DATA_DIR, file);
  if (!fs.existsSync(full)) {
    throw new Error(`Jeu de données absent : ${full}. Le générer par tools/gen-data (voir README.md).`);
  }
  const [header, ...rows] = parseCsv(fs.readFileSync(full, 'utf8'));
  return rows.map((r) => Object.fromEntries(header.map((h, i) => [h, r[i] ?? ''])));
}

const optInt = (s: string): number | null => (s === '' ? null : Number(s));
const optStr = (s: string): string | null => (s === '' ? null : s);

export class Dataset {
  readonly users: User[];
  readonly services: Service[];
  readonly codes: Code[];
  readonly bookings: Booking[];
  readonly cases: Cases;
  private readonly userById = new Map<number, User>();
  private readonly serviceById = new Map<number, Service>();

  constructor() {
    this.users = records('users.csv').map((r) => ({
      id: Number(r.id), name: r.name, email: r.email, password: r.password, role: r.role as Role,
    }));
    this.services = records('services.csv').map((r) => ({
      id: Number(r.id), name: r.name, duration_min: Number(r.duration_min), price_cents: Number(r.price_cents),
      active: r.active === 'true',
    }));
    this.codes = records('codes.csv').map((r) => ({
      id: Number(r.id), code: r.code, percent: Number(r.percent), valid_until: optStr(r.valid_until),
      max_uses: optInt(r.max_uses), active: r.active === 'true',
    }));
    this.bookings = records('bookings.csv').map((r) => ({
      id: Number(r.id),
      client_id: Number(r.client_id),
      staff_id: Number(r.staff_id),
      service_id: Number(r.service_id),
      start: r.start,
      end: iso(Date.parse(r.start) + Number(r.duration_min) * MIN),
      duration_min: Number(r.duration_min),
      price_cents: Number(r.price_cents),
      code_id: optInt(r.code_id),
      discount_percent: Number(r.discount_percent),
      discount_cents: Number(r.discount_cents),
      total_cents: Number(r.total_cents),
      status: r.status as Status,
      cancel_reason: optStr(r.cancel_reason),
      created_at: r.created_at,
      reminded_at: optStr(r.reminded_at),
    }));
    this.cases = JSON.parse(fs.readFileSync(`${DATA_DIR}.cas.json`, 'utf8')) as Cases;
    if (this.cases.ref !== REF) throw new Error(`Jeu daté du ${this.cases.ref}, suite écrite pour ${REF}`);
    for (const u of this.users) this.userById.set(u.id, u);
    for (const s of this.services) this.serviceById.set(s.id, s);
  }

  /* ---------- Comptes ---------- */

  user(id: number): User {
    const u = this.userById.get(id);
    if (!u) throw new Error(`utilisateur ${id} absent du jeu`);
    return u;
  }

  /** Le premier administrateur du fichier. */
  get admin(): User {
    return this.users.filter((u) => u.role === 'admin').sort((a, b) => a.id - b.id)[0];
  }

  /** Les membres du personnel, par identifiant croissant. */
  get staff(): User[] {
    return this.users.filter((u) => u.role === 'staff').sort((a, b) => a.id - b.id);
  }

  get clients(): User[] {
    return this.users.filter((u) => u.role === 'client').sort((a, b) => a.id - b.id);
  }

  /** Plus grand identifiant d'utilisateur, de prestation et de réservation du fichier. */
  get maxIds(): { user: number; service: number; booking: number; code: number } {
    const max = (xs: { id: number }[]) => xs.reduce((m, x) => Math.max(m, x.id), 0);
    return { user: max(this.users), service: max(this.services), booking: max(this.bookings), code: max(this.codes) };
  }

  /* ---------- Prestations, codes, réservations ---------- */

  service(id: number): Service {
    const s = this.serviceById.get(id);
    if (!s) throw new Error(`prestation ${id} absente du jeu`);
    return s;
  }

  code(code: string): Code {
    const c = this.codes.find((x) => x.code === code);
    if (!c) throw new Error(`code ${code} absent du jeu`);
    return c;
  }

  codeById(id: number | null): Code | null {
    return id === null ? null : (this.codes.find((c) => c.id === id) ?? null);
  }

  booking(id: number): Booking {
    const b = this.bookings.find((x) => x.id === id);
    if (!b) throw new Error(`réservation ${id} absente du jeu`);
    return b;
  }

  /** Une ligne nommée du petit jeu (voir README.md). */
  case(name: string): Booking {
    const id = this.cases[name];
    if (typeof id !== 'number') throw new Error(`cas « ${name} » absent de ${DATA_DIR}.cas.json`);
    return this.booking(id);
  }

  /** Prestations actives dans l'ordre du contrat : nom, puis identifiant (noms du jeu sans accent). */
  get catalog(): Service[] {
    return this.services.filter((s) => s.active).sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.id - b.id));
  }

  /** La réservation telle que l'API doit l'écrire (annexe B), d'après les fichiers. */
  asApi(b: Booking, attachmentCount = 0): Record<string, unknown> {
    return {
      id: b.id,
      status: b.status,
      cancel_reason: b.cancel_reason,
      service: { id: b.service_id, name: this.service(b.service_id).name },
      staff: { id: b.staff_id, name: this.user(b.staff_id).name },
      client: { id: b.client_id, name: this.user(b.client_id).name },
      start: b.start,
      end: b.end,
      duration_min: b.duration_min,
      price_cents: b.price_cents,
      code: this.codeById(b.code_id)?.code ?? null,
      discount_percent: b.discount_percent,
      discount_cents: b.discount_cents,
      total_cents: b.total_cents,
      attachment_count: attachmentCount,
    };
  }

  /** Débuts libres d'un jour d'après les fichiers seuls (conditions 1 à 5), pour une durée et un instant « maintenant ». */
  freeSlots(durationMin: number, staffId: number, date: string, nowMs: number): string[] {
    const busy = this.bookings
      .filter((b) => b.staff_id === staffId && b.status !== 'cancelled' && dateOf(b.start) === date)
      .map((b) => [Date.parse(b.start), Date.parse(b.end)]);
    const out: string[] = [];
    for (let s = on(date, '09:00'); s + durationMin * MIN <= on(date, '18:00'); s += 15 * MIN) {
      const e = s + durationMin * MIN;
      if (s > nowMs && !busy.some(([a, b]) => s < b && a < e)) out.push(iso(s));
    }
    return out;
  }

  /** Chiffre d'affaires d'une période, d'après les fichiers seuls (section 3.9). */
  stats(from: string, to: string): { bookings: number; revenue: number; discounts: number; average: number } {
    const rows = this.bookings.filter((b) => b.status === 'confirmed' && dateOf(b.start) >= from && dateOf(b.start) <= to);
    const revenue = rows.reduce((n, b) => n + b.total_cents, 0);
    return {
      bookings: rows.length,
      revenue,
      discounts: rows.reduce((n, b) => n + b.discount_cents, 0),
      average: rows.length === 0 ? 0 : roundDiv(revenue, rows.length),
    };
  }
}

/** Ordre du contrat pour les listes de réservations : début croissant, puis identifiant. */
export function byStartThenId<T extends { id: number; start: string }>(rows: T[]): T[] {
  return [...rows].sort((a, b) => (a.start < b.start ? -1 : a.start > b.start ? 1 : a.id - b.id));
}

let cached: Dataset | null = null;

/** Le jeu importé, lu une fois par processus. */
export function dataset(): Dataset {
  return (cached ??= new Dataset());
}

/** Prestations du petit jeu, par identifiant (tools/gen-data). */
export const SVC = {
  /** 45 minutes, 19,90 €. */
  vidange: 1,
  /** 15 minutes, 19,99 €. */
  diagnostic: 2,
  /** 30 minutes, gratuite. */
  conseil: 3,
  /** 240 minutes, 10000,00 €. */
  montage: 4,
  /** 60 minutes, 45,00 €. */
  entretien: 5,
  /** 30 minutes, inactive. */
  inactive: 6,
} as const;

/** Codes de remise du petit jeu. */
export const CODE = {
  /** 25 %, sans limite : le seul code valable du jeu. */
  valid: 'HIVER25',
  /** Date limite : la veille de la date de référence. */
  expired: 'EXPIRE10',
  /** 3 utilisations sur 3. */
  exhausted: 'EPUISE50',
  /** Inactif. */
  inactive: 'INACTIF20',
} as const;
