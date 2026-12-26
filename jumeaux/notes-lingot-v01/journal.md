# Journal : Notes en Lingot (v0.1, agent A)

Début : 2026-12-26 15:48:28 heure locale (UTC+1), soit 14:48 UTC.

## Lecture
- Cahier des charges `docs/12-notes-cahier-des-charges.md` : 23 494 octets.

## Ressources MCP lues (octets)
- lingot://spec 12 037 ; lingot://exemples/notes 14 452
- ref/donnees 2 949 ; ref/vues 5 763 ; ref/expressions 3 156 ; ref/actions 3 355 ; ref/acces 7 167 ; ref/pages 1 728 ; ref/gabarits 3 128 ; ref/api 1 338
- recettes : historique 1 991, recherche 2 028, fichiers 1 989, api 2 092, api-contrat 2 009, pagination 2 341, partage 3 076, exploitation 4 109, auth 2 092, comptes 1 789, formulaires 2 151, gabarit-commun 1 991, verifications 1 857, listes 2 457, fil 1 939, fonctions 1 947, agregats 2 273, collections 1 438, json 1 967, flux 1 939, mentions 1 832, extensions 3 084, extensions-kit 3 225, extensions-vues 3 532, upsert 2 033, stockage 2 103, operateur 1 996
- lingot://ui 6 101
(15:48 → 15:53 : lecture, environ 5 min ; heures locales CET)

## Décisions de conception (premier jet)
- Recherche : `matches` cherche des mots entiers ; le cahier veut une sous-chaîne au milieu d'un mot → `contains_all(lower(titre || ' ' || texte), lower(:q))`, jointure membres → notes (fusion par carnet), `max_rows_read` relevé.
- Compteurs exacts (notes d'un carnet, notes d'un mot-clé) tenus dans des colonnes (`notebooks.note_count`, `notebook_keywords.n` par upsert ±1) : un `count(*)` sur le carnet de 200 000 notes dépasserait `max_rows_read` et les 20 ms.
- Filtre par mot-clé : `note_keywords` recopie `pinned` et `updated_at` de la note pour paginer dans l'ordre du carnet par son propre index.
- Versions : `note_versions` sans titre ni texte pour la version courante (lus dans `notes`) ; l'import n'écrit donc pas deux fois le million de textes.
- Membres : email, nom et rang (owner = 0) recopiés dans `members` pour trier « owner puis adresse » par index.
- Règles : `can_read... else not_found` (non-membre : 404), puis `check can_edit... else 'forbidden' status 403` dans l'action (rôle insuffisant : 403), comme l'annexe B.
- Module d'extension Rust (wasm) `norm` : normalisation des textes (fins de ligne, blancs), validation des mots-clés (lettres Unicode), liste JSON de mots-clés, nom de fichier sans chemin, terme de recherche : la source Lingot n'a pas de classe « lettre Unicode » ni de découpage en mots.

## `lingot check` (au fil de l'eau) : 24 lancés, 10 en échec
1. échec : E0130 `signups_per_minute` borné à 1000 (fix appliqué tel quel), E0207 alias `k` repris par la liste `columns` (renommé).
2. échec : E0403 tri d'une vue paginée qui doit finir par une colonne unique ; fix « ajouter `x.id` » appliqué tel quel : `..., k.note_id desc, k.id desc`.
3. réussi (vues seules).
4. échec, 11 causes (actions) : E0205 valeur peut-être nulle (fix `coalesce` appliqué tel quel), E0205 énumération attendue (paramètre `role role`), E0223 `json` testé dans un `where` (drapeau `let given = :keywords is not absent`), E0305 upsert des compteurs (fix `unscoped (notebook_keywords)` appliqué tel quel : le cas « compteur » de la doc), E0203 faute de frappe.
5. échec : E0409 `json_each` joint à `notes` ; fix `unscoped (notebook_keywords, notes)`.
6. échec : E0205 (lets nullables) ; 7. échec : E0305 `:nb` lu par `let` n'est pas contrôlé → retour à la jointure et au fix de l'étape 5, appliqué tel quel.
8. réussi. 9. échec : gabarits absents (E0506) + E0403 sur la vue vide `search_none`. 10. échec : E0501 bloc dans un attribut, E0509 fichiers statiques absents. 11. réussi.
12-13. réussis (borne de date pour les rappels, `max_request_bytes`). 14. échec E0203 (copier-coller). 15-17. réussis (réécriture des versions).
18. échec E0305 « rôle éprouvé » dès que des règles testent `m.role` (actions de formulaire) : la création du carnet écrivait `u.id` au lieu de `session.user_id` (corrigé) ; rôles donnés par un membre : `unscoped (members)` proposé, appliqué.
19. échec : le fix proposé `policy x: is_member(:id) else not_found and owns(:id);` **ne compile pas** (E0101 `unexpected and`).
20-24. réussis (unscoped members, membres paginés, gabarit, deux vues de recherche par trigrammes).
Les corrections proposées ont compilé telles quelles, sauf celle de l'étape 19.

## Blocages
- 16:01 → 16:05 (4 min) : texte de 20 000 caractères de 4 octets refusé (`body_too_large`, puis `overflow`) : un `let`, un `check` ou une comparaison sur `trim(:body)` est borné à 64 Kio ; seule l'écriture dans la colonne (`set body = trim(:body)`) suit `max_bytes`. Contournement : l'extension ne normalise plus le texte (Lingot `trim` + `\r\n` lu `\n` par les formulaires), longueur vérifiée après écriture (`let blen = select length(n.body)...`), détection de changement par comparaison de colonnes (version courante recopiée par upsert dans `note_versions`).
- 16:03 (2 min) : un `kill` semblait sans effet : la sortie de `ps` passe par RTK, qui la tronque ; le premier serveur tournait encore et gardait la base (`data_file_in_use`). `rtk proxy ps` le montre.
- 16:06 (3 min) : un refus de rôle par `check ... status 403` répond 303 + `form-error` par un formulaire, pas 403 ; l'API, elle, doit distinguer 404 (non-membre) et 403 (rôle). Une règle ne sait pas faire les deux (le fix « `else not_found and ...` » ne compile pas) → actions `f_*` pour les formulaires (règle de rôle : 403), actions de l'API avec `... else not_found` puis `check` 403. Duplication d'environ 170 lignes.

- 16:08 (5 min) : la recherche d'un mot rare par un membre du grand carnet parcourt 200 000 notes (0,45 s seul, 2 à 4 s et `503 busy` à 64 connexions). Contournement : vue `scan (notes)` présélectionnée par trigrammes (`contains(lower(n.title), ...) or contains(lower(n.body), ...)`), choisie par règle (`in_big_notebook()` et terme sans espace) ; 8 ms sous charge. Coût : `lingot migrate` 87 s, import 70 → 150 s.

## Vérifications faites
- `tools/verify.py` (109 contrôles) : 109/109 sur le petit jeu depuis un dossier propre (`git archive` puis `run.sh import` et `run.sh start` sur le port 8101) ; 108/109 sur le grand jeu (le contrôle « filtre » suppose un carnet sans autre note `équipe` épinglée : défaut du contrôle, pas de l'application).
- Couvert : inscription, connexion (casse de l'adresse), déconnexion, refus anonymes (303 vers /login), carnets (création, renommage, suppression, bornes 1-80), membres (invitation, doublon, adresse inconnue, rôle invalide, changement de rôle, retrait, départ, transfert ; par formulaire et par l'API), notes (bornes 120 et 20 000, blancs, `\r\n`), versions (conflit, version inchangée, restauration, historique paginé, page de version, 404), mots-clés (minuscules, invalides, 10 au plus, doublons, retrait, compteurs), épingle, rappels (retard, effacement), filtres combinés, pagination sans doublon avec insertion entre deux pages, recherche (sous-chaîne, majuscules, accents, `%` `_` `*` littéraux, plusieurs mots, termes refusés), pièces jointes (2 Mio pile, 2 Mio + 1, vide, nom vide, `dir/`, 255/256 caractères, chemin retiré, 10 au plus, octets identiques, en-têtes), CSRF (sans jeton, origine étrangère), CSP, cookies HttpOnly, écritures forgées par un lecteur et un non-membre (403/404, rien de modifié), API (formes JSON, 401/403/404/409/400, curseur forgé, `limit` 0/101), concurrence (20 PUT sur la même version : 1 réussit ; 30 créations simultanées : compteurs exacts ; restaurations simultanées : numéros distincts).
- Chrome headless (CDP) : captures de toutes les pages ; parcours réel inscription → carnet → note → erreur → modification → pièce jointe (champ fichier) → mot-clé → suppression → déconnexion. Aucune page ne contient de script : avec ou sans JavaScript, même comportement.
- Charge sur le grand jeu : voir `LIVRAISON.md`.
- Non vérifié : comportement sous un client de charge plus rapide que Node (le client plafonne vers 10 000 req/s) ; vrai navigateur sur mobile ; la suite cachée.

## Bilan
Fin : 2026-12-26 16:27 heure locale (UTC+1) ; durée totale environ 40 min.
Lignes écrites par moi :
- Lingot : 6 fichiers, 906 lignes (schema 89, policies 24, views 245, actions 294, forms 171 dont environ 170 dupliquées de l'API, pages 83).
- Gabarits HTML : 13 fichiers, 360 lignes. CSS : 1 fichier, 44 lignes. SVG : 1 ligne. `lingot.toml` : 36 lignes.
- Rust (extension) : 1 fichier, 143 lignes (le kit et `Cargo.toml` sont générés par `lingot ext new`).
- Shell : `run.sh`, 26 lignes. Python : 5 fichiers, 635 lignes (import 121, générateur, client et vérification, scénarios). JavaScript (outils de test, pas dans l'application) : 3 fichiers, 115 lignes.
`unscoped` : 11 règles.
- `unscoped (members)` × 6 (`invite_member`, `set_role`, `transfer_owner` et leurs jumelles `f_*`) : un rôle donné par l'owner doit survivre à son départ ou à sa rétrogradation (transfert de propriété) ; Lingot demande de le déclarer.
- `unscoped (notebook_keywords)` × 5 (`add_keyword`, `remove_keyword`, `delete_note`, `f_delete_note`, `patch_note`) : compteur de notes par mot-clé et par carnet, écrit par upsert ±1 ; l'écriture est gardée par `edits_note`.
- `unscoped (notes)` × 1 (`patch_note`, avec le précédent) : `json_each` des mots-clés joint à la note désignée par l'URL ; la règle et le `check edits_note` la contrôlent.

## Tour de correction
Début 16:35, fin 16:50 (heure locale, UTC+1) ; environ 15 min (dont 6 min d’import du grand jeu). Même binaire (`lingot-e8bf52c`), documentation MCP seule (relu `lingot://ref/gabarits` 3 128 o, `lingot://recettes/formulaires` 2 151 o, `lingot://ref/expressions` 3 156 o, `lingot://ref/api` 1 338 o, `lingot://recettes/pagination` 2 341 o, `lingot://recettes/json` 1 967 o, `lingot://recettes/fonctions` 1 947 o, `lingot://recettes/recherche` 2 028 o, `lingot://ref/actions`).
Suite cachée sur la première livraison : all 144/155, slow 3/3. Sondes sur chaque test en échec (client Python, petit jeu puis grand jeu réimporté : 374 s, machine chargée à 7).

Causes trouvées et corrigées (commit suivant `b0bbe7d`) :
- F2-06, F2-07 : le renommage (`rename-name`, `rename-submit`) et `delete-notebook` étaient dans un `<details>` replié, donc invisibles pour un navigateur. Section toujours ouverte.
- S4-05 : un champ `notebook_id` ajouté au formulaire de création écrasait le champ caché (Lingot garde la dernière valeur) : la note partait dans un autre carnet dont le compte est éditeur. Le champ caché s'appelle `nb` ; `notebook_id`, `author_id` et `version` sont des paramètres acceptés et ignorés. L'auteur venait déjà de la session ; le formulaire de modification garde `version` (le cahier demande un champ caché portant le numéro ; un `version` ajouté après lui donne `conflict`, rien n'est écrit).
- F8-04 (API) : un mot d'un caractère est refusé (400) par un `check` qui cherche ` x ` pour chaque lettre ou chiffre courant (a-z, 0-9, lettres accentuées françaises), l'extension étant refusée dans un `check` (E0553).
- F6-05 (possible) : `İ` en mot-clé restait majuscule (sa minuscule complète a deux points de code) ; minuscule simple `i` désormais.

Sans cause trouvée (comportement conforme à mes sondes) : F4-02 (bornes 120/20 000 en points de code, émojis et lettres combinées, API et formulaires, création et modification), F5-02 (versions 1 à n, restauration, 0, -1, `abc`, 999, très grand nombre : 404), F9-03/04/06 (vide → `file_empty`, 2 Mio accepté, 2 Mio + 1 → `file_too_large`, au-delà de 4 Mio → 413, 10 au plus, ordre d'ajout, nom de 255 points de code accepté et 256 refusé), F6-05 (remplacement, doublons, invalides, compteurs). Hypothèse : `503 busy` sous la concurrence de la suite (la recherche multi-mots d'un membre du carnet de 200 000 notes prend 1,4 s), non vérifiée.

Ce qui reste :
- F10-03 : `limit=` vide est lu comme absent (20 lignes), de même `cursor=` vide ; le `limit` implicite de `page 20 max 100` ne se contrôle pas dans la vue. Manque de Lingot.
- F8-04 (API) : plus de 5 mots n'est pas refusé (pas de découpage ni de remplacement de texte dans une vue) ; mots d'un caractère hors de la liste énumérée (autres écritures, ponctuation) non plus.
- Restauration d'un texte de plus de 64 Kio : toujours `overflow` (pas de sous-requête scalaire dans un `set`, E0110/E0404).
Vérification : `lingot check` sans erreur, tests de l'extension 3/3, `tools/verify.py` 109/109 sur jeu neuf (le contrôle `concurrent kw count` compte cumulativement si on le relance sur la même base).
