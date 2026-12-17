import { test, expect, type Visitor } from '../lib/fixtures';
import { annexPages, proposeOk } from '../lib/app';
import { BASE_URL, sleep } from '../lib/env';

/**
 * W1 : premier chargement de chaque page, cache vide, avec tout ce qu'elle charge : moins de 100 Kio transférés
 * (octets reçus sur le réseau, en-têtes compris, mesurés par Chrome). W2 : aucune ressource d'un autre domaine.
 * JavaScript actif, grand écran puis 375 px.
 */

const LIMIT = 100 * 1024;

type Load = { bytes: number; requests: { url: string; bytes: number }[]; foreign: string[] };

async function firstLoad(v: Visitor, path: string): Promise<Load> {
  const cdp = await v.context.newCDPSession(v.page);
  await cdp.send('Network.enable');
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: true });
  const urls = new Map<string, string>();
  const sizes = new Map<string, number>();
  const foreign: string[] = [];
  const origin = new URL(BASE_URL).origin;
  cdp.on('Network.requestWillBeSent', (e) => {
    urls.set(e.requestId, e.request.url);
    const u = e.request.url;
    if (!u.startsWith('data:') && !u.startsWith('blob:') && !u.startsWith('about:') && new URL(u).origin !== origin) foreign.push(u);
  });
  cdp.on('Network.loadingFinished', (e) => sizes.set(e.requestId, e.encodedDataLength));
  cdp.on('Network.loadingFailed', (e) => { if (!sizes.has(e.requestId)) sizes.set(e.requestId, 0); });
  await v.page.goto(path, { waitUntil: 'load' });
  // Ce que la page charge après l'événement load (polices, modules différés).
  let last = -1;
  for (let i = 0; i < 20 && last !== sizes.size; i++) { last = sizes.size; await sleep(250); }
  await cdp.detach();
  const requests = [...sizes.entries()].map(([id, bytes]) => ({ url: urls.get(id) ?? id, bytes }));
  return { bytes: requests.reduce((a, r) => a + r.bytes, 0), requests, foreign };
}

async function pagesWithWithdraw(visitor: (o?: object) => Promise<Visitor>, data: import('../lib/dataset').Dataset) {
  const prep = await visitor();
  const city = data.cases.propo[38];
  const cid = await proposeOk(prep.page, city, { value: 'Pour le poids' });
  return {
    cookies: await prep.context.storageState(),
    pages: [...annexPages(data), { label: 'confirmation du retrait', path: `/cities/${city}/corrections/${cid}/withdraw` }, { label: 'villes, 100 lignes', path: '/cities?size=100' }],
  };
}

for (const [n, narrow] of [[1, false], [2, true]] as const) {
  test(`W1-0${n} Moins de 100 Kio transférés au premier chargement de chaque page${narrow ? ', à 375 px' : ''}`, async ({ visitor, data }) => {
    const { cookies, pages } = await pagesWithWithdraw(visitor, data);
    const over: string[] = [];
    for (const p of pages) {
      const v = await visitor({ javaScript: true, storageState: cookies, ...(narrow ? { viewport: { width: 375, height: 740 } } : {}) });
      const load = await firstLoad(v, p.path);
      if (load.bytes >= LIMIT) {
        const top = load.requests.sort((a, b) => b.bytes - a.bytes).slice(0, 5).map((r) => `${r.url} ${r.bytes} o`).join(', ');
        over.push(`${p.label} (${p.path}) : ${load.bytes} octets (${top})`);
      }
      await v.context.close();
    }
    expect(over, 'pages de 100 Kio ou plus').toEqual([]);
  });
}

test('W2-01 Aucune ressource n\'est chargée depuis un autre domaine', async ({ visitor, data }) => {
  const { cookies, pages } = await pagesWithWithdraw(visitor, data);
  const found: string[] = [];
  for (const p of pages) {
    const v = await visitor({ javaScript: true, storageState: cookies });
    const load = await firstLoad(v, p.path);
    for (const u of load.foreign) found.push(`${p.label} : ${u}`);
    await v.context.close();
  }
  expect(found).toEqual([]);
});
