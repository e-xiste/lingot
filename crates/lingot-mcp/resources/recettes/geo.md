# Recette : recherche géographique (`within`, `inside`)

```lingot
table spots (
  id id primary key,
  name text not null,
  lat decimal(6) not null,
  lon decimal(6) not null
);
view spots_near(lat decimal(6), lon decimal(6), km decimal(3) = 5) as
  select s.id, s.name, round(distance, 1) as km
  from spots s
  where within(s.lat, s.lon, :lat, :lon, :km)
  order by distance, s.id
  page 20;
policy spots_near: public;
view spots_in(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select s.id, s.name, s.lat, s.lon
  from spots s
  where inside(s.lat, s.lon, :south, :west, :north, :east)
  order by s.id desc
  page 100;
policy spots_in: public;
```

- Position : deux colonnes `decimal` (degrés, `decimal(6)` ≈ 0,1 m) de la première table ; pas de type `point`. Coordonnée `null` ou hors bornes : jamais trouvée.
- `within(x.lat, x.lon, lat, lon, km)` : à au plus `km` km (sphère, au mètre). `inside(x.lat, x.lon, south, west, north, east)` : bornes comprises ; `west > east` passe l'antiméridien.
- Un terme du `where` joint par `and`, une recherche par vue ; arguments de zone : paramètres, session, constantes.
- `distance` (nom seul, vue `within`) : `decimal(3)` en km, dans la projection et l'ordre.
- Ordre : `order by distance, x.id` ou `order by x.id desc` ; `inside` : `order by x.id desc`. `page n` et curseur marchent.
- 400 `invalid_param` : latitude hors [-90, 90], longitude hors [-180, 180], rayon ≤ 0 ou > 1000 km, `south > north`. Argument `null` : aucune ligne.
- Accès : sans égalité qui borne la table (`x.owner = session.user_id`, `x.map_id = :map_id` contrôlé par la règle), seulement `public` ou `operator`. Sinon E0226.
- Index déduit, tenu dans chaque écriture ; table remplie : `lingot migrate`. Par distance, la page lit le voisinage ; par récence ou rectangle, toute la zone (budget, `too_costly`).
