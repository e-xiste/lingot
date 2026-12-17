import { test, expect } from '../lib/fixtures';
import { annexPages, proposeOk, raw } from '../lib/app';

/** S4 : en-tête Content-Security-Policy qui interdit le script en ligne (script-src sans 'unsafe-inline'). */

/** Directive qui gouverne les scripts : script-src, à défaut default-src. */
function scriptSrc(csp: string): string | null {
  const dirs = new Map(csp.split(';').map((d) => d.trim().split(/\s+/)).filter((d) => d[0]).map((d) => [d[0].toLowerCase(), d.slice(1).join(' ')]));
  return dirs.get('script-src') ?? dirs.get('default-src') ?? null;
}

test('S4-01 Chaque page porte une CSP dont script-src (ou default-src) n\'autorise pas \'unsafe-inline\'', async ({ visitor, data }) => {
  const v = await visitor();
  const id = data.cases.propo[23];
  const cid = await proposeOk(v.page, id, { value: 'CSP' });
  const paths = [...annexPages(data).map((p) => p.path), `/cities/${id}?tab=corrections`, `/cities/${id}/corrections/${cid}/withdraw`, '/cities?q=a', '/nexiste-pas'];
  for (const path of paths) {
    const res = await raw(v.request, path);
    const headers = res.headersArray().filter((h) => h.name.toLowerCase() === 'content-security-policy').map((h) => h.value);
    expect(headers.length, `${path} : en-tête Content-Security-Policy`).toBeGreaterThan(0);
    for (const csp of headers) {
      const src = scriptSrc(csp);
      expect(src, `${path} : script-src ou default-src dans « ${csp} »`).not.toBeNull();
      expect(src!.toLowerCase(), `${path} : pas de 'unsafe-inline'`).not.toContain("'unsafe-inline'");
      expect(src!, `${path} : pas de joker`).not.toMatch(/(^|\s)(\*|https?:|data:)(\s|$)/);
    }
  }
});

test('S4-02 La CSP est appliquée : un script en ligne ajouté à la page ne s\'exécute pas', async ({ visitor }) => {
  const { page } = await visitor({ javaScript: true });
  await page.goto('/about');
  const ran = await page.evaluate(() => new Promise<boolean>((resolve) => {
    (window as unknown as { __inline?: boolean }).__inline = false;
    const s = document.createElement('script');
    s.textContent = 'window.__inline = true;';
    document.body.appendChild(s);
    setTimeout(() => resolve((window as unknown as { __inline?: boolean }).__inline === true), 100);
  }));
  expect(ran, 'script en ligne bloqué').toBe(false);
});
