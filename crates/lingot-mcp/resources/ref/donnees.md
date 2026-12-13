# Référence : données

Complète `lingot://spec` (lexique, types, une table et ses contraintes, `auth_user`, un prédicat).

## Types

- `decimal(2)` : exact, recette `decimaux`. `json` : recette `json`.
- `text` : 1 Mio au plus par colonne ; au-delà, l'écriture est refusée, code `too_costly`. Relever : `body text max_bytes 4194304` (16 Mio au plus, listé par `lingot access`). Le corps d'une requête suit : 64 Kio, plus trois fois la colonne relevée qu'un paramètre `text` remplit tel quel (`values (:body)`, `set body = :body` ; un calcul, `trim(:body)`, s'arrête à 64 Kio). Une ligne se lit et s'écrit entière : à 16 Mio, 40 ms pour la rendre, 4 ms par ligne parcourue même sans cette colonne. Baisser la limite ne touche pas les valeurs présentes ; seule une valeur nouvelle la respecte. Un contenu plus gros est un `file`.
- Tri d'énumération : ordre déclaré. Énumération en paramètre : hors liste, 400.
- Fichier (recettes `fichiers`, `stockage`) : type `file` (colonne, paramètre d'action, `<input type="file">`), lu par `f is [not] null`, `file_name(f)`, `file_size(f)`, `file_type(f)`, servi par `download "/f/{id}" (id id) from vue(id => :id);` ; `... as image;` l'affiche, `p file as image(1600)` la réduit (recette `images`).

## Tables

- Historique avec auteurs : `table t (...) with history [keep 90 days];`, recette `historique`.
- Changer le schéma d'une base remplie : recette `migrations`.

## Expressions nommées, colonnes reprises

- Expression nommée, de tout type : `function euros(c int) as (:c / 100) || ',' || lpad(:c % 100, 2, '0') || ' €';`, appelée `euros(sum(b.price))`.
- Colonnes reprises : `columns card(p, a) as p.id, a.name;`, `select card(p, a), ...` (recette `fil`).
- Noms pris par les fonctions intégrées, refusés pour les tiens (E0207) : recette `fonctions`.

## Paramètres

- `timestamp` reçu du formulaire d'une action ou de l'adresse d'une page : RFC 3339 (`2027-03-02T09:00:00Z`), ou ce qu'envoie `<input type="datetime-local">` (`2027-03-02T10:00`), lu dans le fuseau de l'application (`[server] timezone`). Route d'API, requête comme corps JSON : RFC 3339 seulement.
- Préremplir : `<input type="datetime-local" value="{{e.at}}">` écrit un `timestamp` en `2027-03-02T10:00`, heure de l'application ; `type="date"` : `2027-03-02` ; `type="time"` : `10:00`. Le type du champ décide, rien d'autre à écrire.
- Défaut de paramètre : un littéral (`= null`, `= 0`, `= 'x'`), jamais `today()` : `day date = null`, puis `coalesce(:day, today())`.
