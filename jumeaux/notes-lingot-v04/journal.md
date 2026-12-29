# Journal : Notes en Lingot v0.4 (agent A)

- Début : 2026-12-29 23:16 UTC (lecture du cahier, 23 494 octets).

## Ressources MCP lues
Client JSON-RPC maison (python, stdio). Tailles en octets du texte rendu :
- resources/list + tools/list (~9 000)
- lingot://spec 12 170 ; lingot://exemples/notes 14 452
- ref/donnees 2 949 ; ref/vues 6 364 ; ref/expressions 3 470 ; ref/actions 3 355 ; ref/acces 7 457 ; ref/pages 1 958 ; ref/gabarits 3 144 ; ref/api 1 401
- recettes/api 2 541 ; api-contrat 2 093 ; historique 1 991 ; recherche 2 028 ; fichiers 1 989 ; pagination 2 515 ; partage 3 076 ; auth 2 092 ; comptes 1 789 ; formulaires 2 151 ; gabarit-commun 1 991 ; exploitation 4 429 ; agregats 2 273 ; verifications 1 857 ; listes 2 457 ; fonctions 2 148
- recettes/fil 1 939 ; collections 2 044 ; interface 2 291 ; lingot://ui 6 101
- recettes/extensions 3 084 ; extensions-kit 3 225 ; json 1 967 ; flux 1 976 ; extensions-vues 3 681 ; essais 1 840

## Décisions de conception (23:40)
- Profil `profiles(user_id unique, name)` : `auth_user` n'a pas de nom ; inscription par une action `register` qui appelle `auth_signup`.
- Versions dans une table explicite `note_versions(note_id, version, title, body, author_id, created_at)`, unique (note_id, version) : `with history` journaliserait aussi l'épingle et le rappel. Contrôle de concurrence : `check` du numéro courant puis écriture conditionnée.
- Mots-clés : `keywords(notebook_id, word)` + `note_keywords(note_id, keyword_id, …)` pour compter par index compté.
- Module d'extension Rust `txt` : trim ASCII + fins de ligne, validation des mots-clés (lettres Unicode), adresse, terme de recherche. Le langage n'a ni regex ni trim ASCII.
- Codes d'API ramenés au cahier par `[api.errors]` (invalid_param → invalid, unauthenticated → unauthorized…) ; les `check` portent directement `invalid`, `conflict`, `forbidden`, `not_found`.
