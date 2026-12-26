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

## `lingot check` (au fil de l'eau)
1. échec : E0130 `signups_per_minute` borné à 1000 (fix appliqué tel quel), E0207 alias `k` repris par la liste `columns` (renommé).
2. échec : E0403 tri d'une vue paginée qui doit finir par une colonne unique (`k.note_id`) ; fix « ajouter `x.id` » appliqué : `..., k.note_id desc, k.id desc`.
3. réussi (vues seules).
4. échec, 11 causes (actions) : E0205 valeur peut-être nulle (fix `coalesce` appliqué tel quel), E0205 énumération attendue (paramètre `role role`), E0223 `json` testé dans un `where`, E0305 upsert des compteurs `notebook_keywords` (fix proposé : `unscoped (notebook_keywords)`, appliqué : c'est le cas « compteur » de la doc), E0203 paramètre inconnu (faute de frappe).
5. échec : E0409 `json_each` joint à `notes` ; fix proposé `unscoped (notebook_keywords, notes)`.
6. échec : E0205 (lets nullables) ; 7. échec : E0305 `:nb` lu par `let` n'est pas contrôlé → retour à la jointure et au fix de l'étape 5, appliqué tel quel.
8. réussi. 9. échec : gabarits absents (E0506) + E0403 sur la vue vide `search_none`. 10. échec : E0501 bloc dans un attribut, E0509 fichiers statiques. 11. réussi.
12-14. réussis (max_request_bytes, trim au lieu de l'extension pour le texte). 15. échec E0203 (copier-coller). 16-18. réussis.
19. échec E0305 « rôle éprouvé » dès que des règles testent `m.role` (actions de formulaire) : création du carnet qui écrit `u.id` au lieu de `session.user_id` (corrigé), rôles donnés par un membre (`unscoped (members)` proposé, appliqué).
20. échec : le fix proposé `policy x: is_member(:id) else not_found and owns(:id);` **ne compile pas** (E0101 `unexpected and`). 21. réussi.

## Blocages
- 16:01 → 16:05 (4 min) : texte de 20 000 caractères de 4 octets refusé (`body_too_large`, puis `overflow`) : un `let`, un `check` ou une comparaison sur `trim(:body)` est borné à 64 Kio ; seule l'écriture dans la colonne (`set body = trim(:body)`) suit `max_bytes`. Contournement : l'extension ne normalise plus le texte (Lingot `trim` + `\r\n` lu `\n` par les formulaires), longueur vérifiée après écriture (`let blen = select length(n.body)...`), détection de changement par comparaison de colonnes (version courante recopiée par upsert dans `note_versions`).
- 16:03 (2 min) : un `kill` semblait sans effet : la sortie de `ps` passe par RTK, qui la tronque ; le premier serveur tournait encore et gardait la base (`data_file_in_use`). `rtk proxy ps` le montre.
- 16:06 (3 min) : un refus de rôle par `check ... status 403` répond 303 + `form-error` par un formulaire, pas 403 ; l'API, elle, doit distinguer 404 (non-membre) et 403 (rôle). Une règle ne sait pas faire les deux (le fix « `else not_found and ...` » ne compile pas) → actions `f_*` pour les formulaires (règle de rôle : 403), actions de l'API avec `... else not_found` puis `check` 403. Duplication d'environ 170 lignes.

