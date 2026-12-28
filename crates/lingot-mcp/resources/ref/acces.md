# Référence : règles d'accès

Complète `lingot://spec` (forme d'une règle, règle des écritures en une phrase).

## Refus

Écriture refusée par sa règle : 403 même sans ligne (API : `forbidden` ; formulaire : page 403, sans `request.error`) ; ne propose le formulaire qu'à qui a le droit. `policy a: <condition> else not_found;` répond 404 `not_found` à la place, comme une ligne absente. `is_member(:id) else not_found and can_edit(:id)` : 404 au non-membre, 403 au membre sans le rôle.

## Écritures (E0305)

Hors `operator`, `public` compris, le `where` de chaque `update` et `delete` porte en `and` l'une de ces égalités :

- `<colonne de compte> = session.user_id` (colonne `references auth_user(id)` ou `default session.user_id`). Colonne **libre** (un `update` y met un compte sous `unscoped`, sans rôle prouvé) : elle ne couvre ni le `set` d'un compte ou d'une clé étrangère, ni l'émission d'un jeton. Une clé étrangère libre (`update cases set client_ref = :c` sous `unscoped (cases)`) ne prouve rien, ni dans un `exists`, ni dans une règle, ni par une chaîne : fais contrôler la ligne par la règle (`policy attach: manages(:case_id) and my_client(:c);`), sans `unscoped`, ou ne l'écris que par `insert` ;
- un `exists` relié à la ligne par une clé étrangère de même cible, et qui porte cette égalité : `and can_read(notebook_id)` ;
- `<id ou clé étrangère> = :p`, si un `exists` de la règle compare `:p` à une colonne de même cible et porte l'égalité de session (chaque branche d'`or`) : `policy a: can_read(:notebook_id);` couvre `where notebook_id = :notebook_id` ;
- `id = :x` d'un `let x = insert ... returning id` dans cette table.

Valeur recopiée d'une ligne lue par sa clé (`insert into members (...) select r.notebook_id, ... from requests r where r.id = :p`) : contrôlée si la règle prouve cette ligne et cette colonne, `exists (select 1 from requests r where r.id = :p and can_edit(r.notebook_id))` (ou par `join`), dans chaque branche d'`or` ; recette `partage`.

Une colonne qui relie un `exists` compte si chaque écriture y met une valeur contrôlée (`lingot access`) : ni ligne choisie par `then`/`schedule`, ni compte changé par `update`. Un `insert` ou `set` dans une table qu'une vue range sous sa règle y met une clé contrôlée, ou `unscoped (cible)`. Un rôle éprouvé (`m.role = 'owner'`) s'écrit sous un rôle au moins égal, en créant chaque ligne comparée (`references`), ou au défaut ; donné par un membre, avec sa ligne en `references members(id) on delete cascade` (rétrograder, déplacer : `delete`) ou `unscoped`. Une règle lit les membres, pas une table remplie grâce à eux (sauf lien `on delete cascade`).

Une écriture qui ne dépend pas de l'utilisateur (stock, compteur) se déclare : `policy a: authenticated unscoped (stock);`. Jamais par précaution : l'erreur donne la ligne à écrire. Une vue qui lit une table sans le prédicat que les autres vues lui appliquent, à dessein : `policy stats: is_admin() unguarded (posts);` (note tue, `lingot access` le rapporte). Gardent aussi : l'appartenance par jointure (`members m join notes n on n.notebook_id = m.notebook_id where m.user_id = session.user_id`), une règle `can_read_note(:id)` avec `n.id = :id`. Ne comptent pas : `is not null`, `<>`, `or`, une valeur lue par `let ... = select`, un `id` sans `references`.

## Rôle global prouvé (administrateur)

`predicate is_admin() as exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');` Une règle, ou une branche d'`or` (`can_manage(:id) or is_admin()`, aussi dans un `exists` : `exists (select 1 from parts p where p.id = :part_id and can_manage(p.item_id))`), qui exige ce rôle couvre **toutes** les écritures de l'action pour qui le tient, sans `unscoped`. Les autres branches rattachent toujours la ligne au compte. Le rôle est prouvé quand personne ne peut se le donner :

- la table du rôle a une ligne par compte : une seule colonne `references auth_user(id)`, `unique` à elle seule ;
- la valeur exigée n'est pas le défaut de la colonne ;
- chaque action qui peut écrire cette valeur dans la colonne, ou changer le compte d'une ligne, exige elle-même ce rôle : `policy set_role: is_admin() unscoped (profiles);` (`unscoped` : le rôle donné survit à qui l'a donné). Une inscription écrit le défaut, ou borne par `check :role in ('client')`.

Le premier titulaire vient de `lingot import` ou d'une action `operator`. `lingot access` écrit `global role proven: profiles.role = 'admin'`, les actions couvertes et celle qui, fixant le mot de passe d'un autre, donne le rôle ; un `unscoped` inutile est noté. Non prouvé : **une seule** E0305 nomme l'action fautive et liste les actions touchées.

Un rôle global ne cloisonne pas ses porteurs entre eux : sous `policy a: is_staff();`, chacun écrit la ligne d'un autre. `lingot check` nomme les rôles prouvés et note l'action qui écrit ainsi une ligne (ou sa fille par `references`) dont une colonne de compte, preuve ailleurs (`c.staff_id = session.user_id`), désigne des porteurs du même rôle. Cloisonner : le propriétaire, `or` un rôle au-dessus (`exists (... x.staff_id = session.user_id) or is_admin()`, jamais noté) ; voulu : `unscoped (cases)`. Restent à déclarer : `auth_set_password` et `auth_revoke_tokens` d'un autre compte (`unscoped (auth_user)`). Recette `roles`.

## Jeton prouvé (invitation, lien à usage unique)

`update cases set client_id = :uid, invite = null where invite = :token and invite_until > now();` (ou `delete`) est couvert sans `unscoped`, sous toute règle, `public` compris : qui présente le jeton écrit, une fois, la ligne qu'il nomme. Prouvé quand :

- `:token` est un paramètre `text` déclaré ; `invite` est `text`, sans défaut ni `references`, `unique (invite)` à elle seule, dans une table sans historique ;
- la colonne ne reçoit que `null` ou un `let t = random_token();` de la même action (ni paramètre, ni `random_code`, ni calcul, ni copie, ni `do update`) ;
- l'action qui tire le jeton contrôle la ligne (forme ordinaire ou rôle prouvé ; ni colonne libre, ni `schedule`/`then`, ni `in batches`), écrit l'échéance dans la même instruction, et n'emploie `:t` que là, dans `return` et dans `perform` ;
- la colonne n'est jamais lue : ni `select`, ni tri, ni borne, ni `matches`, ni `returning`. Permis : `invite = :param` et `invite is [not] null` ;
- l'écriture consomme le jeton (`invite = null`, ou `delete`) et borne l'échéance (`> now()` sur un `timestamp`, `>= today()` sur une `date`), au premier niveau du `where` ; aucune action `unscoped` ne nomme la ligne par lui sans le consommer.

`lingot access` : `token proven: cases.invite`. Une condition manque : E0305 la nomme. Reste à déclarer : `auth_set_password` par un jeton. Recette `roles`.

Lecture par une valeur : une table jointe (ou lue par `array`, `(select ...)`) sur une colonne qui n'est ni clé ni référence (`x.client_name = w.name`), ou par la valeur d'une suite (`x.day = today() - g.value`), rend les lignes de tous les conteneurs qui portent cette valeur ; `lingot access` l'écrit (`by value: ...`, `--json` : `"by_value"`) et la liste en tête. Relie par la clé étrangère, ou vérifie que c'est voulu.

Membres et rôles par conteneur : recette `partage`. Règle `operator` : recette `operateur`. Écrire pour d'autres comptes (notifier) : recette `mentions`.
