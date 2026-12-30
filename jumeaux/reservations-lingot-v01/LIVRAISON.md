# Réservations : livraison Lingot (v01)

## Prérequis

- Le binaire `lingot`, donné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- `python3` (bibliothèque standard seule) pour convertir les CSV de l'annexe D au format d'import de Lingot.
- `bash`. Rien d'autre : pas de base externe, pas de serveur web, pas de tâche cron.

## Commandes

```sh
export LINGOT=/chemin/vers/lingot
./run.sh import <dossier>          # vide data/ (base, pièces jointes, boîte d'envoi, jetons, sessions), puis charge les CSV
TEST_TOKEN=secret ./run.sh start   # sert sur le port 8080 (PORT=8100 pour un autre), au premier plan, tâche planifiée comprise
```

Les données vivent dans `data/` à côté de `run.sh` (hors git). `run.sh import` attend que le serveur soit arrêté.

## Organisation

- `app/schema.lingot` : tables (`profiles` porte le nom et le rôle de chaque compte, `services`, `codes`, `bookings`, `attachments`, `password_resets`, `outbox`) et la fonction `euros(c)` qui écrit un montant `1250,00 €`.
- `app/policies.lingot` : prédicats de rôle (`is_client`, `is_staff`, `is_admin`, `owns`, `can_see`) et une règle par vue et par action. Refus par défaut.
- `app/views.lingot`, `app/actions.lingot`, `app/pages.lingot` : lectures, écritures, pages, routes d'API, points d'accès de test.
- `app/templates/` : gabarits ; `app/static/app.css` : la feuille de style (3,9 Ko, aucun JavaScript).
- `tools/convert.py` : `users.csv` → `auth_user.csv` + `profiles.csv`, calcule `end_at` des réservations ; le reste est recopié.

## Choix

- Rôle global dans `profiles` (une ligne par compte, défaut `client`) : Lingot le prouve, l'inscription ne peut créer qu'un client, les écritures d'administration n'ont pas besoin d'`unscoped`.
- Chevauchement : `end_at` stocké, test sur l'index `(staff_id, start)` borné à 4 heures en arrière. Une action Lingot est une transaction sérialisée : sous N créations simultanées du même créneau, une seule réussit (vérifié avec 30 requêtes parallèles), et un code ne dépasse pas son maximum (vérifié).
- Utilisations d'un code : comptées sur `bookings.code_id` par un index compté, jamais tenues à la main ; une réservation annulée compte toujours.
- Arrondi « demi vers le haut » en entiers : `(prix × % + 50) / 100` ; panier moyen `(2 × somme + n) / (2 × n)`.
- E-mails : table `outbox` écrite dans la transaction qui les provoque, lue par `GET /_test/outbox`. Corps sur une ligne, parties séparées par « · ».
- Points d'accès de test : règle `operator` liée à `TEST_TOKEN` et à l'en-tête `X-Test-Token` (404 sinon, et 404 si la variable est absente ou vide). Horloge : actions intégrées de Lingot, que lisent `now()`, `today()` et les défauts de colonne. Tâche : `schedule run_jobs every interval '60 seconds'`, suspendue quand l'horloge est figée ; `POST /_test/jobs/run` l'exécute.
- Pagination : curseur signé de Lingot (opaque ; forgé → 400 `invalid`). Les codes d'erreur du serveur sont renommés par `[api.errors]` pour suivre l'annexe B (`invalid`, `unauthorized`).
- Mot de passe : hachage de Lingot ; à l'import, coût réduit (`import_password_cost = "reduced"`, 3 s pour 20 042 comptes au lieu de plusieurs minutes), rehaché au coût plein à la première connexion.
- Production : `lingot serve` (mode production, caches actifs). Sécurité fournie par Lingot et vérifiée : CSRF sur chaque formulaire, sortie échappée, CSP `default-src 'self'`, cookies `HttpOnly; SameSite=Lax`, `nosniff`, `Content-Disposition: attachment` pour les pièces jointes, type reconnu au contenu.

## Écarts connus et limites

- **Débit** : Lingot borne l'inscription et les échecs de connexion par client ; je les ai relevés au maximum permis (`signups_per_minute = 1000`, `login_attempts_per_minute = 1000`). Au-delà de 1 000 inscriptions par minute depuis une même adresse, l'inscription répond `rate_limited` (affiché en `form-error`). Le cahier dit que l'application ne limite pas les requêtes : c'est un manque de Lingot (pas de valeur « illimité »).
- Un formulaire refusé par validation revient à la page par une redirection 303 (motif de Lingot) ; la page affichée porte `form-error`.
- Fichier de plus de 2 Mio : `form-error` (« Fichier trop gros »), vérifié jusqu’à 8 Mio ; au-delà de 9 Mio de corps (`max_request_bytes`), Lingot coupe la requête (413).
- Un code de remise saisi par l'administrateur en minuscules est refusé (le cahier n'impose la normalisation qu'à la réservation) ; `max_uses` doit valoir au moins 1.
- Un paramètre de liste mal formé (`?status=foo`) répond 400 (page d'erreur), pas un `form-error`.
- Le lien de réinitialisation est toujours `http://localhost:8080/reset/<jeton>`, comme l'exige la section 3.7, quel que soit le port réel.

## Manques de Lingot rencontrés

- Pas de chaîne sur plusieurs lignes (E0105) : un e-mail en texte brut ne peut pas avoir de sauts de ligne.
- `{{money}}` groupe les milliers avec une espace fine : il a fallu une `function` pour le format exigé.
- Pas de sous-requête scalaire dans un `let` (E0110) : deux `let ... = select` et un `coalesce`.
- Limites de débit de l'authentification plafonnées à 1 000 par minute, sans moyen de les retirer.
- Aucun blocage : tout le cahier s'écrit avec les constructions documentées.

## Vérifié / non vérifié

Vérifié par `curl`/scripts et Chrome sans tête, sur un petit jeu (noms accentués, virgules, guillemets, balisage, chaque rôle) et un grand jeu (200 000 réservations) : voir `journal.md`. Non vérifié : comportement sous la vraie suite cachée, débit avec un vrai outil de charge (aucun sur la machine), envoi de fichiers par un navigateur réel (vérifié par script : 2 Mio, 2 Mio + 1 octet, 8 Mio).
