# Recette : superviser la production

Rien à déclarer : `lingot serve` mesure tout seul, garde 30 jours de séries (fichier `.<base>.monitor`) et un journal (`.<base>.logs/`, 128 Mio et 7 jours au plus ; au-delà de 20 requêtes/s, un échantillon), à côté de `[data] path`.

## Regarder

- `lingot monitor <app>` (serveur en marche, même dossier, même compte) : dernière minute, totaux, routes, erreurs 5xx, et une adresse `http://localhost:<port>/_lingot/monitor?ticket=...` à ouvrir dans la minute (un bouton, puis un cookie de 12 h limité au tableau de bord ; `http://` sur `localhost` seulement). `--json` : les mesures brutes.
- `lingot logs <app> --level=warn --since=1h`, `--status=5xx`, `--route=create_note`, `--id=<X-Request-Id>`, `--q=texte`, `--follow`, `--json`.
- Par HTTP, avec l'en-tête de `[operator]` (`lingot://recettes/operateur`) : `GET /_lingot/monitor/json` (`?range=1h|24h|30d`, `?series=0`), `/_lingot/monitor`, `/_lingot/monitor/logs?status=5xx`. Sans accès : 404, comme une route inconnue.

## Lire

- Routes par nom déclaré (`GET /notes/{id}`, `POST /_action/create_note`), jamais par URL. `failed` : échecs d'action par code (`check ... else`).
- Chaque réponse (sauf un 404) porte `X-Request-Id` ; une erreur 5xx ou une requête lente renvoie au journal par cet identifiant.
- Ni paramètre, ni corps, ni cookie, ni valeur de ligne : le compte n'apparaît que par son `id`.

## Alerter (facultatif)

```toml
[monitor.alerts]
webhook = "https://hooks.example.com/x"
secret = "ALERT_HOOK"        # LINGOT_SECRET_ALERT_HOOK, en Bearer
error_rate_percent = 5       # 5xx sur 5 min
p95_ms = 800                 # p95 d'une route, dernière minute
jobs_pending = 1000          # effets et lots en attente
```

Une alerte part après 3 minutes au-delà du seuil, sa fin après 3 minutes en deçà (`POST` JSON). Au moins un seuil.

`LINGOT_LOG=off` coupe la console, `LINGOT_LOG=json` l'écrit en JSON ; le journal sur disque reste.
