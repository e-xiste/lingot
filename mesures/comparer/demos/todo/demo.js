'use strict';
/*
 * Description de la démo Todo (l'application du POC du 5 décembre 2026), commune à ses deux
 * livraisons : poc/a (Lingot) et poc/b (Symfony). Jeu de données, comptes et paramètres des
 * scénarios, pages pesées. Les livraisons sont décrites à côté (lingot.json, symfony.json) ; elles
 * passent par les emballages emballage-*.sh, qui servent une copie de la livraison sur le port de
 * la mesure sans rien changer sous poc/.
 *
 * Scénarios : ceux du POC d'origine (docs/05-tests-et-mesures.md, acceptance/tools/load/scenarios.js),
 * P1 à P5, A1 à A3 et le mélange M1.
 */
const path = require('path');
const csv = require('../../lib/csv');

/** Date de génération du jeu (gen-data --date) : « aujourd'hui » et « en retard » s'y rapportent. */
const DATE_JEU = '2026-12-18';

/**
 * Tirage de l'échantillon : le même algorithme et la même graine que acceptance/tools/load/prepare
 * (mulberry32, graine 1, 64 utilisateurs, 5 listes en propre non vides et étiquetées par
 * utilisateur, les 20 premières tâches de chaque liste). Déterministe : même jeu, même échantillon.
 */
function rng(seed) {
  let s = seed >>> 0;
  return (n) => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return Math.floor((((t ^ (t >>> 14)) >>> 0) / 4294967296) * n);
  };
}

module.exports = {
  nom: 'todo',
  titre: 'Todo (POC)',
  contrat: 'docs/04-todo-cahier-des-charges.md',

  /** Le grand jeu de l'annexe C (graine 42) ; {data} est le dossier de sortie. Chemin relatif à la racine du dépôt. */
  jeu: {
    generer: ['acceptance/tools/gen-data', '--seed', '42', '--date', DATE_JEU, '--out', '{data}'],
    fichiers: ['auth_user.csv', 'lists.csv', 'members.csv', 'tasks.csv', 'tags.csv', 'task_tags.csv'],
    description: `1 000 comptes, 10 000 listes, 30 000 membres, 1 000 000 de tâches, 50 000 étiquettes, 1 500 000 liens tâche-étiquette (graine 42, date ${DATE_JEU})`,
  },

  env: {},

  k6: path.join(__dirname, 'scenarios.js'),
  scenarios: [
    { id: 'P1', titre: 'Tableau de bord `/`' },
    { id: 'P2', titre: 'Page d\'une liste `/lists/{id}`' },
    { id: 'P3', titre: 'Liste filtrée `/lists/{id}?done=false&tag_id=`' },
    { id: 'P4', titre: 'Aujourd\'hui `/today`' },
    { id: 'P5', titre: 'Tâche `/tasks/{id}`' },
    { id: 'A1', titre: 'API `GET /api/lists`' },
    { id: 'A2', titre: 'API `GET /api/lists/{id}/tasks`' },
    { id: 'A3', titre: 'API `POST /api/lists/{id}/tasks` (création)', ecriture: true },
    { id: 'M1', titre: 'Mélange : 80 % de lectures P1 à P5, 20 % de créations A3', ecriture: true },
  ],

  /** Formulaires réels, repérés par leurs data-testid (annexe A). */
  connexion: { page: '/login', email: 'login-email', motDePasse: 'login-password', envoyer: 'login-submit' },
  jeton: { page: '/settings', bouton: 'create-token', valeur: 'token-value' },

  echantillon(dataDir) {
    const f = (name) => path.join(dataDir, name);
    const users = [];
    csv.each(f('auth_user.csv'), (r) => users.push({ id: Number(r.id), email: r.email, password: r.password }));
    const owned = new Map();
    csv.each(f('members.csv'), (r) => {
      if (r.role !== 'owner') return;
      const u = Number(r.user_id);
      if (!owned.has(u)) owned.set(u, []);
      owned.get(u).push(Number(r.list_id));
    });
    const tags = new Map();
    csv.each(f('tags.csv'), (r) => {
      const l = Number(r.list_id);
      if (!tags.has(l)) tags.set(l, []);
      tags.get(l).push(Number(r.id));
    });
    const tasks = new Map();
    const size = new Map();
    csv.each(f('tasks.csv'), (r) => {
      const l = Number(r.list_id);
      size.set(l, (size.get(l) || 0) + 1);
      let t = tasks.get(l);
      if (!t) tasks.set(l, (t = []));
      if (t.length < 20) t.push(Number(r.id));
    });

    const pick = rng(1);
    const shuffle = (xs) => {
      for (let i = xs.length - 1; i > 0; i--) {
        const j = pick(i + 1);
        [xs[i], xs[j]] = [xs[j], xs[i]];
      }
      return xs;
    };
    const comptes = [];
    for (const u of shuffle([...users])) {
      if (comptes.length >= 64) break;
      const usable = (owned.get(u.id) ?? []).filter((l) => (tasks.get(l) ?? []).length > 0 && (tags.get(l) ?? []).length > 0);
      if (usable.length === 0) continue;
      const lists = shuffle(usable).slice(0, 5).map((l) => ({ id: l, tags: tags.get(l), tasks: tasks.get(l) }));
      comptes.push({ ...u, role: 'user', lists });
    }
    if (comptes.length < 64) throw new Error(`échantillon : ${comptes.length} comptes exploitables seulement`);

    // Pages pesées : premier compte de l'échantillon, sa plus grande liste (parmi les 5 tirées).
    const first = comptes[0];
    const big = [...first.lists].sort((a, b) => (size.get(b.id) || 0) - (size.get(a.id) || 0) || a.id - b.id)[0];
    return {
      comptes,
      params: { date_jeu: DATE_JEU, taille_liste_pesee: size.get(big.id) || 0 },
      pages: [
        { id: 'connexion', titre: 'Connexion `/login`', url: '/login', role: null },
        { id: 'tableau', titre: 'Tableau de bord `/`', url: '/', role: 'user' },
        { id: 'liste', titre: `Page d'une liste \`/lists/{id}\` (${size.get(big.id) || 0} tâches)`, url: `/lists/${big.id}`, role: 'user' },
        { id: 'liste_filtree', titre: 'Liste filtrée `?done=false&tag_id=`', url: `/lists/${big.id}?done=false&tag_id=${big.tags[0]}`, role: 'user' },
        { id: 'aujourdhui', titre: 'Aujourd\'hui `/today`', url: '/today', role: 'user' },
        { id: 'tache', titre: 'Tâche `/tasks/{id}`', url: `/tasks/${big.tasks[0]}`, role: 'user' },
        { id: 'partage', titre: 'Partage `/lists/{id}/share`', url: `/lists/${big.id}/share`, role: 'user' },
        { id: 'reglages', titre: 'Réglages `/settings`', url: '/settings', role: 'user' },
      ],
    };
  },

  limites: [
    `Le jeu est généré à la date du ${DATE_JEU}, jour de la campagne : « aujourd'hui » et « en retard » (tableau de bord, \`/today\`) s'y rapportent. Une campagne lancée un autre jour sur le même jeu verrait d'autres volumes dans ces deux pages ; il faut alors régénérer le jeu avec \`--date\` du jour.`,
    'Échantillon : 64 comptes et, pour chacun, 5 listes en propre (non vides, étiquetées) et leurs 20 premières tâches, tirés comme dans le POC d\'origine (`acceptance/tools/load/prepare`, graine 1). Les listes partagées et le fond d\'une longue liste (curseur) ne sont pas mesurés en charge.',
    'Les créations (A3, M1) restent en base : ces scénarios passent en dernier, A3 avant M1. Chaque tâche créée a un titre distinct ; aucune n\'a d\'échéance, elles n\'entrent donc ni dans « en retard » ni dans `/today`.',
    'Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu\'une seconde peut manquer.',
    'Les deux livraisons sont celles du POC, gelées : leur réglage n\'a pas été repris pour cette machine (Symfony : 32 workers FrankenPHP, `shared_buffers` de 2 Go pour PostgreSQL, choisis pour la machine de 8 cœurs et 64 Go du POC).',
    'L\'inscription, la connexion, le partage et les formulaires d\'écriture des pages ne sont pas mesurés en charge.',
  ],
};
