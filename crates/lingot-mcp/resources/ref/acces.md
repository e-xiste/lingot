# Référence : règles d'accès

Complète `lingot://spec` (forme d'une règle, règle des écritures en une phrase).

## Refus

Écriture refusée par sa règle : 403 même sans ligne (API : `forbidden` ; formulaire : page 403, sans `request.error`) ; ne propose le formulaire qu'à qui a le droit.

## Écritures (E0305)

Hors `operator`, `public` compris, le `where` de chaque `update` et `delete` porte en `and` l'une de ces égalités :

- `<colonne de compte> = session.user_id` (colonne `references auth_user(id)` ou `default session.user_id`) ;
- un `exists` relié à la ligne par une clé étrangère de même cible, et qui porte cette égalité : `and can_read(notebook_id)` ;
- `<id ou clé étrangère> = :p`, si un `exists` de la règle compare `:p` à une colonne de même cible et porte l'égalité de session (chaque branche d'`or`) : `policy a: can_read(:notebook_id);` couvre `where notebook_id = :notebook_id` ;
- `id = :x` d'un `let x = insert ... returning id` dans cette table.

Une colonne qui relie un `exists` compte si chaque écriture y met une valeur contrôlée (`lingot access`) : ni ligne choisie par `then`/`schedule`, ni compte changé par `update`. Un `insert` ou `set` dans une table qu'une vue range sous sa règle y met une clé contrôlée, ou `unscoped (cible)`. Un rôle éprouvé (`m.role = 'owner'`) s'écrit sous un rôle au moins égal, en créant chaque ligne comparée (`references`), ou au défaut ; donné par un membre, avec sa ligne en `references members(id) on delete cascade` (rétrograder, déplacer : `delete`) ou `unscoped`. Une règle lit les membres, pas une table remplie grâce à eux (sauf lien `on delete cascade`).

Une écriture qui ne dépend pas de l'utilisateur se déclare : `policy a: is_admin() unscoped (stock);`. Une vue qui lit une table sans le prédicat que les autres vues lui appliquent, à dessein : `policy stats: is_admin() unguarded (posts);` (la note de `lingot check` se tait, `lingot access` le rapporte). Ne comptent pas : `is not null`, `<>`, `or`, une valeur lue par `let ... = select`, un `id` sans `references`.

Membres et rôles : recette `partage`. Règle `operator` : recette `operateur`. Écrire pour d'autres comptes (notifier) : recette `mentions`.
