import type { APIRequestContext, APIResponse, Locator } from '@playwright/test';

/**
 * Lecture d'un formulaire réel dans la page, puis rejeu par HTTP direct.
 *
 * La suite ne suppose rien sur les noms de champs, les cibles ni le balisage : elle repère
 * le formulaire par un élément du contrat (un data-testid), relève sa cible, sa méthode et
 * tous ses champs (cachés compris), puis le rejoue, éventuellement modifié, avec les
 * cookies voulus.
 */

export type FormField = {
  name: string;
  value: string;
  /** Type du contrôle : hidden, text, select, textarea, submit, ... */
  type: string;
  hidden: boolean;
  /** data-testid du contrôle, s'il en porte un. */
  testid: string | null;
};

export type FormSnapshot = {
  pageUrl: string;
  action: string;
  method: string;
  enctype: string;
  fields: FormField[];
  /** Champs de fichier du formulaire (jamais remplis à la lecture). */
  files: { name: string; testid: string | null }[];
};

/** Un fichier à envoyer dans un champ de fichier. */
export type FilePart = { name: string; mimeType: string; buffer: Buffer };

/**
 * Relève le formulaire qui contient `control` (un champ ou un bouton du contrat).
 * Si `control` est un bouton d'envoi, il est le déclencheur ; sinon c'est le premier
 * bouton d'envoi du formulaire, comme dans un navigateur.
 */
export async function readForm(control: Locator): Promise<FormSnapshot> {
  const snap = await control.evaluate((el): FormSnapshot | null => {
    type Ctl = HTMLInputElement | HTMLButtonElement | HTMLSelectElement | HTMLTextAreaElement;
    const form = ((el as HTMLInputElement).form ?? el.closest('form')) as HTMLFormElement | null;
    if (!form) return null;
    const kind = (e: Element) => (e.getAttribute('type') || '').toLowerCase();
    const isSubmitter = (e: Element) =>
      (e.tagName === 'BUTTON' && (kind(e) === '' || kind(e) === 'submit')) ||
      (e.tagName === 'INPUT' && (kind(e) === 'submit' || kind(e) === 'image'));
    const controls = Array.from(form.elements) as Ctl[];
    const submitter = isSubmitter(el) ? el : (controls.find(isSubmitter) ?? null);

    const rawAction = submitter?.getAttribute('formaction') ?? form.getAttribute('action') ?? '';
    const action = new URL(rawAction === '' ? document.URL : rawAction, document.baseURI).href;
    const method = (submitter?.getAttribute('formmethod') ?? form.getAttribute('method') ?? 'get').toLowerCase();
    const enctype = (
      submitter?.getAttribute('formenctype') ??
      form.getAttribute('enctype') ??
      'application/x-www-form-urlencoded'
    ).toLowerCase();

    const fields: FormField[] = [];
    const files: { name: string; testid: string | null }[] = [];
    for (const c of controls) {
      const name = c.getAttribute('name');
      if (!name || c.matches(':disabled')) continue;
      const testid = c.getAttribute('data-testid');
      const tag = c.tagName;
      if (tag === 'SELECT') {
        for (const o of Array.from((c as HTMLSelectElement).selectedOptions)) {
          fields.push({ name, value: o.value, type: 'select', hidden: false, testid });
        }
      } else if (tag === 'TEXTAREA') {
        fields.push({ name, value: (c as HTMLTextAreaElement).value, type: 'textarea', hidden: false, testid });
      } else if (tag === 'BUTTON') {
        if (c === submitter) fields.push({ name, value: (c as HTMLButtonElement).value, type: 'submit', hidden: false, testid });
      } else if (tag === 'INPUT') {
        const input = c as HTMLInputElement;
        const t = (input.type || 'text').toLowerCase();
        if (t === 'file') {
          files.push({ name, testid });
          continue;
        }
        if (t === 'reset' || t === 'button') continue;
        if ((t === 'submit' || t === 'image') && c !== submitter) continue;
        if ((t === 'checkbox' || t === 'radio') && !input.checked) continue;
        fields.push({ name, value: input.value, type: t, hidden: t === 'hidden', testid });
      }
    }
    return { pageUrl: document.URL, action, method, enctype, fields, files };
  });
  if (!snap) throw new Error(`readForm : aucun <form> autour de ${control}`);
  return snap;
}

const SECRET_NAME = /csrf|xsrf|token|authenticity|nonce/i;

/** Valeur qu'un attaquant peut deviner : vide, entier, mot court, date, chemin ou URL. */
function predictable(value: string): boolean {
  return (
    value === '' ||
    /^-?\d+$/.test(value) ||
    /^[A-Za-z_-]{1,12}$/.test(value) ||
    // « action:identifiant » (`done:42`) : l'acte demandé, pas un secret.
    /^[A-Za-z_-]{1,12}:\d{1,12}$/.test(value) ||
    /^\d{4}-\d{2}-\d{2}$/.test(value) ||
    value.startsWith('/') ||
    /^https?:\/\//.test(value)
  );
}

/**
 * Champs cachés tenus pour des secrets anti-CSRF : sans data-testid, et soit nommés comme
 * un jeton, soit porteurs d'une valeur qu'un attaquant ne peut pas deviner.
 */
export function secretFields(form: FormSnapshot): FormField[] {
  return form.fields.filter((f) => f.hidden && !f.testid && (SECRET_NAME.test(f.name) || !predictable(f.value)));
}

/** Copie de `form` dont les secrets prennent la valeur des champs de même nom de `donor`. */
export function withSecretsFrom(form: FormSnapshot, donor: FormSnapshot): FormSnapshot {
  const secrets = new Set(secretFields(form).map((f) => f.name));
  return {
    ...form,
    fields: form.fields.map((f) => {
      if (!secrets.has(f.name)) return f;
      const d = donor.fields.find((x) => x.hidden && x.name === f.name);
      return d ? { ...f, value: d.value } : f;
    }),
  };
}

export type ReplayOptions = {
  /** Valeurs à poser, par data-testid du champ. */
  values?: Record<string, string>;
  /** Noms de champs à retirer du corps. */
  drop?: string[];
  /** Champs à ajouter au corps, par nom (un champ que le formulaire n'a pas). */
  extra?: Record<string, string>;
  /** Fichiers à envoyer, par data-testid du champ de fichier (formulaire multipart). */
  files?: Record<string, FilePart>;
  /** En-têtes d'une requête venue d'un autre site (Origin, Referer, Sec-Fetch-Site). */
  crossSite?: boolean;
};

/**
 * Rejoue le formulaire par HTTP avec les cookies de `request`. Ne suit pas les redirections.
 * Les en-têtes Origin, Referer et Sec-Fetch-* imitent un navigateur : même origine par défaut.
 */
export async function replayForm(
  request: APIRequestContext,
  form: FormSnapshot,
  opts: ReplayOptions = {},
): Promise<APIResponse> {
  const drop = new Set(opts.drop ?? []);
  const fields = form.fields.filter((f) => !drop.has(f.name)).map((f) => ({ ...f }));
  for (const [testid, value] of Object.entries(opts.values ?? {})) {
    const targets = fields.filter((f) => f.testid === testid);
    if (targets.length === 0) throw new Error(`replayForm : aucun champ « ${testid} » dans le formulaire`);
    for (const t of targets) t.value = value;
  }
  for (const [name, value] of Object.entries(opts.extra ?? {})) {
    fields.push({ name, value, type: 'text', hidden: false, testid: null });
  }

  const origin = new URL(form.pageUrl).origin;
  const headers: Record<string, string> = opts.crossSite
    ? { Origin: 'https://attaquant.example', Referer: 'https://attaquant.example/', 'Sec-Fetch-Site': 'cross-site' }
    : { Origin: origin, Referer: form.pageUrl, 'Sec-Fetch-Site': 'same-origin' };
  headers['Sec-Fetch-Mode'] = 'navigate';
  headers['Sec-Fetch-Dest'] = 'document';
  headers['Sec-Fetch-User'] = '?1';
  headers['Accept'] = 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8';

  const common = { maxRedirects: 0, failOnStatusCode: false } as const;

  if (form.method !== 'post') {
    const url = new URL(form.action);
    url.search = '';
    for (const f of fields) url.searchParams.append(f.name, f.value);
    return request.get(url.href, { ...common, headers });
  }
  if (form.enctype.startsWith('multipart/form-data')) {
    const body = new FormData();
    for (const f of fields) body.append(f.name, f.value);
    for (const [testid, part] of Object.entries(opts.files ?? {})) {
      const target = form.files.find((f) => f.testid === testid);
      if (!target) throw new Error(`replayForm : aucun champ de fichier « ${testid} » dans le formulaire`);
      body.append(target.name, new File([new Uint8Array(part.buffer)], part.name, { type: part.mimeType }));
    }
    return request.post(form.action, { ...common, headers, multipart: body });
  }
  const body = new URLSearchParams();
  for (const f of fields) body.append(f.name, f.value);
  return request.post(form.action, {
    ...common,
    headers: { ...headers, 'Content-Type': 'application/x-www-form-urlencoded' },
    data: body.toString(),
  });
}

/**
 * Les requêtes forgées à tenter pour un formulaire sans son jeton CSRF :
 *  - toujours : requête venue d'un autre site, secrets retirés ;
 *  - si le formulaire porte un secret : même requête depuis la même origine, secrets retirés.
 */
export function csrfForgeries(form: FormSnapshot): { label: string; opts: ReplayOptions }[] {
  const drop = secretFields(form).map((f) => f.name);
  const list = [{ label: 'autre site, sans jeton', opts: { drop, crossSite: true } as ReplayOptions }];
  if (drop.length > 0) list.push({ label: 'même origine, sans jeton', opts: { drop } });
  return list;
}

/**
 * Copie de `form` qui vise un autre identifiant : le segment `/from` du chemin de la cible
 * devient `/to`, et tout champ dont la valeur est `from` prend la valeur `to`.
 */
export function retarget(form: FormSnapshot, from: number, to: number): FormSnapshot {
  const url = new URL(form.action);
  url.pathname = url.pathname
    .split('/')
    .map((seg) => (seg === String(from) ? String(to) : seg))
    .join('/');
  for (const [k, v] of Array.from(url.searchParams.entries())) if (v === String(from)) url.searchParams.set(k, String(to));
  return {
    ...form,
    action: url.href,
    fields: form.fields.map((f) => (f.value === String(from) ? { ...f, value: String(to) } : f)),
  };
}
