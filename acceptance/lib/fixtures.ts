import { test as base, expect, type APIRequestContext, type BrowserContext, type Page } from '@playwright/test';
import { ACTION_TIMEOUT, BASE_URL, JS_ENABLED, NAVIGATION_TIMEOUT } from './env';
import { Api, createToken, expectPath, newCreds, signup, type Creds } from './app';

export { expect };

/** Un navigateur isolé (ses propres cookies). `request` partage les cookies de `page`. */
export type Visitor = { context: BrowserContext; page: Page; request: APIRequestContext };

/** Un utilisateur inscrit par `/signup`, avec sa session ouverte. */
export type Actor = Visitor &
  Creds & {
    /** Client de l'API avec un jeton créé à la demande par `/settings` (une seule fois). */
    api(): Promise<Api>;
  };

type Fixtures = {
  targetUp: void;
  /** Ouvre un navigateur anonyme. */
  visitor: (opts?: { javaScript?: boolean; storageState?: Awaited<ReturnType<BrowserContext['storageState']>> }) => Promise<Visitor>;
  /** Inscrit un nouvel utilisateur à l'adresse unique. */
  actor: (prefix?: string) => Promise<Actor>;
  /** Client de l'API sans jeton ni cookie. */
  anonymousApi: Api;
};

export const test = base.extend<Fixtures>({
  // Rien n'écoute sur BASE_URL : chaque test échoue aussitôt, sans ouvrir de navigateur.
  targetUp: [
    async ({}, use) => {
      const down = process.env.ACCEPTANCE_TARGET_DOWN;
      if (down) throw new Error(`Cible injoignable : ${BASE_URL} (${down})`);
      await use();
    },
    { auto: true },
  ],

  visitor: async ({ browser }, use) => {
    const contexts: BrowserContext[] = [];
    await use(async (opts = {}) => {
      const context = await browser.newContext({
        baseURL: BASE_URL,
        javaScriptEnabled: opts.javaScript ?? JS_ENABLED,
        storageState: opts.storageState,
      });
      contexts.push(context);
      context.setDefaultTimeout(ACTION_TIMEOUT);
      context.setDefaultNavigationTimeout(NAVIGATION_TIMEOUT);
      const page = await context.newPage();
      return { context, page, request: context.request };
    });
    for (const c of contexts) await c.close();
  },

  actor: async ({ visitor, request }, use) => {
    await use(async (prefix = 'acc') => {
      const v = await visitor();
      const creds = newCreds(prefix);
      await signup(v.page, creds);
      await expectPath(v.page, '/');
      let api: Api | null = null;
      return {
        ...v,
        ...creds,
        api: async () => (api ??= new Api(request, await createToken(v.page))),
      };
    });
  },

  anonymousApi: async ({ request }, use) => {
    await use(new Api(request, null));
  },
});
