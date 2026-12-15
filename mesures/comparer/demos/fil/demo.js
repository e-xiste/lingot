'use strict';
/*
 * Description de la démo Fil, commune à ses livraisons : jeu de données, comptes et paramètres
 * des scénarios, notifications préparées, pages pesées. Les livraisons sont décrites à côté
 * (lingot.json, symfony.json).
 */
const path = require('path');
const csv = require('../../lib/csv');

const N = 64; // comptes par rôle

/** Écart à intervalles réguliers : n éléments de xs, du premier au dernier. */
const spread = (xs, n) => (xs.length <= n ? xs : Array.from({ length: n }, (_, i) => xs[Math.floor((i * xs.length) / n)]));

module.exports = {
  nom: 'fil',
  titre: 'Fil',
  contrat: 'docs/11-fil-cahier-des-charges.md',

  jeu: {
    generer: ['acceptance-fil/tools/gen-data', '--out', '{data}'],
    fichiers: ['users.csv', 'posts.csv', 'follows.csv', 'likes.csv'],
    description: '100 000 comptes, 1 000 000 de messages, 2 000 000 d\'abonnements dont 50 000 vers le compte « vedette », 1 000 000 de « j\'aime » (graine 42)',
  },

  env: {},

  k6: path.join(__dirname, 'scenarios.js'),
  scenarios: [
    { id: 'P1', titre: 'Profil public `/u/{handle}` (anonyme)' },
    { id: 'P2', titre: 'Fil d\'accueil `/` d\'un compte qui suit 40 comptes' },
    { id: 'P3', titre: 'Page d\'un message `/p/{id}` et ses réponses' },
    { id: 'P4', titre: 'Notifications `/notifications`' },
    { id: 'P5', titre: 'Recherche de comptes `/search?q=`' },
    { id: 'A1', titre: 'API `GET /api/feed`' },
    { id: 'A2', titre: 'API `POST /api/posts` (compte ordinaire)', ecriture: true },
    { id: 'A3', titre: 'API `PUT /api/posts/{id}/like`', ecriture: true },
    {
      id: 'V1',
      titre: 'API `POST /api/posts` du compte aux 50 000 abonnés (une à la fois)',
      ecriture: true,
      niveaux: [1],
      iterations: 5,
      extras: { x_arrivee: 'délai entre la réponse et la présence du message dans le fil des 4 abonnés observés' },
    },
  ],

  connexion: { page: '/login', email: 'login-email', motDePasse: 'login-password', envoyer: 'login-submit' },
  jeton: { page: '/settings', bouton: 'create-token', valeur: 'token-value' },

  /**
   * Comptes et paramètres, tirés du jeu sans hasard :
   *  - lecteurs : les 64 comptes qui suivent le plus de comptes (fil, message, recherche, API, « j'aime ») ;
   *  - auteurs : 64 comptes ordinaires, au nombre d'abonnés le plus proche de la moyenne, qui ont publié
   *    (publication, notifications) ;
   *  - la vedette (le compte aux 50 000 abonnés) et 4 de ses abonnés (premier et dernier par numéro,
   *    premier et dernier abonnés en date) pour voir arriver ses messages.
   */
  echantillon(dataDir) {
    const users = csv.read(path.join(dataDir, 'users.csv'));
    const maxUser = users.reduce((a, u) => Math.max(a, Number(u.id)), 0);
    const postCount = new Int32Array(maxUser + 1);
    const lastPost = new Map(); // auteur -> [created_at, id]
    const replyCount = new Map();
    let maxPost = 0;
    csv.each(path.join(dataDir, 'posts.csv'), (p) => {
      const id = Number(p.id);
      const a = Number(p.author_id);
      maxPost = Math.max(maxPost, id);
      postCount[a]++;
      const l = lastPost.get(a);
      if (!l || p.created_at > l[0] || (p.created_at === l[0] && id > l[1])) lastPost.set(a, [p.created_at, id]);
      if (p.reply_to) replyCount.set(Number(p.reply_to), (replyCount.get(Number(p.reply_to)) || 0) + 1);
    });
    const vedette = users.find((u) => u.handle === 'vedette');
    if (!vedette) throw new Error('jeu sans compte « vedette »');
    const vid = Number(vedette.id);
    const following = new Int32Array(maxUser + 1);
    const followers = new Int32Array(maxUser + 1);
    const fans = []; // abonnés de la vedette : [follower_id, created_at]
    csv.each(path.join(dataDir, 'follows.csv'), (f) => {
      following[Number(f.follower_id)]++;
      followers[Number(f.followee_id)]++;
      if (Number(f.followee_id) === vid) fans.push([Number(f.follower_id), f.created_at]);
    });
    const account = (u, role, extra = {}) => ({ id: Number(u.id), email: u.email, password: u.password, handle: u.handle, role, ...extra });
    const byId = (a, b) => Number(a.id) - Number(b.id);

    const others = users.filter((u) => Number(u.id) !== vid);
    const n = Math.min(N, Math.floor(others.length / 3)); // petit jeu : un tiers des comptes par rôle
    const lecteurs = [...others].sort((a, b) => following[b.id] - following[a.id] || byId(a, b)).slice(0, n).sort(byId);
    const taken = new Set(lecteurs.map((u) => u.id));
    const mean = users.reduce((a, u) => a + followers[u.id], 0) / users.length;
    const auteurs = others
      .filter((u) => !taken.has(u.id) && postCount[u.id] > 0)
      .sort((a, b) => Math.abs(followers[a.id] - mean) - Math.abs(followers[b.id] - mean) || byId(a, b))
      .slice(0, n)
      .sort(byId);
    for (const u of auteurs) taken.add(u.id);
    const free = fans.filter(([id]) => !taken.has(String(id)));
    const fanList = free.length ? free : fans;
    const pickFan = [
      fanList.reduce((a, x) => (x[0] < a[0] ? x : a)),
      fanList.reduce((a, x) => (x[0] > a[0] ? x : a)),
      fanList.reduce((a, x) => (x[1] < a[1] || (x[1] === a[1] && x[0] < a[0]) ? x : a)),
      fanList.reduce((a, x) => (x[1] > a[1] || (x[1] === a[1] && x[0] > a[0]) ? x : a)),
    ];
    const abonnes = [...new Set(pickFan.map((x) => x[0]))].map((id) => users.find((u) => Number(u.id) === id));

    // Profils : comptes d'au moins 20 messages (une page pleine), répartis par numéro.
    let profils = others.filter((u) => postCount[u.id] >= 20);
    if (profils.length < 8) profils = [...others].sort((a, b) => postCount[b.id] - postCount[a.id] || byId(a, b)).slice(0, N);
    profils = spread(profils.sort(byId), N);
    // Messages : les 64 qui ont le plus de réponses.
    const messages = [...replyCount].sort((a, b) => b[1] - a[1] || a[0] - b[0]).slice(0, N);
    // Recherche : les trois premiers caractères de 64 identifiants répartis (chaque terme a au moins un résultat).
    const termes = [...new Set(spread([...users].sort(byId), N).map((u) => u.handle.slice(0, 3).toLowerCase()).filter((t) => t.length >= 2))];

    return {
      comptes: [
        ...lecteurs.map((u) => account(u, 'lecteur', { following: following[u.id] })),
        ...auteurs.map((u) => account(u, 'auteur', { last_post: lastPost.get(Number(u.id))[1], followers: followers[u.id] })),
        account(vedette, 'vedette', { followers: followers[vid] }),
        ...abonnes.map((u) => account(u, 'abonne')),
      ],
      params: {
        profils: profils.map((u) => u.handle),
        messages: messages.map(([id]) => id),
        reponses_par_message: { max: messages[0]?.[1] ?? 0, min: messages[messages.length - 1]?.[1] ?? 0 },
        termes,
        abonnements_des_lecteurs: { min: Math.min(...lecteurs.map((u) => following[u.id])), max: Math.max(...lecteurs.map((u) => following[u.id])) },
        abonnes_des_auteurs: { min: Math.min(...auteurs.map((u) => followers[u.id])), max: Math.max(...auteurs.map((u) => followers[u.id])), moyenne_du_jeu: Math.round(mean * 10) / 10 },
        max_post: maxPost,
        // « J'aime » : chaque requête vise un couple (lecteur, message) neuf, dans une plage de
        // messages propre à l'exécution et à la phase.
        like_base: 1000,
        like_span: 20000,
        notifications_par_auteur: Math.min(40, lecteurs.length),
      },
      pages: [
        { id: 'profil', titre: 'Profil public `/u/{handle}`', url: `/u/${profils[0].handle}`, role: null },
        { id: 'connexion', titre: 'Connexion `/login`', url: '/login', role: null },
        { id: 'fil', titre: 'Fil d\'accueil `/`', url: '/', role: 'lecteur' },
        { id: 'message', titre: 'Page d\'un message `/p/{id}`', url: `/p/${messages[0][0]}`, role: 'lecteur' },
        { id: 'notifications', titre: 'Notifications `/notifications`', url: '/notifications', role: 'auteur' },
        { id: 'recherche', titre: 'Recherche `/search?q=`', url: `/search?q=${encodeURIComponent(termes[0])}`, role: 'lecteur' },
        { id: 'vedette', titre: 'Profil de la vedette `/u/vedette`', url: '/u/vedette', role: 'lecteur' },
      ],
    };
  },

  /**
   * Notifications à lire : l'import n'en crée aucune. Pour chaque auteur, 40 lecteurs aiment son
   * dernier message par l'API (2 560 « j'aime », 40 notifications non lues par auteur), en 8 requêtes
   * simultanées. Mêmes requêtes pour toutes les livraisons ; ni abonnement ni message : les fils
   * mesurés ne changent pas.
   */
  async apresSessions({ baseUrl, sessions, params }) {
    const lecteurs = sessions.filter((s) => s.role === 'lecteur');
    const auteurs = sessions.filter((s) => s.role === 'auteur');
    const jobs = [];
    auteurs.forEach((a, j) => {
      for (let k = 0; k < params.notifications_par_auteur; k++) jobs.push([lecteurs[(j + k) % lecteurs.length], a.last_post]);
    });
    let next = 0;
    let bad = null;
    const t0 = Date.now();
    await Promise.all(
      Array.from({ length: 8 }, async () => {
        while (next < jobs.length && !bad) {
          const [s, post] = jobs[next++];
          const res = await fetch(`${baseUrl}/api/posts/${post}/like`, { method: 'PUT', headers: { Authorization: `Bearer ${s.token}`, Accept: 'application/json' } });
          await res.arrayBuffer();
          if (res.status !== 200) bad = `PUT /api/posts/${post}/like : ${res.status}`;
        }
      }),
    );
    if (bad) throw new Error(`notifications : ${bad}`);
    return [`préparation : ${jobs.length} « j'aime » par l'API pour donner ${params.notifications_par_auteur} notifications à chaque auteur, en ${Math.round((Date.now() - t0) / 100) / 10} s (hors mesure)`];
  },

  limites: [
    'Import : les deux livraisons ne hachent pas les mots de passe importés au même coût. Lingot les hache à un coût réduit (`import_password_cost = "reduced"`, 40 fois moins que son coût normal), Symfony en argon2id au coût minimal (environ 20 µs) ; chacune refait le hachage au coût de production à la première connexion (`LIVRAISON.md` des deux livraisons). L\'import de Lingot écrit aussi le fil de chaque compte (20,8 millions de lignes), que Symfony calcule à la lecture : l\'écart d\'import mesure d\'abord ce choix.',
    'Les deux livraisons ne font pas le même choix pour le fil : Lingot l\'écrit à la publication (une ligne par abonné), Symfony le calcule à la lecture. Les lectures du fil (P2, A1) favorisent donc le premier modèle, les publications (A2, V1) le second.',
    'Fil d\'accueil (P2, A1) : les 64 comptes qui suivent le plus de comptes ; dans le grand jeu, ils en suivent tous 40 (dont la vedette). Un compte qui en suivrait des centaines n\'existe pas dans le jeu et n\'est pas mesuré.',
    'Publication ordinaire (A2) : 64 comptes au nombre d\'abonnés le plus proche de la moyenne du jeu (20), ayant déjà publié. Les messages publiés restent en base et entrent dans les fils : ce scénario passe après toutes les lectures.',
    '« J\'aime » (A3) : chaque requête vise un couple (compte, message) neuf, dans une plage de messages propre à l\'exécution et à la phase ; elle crée donc toujours un « j\'aime » et une notification. Le coût d\'un « j\'aime » déjà posé (qui ne change rien) n\'est pas mesuré.',
    'Notifications (P4) : l\'import n\'en crée aucune ; avant les tirs, 40 lecteurs aiment le dernier message de chaque auteur par l\'API (2 560 requêtes, hors mesure), d\'où 40 notifications non lues par auteur, deux pages. Seul le genre `like` est présent.',
    'Recherche (P5) : les trois premiers caractères de 64 identifiants répartis dans le jeu ; chaque terme a des résultats (plus de 20 en général). Un terme sans résultat n\'est pas mesuré.',
    'Vedette (V1) : une connexion, 5 publications par répétition, l\'une après l\'autre ; après chaque réponse, 4 abonnés (premier et dernier par numéro, premier et dernier abonnés en date) interrogent `GET /api/feed?limit=5` toutes les 100 ms jusqu\'à y voir le message (délai maximal : 120 s). Le délai rapporté est celui du dernier des quatre : rien ne garantit que ce soit le dernier des 50 000 abonnés servi. Le blocage des autres écritures pendant la diffusion n\'est pas mesuré ici (test V3-01 de la suite d\'acceptation).',
    'Le fil en direct (interrogation toutes les 2 s côté Symfony, signal `/_lingot/live` côté Lingot), l\'inscription et l\'envoi de l\'e-mail de bienvenue ne sont pas mesurés en charge.',
    'Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu\'une seconde peut manquer.',
  ],
};
