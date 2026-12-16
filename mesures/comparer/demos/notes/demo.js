'use strict';
/*
 * Description de la démo Notes, commune à ses livraisons : jeu de données, comptes et paramètres
 * des scénarios, versions préparées, pages pesées. Les livraisons sont décrites à côté
 * (lingot.json, symfony.json).
 */
const path = require('path');
const csv = require('../../lib/csv');

const N = 64; // comptes par rôle
const GRAND = 1; // le carnet partagé du grand jeu (5 000 membres, 200 000 notes)
const VERSIONS = 25; // versions données à chaque note d'historique avant les tirs (plus d'une page de 20)

/** Écart à intervalles réguliers : n éléments de xs, du premier au dernier. */
const spread = (xs, n) => (xs.length <= n ? xs : Array.from({ length: n }, (_, i) => xs[Math.floor((i * xs.length) / n)]));

module.exports = {
  nom: 'notes',
  titre: 'Notes',
  contrat: 'docs/12-notes-cahier-des-charges.md',

  jeu: {
    generer: ['acceptance-notes/tools/gen-data', '--out', '{data}'],
    fichiers: ['users.csv', 'notebooks.csv', 'members.csv', 'notes.csv', 'note_keywords.csv'],
    description: '50 000 comptes, 100 000 carnets, 300 000 adhésions, 1 000 000 de notes (texte de 400 caractères en moyenne) dont 200 000 dans le carnet 1 aux 5 000 membres, 1 500 000 mots-clés (graine 42)',
  },

  env: {},

  k6: path.join(__dirname, 'scenarios.js'),
  scenarios: [
    { id: 'P1', titre: 'Mes carnets `/` (membre du grand carnet)' },
    { id: 'P2', titre: 'Carnet aux 200 000 notes `/notebooks/1`, première page (membre)' },
    { id: 'P3', titre: 'Carnet ordinaire `/notebooks/{id}` (son owner)' },
    { id: 'P4', titre: 'Page d\'une note du grand carnet `/notes/{id}` (membre)' },
    { id: 'P5', titre: 'Historique `/notes/{id}/history` (25 versions)' },
    { id: 'P6', titre: 'Rappels `/reminders` (membre du grand carnet)' },
    { id: 'A1', titre: 'API `GET /api/notebooks/1/notes` (membre)' },
    { id: 'R1', titre: 'API recherche, mot rare `quetzal` (membre du grand carnet)' },
    { id: 'R2', titre: 'API recherche, mot fréquent `dossier` (membre du grand carnet)' },
    { id: 'R3', titre: 'API recherche, deux mots `quetzal matin` (membre du grand carnet)' },
    { id: 'R4', titre: 'API recherche, mot rare `quetzal` (compte ordinaire)' },
    { id: 'R5', titre: 'API recherche, mot fréquent `dossier` (compte ordinaire)' },
    { id: 'R6', titre: 'API recherche, deux mots `quetzal matin` (compte ordinaire)' },
    { id: 'W1', titre: 'API `POST /api/notebooks/{id}/notes`, carnet ordinaire', ecriture: true },
    { id: 'W2', titre: 'API `PUT /api/notes/{id}`, version courante (une note par client)', ecriture: true },
    { id: 'W3', titre: 'API `POST /api/notebooks/1/notes`, carnet aux 200 000 notes', ecriture: true },
  ],

  connexion: { page: '/login', email: 'login-email', motDePasse: 'login-password', envoyer: 'login-submit' },
  jeton: { page: '/settings', bouton: 'create-token', valeur: 'token-value' },

  /**
   * Comptes et paramètres, tirés du jeu sans hasard :
   *  - membres : 64 editors du carnet 1, répartis par numéro (pages, recherche, rappels, création
   *    dans le grand carnet) ;
   *  - ordinaires : 64 comptes qui ne sont pas membres du carnet 1 et sont owner d'un carnet d'au
   *    moins 8 notes, répartis par numéro ; chacun garde le plus grand carnet dont il est owner, deux
   *    notes à modifier (une par phase) et une note d'historique.
   */
  echantillon(dataDir) {
    const users = csv.read(path.join(dataDir, 'users.csv'));
    const members = csv.read(path.join(dataDir, 'members.csv'));
    const maxNb = members.reduce((a, m) => Math.max(a, Number(m.notebook_id)), 0);
    const count = new Int32Array(maxNb + 1);
    const firstNotes = new Map(); // carnet -> 3 premières notes du fichier
    const grandNotes = [];
    csv.each(path.join(dataDir, 'notes.csv'), (n) => {
      const nb = Number(n.notebook_id);
      count[nb]++;
      if (nb === GRAND) {
        if (grandNotes.length < N) grandNotes.push(Number(n.id));
        return;
      }
      const l = firstNotes.get(nb);
      if (!l) firstNotes.set(nb, [Number(n.id)]);
      else if (l.length < 3) l.push(Number(n.id));
    });
    if (count[GRAND] < 100) throw new Error('jeu sans grand carnet (carnet 1)');
    const inGrand = new Set();
    const owned = new Map(); // compte -> carnets dont il est owner
    const memberships = new Map();
    for (const m of members) {
      memberships.set(m.user_id, (memberships.get(m.user_id) || 0) + 1);
      if (Number(m.notebook_id) === GRAND) inGrand.add(m.user_id);
      else if (m.role === 'owner') (owned.get(m.user_id) || owned.set(m.user_id, []).get(m.user_id)).push(Number(m.notebook_id));
    }
    const byId = (a, b) => Number(a.id) - Number(b.id);
    const account = (u, role, extra = {}) => ({ id: Number(u.id), email: u.email, password: u.password, role, carnets: memberships.get(u.id) || 0, ...extra });
    const userById = new Map(users.map((u) => [u.id, u]));
    const minNotes = Math.min(8, Math.max(3, Math.floor(count[GRAND] / 25))); // petit jeu : carnets plus petits

    const editors = members.filter((m) => Number(m.notebook_id) === GRAND && m.role === 'editor').map((m) => userById.get(m.user_id));
    const membres = spread(editors.sort(byId), N);
    const candidats = users
      .filter((u) => !inGrand.has(u.id) && owned.has(u.id))
      .map((u) => {
        const nb = owned.get(u.id).reduce((a, x) => (count[x] > count[a] || (count[x] === count[a] && x < a) ? x : a));
        return { u, nb };
      })
      .filter((x) => count[x.nb] >= minNotes && (firstNotes.get(x.nb) || []).length === 3)
      .sort((a, b) => byId(a.u, b.u));
    const ordinaires = spread(candidats, N);
    if (membres.length < 4 || ordinaires.length < 4) throw new Error(`échantillon trop petit (${membres.length} membres, ${ordinaires.length} comptes ordinaires)`);
    const counts = (xs) => ({ min: Math.min(...xs), max: Math.max(...xs) });

    return {
      comptes: [
        ...membres.map((u) => account(u, 'membre')),
        ...ordinaires.map(({ u, nb }) => {
          const [e0, e1, h] = firstNotes.get(nb);
          return account(u, 'ordinaire', { carnet: nb, notes_carnet: count[nb], edit: [e0, e1], historique: h });
        }),
      ],
      params: {
        grand: GRAND,
        notes_du_grand_carnet: count[GRAND],
        notes_grand: grandNotes,
        notes_des_carnets_ordinaires: counts(ordinaires.map((x) => count[x.nb])),
        carnets_des_membres: counts(membres.map((u) => memberships.get(u.id))),
        carnets_des_ordinaires: counts(ordinaires.map((x) => memberships.get(x.u.id))),
        recherche: { rare: 'quetzal', frequent: 'dossier', deux: 'quetzal matin' },
        versions_preparees: VERSIONS,
      },
      pages: [
        { id: 'connexion', titre: 'Connexion `/login`', url: '/login', role: null },
        { id: 'carnets', titre: 'Mes carnets `/`', url: '/', role: 'membre' },
        { id: 'grand', titre: 'Carnet aux 200 000 notes `/notebooks/1`', url: `/notebooks/${GRAND}`, role: 'membre' },
        { id: 'carnet', titre: 'Carnet ordinaire `/notebooks/{id}`', url: `/notebooks/${ordinaires[0].nb}`, role: 'ordinaire' },
        { id: 'note', titre: 'Note `/notes/{id}`', url: `/notes/${grandNotes[0]}`, role: 'membre' },
        { id: 'historique', titre: 'Historique `/notes/{id}/history`', url: `/notes/${firstNotes.get(ordinaires[0].nb)[2]}/history`, role: 'ordinaire' },
        { id: 'rappels', titre: 'Rappels `/reminders`', url: '/reminders', role: 'membre' },
        { id: 'recherche', titre: 'Recherche `/search?q=quetzal`', url: '/search?q=quetzal', role: 'membre' },
      ],
    };
  },

  /**
   * Avant les tirs, mêmes requêtes pour toutes les livraisons :
   *  - historique : chaque compte ordinaire modifie 25 fois sa note d'historique par l'API (lecture
   *    de la version, puis PUT), d'où 26 versions, deux pages ;
   *  - recherche : un appel de chaque recherche par le premier membre et le premier compte ordinaire,
   *    pour noter le nombre de lignes rendues.
   * Le compte rendu reprend les notes rendues.
   */
  async apresSessions({ baseUrl, sessions, params }) {
    const notes = [];
    const ordinaires = sessions.filter((s) => s.role === 'ordinaire');
    const membres = sessions.filter((s) => s.role === 'membre');
    const call = async (s, method, url, body) => {
      const res = await fetch(`${baseUrl}${url}`, {
        method,
        headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json', ...(body ? { 'Content-Type': 'application/json' } : {}) },
        body: body ? JSON.stringify(body) : undefined,
      });
      const text = await res.text();
      let json = null;
      try {
        json = JSON.parse(text);
      } catch {}
      return { status: res.status, json, ms: 0 };
    };
    const t0 = Date.now();
    let next = 0;
    let bad = null;
    await Promise.all(
      Array.from({ length: 8 }, async () => {
        while (next < ordinaires.length && !bad) {
          const s = ordinaires[next++];
          const g = await call(s, 'GET', `/api/notes/${s.historique}`);
          if (g.status !== 200) {
            bad = `GET /api/notes/${s.historique} : ${g.status}`;
            break;
          }
          let { title, body, version } = g.json;
          for (let k = 1; k <= params.versions_preparees && !bad; k++) {
            const r = await call(s, 'PUT', `/api/notes/${s.historique}`, { title, body: `${body}\nRévision ${k}.`, version });
            if (r.status !== 200) bad = `PUT /api/notes/${s.historique} : ${r.status}`;
            else ({ body, version } = r.json);
          }
        }
      }),
    );
    if (bad) throw new Error(`historique : ${bad}`);
    notes.push(`préparation : ${ordinaires.length * params.versions_preparees} modifications par l'API pour donner ${params.versions_preparees + 1} versions à la note d'historique de chaque compte ordinaire, en ${Math.round((Date.now() - t0) / 100) / 10} s (hors mesure)`);

    const qs = params.recherche;
    const parts = [];
    for (const [s, qui] of [[membres[0], 'membre du grand carnet'], [ordinaires[0], 'compte ordinaire']]) {
      for (const [k, q] of Object.entries(qs)) {
        const t = Date.now();
        const r = await call(s, 'GET', `/api/search?q=${encodeURIComponent(q)}`);
        const rows = r.json && Array.isArray(r.json.rows) ? r.json.rows : null;
        parts.push(`${qui}, ${k} « ${q} » : ${r.status}, ${rows ? `${rows.length} ligne(s) en première page${r.json.next_cursor ? ', page suivante' : ''}` : 'pas de liste'}, ${Date.now() - t} ms à vide`);
      }
    }
    notes.push(`recherche, contrôle avant les tirs (un appel chacune) : ${parts.join(' ; ')}`);
    return notes;
  },

  limites: [
    'Import : les deux livraisons ne hachent pas les mots de passe importés au même coût. Lingot les hache à un coût réduit (`import_password_cost = "reduced"`, environ 40 fois moins que son coût normal), Symfony en bcrypt de coût 4 ; chacune refait le hachage au coût de production à la première connexion (`LIVRAISON.md` des deux livraisons). L\'import de Symfony comprend le démarrage du conteneur PostgreSQL (supprimé avant chaque import), pas la construction de l\'image, faite hors mesure.',
    'Recherche à plusieurs mots (R3, R6) : l\'API de Lingot ne découpe pas le terme en mots ; `GET /api/search?q=quetzal matin` y cherche la sous-chaîne entière (écart 2 de son `LIVRAISON.md`), alors que Symfony cherche les notes qui contiennent les deux mots. Les deux scénarios sont mesurés quand même : ils ne rendent pas le même résultat (voir les notes de la campagne). Seul le formulaire de la page `/search` découpe le terme côté Lingot ; il n\'est pas mesuré.',
    'Membres du grand carnet : 64 editors du carnet 1 (5 000 membres, 200 000 notes), répartis par numéro ; ils sont aussi membres de quelques autres carnets. Comptes ordinaires : 64 comptes qui ne sont pas membres du carnet 1 et sont owner d\'un carnet d\'au moins 8 notes ; leur carnet mesuré (P3, W1) est le plus grand dont ils sont owner (8 à une vingtaine de notes : le carnet moyen du jeu en a 8).',
    'Page d\'une note (P4) : 64 notes du carnet 1, les premières du fichier ; une seule version chacune, ni pièce jointe ni rappel en général.',
    'Historique (P5) : avant les tirs, chaque compte ordinaire modifie 25 fois une de ses notes par l\'API (1 600 requêtes, hors mesure), d\'où 26 versions : la page en montre 20, avec un lien vers la suivante. Ces notes ne servent pas à W2.',
    'Modification (W2) : chaque client virtuel a sa propre note (une par compte ordinaire et par phase : l\'échauffement modifie la première, la mesure la seconde, pour qu\'une écriture de l\'échauffement interrompue ne crée pas de conflit au début de la mesure) ; il lit sa version courante une fois par tir (`GET /api/notes/{id}`, non compté), puis enchaîne les `PUT` avec la version rendue par le précédent. Aucun conflit n\'est donc mesuré ; le coût d\'un 409 ne l\'est pas.',
    'Les écritures passent après toutes les lectures. W3 crée des notes dans le carnet 1 : elles ne changent pas les lectures, déjà faites. Les créations restent en base jusqu\'au prochain import.',
    'Pièces jointes, mots-clés, épingles, invitations et `PATCH` (absent de Lingot, écart 1 de son `LIVRAISON.md`) ne sont pas mesurés en charge.',
    'Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu\'une seconde peut manquer.',
  ],
};
