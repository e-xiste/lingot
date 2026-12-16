import { test as base, expect, type APIRequestContext, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { ACTION_TIMEOUT, BASE_URL, JS_ENABLED, NAVIGATION_TIMEOUT, uid } from './env';
import { Api, type ApiNotebook } from './api';
import { createToken, login, newAccount, signup, type Account } from './app';
import { dataset, type Dataset } from './dataset';

export { expect };

/** Un navigateur isolé (ses propres cookies). `request` partage les cookies de `page`. */
export type Visitor = { context: BrowserContext; page: Page; request: APIRequestContext };
/** Un compte connecté dans son navigateur, avec un jeton d'API et son identifiant (`user_id`). */
export type Actor = Visitor & Account & { api: Api; id: number };
export type Member = Account & { api: Api };
/** Un carnet neuf et ses quatre comptes : owner, editor, reader, et un compte qui n'en est pas membre. */
export type Team = { nb: ApiNotebook; owner: Actor; editor: Actor; reader: Actor; outsider: Actor };

type Options = { javaScript?: boolean; storageState?: Awaited<ReturnType<BrowserContext['storageState']>> };
type Fixtures = {
  targetUp: void;
  /** Ouvre un navigateur anonyme. */
  visitor: (opts?: Options) => Promise<Visitor>;
  /** Inscrit un compte neuf par `/signup` et crée son jeton par `/settings`. */
  account: (over?: Partial<Account>, opts?: Options) => Promise<Actor>;
  /** Connecte un compte du jeu importé. À lire seulement : d'autres tests comptent ses lignes. */
  imported: (key: string) => Promise<Actor>;
  /** Un carnet neuf, avec un editor, un reader (invités par l'API) et un compte extérieur. */
  team: (opts?: Options) => Promise<Team>;
  data: Dataset;
};
type WorkerFixtures = {
  /** 16 comptes neufs, partagés par les tests de concurrence : ils n'agissent que sur des lignes neuves. */
  crowd: Member[];
};

async function newVisitor(browser: Browser, opts: Options = {}): Promise<Visitor> {
  const context = await browser.newContext({ baseURL: BASE_URL, javaScriptEnabled: opts.javaScript ?? JS_ENABLED, storageState: opts.storageState });
  context.setDefaultTimeout(ACTION_TIMEOUT);
  context.setDefaultNavigationTimeout(NAVIGATION_TIMEOUT);
  return { context, page: await context.newPage(), request: context.request };
}

export const test = base.extend<Fixtures, WorkerFixtures>({
  // Rien n'écoute sur BASE_URL : chaque test échoue aussitôt, sans ouvrir de navigateur.
  targetUp: [
    async ({}, use) => {
      if (process.env.ACCEPTANCE_TARGET_DOWN) throw new Error(`Cible injoignable : ${BASE_URL}`);
      await use();
    },
    { auto: true },
  ],

  visitor: async ({ browser }, use) => {
    const contexts: BrowserContext[] = [];
    await use(async (opts) => {
      const v = await newVisitor(browser, opts);
      contexts.push(v.context);
      return v;
    });
    for (const c of contexts) await c.close();
  },

  account: async ({ visitor }, use) => {
    await use(async (over, opts = {}) => {
      // La préparation se fait sans JavaScript ; le navigateur demandé reprend ensuite la session.
      let v = await visitor(opts.javaScript ? { javaScript: false } : opts);
      const c = newAccount(over);
      await signup(v.page, c);
      const api = new Api(await createToken(v.page));
      if (opts.javaScript) v = await visitor({ javaScript: true, storageState: await v.context.storageState() });
      return { ...v, ...c, api, id: 0 };
    });
  },

  imported: async ({ visitor, data }, use) => {
    await use(async (key) => {
      const u = data.user(key);
      const v = await visitor();
      await login(v.page, u);
      return { ...v, email: u.email, password: u.password, name: u.name, api: new Api(await createToken(v.page)), id: u.id };
    });
  },

  team: async ({ account }, use) => {
    await use(async (opts) => {
      const [owner, editor, reader, outsider] = [await account({}, opts), await account({}, opts), await account({}, opts), await account({}, opts)];
      const nb = await owner.api.createNotebook(`Carnet ${uid()}`);
      editor.id = (await owner.api.invite(nb.id, editor.email, 'editor')).user_id;
      reader.id = (await owner.api.invite(nb.id, reader.email, 'reader')).user_id;
      owner.id = (await owner.api.members(nb.id)).find((m) => m.role === 'owner')!.user_id;
      return { nb, owner, editor, reader, outsider };
    });
  },

  data: async ({}, use) => {
    await use(dataset());
  },

  crowd: [
    async ({ browser }, use) => {
      const members: Member[] = [];
      for (let i = 0; i < 16; i++) {
        const v = await newVisitor(browser);
        const c = newAccount();
        await signup(v.page, c);
        members.push({ ...c, api: new Api(await createToken(v.page)) });
        await v.context.close();
      }
      await use(members);
    },
    { scope: 'worker', timeout: 180_000 },
  ],
});

/** Un carnet de l'owner où toute la foule est editor. */
export async function crowdNotebook(owner: Api, crowd: Member[]): Promise<number> {
  const nb = await owner.createNotebook('Foule');
  await Promise.all(crowd.map((m) => owner.invite(nb.id, m.email, 'editor')));
  return nb.id;
}
