# Recipe: map (`ui="map"`)

Leaflet 1.9.4 is embedded; Lingot serves it only to pages with a map. `lingot.toml`:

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

- One marker per `<a href data-lat data-lon>` (numbers, E0546); its popup carries the link. Without JavaScript, the list alone.
- `[map]` required (E0545), no tile server by default: `tile.openstreetmap.org` does not serve production. `tiles`: `https://`, one host (added to `img-src`), `{z}`, `{x}`, `{y}`.
- `search`: when the map moves, the page is reread with `south`, `west`, `north`, `east` (declared with a default, E0546); list, markers and address follow. Without `search`: a fixed list.
- `data-map-labels`: zoom in, zoom out, close, number of places (`#`), in the page's language. `aria-label` names the map (E0518).
- `data-map-view="48.85,2.35,12"`: starting view; otherwise all places. `small`, `large`: height.
- `lingot-live` on the map: markers redrawn when an action writes.
- Keyboard: Tab to the markers, Enter opens, Escape closes; arrows, `+`, `-`.
