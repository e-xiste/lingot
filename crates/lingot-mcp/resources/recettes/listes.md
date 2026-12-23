# Recette : listes sans égalité (catalogue, administration, totaux)

Une vue atteint sa première table par une égalité (E0401). Si elle doit la lire entière, elle le déclare en dernier : `scan (<table>)`. L'index déduit sert les égalités à des littéraux, puis le tri.

```sql
-- Catalogue public : index (active, name, id).
view catalogue() as
  select s.id, s.name, s.price from services s
  where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;

-- Liste d'administration : curseur sur l'index (start desc, id).
view all_bookings(q text = null) as
  select b.id, b.client, s.name as service, b.start
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q))
                    or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 20 scan (bookings);
policy all_bookings: is_staff();

-- Total par jour, le plus fort d'abord.
view revenue(staff_id id) as
  select date(b.start) as day, sum(b.price) as total, count(*) as n
  from bookings b where b.staff_id = :staff_id
  group by date(b.start) order by total desc, day limit 100;
policy revenue: is_staff();
```

- `scan` nomme la première table, et seulement si aucune égalité ne la borne ; table jointe et sous-requête restent atteintes par une égalité. Refusé hors d'une vue, dans une unité `operator`, une vue `returns one` sans agrégat. `lingot_explain` et `lingot_access` l'affichent.
- Personnel (tout) et client (les siennes, par index) sur une route : `expose view all_bookings or my_bookings as get "/api/bookings";` (E0607).
- `contains(t, motif)` : sous-chaîne exacte. Écrit comme ci-dessus (colonne nue ou sous `lower`, seul ou en `or`, tables jointes par une clé), Lingot tient un index de trigrammes : un motif rare ou absent ne lit que ses lignes (`Preselect` dans `lingot_explain`) ; sinon `lingot check` écrit une note et la forme à écrire. Champ : `<form method="get" action="/admin"><input name="q" value="{{params.q}}"></form>`.
- Page N tapée (`?q=…&page=3`) : `page 20 numbered 50` donne `page int = 1` à la vue ; passe `page => :page`. Coût : (N − 1) × 20 lignes sautées, borne dans `lingot_explain`.
- Tri par expression ou alias (`order by total desc`) : en mémoire, donc `limit`, jamais `page`.
- Relue sans écriture entre-temps, une vue coûteuse est reprise de mémoire : n'écris ni cache ni table de comptes.
