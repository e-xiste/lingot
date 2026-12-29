# Recipe: geographic search (`within`, `inside`)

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

- Position: two `decimal` columns (degrees, `decimal(6)` ≈ 0.1 m) of the first table; no `point` type. A `null` or out-of-range coordinate: never found.
- `within(x.lat, x.lon, lat, lon, km)`: at most `km` km away (sphere, to the metre). `inside(x.lat, x.lon, south, west, north, east)`: bounds included; `west > east` crosses the antimeridian.
- A term of the `where` joined by `and`, one search per view; zone arguments: parameters, session, constants.
- `distance` (bare name, `within` view): `decimal(3)` in km, in the projection and the order.
- Order: `order by distance, x.id` or `order by x.id desc`; `inside`: `order by x.id desc`. `page n` and cursor work.
- 400 `invalid_param`: latitude outside [-90, 90], longitude outside [-180, 180], radius ≤ 0 or > 1000 km, `south > north`. A `null` argument: no row.
- Access: without an equality that bounds the table (`x.owner = session.user_id`, `x.map_id = :map_id` checked by the policy), only `public` or `operator`. Otherwise E0226.
- Deduced index, kept in each write; filled table: `lingot migrate`. By distance, the page reads the neighbourhood; by recency or rectangle, the whole zone (budget, `too_costly`).
