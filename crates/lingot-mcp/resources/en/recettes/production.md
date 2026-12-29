# Recipe: production, TLS, update without downtime

## Behind Caddy (recommended)

Caddy obtains the certificate (ACME), redirects HTTP and sends HSTS; Lingot listens in clear, `[server] proxies = 1`:

```
app.example.com {
	reverse_proxy 127.0.0.1:8080
}
```

## Native TLS

```toml
[server]
port = 443
tls_cert = "/etc/letsencrypt/live/app.example.com/fullchain.pem"
tls_key = "/etc/letsencrypt/live/app.example.com/privkey.pem"
http_redirect_port = 80   # 308 to HTTPS
```

Both files or neither (E0130). `hsts_max_age` (one year by default, 0: none). Certificate reloaded without restart: SIGHUP, or file changed; an expired certificate is refused. No built-in ACME: certbot `--webroot -w` the folder of `acme_webroot`.

## Update without downtime (Linux)

New binary at the same path, or new source, then `kill -USR2 <pid>` (`systemctl reload`). The server itself starts `lingot serve <app> --takeover` (started by hand: refused), which receives the ports; the old one finishes its requests and closes the database; the new one opens it. A faulty source or a new one silent for 10 s: the old one takes over again. No request lost, except a file upload that lasts more than `LINGOT_STOP_SECONDS` (10 s). `lingot backup` and `export` go through the server; `import`, `restore`: stop it first.

A script at the binary's path ends with `exec /usr/local/bin/lingot "$@"`. Never delete `.<base>.lock`; a database with hard links is refused. `LINGOT_*_SECONDS`: 1 to 600.

Schema changed: the new one refuses, the old one takes over again. Stop the server, `lingot migrate <app>` (`--dry-run` first), then start.

## systemd

```ini
[Service]
Type=notify
NotifyAccess=all
WorkingDirectory=/srv/app
ExecStart=/usr/local/bin/lingot serve app
ExecReload=/bin/kill -USR2 $MAINPID
KillMode=mixed
Restart=on-failure
```

Ports 443 and 80: `AmbientCapabilities=CAP_NET_BIND_SERVICE`.
