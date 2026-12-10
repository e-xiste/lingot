# Recette : production, TLS, mise à jour sans coupure

## Derrière Caddy (recommandé)

Caddy obtient le certificat (ACME), redirige HTTP et envoie HSTS ; Lingot écoute en clair, `[server] proxies = 1` :

```
app.example.com {
	reverse_proxy 127.0.0.1:8080
}
```

## TLS natif

```toml
[server]
port = 443
tls_cert = "/etc/letsencrypt/live/app.example.com/fullchain.pem"
tls_key = "/etc/letsencrypt/live/app.example.com/privkey.pem"
http_redirect_port = 80   # 308 vers HTTPS
```

Les deux fichiers ou aucun (E0130). `hsts_max_age` (un an par défaut, 0 : sans). Certificat rechargé sans redémarrer : SIGHUP, ou fichier changé ; un certificat expiré est refusé. Pas d'ACME intégré : certbot `--webroot -w` le dossier de `acme_webroot`.

## Mise à jour sans coupure (Linux)

Nouveau binaire au même chemin, ou nouvelle source, puis `kill -USR2 <pid>` (`systemctl reload`). Le serveur lance lui-même `lingot serve <app> --takeover` (lancé à la main : refusé), qui reçoit les ports ; l'ancien finit ses requêtes et ferme la base ; le nouveau l'ouvre. Une source fautive ou un nouveau muet 10 s : l'ancien reprend. Aucune requête perdue, sauf un envoi de fichier qui dure plus de `LINGOT_STOP_SECONDS` (10 s). `lingot backup` et `export` passent par le serveur ; `import`, `restore` : arrête d'abord.

Un script au chemin du binaire finit par `exec /usr/local/bin/lingot "$@"`. Ne supprime jamais `.<base>.lock` ; une base à liens durs est refusée. `LINGOT_*_SECONDS` : 1 à 600.

Schéma changé : le nouveau refuse, l'ancien reprend. Arrête le serveur, `lingot migrate <app>` (`--dry-run` d'abord), puis démarre.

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

Ports 443 et 80 : `AmbientCapabilities=CAP_NET_BIND_SERVICE`.
