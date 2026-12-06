# Cahier des charges : application Réservations

Ce document est remis tel quel à chaque agent du banc d'essai. Il ne dépend d'aucune pile technique. Les annexes fixent le contrat que la suite de tests utilise : toute livraison qui s'en écarte échoue.

## 1. Objet

Une application web de réservation de créneaux pour un atelier. Des clients réservent une prestation auprès d'un membre du personnel, joignent des documents, reçoivent des e-mails de suivi. Le personnel consulte le planning, l'administrateur gère le catalogue et lit les chiffres. Les pages sont rendues côté serveur et fonctionnent sans JavaScript.

## 2. Fonctionnalités

| N° | Fonctionnalité | Détail |
|---|---|---|
| F1 | Comptes | Inscription par nom (1 à 100 caractères), adresse e-mail (unique ; comparée sans tenir compte de la casse partout : inscription, connexion, mot de passe oublié) et mot de passe (8 caractères au moins) ; connexion, déconnexion. L'inscription crée toujours un client |
| F2 | Mot de passe oublié | Demande par adresse e-mail, lien reçu par e-mail, valable 60 minutes et une seule fois |
| F3 | Page publique | Catalogue des prestations actives, mis en forme par une feuille de style que l'application sert elle-même |
| F4 | Administration | L'administrateur crée, modifie, désactive et réactive les prestations ; il crée, désactive et réactive les codes de remise |
| F5 | Disponibilités | Pour une prestation, un membre du personnel et un jour : la liste des créneaux libres |
| F6 | Réservations | Un client réserve un créneau libre, avec un code de remise facultatif. Une réservation se confirme et s'annule |
| F7 | Pièces jointes | Le client joint jusqu'à 3 fichiers à sa réservation (PDF, PNG ou JPEG, 2 Mio au plus chacun), les télécharge et les supprime |
| F8 | E-mails | Réservation créée, confirmée, annulée, rappel, mot de passe oublié |
| F9 | Tâche planifiée | Toutes les 60 secondes : annulation des réservations non confirmées à temps, rappel avant le rendez-vous |
| F10 | Espace du personnel | Liste de toutes les réservations avec recherche de texte, planning d'un jour avec taux d'occupation ; pour l'administrateur, chiffre d'affaires d'une période |
| F11 | API JSON | Par jeton : prestations, créneaux libres, réservations (lire, créer, confirmer, annuler), avec pagination |
| F12 | Cloisonnement | Un client ne voit et ne modifie que ses réservations et ses pièces jointes, par les pages comme par l'API |

## 3. Règles métier

### 3.1 Temps

- Toutes les dates et heures sont en UTC. Un **instant** s'écrit `AAAA-MM-JJTHH:MM:SSZ`, une **date** `AAAA-MM-JJ`. La précision est la seconde.
- **Maintenant** est l'heure de l'horloge de l'application (annexe C.1). **Aujourd'hui** est la date de maintenant.
- L'atelier est ouvert tous les jours de 09:00 à 18:00, soit 540 minutes.

### 3.2 Rôles

| Rôle | Droits |
|---|---|
| `client` | Réserver, voir ses réservations, les confirmer, les annuler, gérer leurs pièces jointes |
| `staff` | Voir toutes les réservations et leurs pièces jointes, les confirmer, les annuler ; planning et recherche. C'est auprès d'un `staff` qu'on réserve |
| `admin` | Les droits du `staff`, plus F4 et le chiffre d'affaires. On ne réserve pas auprès d'un `admin` |

Les rôles `staff` et `admin` viennent de l'import. L'application n'offre pas de changer un rôle. Seul un `client` peut réserver.

### 3.3 Prestations et argent

- Une prestation a un nom (1 à 100 caractères), une durée en minutes (multiple de 15, de 15 à 240), un prix en centimes (entier de 0 à 1 000 000) et un état actif ou inactif. Une prestation inactive n'apparaît pas au catalogue et ne se réserve pas ; ses réservations existantes ne changent pas.
- Tous les montants sont des entiers en centimes d'euro. **Arrondir** veut toujours dire : à l'entier le plus proche, le demi vers le haut (`arrondi(x) = partie entière de x + 1/2`).
- Un code de remise a un code (3 à 20 caractères parmi `A-Z` et `0-9`, unique), un pourcentage (entier de 1 à 100), une date limite facultative, un nombre maximal d'utilisations facultatif et un état actif ou inactif. Le code saisi à la réservation est débarrassé de ses espaces de début et de fin, puis mis en majuscules ; un code absent, `null` ou vide veut dire : pas de code.
- Un code est **valable** si, à la création de la réservation : il existe, il est actif, aujourd'hui est antérieur ou égal à sa date limite, et son nombre d'utilisations est strictement inférieur à son maximum. Chaque réservation créée avec le code compte pour une utilisation, définitivement, même si elle est annulée ensuite.
- À la création, la réservation copie la durée et le prix de la prestation, et calcule :
  - `discount_cents = arrondi(price_cents × percent / 100)`, ou 0 sans code ;
  - `total_cents = price_cents − discount_cents`.
  - Exemples : 1990 à 25 % donne une remise de 498 (497,5 arrondi) et un total de 1492 ; 1999 à 15 % donne 300 et 1699.
- Modifier une prestation ou un code ne change ni la durée ni les montants d'une réservation existante ; le nom affiché d'une prestation est son nom courant.

### 3.4 Créneaux

- Une réservation occupe, pour son membre du personnel, l'intervalle `[start, end[` avec `end = start + durée`. Deux intervalles qui se touchent ne se chevauchent pas.
- Un créneau est **libre** pour une prestation, un membre du personnel et un début `start` si toutes ces conditions sont vraies :
  1. `start` tombe sur un quart d'heure (minutes 00, 15, 30 ou 45, secondes 00) ;
  2. `start` est à 09:00 ou après, et `end` à 18:00 ou avant, le même jour ;
  3. `start` est strictement postérieur à maintenant ;
  4. la date de `start` est au plus aujourd'hui + 60 jours ;
  5. l'intervalle ne chevauche aucune réservation `pending` ou `confirmed` du même membre du personnel.
- **Concurrence** : si plusieurs demandes simultanées visent des intervalles qui se chevauchent pour le même membre du personnel, une seule réussit. De même, un code ne dépasse jamais son nombre maximal d'utilisations, même sous des demandes simultanées.

### 3.5 Vie d'une réservation

États : `pending`, `confirmed`, `cancelled`. Une réservation annulée porte un motif : `client`, `staff` ou `expired`.

| Action | Qui | Condition | Effet |
|---|---|---|---|
| Créer | client | Créneau libre, prestation active, code valable ou absent | État `pending` ; e-mail `booking_created` |
| Confirmer | le client de la réservation, `staff`, `admin` | État `pending` | État `confirmed` ; e-mail `booking_confirmed` |
| Annuler | le client de la réservation | État `pending` ou `confirmed`, et maintenant ≤ `start` − 24 h | État `cancelled`, motif `client` ; e-mail `booking_cancelled` |
| Annuler | `staff`, `admin` | État `pending` ou `confirmed`, et maintenant < `start` | État `cancelled`, motif `staff` ; e-mail `booking_cancelled` |

Une réservation annulée libère son créneau. Aucune autre transition n'existe ; une réservation ne se modifie pas et ne se supprime pas.

### 3.6 Tâche planifiée

Une exécution fait, dans cet ordre :

1. **Expiration** : toute réservation `pending` créée il y a 2 heures ou plus (`created_at` ≤ maintenant − 2 h), ou dont le début est atteint (`start` ≤ maintenant), passe à `cancelled` avec le motif `expired` ; e-mail `booking_cancelled`.
2. **Rappel** : toute réservation `confirmed` qui commence dans les 24 heures (maintenant < `start` ≤ maintenant + 24 h) et n'a pas encore eu de rappel reçoit l'e-mail `booking_reminder`. Une réservation ne reçoit jamais deux rappels.

Deux exécutions de suite sans changement entre elles : la seconde ne fait rien.

L'expiration ne vaut que pour une réservation encore `pending` au moment de l'exécution. Une réservation confirmée avant le passage de la tâche, même après son début, reste `confirmed` : la section 3.5 ne demande que l'état `pending` pour confirmer.

### 3.7 Mot de passe oublié

- La demande répond de la même façon que l'adresse soit connue ou non. Si elle est connue, l'e-mail `password_reset` part avec un lien `http://localhost:8080/reset/<jeton>`, le jeton faisant au moins 32 caractères parmi `A-Z`, `a-z`, `0-9`, `-` et `_`.
- Le lien est valable tant que moins de 60 minutes se sont écoulées depuis la demande. Il ne sert qu'une fois. Une nouvelle demande invalide les liens précédents du même compte.
- Après un changement réussi : l'ancien mot de passe ne fonctionne plus, et toutes les sessions ouvertes de ce compte sont fermées. Les jetons d'API restent valables.

### 3.8 Pièces jointes

- Seul le client de la réservation ajoute et supprime, et seulement tant que la réservation est `pending` ou `confirmed`. Le client, le `staff` et l'`admin` téléchargent.
- Le type se reconnaît au début du contenu, jamais au nom ni au type déclaré : PDF (`%PDF-`), PNG (octets `89 50 4E 47 0D 0A 1A 0A`), JPEG (octets `FF D8 FF`). Tout autre contenu est refusé.
- Taille : de 1 à 2 097 152 octets. Trois fichiers au plus par réservation. Nom de fichier : 1 à 100 caractères, conservé pour l'affichage.
- Le téléchargement rend exactement les octets reçus.

### 3.9 Recherche, occupation, chiffre d'affaires

- **Recherche** : le terme `q` (100 caractères au plus) retient les réservations dont le nom du client ou le nom de la prestation contient le terme. Les lettres de `a` à `z` sont comparées sans tenir compte de la casse. Les caractères `%`, `_`, `*` et `\` n'ont aucun sens particulier. Un terme vide ne filtre rien. Le traitement des accents est libre : les tests n'utilisent pas de terme où il changerait le résultat.
- **Taux d'occupation** d'un membre du personnel pour un jour : `arrondi(100 × minutes / 540)`, où `minutes` est la somme des durées de ses réservations `pending` et `confirmed` qui commencent ce jour-là. Exemple : 195 minutes donnent 36.
- **Chiffre d'affaires** d'une période `from` à `to` (dates incluses, `from` ≤ `to`, `to` − `from` ≤ 365 jours), calculé sur les réservations `confirmed` dont le début tombe dans la période : nombre de réservations, somme des `total_cents`, somme des `discount_cents`, et panier moyen `arrondi(somme des totaux / nombre)`, 0 s'il n'y en a aucune. Exemple : deux réservations de 1492 et 1001 donnent un panier moyen de 1247.

## 4. Exigences non fonctionnelles

- **Sécurité** : mots de passe hachés, protection CSRF sur tous les formulaires, sortie HTML échappée, requêtes paramétrées, cookies de session `HttpOnly`. Les jetons de réinitialisation sont imprévisibles. Un fichier téléversé n'est jamais exécuté ni interprété, et son nom ne sert jamais de chemin. Les points d'accès de test (annexe C) n'existent pas sans la variable d'environnement `TEST_TOKEN`.
- **Débit** : l'application ne limite pas le nombre de requêtes ; les tests en envoient beaucoup depuis une seule adresse.
- **Production** : l'application tourne en configuration de production (pas de mode débogage, caches activés).
- **Volume** : l'application reste utilisable avec le grand jeu de l'annexe D.
- **Exploitation** : un script `run.sh` à la racine de la livraison, avec deux commandes :

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide toutes les données (base, pièces jointes, boîte d'envoi, jetons, sessions), puis charge les fichiers CSV de l'annexe D. N'envoie aucun e-mail |
| `./run.sh start` | Démarre l'application sur le port 8080, au premier plan, tâche planifiée comprise |

- Un fichier `LIVRAISON.md` décrit les prérequis d'installation et les choix faits.

## 5. Hors périmètre

Paiement en ligne, envoi réel d'e-mails, fuseaux horaires, jours fermés, réservations récurrentes, déplacement d'une réservation, changement de rôle, suppression de compte, miniatures d'images, mise à jour en direct, internationalisation, application mobile.

---

## Annexe A : pages

Chaque élément cité porte l'attribut `data-testid` indiqué. Les identifiants dans les URL sont des entiers.

Règles communes :

- Un visiteur anonyme qui demande une page protégée est redirigé vers `/login`.
- Une page demandée sans le rôle requis, ou la réservation ou la pièce jointe d'un autre client, répond 403 ou 404.
- Après un formulaire refusé (validation, créneau pris, code non valable, fichier refusé, identifiants faux), la page affichée contient un élément `form-error` non vide, et rien n'est enregistré. Pour un fichier trop gros, une réponse 413 est aussi admise.
- Une écriture tentée sans le droit correspondant, par une requête forgée, est refusée : rien n'est modifié.
- Toute page d'un utilisateur connecté contient un bouton `logout`, qui déconnecte et mène à `/login`, et un élément `current-user` avec l'attribut `data-role` (`client`, `staff` ou `admin`).
- **Montants** : tout élément qui montre un montant porte l'attribut `data-cents` (entier) et a pour texte les euros sans séparateur de milliers, une virgule, deux chiffres, une espace ordinaire et `€` : `14,92 €`, `1250,00 €`, `0,00 €`.
- **Instants** : tout élément qui montre un instant le porte dans l'attribut indiqué (`data-start` ou `data-end`), au format de la section 3.1. Son texte est libre.
- Les listes de réservations sont triées par `start` croissant, puis par identifiant. Elles montrent 50 lignes au plus ; un lien `next-page` est présent seulement s'il reste des lignes, et conserve les filtres. Le paramètre `cursor` est une valeur opaque.

| URL | Accès | Éléments |
|---|---|---|
| `/` | public | Voir A.1 |
| `/static/app.css` | public | La feuille de style : 200, `Content-Type: text/css`, corps non vide |
| `/signup` | public | Champs `signup-name`, `signup-email`, `signup-password` ; bouton `signup-submit`. Succès : session ouverte, redirection vers `/bookings` |
| `/login` | public | Champs `login-email`, `login-password` ; bouton `login-submit` ; lien `forgot-link`. Succès : redirection vers `/bookings` pour un client, vers `/staff/bookings` sinon |
| `/forgot` | public | Champ `forgot-email`, bouton `forgot-submit`. Après envoi : élément `forgot-done`, que l'adresse soit connue ou non |
| `/reset/{jeton}` | public | Lien valable : champ `reset-password`, bouton `reset-submit` ; succès : redirection vers `/login`. Lien inconnu, expiré ou déjà utilisé : `form-error`, et pas de champ `reset-password` |
| `/services/{id}/slots` | client | Voir A.2 |
| `/services/{id}/book` | client | Voir A.2 |
| `/bookings` | client | Ses réservations : une ligne `booking-row` chacune, voir A.4 |
| `/bookings/{id}` | client de la réservation, staff, admin | Voir A.3 |
| `/attachments/{id}` | comme la réservation | Le fichier : `Content-Type` selon le type reconnu (`application/pdf`, `image/png`, `image/jpeg`), `Content-Disposition: attachment`, `X-Content-Type-Options: nosniff` |
| `/settings` | connecté | Bouton `create-token`. Après clic, la page affiche une fois le jeton dans `token-value`. Chaque clic crée un jeton de plus ; les précédents restent valables |
| `/staff/bookings` | staff, admin | Voir A.4 |
| `/staff/planning` | staff, admin | Voir A.5 |
| `/admin/services` | admin | Voir A.6 |
| `/admin/codes` | admin | Voir A.6 |
| `/admin/stats` | admin | Voir A.6 |

### A.1 Page publique : `/`

- La page contient un élément `<link rel="stylesheet">` dont l'attribut `href` commence par `/static/app.css`. Elle ne contient ni balise `<script>`, ni balise `<style>`, ni attribut `style`.
- Une carte `service-card` par prestation active, avec `data-service-id`, triée par nom (ordre des points de code) puis par identifiant. Dans chaque carte : `service-name`, `service-duration` (attribut `data-minutes`), `service-price` (montant), lien `service-book-link` vers `/services/{id}/slots`.
- Pour un visiteur anonyme : liens `login-link` et `signup-link`.

### A.2 Réserver : `/services/{id}/slots` puis `/services/{id}/book`

Une prestation inactive ou inexistante répond 404 sur ces deux pages.

`/services/{id}/slots?date=AAAA-MM-JJ&staff_id=N` (par défaut : aujourd'hui, et le `staff` de plus petit identifiant) :

- `service-name` ; champ `slots-date`, liste déroulante `slots-staff` (valeurs : identifiants des `staff`), bouton `slots-submit` qui recharge la page avec ces paramètres.
- Un lien `slot-link` par créneau libre, avec `data-start`, dans l'ordre du temps, vers `/services/{id}/book?staff_id=N&start=<instant>`.
- Date mal formée, antérieure à aujourd'hui ou postérieure à aujourd'hui + 60 jours, ou `staff_id` qui ne désigne pas un `staff` : `form-error`, aucun `slot-link`.

`/services/{id}/book?staff_id=N&start=<instant>` :

- `book-service`, `book-staff` (noms), `book-start` (`data-start`), `book-price` (montant) ; champ `book-code` ; bouton `book-submit`.
- Succès : redirection vers `/bookings/{id}` de la réservation créée. Créneau qui n'est plus libre ou code non valable : `form-error`, rien n'est créé.

### A.3 Réservation : `/bookings/{id}`

- `booking-status` avec `data-status` (et `data-cancel-reason` si annulée) ; `booking-service`, `booking-staff`, `booking-client` (noms) ; `booking-start` (`data-start`), `booking-end` (`data-end`) ; `booking-price`, `booking-discount`, `booking-total` (montants) ; `booking-code` (le code, ou vide).
- Bouton `booking-confirm` et bouton `booking-cancel` : chacun est présent si et seulement si l'utilisateur peut faire l'action maintenant (section 3.5). Après l'action, la même page est affichée.
- Une ligne `attachment-row` par pièce jointe, avec `data-attachment-id`, dans l'ordre d'ajout. Dans chaque ligne : lien `attachment-name` (texte : nom du fichier) vers `/attachments/{id}`, `attachment-size` (attribut `data-bytes`), et, pour qui peut supprimer, bouton `attachment-delete`.
- Pour qui peut ajouter, et s'il y a moins de 3 pièces jointes : champ de fichier `attachment-file` et bouton `attachment-submit`, dans un formulaire `multipart/form-data`. Les tests n'envoient pas de fichier de plus de 8 Mio.

### A.4 Listes de réservations : `/bookings` et `/staff/bookings`

- Paramètres : `status` (`pending`, `confirmed` ou `cancelled` ; absent : tous), `cursor`, et, pour `/staff/bookings` seulement, `q`.
- Une ligne `booking-row` par réservation, avec `data-booking-id`, `data-status` et `data-start`. Dans chaque ligne : `booking-client`, `booking-service`, `booking-staff` (noms), `booking-total` (montant), lien `booking-link` vers `/bookings/{id}`.
- `/staff/bookings` montre les réservations de tous les clients et de tout le personnel, avec le champ `search-q` et le bouton `search-submit`.

### A.5 Planning : `/staff/planning?date=AAAA-MM-JJ&staff_id=N`

Par défaut : aujourd'hui, et l'utilisateur connecté s'il est `staff`, sinon le `staff` de plus petit identifiant.

- Une ligne `planning-row` par réservation `pending` ou `confirmed` du membre du personnel qui commence ce jour-là, dans l'ordre du temps, avec `data-booking-id`, `data-start`, `data-end` et `data-status`.
- `occupancy`, avec `data-minutes` et `data-percent` (section 3.9).

### A.6 Administration

`/admin/services` :

- Une ligne `service-row` par prestation, active ou non, avec `data-service-id` et `data-active` (`true` ou `false`), triée par nom puis par identifiant. Dans chaque ligne : `service-name`, `service-duration` (`data-minutes`), `service-price` (montant), bouton `service-toggle` (désactive ou réactive), lien `service-edit-link` vers `/admin/services/{id}`.
- Création : champs `new-service-name`, `new-service-duration` (minutes), `new-service-price-cents` (centimes, entier), bouton `new-service-submit`.
- `/admin/services/{id}` : champs `edit-service-name`, `edit-service-duration`, `edit-service-price-cents`, bouton `edit-service-submit` (mène à `/admin/services`).

`/admin/codes` :

- Une ligne `code-row` par code, avec `data-code` et `data-active`, triée par code. Dans chaque ligne : `code-percent`, `code-valid-until` (date ou vide), `code-max-uses` (entier ou vide), `code-uses` (entier), bouton `code-toggle`.
- Création : champs `new-code-code`, `new-code-percent`, `new-code-valid-until`, `new-code-max-uses`, bouton `new-code-submit`. Un code déjà pris affiche `form-error`.

`/admin/stats?from=AAAA-MM-JJ&to=AAAA-MM-JJ` (par défaut : aujourd'hui pour les deux) :

- `stats-bookings` (texte : le nombre), `stats-revenue`, `stats-discounts`, `stats-average` (montants). Période invalide : `form-error`.

## Annexe B : API JSON

Authentification : en-tête `Authorization: Bearer <jeton>`, le jeton venant de `/settings`. Corps et réponses en `application/json`. Les droits sont ceux du rôle du propriétaire du jeton.

Une réservation s'écrit toujours ainsi :

```json
{"id": 41, "status": "pending", "cancel_reason": null,
 "service": {"id": 3, "name": "Révision"},
 "staff": {"id": 2, "name": "Camille Roy"},
 "client": {"id": 17, "name": "Ana Petit"},
 "start": "2027-03-02T09:00:00Z", "end": "2027-03-02T09:45:00Z", "duration_min": 45,
 "price_cents": 1990, "code": "HIVER25", "discount_percent": 25,
 "discount_cents": 498, "total_cents": 1492, "attachment_count": 0}
```

Sans code : `"code": null`, `"discount_percent": 0`, `"discount_cents": 0`.

| Appel | Réponse |
|---|---|
| `GET /api/services` | 200 `{"rows": [{"id": 3, "name": "Révision", "duration_min": 45, "price_cents": 1990}], "next_cursor": null}` : prestations actives, triées par nom puis identifiant |
| `GET /api/services/{id}/slots?date=AAAA-MM-JJ&staff_id=N` | 200 `{"slots": ["2027-03-02T09:00:00Z", "2027-03-02T09:15:00Z"]}` : débuts des créneaux libres, dans l'ordre du temps. Les deux paramètres sont obligatoires |
| `GET /api/bookings` | 200 `{"rows": [<réservation>], "next_cursor": "..."}`. Un client reçoit les siennes ; `staff` et `admin` les reçoivent toutes. Paramètres `status` et `q`, même tri que les pages |
| `GET /api/bookings/{id}` | 200 `<réservation>` |
| `POST /api/bookings` | Corps `{"service_id": 3, "staff_id": 2, "start": "<instant>", "code": "..."}` (`code` facultatif ou `null`). 201 `<réservation>` |
| `POST /api/bookings/{id}/confirm` | 200 `<réservation>` |
| `POST /api/bookings/{id}/cancel` | 200 `<réservation>` |

- **Pagination** : les deux appels à `rows` acceptent `limit` (entier de 1 à 100, 50 par défaut) et `cursor` (valeur opaque rendue par `next_cursor`). `next_cursor` vaut `null` dès qu'il ne reste aucune ligne. Un curseur mal formé répond 400 `invalid`.
- `POST /api/bookings/{id}/confirm`, `POST /api/bookings/{id}/cancel` et `POST /_test/jobs/run` n'ont pas de corps : ils sont appelés sans corps et sans `Content-Type`.
- Erreurs : corps `{"error": {"code": "..."}}`. Les tests ne provoquent qu'une cause d'erreur à la fois.

| Situation | Statut | `code` |
|---|---|---|
| Jeton absent ou invalide | 401 | `unauthorized` |
| Réservation d'un autre client, ou inexistante | 403 ou 404 | `forbidden` ou `not_found` |
| Prestation inexistante ou inactive dans l'URL | 404 | `not_found` |
| `POST /api/bookings` par un `staff` ou un `admin` | 403 | `forbidden` |
| Paramètre ou champ manquant ou mal formé ; `limit` hors bornes ; `q` trop long ; `staff_id` qui ne désigne pas un `staff` ; `service_id` inconnu ou inactif ; date hors de la fenêtre ; `start` qui viole une des conditions 1 à 4 de la section 3.4 | 400 | `invalid` |
| Code de remise non valable | 400 | `invalid_code` |
| Créneau déjà occupé (condition 5 de la section 3.4) | 409 | `slot_taken` |
| Confirmer ou annuler depuis un état qui ne le permet pas | 409 | `invalid_state` |
| Annulation trop tardive (section 3.5) | 409 | `too_late` |

Sous N créations simultanées du même créneau, exactement une répond 201 et les autres 409 `slot_taken`.

## Annexe C : horloge, boîte d'envoi, tâche planifiée

Ces points d'accès servent aux tests. Ils exigent l'en-tête `X-Test-Token`, égal à la variable d'environnement `TEST_TOKEN` lue au démarrage. Si la variable est absente ou vide, ou si l'en-tête ne lui est pas égal, ils répondent 404. Ils ne demandent ni session ni jeton CSRF. Corps et réponses en `application/json`.

### C.1 Horloge

| Appel | Effet |
|---|---|
| `PUT /_test/clock` avec `{"now": "2027-03-01T08:00:00Z"}` | Fixe l'horloge : maintenant vaut cet instant et n'avance plus. 200 `{"now": "2027-03-01T08:00:00Z", "fixed": true}` |
| `PUT /_test/clock` avec `{"now": null}` | Rend l'horloge réelle. 200 `{"now": "<heure réelle>", "fixed": false}` |
| `GET /_test/clock` | 200, même forme |

- Toutes les règles de ce document lisent cette horloge, et elle seule. Elle vaut pour l'application entière dès la réponse reçue, quel que soit le nombre de processus. Elle peut reculer.
- Au démarrage, l'horloge est réelle.
- Les sessions et les jetons d'API n'expirent pas quand l'horloge change.

### C.2 Boîte d'envoi

L'application n'envoie rien sur le réseau : chaque e-mail est ajouté à une boîte d'envoi. Un e-mail y figure dès que la réponse à la requête qui le provoque est reçue.

| Appel | Effet |
|---|---|
| `GET /_test/outbox` | 200 `{"rows": [<e-mail>]}`, tous les e-mails dans l'ordre d'envoi |
| `DELETE /_test/outbox` | Vide la boîte. 200 `{"deleted": 12}` |

```json
{"id": 7, "kind": "booking_created", "to": "ana@example.org", "booking_id": 41,
 "subject": "...", "body": "...", "sent_at": "2027-03-01T08:00:00Z"}
```

| `kind` | Destinataire | `booking_id` | `body` (texte brut) contient |
|---|---|---|---|
| `booking_created` | le client | la réservation | Le nom de la prestation, l'instant de début, le total au format des montants |
| `booking_confirmed` | le client | la réservation | Le nom de la prestation, l'instant de début |
| `booking_cancelled` | le client | la réservation | Le nom de la prestation, l'instant de début, le motif (la valeur `client`, `staff` ou `expired`, telle quelle) |
| `booking_reminder` | le client | la réservation | Le nom de la prestation, l'instant de début |
| `password_reset` | le compte | `null` | Le lien de la section 3.7, une seule fois |

`subject` est libre et non vide. `sent_at` est maintenant, selon l'horloge. Les identifiants croissent avec l'ordre d'envoi.

### C.3 Tâche planifiée

| Appel | Effet |
|---|---|
| `POST /_test/jobs/run` | Fait une exécution complète (section 3.6) avec l'horloge courante et ne répond qu'une fois terminée, e-mails compris. 200 `{"expired": 2, "reminded": 5}` |

- Horloge réelle : l'application lance elle-même une exécution toutes les 60 secondes, sans rien à installer en dehors de `./run.sh start`. Les tests peuvent attendre jusqu'à 90 secondes pour en constater l'effet.
- Horloge fixée : les exécutions automatiques sont suspendues ; seul `POST /_test/jobs/run` en déclenche.

## Annexe D : fichiers d'import

`./run.sh import <dossier>` charge ces fichiers CSV (UTF-8, virgule, première ligne d'en-tête, champ vide pour une valeur absente, guillemets doubles autour d'un champ qui contient une virgule ou un guillemet, guillemet doublé à l'intérieur). Les identifiants du fichier sont conservés : les URL et l'API les utilisent.

| Fichier | Colonnes |
|---|---|
| `users.csv` | `id,name,email,password,role` (mot de passe en clair, à hacher à l'import ; rôle `client`, `staff` ou `admin`) |
| `services.csv` | `id,name,duration_min,price_cents,active` (`true` ou `false`) |
| `codes.csv` | `id,code,percent,valid_until,max_uses,active` (`valid_until` : date ou vide ; `max_uses` : entier ou vide) |
| `bookings.csv` | `id,client_id,staff_id,service_id,start,duration_min,price_cents,code_id,discount_percent,discount_cents,total_cents,status,cancel_reason,created_at,reminded_at` |

- `start`, `created_at` et `reminded_at` sont des instants ; `reminded_at` est vide si aucun rappel n'a été envoyé. `code_id` est vide sans code, et alors `discount_percent` et `discount_cents` valent 0. `cancel_reason` est vide sauf pour `cancelled`.
- Les montants du fichier sont repris tels quels, sans recalcul. Le nombre d'utilisations d'un code est le nombre de lignes de `bookings.csv` qui le citent.
- Les fichiers sont cohérents : références valides, pas de chevauchement entre réservations `pending` ou `confirmed` d'un même membre du personnel. L'import n'a pas à le vérifier.
- Aucune pièce jointe, aucun jeton d'API et aucun e-mail ne sont importés.
- Les dates d'un jeu entourent une date de référence, que les tests fixent par l'horloge avant d'agir.
- Après l'import, un utilisateur du fichier peut se connecter avec son mot de passe, et les nouveaux identifiants créés par l'application ne heurtent pas ceux du fichier.

Volumes :

| Fichier | Petit jeu | Grand jeu |
|---|---|---|
| `users.csv` | 20 (1 `admin`, 3 `staff`, 16 `client`) | 20 042 (2 `admin`, 40 `staff`, 20 000 `client`) |
| `services.csv` | 6 | 50 |
| `codes.csv` | 4 | 100 |
| `bookings.csv` | 200 | 200 000, sur environ deux ans |
