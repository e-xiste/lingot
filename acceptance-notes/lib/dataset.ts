import fs from 'node:fs';
import path from 'node:path';
import { DATA_DIR, cmpCodePoints, lowerSimple } from './env';

/** Le petit jeu importé, relu dans les fichiers CSV : les attentes des tests en viennent. */
export type User = { id: number; email: string; password: string; name: string };
export type Notebook = { id: number; name: string; createdAt: string };
export type Member = { notebook: number; user: number; role: string };
export type Note = {
  id: number; notebook: number; author: number; title: string; body: string; pinned: boolean; remindOn: string | null;
  createdAt: string; updatedAt: string; keywords: string[];
};
export type Cases = {
  taille: string;
  users: Record<string, number>;
  notebooks: Record<string, number>;
  notes: Record<string, number>;
  rare: string;
  second: string;
};

function parseCsv(file: string): string[][] {
  const text = fs.readFileSync(path.join(DATA_DIR, file), 'utf8');
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  while (i < text.length) {
    let field = '';
    if (text[i] === '"') {
      for (i++; ; i++) {
        if (text[i] === '"') {
          if (text[i + 1] !== '"') break;
          i++;
        }
        field += text[i];
      }
      i++;
    } else {
      while (i < text.length && text[i] !== ',' && text[i] !== '\n') field += text[i++];
    }
    row.push(field);
    if (text[i] === '\n' || i >= text.length) {
      rows.push(row);
      row = [];
    }
    i++;
  }
  return rows.slice(1);
}

/** Ordre d'un carnet (3.5) : épinglées d'abord, dernière modification décroissante, identifiant décroissant. */
export const listOrder = (a: Note, b: Note) =>
  Number(b.pinned) - Number(a.pinned) || (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : b.id - a.id);
/** Ordre de la recherche (3.7). */
export const dateOrder = (a: Note, b: Note) => (a.updatedAt < b.updatedAt ? 1 : a.updatedAt > b.updatedAt ? -1 : b.id - a.id);
/** Ordre des rappels (3.6). */
export const remindOrder = (a: Note, b: Note) => (a.remindOn! < b.remindOn! ? -1 : a.remindOn! > b.remindOn! ? 1 : a.id - b.id);

export class Dataset {
  readonly cases: Cases;
  readonly users: User[];
  readonly notebooks: Notebook[];
  readonly members: Member[];
  readonly notes: Note[];

  constructor() {
    this.cases = JSON.parse(fs.readFileSync(`${DATA_DIR}.cas.json`, 'utf8')) as Cases;
    if (this.cases.taille !== 'petit') throw new Error(`ces tests exigent le petit jeu ; ${DATA_DIR} est le ${this.cases.taille} jeu`);
    this.users = parseCsv('users.csv').map(([id, email, password, name]) => ({ id: Number(id), email, password, name }));
    this.notebooks = parseCsv('notebooks.csv').map(([id, name, createdAt]) => ({ id: Number(id), name, createdAt }));
    this.members = parseCsv('members.csv').map(([nb, u, role]) => ({ notebook: Number(nb), user: Number(u), role }));
    this.notes = parseCsv('notes.csv').map(([id, nb, author, title, body, pinned, remind, createdAt, updatedAt]) => ({
      id: Number(id), notebook: Number(nb), author: Number(author), title, body, pinned: pinned === 'true', remindOn: remind || null,
      createdAt, updatedAt, keywords: [],
    }));
    for (const [id, word] of parseCsv('note_keywords.csv')) this.notes[Number(id) - 1].keywords.push(word);
    for (const n of this.notes) n.keywords.sort(cmpCodePoints);
  }

  user(key: string): User {
    const id = this.cases.users[key];
    if (!id) throw new Error(`jeu de données : pas de compte ${key}`);
    return this.users[id - 1];
  }
  nb(key: string): number {
    const id = this.cases.notebooks[key];
    if (!id) throw new Error(`jeu de données : pas de carnet ${key}`);
    return id;
  }
  note(id: number): Note {
    return this.notes[id - 1];
  }
  role(notebook: number, user: number): string | null {
    return this.members.find((m) => m.notebook === notebook && m.user === user)?.role ?? null;
  }
  /** Mes carnets, par ordre des points de code du nom, puis identifiant. */
  notebooksOf(user: number): (Notebook & { role: string; count: number })[] {
    return this.members.filter((m) => m.user === user)
      .map((m) => ({ ...this.notebooks[m.notebook - 1], role: m.role, count: this.notesOf(m.notebook).length }))
      .sort((a, b) => cmpCodePoints(a.name, b.name) || a.id - b.id);
  }
  notesOf(notebook: number): Note[] {
    return this.notes.filter((n) => n.notebook === notebook).sort(listOrder);
  }
  /** Membres : owner d'abord, puis par adresse (en minuscules). */
  membersOf(notebook: number): (User & { role: string })[] {
    return this.members.filter((m) => m.notebook === notebook)
      .map((m) => ({ ...this.users[m.user - 1], role: m.role }))
      .sort((a, b) => Number(b.role === 'owner') - Number(a.role === 'owner') || cmpCodePoints(a.email.toLowerCase(), b.email.toLowerCase()));
  }
  /** Mots-clés d'un carnet avec leur nombre de notes, par ordre des points de code. */
  keywordsOf(notebook: number): { word: string; count: number }[] {
    const counts = new Map<string, number>();
    for (const n of this.notes) if (n.notebook === notebook) for (const w of n.keywords) counts.set(w, (counts.get(w) ?? 0) + 1);
    return [...counts].map(([word, count]) => ({ word, count })).sort((a, b) => cmpCodePoints(a.word, b.word));
  }
  remindersOf(user: number): Note[] {
    const mine = new Set(this.members.filter((m) => m.user === user).map((m) => m.notebook));
    return this.notes.filter((n) => mine.has(n.notebook) && n.remindOn).sort(remindOrder);
  }
  search(user: number, term: string): Note[] {
    const words = term.split(/[ \t\n]+/).filter((w) => w !== '').map(lowerSimple);
    const mine = new Set(this.members.filter((m) => m.user === user).map((m) => m.notebook));
    return this.notes.filter((n) => mine.has(n.notebook) && words.every((w) => lowerSimple(n.title).includes(w) || lowerSimple(n.body).includes(w)))
      .sort(dateOrder);
  }
}

let cached: Dataset | null = null;
export const dataset = (): Dataset => (cached ??= new Dataset());
