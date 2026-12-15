import fs from 'node:fs';
import path from 'node:path';
import { DATA_DIR } from './env';

/** Le jeu importé, relu dans les fichiers CSV : les attentes des tests en viennent. */
export type User = { id: number; email: string; password: string; handle: string; name: string };
export type Post = { id: number; author: User; replyTo: number | null; body: string; createdAt: string; likes: number; replies: number };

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

/** Du plus récent au plus ancien : date, puis identifiant (section 3.1). */
export const newestFirst = (a: Post, b: Post) => (a.createdAt < b.createdAt ? 1 : a.createdAt > b.createdAt ? -1 : b.id - a.id);

export class Dataset {
  readonly users: User[];
  readonly posts: Post[];
  readonly follows: { follower: number; followee: number; at: string }[];
  readonly likes: { user: number; post: number }[];
  private readonly byHandle: Map<string, User>;

  constructor() {
    this.users = parseCsv('users.csv').map(([id, email, password, handle, name]) => ({ id: Number(id), email, password, handle, name }));
    this.byHandle = new Map(this.users.map((u) => [u.handle, u]));
    this.posts = parseCsv('posts.csv').map(([id, author, replyTo, body, createdAt]) => ({
      id: Number(id), author: this.users[Number(author) - 1], replyTo: replyTo === '' ? null : Number(replyTo), body, createdAt, likes: 0, replies: 0,
    }));
    for (const p of this.posts) if (p.replyTo !== null) this.posts[p.replyTo - 1].replies++;
    this.follows = parseCsv('follows.csv').map(([a, b, at]) => ({ follower: Number(a), followee: Number(b), at }));
    this.likes = parseCsv('likes.csv').map(([u, p]) => ({ user: Number(u), post: Number(p) }));
    for (const l of this.likes) this.posts[l.post - 1].likes++;
  }

  user(handle: string): User {
    const u = this.byHandle.get(handle);
    if (!u) throw new Error(`jeu de données : pas de compte ${handle}`);
    return u;
  }
  postsOf(handle: string): Post[] {
    return this.posts.filter((p) => p.author.handle === handle).sort(newestFirst);
  }
  /** Réponses directes, de la plus ancienne à la plus récente. */
  repliesOf(id: number): Post[] {
    return this.posts.filter((p) => p.replyTo === id).sort(newestFirst).reverse();
  }
  feedOf(handle: string): Post[] {
    const me = this.user(handle).id;
    const seen = new Set([me, ...this.follows.filter((f) => f.follower === me).map((f) => f.followee)]);
    return this.posts.filter((p) => seen.has(p.author.id)).sort(newestFirst);
  }
  /** Identifiants publics des abonnés, du dernier abonnement au premier. */
  followersOf(handle: string): string[] {
    const me = this.user(handle).id;
    return this.follows.filter((f) => f.followee === me).sort((a, b) => (a.at < b.at ? 1 : -1)).map((f) => this.users[f.follower - 1].handle);
  }
  followingOf(handle: string): string[] {
    const me = this.user(handle).id;
    return this.follows.filter((f) => f.follower === me).sort((a, b) => (a.at < b.at ? 1 : -1)).map((f) => this.users[f.followee - 1].handle);
  }
  liked(handle: string, post: number): boolean {
    const me = this.user(handle).id;
    return this.likes.some((l) => l.user === me && l.post === post);
  }
  /** Comptes dont l'identifiant commence par `prefix`, triés par points de code, 20 au plus. */
  search(prefix: string): string[] {
    return this.users.map((u) => u.handle).filter((h) => h.startsWith(prefix)).sort().slice(0, 20);
  }
}

let cached: Dataset | null = null;
export const dataset = (): Dataset => (cached ??= new Dataset());
