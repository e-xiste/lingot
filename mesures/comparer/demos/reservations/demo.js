'use strict';
/*
 * Description de la démo Réservations, commune à ses livraisons : jeu de données, comptes et
 * paramètres des scénarios, pages pesées, horloge. Les livraisons sont décrites à côté
 * (lingot.json, symfony.json).
 */
const path = require('path');
const csv = require('../../lib/csv');

/** Date de référence du jeu (acceptance-reservations/tools/gen-data). */
const REF = '2027-03-01T08:00:00Z';
const TEST_TOKEN = 'mesure-comparee';

module.exports = {
  nom: 'reservations',
  titre: 'Réservations',
  contrat: 'docs/09-reservations-cahier-des-charges.md',

  /** Le grand jeu (graine 42) ; {data} est le dossier de sortie. Chemin relatif à la racine du dépôt. */
  jeu: {
    generer: ['acceptance-reservations/tools/gen-data', '--out', '{data}'],
    fichiers: ['users.csv', 'services.csv', 'codes.csv', 'bookings.csv'],
    description: '20 042 comptes, 50 prestations, 100 codes, 200 000 réservations (graine 42)',
  },

  /** Variables d'environnement données à toutes les livraisons et à k6. */
  env: { TEST_TOKEN },

  k6: path.join(__dirname, 'scenarios.js'),
  scenarios: [
    { id: 'P1', titre: 'Page publique `/`' },
    { id: 'P2', titre: 'Liste du client `/bookings`' },
    { id: 'P3', titre: 'Détail `/bookings/{id}`' },
    { id: 'P4', titre: 'Créneaux `/services/{id}/slots`' },
    { id: 'P5', titre: 'Liste du personnel filtrée `/staff/bookings?status=`' },
    { id: 'P6', titre: 'Recherche, terme fréquent' },
    { id: 'P7', titre: 'Recherche, aucun résultat' },
    { id: 'P8', titre: 'Chiffre d\'affaires sur un an `/admin/stats`' },
    { id: 'A1', titre: 'API `GET /api/bookings` (client)' },
    { id: 'A2', titre: 'API `GET /api/bookings` (personnel)' },
    { id: 'A3', titre: 'API `POST /api/bookings` (création)', ecriture: true },
  ],

  /** Formulaires réels, repérés par leurs data-testid (annexe A). */
  connexion: { page: '/login', email: 'login-email', motDePasse: 'login-password', envoyer: 'login-submit' },
  jeton: { page: '/settings', bouton: 'create-token', valeur: 'token-value' },

  /**
   * Comptes à connecter et paramètres des scénarios, tirés du jeu sans hasard :
   * 64 clients répartis régulièrement parmi ceux qui ont au moins 5 réservations, 8 membres du
   * personnel, les 2 administrateurs.
   */
  echantillon(dataDir) {
    const users = csv.read(path.join(dataDir, 'users.csv'));
    const services = csv.read(path.join(dataDir, 'services.csv'));
    const bookings = csv.read(path.join(dataDir, 'bookings.csv'));
    const byClient = new Map();
    for (const b of bookings) {
      if (!byClient.has(b.client_id)) byClient.set(b.client_id, []);
      byClient.get(b.client_id).push(Number(b.id));
    }
    const spread = (xs, n) => (xs.length <= n ? xs : Array.from({ length: n }, (_, i) => xs[Math.floor((i * xs.length) / n)]));
    const account = (u, extra = {}) => ({ id: Number(u.id), email: u.email, password: u.password, role: u.role, ...extra });
    const eligible = users.filter((u) => u.role === 'client' && (byClient.get(u.id) || []).length >= 5);
    const clients = spread(eligible, 64).map((u) => account(u, { bookings: byClient.get(u.id).slice(0, 50) }));
    const staffAll = users.filter((u) => u.role === 'staff');
    const staff = spread(staffAll, 8).map((u) => account(u));
    const admins = users.filter((u) => u.role === 'admin').map((u) => account(u));

    // Terme fréquent : le nom de famille le plus porté parmi les clients, en minuscules (la recherche ignore la casse).
    const families = new Map();
    for (const u of users) if (u.role === 'client') families.set(u.name.split(' ').pop(), (families.get(u.name.split(' ').pop()) || 0) + 1);
    const frequent = [...families].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))[0][0].toLowerCase();
    const active = services.filter((s) => s.active === 'true');
    const shortest = [...active].sort((a, b) => Number(a.duration_min) - Number(b.duration_min) || Number(a.id) - Number(b.id))[0];
    const refDay = Date.parse(`${REF.slice(0, 10)}T00:00:00Z`) / 1000;
    const day = (offset) => new Date((refDay + offset * 86400) * 1000).toISOString().slice(0, 10);
    const first = clients[0];
    return {
      comptes: [...clients, ...staff, ...admins],
      params: {
        ref: REF,
        ref_day_epoch: refDay,
        staff_ids: staffAll.map((u) => Number(u.id)),
        active_service_ids: active.map((s) => Number(s.id)),
        statuses: ['pending', 'confirmed', 'cancelled'],
        q_frequent: frequent,
        q_none: 'zzzz',
        // Une année pleine close la veille de la date de référence : 365 jours, bornes incluses.
        stats_from: day(-365),
        stats_to: day(-1),
        // Créations : la prestation active la plus courte, dans des fenêtres vides après la fin du jeu.
        write_service: { id: Number(shortest.id), duration_min: Number(shortest.duration_min) },
        write_base_epoch: Date.parse('2028-01-01T00:00:00Z') / 1000,
      },
      /** Pages pesées (navigateur, cache vide). `role` : session employée, null pour un visiteur anonyme. */
      pages: [
        { id: 'accueil', titre: 'Page publique `/`', url: '/', role: null },
        { id: 'connexion', titre: 'Connexion `/login`', url: '/login', role: null },
        { id: 'liste_client', titre: 'Liste du client `/bookings`', url: '/bookings', role: 'client' },
        { id: 'detail', titre: 'Détail `/bookings/{id}`', url: `/bookings/${first.bookings[0]}`, role: 'client' },
        { id: 'creneaux', titre: 'Créneaux `/services/{id}/slots`', url: `/services/${shortest.id}/slots?date=${day(7)}&staff_id=${staffAll[0].id}`, role: 'client' },
        { id: 'liste_personnel', titre: 'Liste du personnel `/staff/bookings`', url: '/staff/bookings', role: 'staff' },
        { id: 'recherche', titre: 'Recherche `/staff/bookings?q=`', url: `/staff/bookings?q=${encodeURIComponent(frequent)}`, role: 'staff' },
        { id: 'planning', titre: 'Planning `/staff/planning`', url: `/staff/planning?date=${day(0)}`, role: 'staff' },
        { id: 'stats', titre: 'Chiffre d\'affaires `/admin/stats`', url: `/admin/stats?from=${day(-365)}&to=${day(-1)}`, role: 'admin' },
      ],
    };
  },

  /** Après chaque démarrage : horloge fixée à la date de référence du jeu (annexe C.1), comme le fait la suite d'acceptation. */
  async apresDemarrage({ baseUrl }) {
    const res = await fetch(`${baseUrl}/_test/clock`, {
      method: 'PUT',
      headers: { 'X-Test-Token': TEST_TOKEN, 'Content-Type': 'application/json' },
      body: JSON.stringify({ now: REF }),
    });
    if (res.status !== 200) throw new Error(`PUT /_test/clock : ${res.status}`);
  },

  /** Limites propres à cette démo, reprises dans le compte rendu. */
  limites: [
    'Import : les deux livraisons ne hachent pas les mots de passe au même coût. Symfony importe en bcrypt de coût 4 (le minimum) et refait le hachage au coût 10 à la première connexion ; Lingot hache chaque compte à l\'import au coût fixe de son moteur, environ 30 ms de processeur par compte (`LIVRAISON.md` des deux livraisons). La durée d\'import mesure donc surtout ce choix.',
    'Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu\'une seconde peut manquer.',
    'L\'horloge de l\'application est fixée pendant la charge (date de référence du jeu, 1er mars 2027, comme dans la suite d\'acceptation) : la tâche planifiée automatique est donc suspendue des deux côtés et ne pèse pas dans les mesures.',
    'Création par l\'API : chaque requête vise un créneau distinct de la prestation la plus courte (15 minutes), dans une plage de jours vide située après la fin du jeu ; l\'horloge de test avance de 30 jours chaque fois que 30 jours d\'agenda sont remplis. Le coût d\'un conflit (409) et celui d\'un agenda déjà chargé ne sont pas mesurés. Les réservations créées restent en base : ce scénario passe en dernier.',
    'Recherche : un seul terme fréquent (le nom de famille le plus porté) et un seul terme absent ; les termes rares mais présents ne sont pas mesurés.',
    'Les pièces jointes, l\'inscription, la connexion et les formulaires d\'écriture ne sont pas mesurés en charge.',
  ],
};
