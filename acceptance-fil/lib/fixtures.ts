import { test as base, expect, type APIRequestContext, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { ACTION_TIMEOUT, BASE_URL, JS_ENABLED, NAVIGATION_TIMEOUT } from './env';
import { Api } from './api';
import { createToken, login, newAccount, signup, type Account } from './app';
import { dataset, type Dataset } from './dataset';
import { mail } from './mail';

export { expect };

/** Un navigateur isolé (ses propres cookies). `request` partage les cookies de `page`. */
export type Visitor = { context: BrowserContext; page: Page; request: APIRequestContext };
/** Un compte connecté dans son navigateur, avec un jeton d'API. */
export type Actor = Visitor & Account & { api: Api };
export type Member = Account & { api: Api };

type Options = { javaScript?: boolean; storageState?: Awaited<ReturnType<BrowserContext['storageState']>> };
type Fixtures = {
  targetUp: void;
  /** Ouvre un navigateur anonyme. */
  visitor: (opts?: Options) => Promise<Visitor>;
  /** Inscrit un compte neuf par `/signup` et crée son jeton par `/settings`. */
  account: (over?: Partial<Account>, opts?: Options) => Promise<Actor>;
  /** Connecte un compte du jeu importé. À lire seulement : d'autres tests comptent ses lignes. */
  imported: (handle: string) => Promise<Actor>;
  /** Le service e-mail, remis en marche avant et après le test. */
  mailbox: typeof mail;
  data: Dataset;
};
type WorkerFixtures = {
  /** 24 comptes neufs, partagés par les tests de concurrence : ils n'agissent que sur des lignes neuves. */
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
      return { ...v, ...c, api };
    });
  },

  imported: async ({ visitor, data }, use) => {
    await use(async (handle) => {
      const u = data.user(handle);
      const v = await visitor();
      await login(v.page, u);
      return { ...v, email: u.email, password: u.password, handle: u.handle, name: u.name, api: new Api(await createToken(v.page)) };
    });
  },

  mailbox: async ({}, use) => {
    await mail.mode('ok');
    await use(mail);
    await mail.mode('ok');
  },

  data: async ({}, use) => {
    await use(dataset());
  },

  crowd: [
    async ({ browser }, use) => {
      const members: Member[] = [];
      for (let i = 0; i < 24; i++) {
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
