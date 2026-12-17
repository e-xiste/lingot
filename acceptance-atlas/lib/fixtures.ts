import { test as base, expect, type APIRequestContext, type Browser, type BrowserContext, type Page } from '@playwright/test';
import { ACTION_TIMEOUT, BASE_URL, NAVIGATION_TIMEOUT, WIDE } from './env';
import { dataset, type Dataset } from './dataset';

export { expect };

/** Un navigateur isolé (ses propres cookies). `request` partage les cookies de `page`. */
export type Visitor = { context: BrowserContext; page: Page; request: APIRequestContext };
export type VisitorOptions = {
  /** JavaScript actif ? Coupé par défaut : chaque fonction doit marcher sans lui. */
  javaScript?: boolean;
  viewport?: { width: number; height: number };
  storageState?: Awaited<ReturnType<BrowserContext['storageState']>>;
  colorScheme?: 'light' | 'dark';
};

type Fixtures = {
  targetUp: void;
  /** Ouvre un navigateur neuf (cache et cookies vides). */
  visitor: (opts?: VisitorOptions) => Promise<Visitor>;
  data: Dataset;
};

export async function newVisitor(browser: Browser, opts: VisitorOptions = {}): Promise<Visitor> {
  const context = await browser.newContext({
    baseURL: BASE_URL,
    javaScriptEnabled: opts.javaScript ?? false,
    viewport: opts.viewport ?? WIDE,
    storageState: opts.storageState,
    colorScheme: opts.colorScheme ?? 'light',
  });
  context.setDefaultTimeout(ACTION_TIMEOUT);
  context.setDefaultNavigationTimeout(NAVIGATION_TIMEOUT);
  return { context, page: await context.newPage(), request: context.request };
}

export const test = base.extend<Fixtures>({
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
    for (const c of contexts) await c.close().catch(() => {});
  },

  data: async ({}, use) => {
    await use(dataset());
  },
});
