import { test as base, expect, type APIRequestContext, type BrowserContext, type Page } from '@playwright/test';
import { ACTION_TIMEOUT, BASE_URL, JS_ENABLED, NAVIGATION_TIMEOUT, REF, TEST_TOKEN } from './env';
import { Api, createToken, expectPath, login, newClient, signup, type Creds } from './app';
import { dataset, type Dataset, type User } from './dataset';
import { Slots } from './slots';
import { setClock, testCall } from './testapi';

export { expect };

/** Un navigateur isolé (ses propres cookies). `request` partage les cookies de `page`. */
export type Visitor = { context: BrowserContext; page: Page; request: APIRequestContext };

/** Un utilisateur connecté : client inscrit par `/signup`, ou compte du jeu importé. */
export type Actor = Visitor &
  Creds & {
    name: string;
    /** Client de l'API avec un jeton créé à la demande par `/settings` (une seule fois). */
    api(): Promise<Api>;
  };

type Fixtures = {
  targetUp: void;
  clock: void;
  /** Ouvre un navigateur anonyme. */
  visitor: (opts?: { javaScript?: boolean; storageState?: Awaited<ReturnType<BrowserContext['storageState']>> }) => Promise<Visitor>;
  /** Inscrit un nouveau client à l'adresse unique ; `name` fixe son nom. */
  client: (prefix?: string, name?: string) => Promise<Actor>;
  /** Connecte un membre du personnel du jeu (0 : celui de plus petit identifiant). */
  staff: (index?: number) => Promise<Actor & { id: number }>;
  /** Connecte l'administrateur du jeu. */
  admin: () => Promise<Actor & { id: number }>;
  /** Connecte un compte quelconque du jeu, par identifiant. */
  imported: (userId: number) => Promise<Actor & { id: number }>;
  /** Client de l'API sans jeton ni cookie. */
  anonymousApi: Api;
  /** Créneaux réservés à ce test (voir lib/slots.ts). */
  slots: Slots;
  /** Le jeu importé, lu dans les fichiers CSV. */
  data: Dataset;
};

/** Rend l'horloge réelle. À appeler en fin de fichier : `test.afterAll(realClock)`. */
export async function realClock(): Promise<void> {
  if (process.env.ACCEPTANCE_TARGET_DOWN || TEST_TOKEN === '') return;
  await testCall('PUT', '/_test/clock', { body: { now: null } }).catch(() => undefined);
}

export const test = base.extend<Fixtures>({
  // Rien n'écoute sur BASE_URL : chaque test échoue aussitôt, sans ouvrir de navigateur.
  targetUp: [
    async ({}, use) => {
      const down = process.env.ACCEPTANCE_TARGET_DOWN;
      if (down) throw new Error(`Cible injoignable : ${BASE_URL} (${down})`);
      if (TEST_TOKEN === '') throw new Error('Variable TEST_TOKEN absente : la suite a besoin des points d\'accès /_test/ (annexe C)');
      await use();
    },
    { auto: true },
  ],

  // Chaque test commence à la date de référence du jeu, horloge fixée.
  clock: [
    async ({ targetUp }, use) => {
      void targetUp;
      await setClock(REF);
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

  client: async ({ visitor, request }, use) => {
    await use(async (prefix = 'cli', name?: string) => {
      const v = await visitor();
      const c = newClient(prefix, name);
      await signup(v.page, c);
      await expectPath(v.page, '/bookings');
      let api: Api | null = null;
      return { ...v, ...c, api: async () => (api ??= new Api(request, await createToken(v.page))) };
    });
  },

  imported: async ({ visitor, request, data }, use) => {
    await use(async (userId: number) => {
      const u: User = data.user(userId);
      const v = await visitor();
      await login(v.page, u);
      await expectPath(v.page, u.role === 'client' ? '/bookings' : '/staff/bookings');
      let api: Api | null = null;
      return {
        ...v,
        id: u.id,
        name: u.name,
        email: u.email,
        password: u.password,
        api: async () => (api ??= new Api(request, await createToken(v.page))),
      };
    });
  },

  staff: async ({ imported, data }, use) => {
    await use((index = 0) => imported(data.staff[index].id));
  },

  admin: async ({ imported, data }, use) => {
    await use(() => imported(data.admin.id));
  },

  anonymousApi: async ({ request }, use) => {
    await use(new Api(request, null));
  },

  slots: async ({}, use, testInfo) => {
    await use(new Slots(/[\\/]security[\\/]/.test(testInfo.file) ? 'security' : 'functional'));
  },

  data: async ({}, use) => {
    await use(dataset());
  },
});
