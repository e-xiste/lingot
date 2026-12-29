# Recipe: monitor production

Nothing to declare: `lingot serve` measures on its own, keeps 30 days of series (file `.<base>.monitor`) and a log (`.<base>.logs/`, 128 MiB and 7 days at most; beyond 20 requests/s, a sample), next to `[data] path`.

## Looking

- `lingot monitor <app>` (server running, same folder, same account): last minute, totals, routes, 5xx errors, and an address `http://localhost:<port>/_lingot/monitor?ticket=...` to open within the minute (a button, then a 12 h cookie limited to the dashboard; `http://` on `localhost` only). `--json`: the raw measures.
- `lingot logs <app> --level=warn --since=1h`, `--status=5xx`, `--route=create_note`, `--id=<X-Request-Id>`, `--q=text`, `--follow`, `--json`.
- Over HTTP, with the `[operator]` header (`lingot://recettes/operateur`): `GET /_lingot/monitor/json` (`?range=1h|24h|30d`, `?series=0`), `/_lingot/monitor`, `/_lingot/monitor/logs?status=5xx`. Without access: 404, like an unknown route.

## Reading

- Routes by declared name (`GET /notes/{id}`, `POST /_action/create_note`), never by URL. `failed`: action failures by code (`check ... else`).
- Every response (except a 404) carries `X-Request-Id`; a 5xx error or a slow request points to the log by that identifier.
- No parameter, body, cookie or row value: the account appears only by its `id`.

## Alerting (optional)

```toml
[monitor.alerts]
webhook = "https://hooks.example.com/x"
secret = "ALERT_HOOK"        # LINGOT_SECRET_ALERT_HOOK, as Bearer
error_rate_percent = 5       # 5xx over 5 min
p95_ms = 800                 # p95 of a route, last minute
jobs_pending = 1000          # effects and batches waiting
```

An alert goes out after 3 minutes above the threshold, its end after 3 minutes below (`POST` JSON). At least one threshold.

`LINGOT_LOG=off` silences the console, `LINGOT_LOG=json` writes it as JSON; the log on disk stays.
