# Recette : carte (`ui="map"`)

Leaflet 1.9.4 est embarqué ; Lingot le sert aux seules pages à carte. `lingot.toml` :

```toml
[ui]
max_js_bytes = 170000
max_js_gzip_bytes = 52000
[map]
tiles = "https://tiles.example.org/{z}/{x}/{y}.png"
attribution = "© OpenStreetMap contributors"
```

```sql
view spots_in(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select s.id, s.name, s.lat, s.lon from spots s
  where inside(s.lat, s.lon, :south, :west, :north, :east)
  order by s.id desc page 100;
policy spots_in: public;
page "/map" (south decimal(6) = 41.0, west decimal(6) = -5.0, north decimal(6) = 51.0, east decimal(6) = 9.0)
  load spots = spots_in(south => :south, west => :west, north => :north, east => :east)
  render "map.html";
```

```html
<div ui="map search" aria-label="Spots" data-map-labels="Zoom in|Zoom out|Close|# spots">
  <ul>{{#each spots.rows as s}}
    <li><a href="/spots/{{s.id}}" data-lat="{{s.lat}}" data-lon="{{s.lon}}">{{s.name}}</a></li>
  {{/each}}</ul>
</div>
```

- Un marqueur par `<a href data-lat data-lon>` (nombres, E0546) ; sa bulle porte le lien. Sans JavaScript, la liste seule.
- `[map]` obligatoire (E0545), aucun serveur de tuiles par défaut : `tile.openstreetmap.org` ne sert pas la production. `tiles` : `https://`, un hôte (ajouté à `img-src`), `{z}`, `{x}`, `{y}`.
- `search` : quand la carte bouge, la page est relue avec `south`, `west`, `north`, `east` (déclarés avec un défaut, E0546) ; liste, marqueurs et adresse suivent. Sans `search` : liste fixe.
- `data-map-labels` : zoom avant, zoom arrière, fermer, nombre de lieux (`#`), dans la langue de la page. `aria-label` nomme la carte (E0518).
- `data-map-view="48.85,2.35,12"` : vue de départ ; sinon tous les lieux. `small`, `large` : hauteur.
- `lingot-live` sur la carte : marqueurs redessinés quand une action écrit.
- Clavier : Tab jusqu'aux marqueurs, Entrée ouvre, Échap ferme ; flèches, `+`, `-`.
