# Journal : Notes en Lingot (v0.1, agent A)

Début : 2026-12-26 15:48:28 UTC.

## Lecture
- Cahier des charges `docs/12-notes-cahier-des-charges.md` : 23 494 octets.

## Ressources MCP lues (octets)
- lingot://spec 12 037 ; lingot://exemples/notes 14 452
- ref/donnees 2 949 ; ref/vues 5 763 ; ref/expressions 3 156 ; ref/actions 3 355 ; ref/acces 7 167 ; ref/pages 1 728 ; ref/gabarits 3 128 ; ref/api 1 338
- recettes : historique 1 991, recherche 2 028, fichiers 1 989, api 2 092, api-contrat 2 009, pagination 2 341, partage 3 076, exploitation 4 109, auth 2 092, comptes 1 789, formulaires 2 151, gabarit-commun 1 991, verifications 1 857, listes 2 457, fil 1 939, fonctions 1 947, agregats 2 273, collections 1 438, json 1 967, flux 1 939, mentions 1 832, extensions 3 084, extensions-kit 3 225, extensions-vues 3 532, upsert 2 033, stockage 2 103, operateur 1 996
- lingot://ui 6 101
(15:48 → 16:10 : lecture, environ 20 min)

## Décisions de conception (premier jet)
- Recherche : `matches` cherche des mots entiers ; le cahier veut une sous-chaîne au milieu d'un mot → `contains_all(lower(titre || ' ' || texte), lower(:q))`, jointure membres → notes (fusion par carnet), `max_rows_read` relevé.
- Compteurs exacts (notes d'un carnet, notes d'un mot-clé) tenus dans des colonnes (`notebooks.note_count`, `notebook_keywords.n` par upsert ±1) : un `count(*)` sur le carnet de 200 000 notes dépasserait `max_rows_read` et les 20 ms.
- Filtre par mot-clé : `note_keywords` recopie `pinned` et `updated_at` de la note pour paginer dans l'ordre du carnet par son propre index.
- Versions : `note_versions` sans titre ni texte pour la version courante (lus dans `notes`) ; l'import n'écrit donc pas deux fois le million de textes.
- Membres : email, nom et rang (owner = 0) recopiés dans `members` pour trier « owner puis adresse » par index.
- Règles : `can_read... else not_found` (non-membre : 404), puis `check can_edit... else 'forbidden' status 403` dans l'action (rôle insuffisant : 403), comme l'annexe B.
- Module d'extension Rust (wasm) `norm` : normalisation des textes (fins de ligne, blancs), validation des mots-clés (lettres Unicode), liste JSON de mots-clés, nom de fichier sans chemin, terme de recherche : la source Lingot n'a pas de classe « lettre Unicode » ni de découpage en mots.

