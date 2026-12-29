# Recette : déployer en conteneur (image, migration, santé, sauvegarde)

À côté de `app/` : le binaire `lingot` (celui du MCP) et ce `Dockerfile`.

```dockerfile
FROM debian:trixie-slim
COPY lingot /usr/local/bin/lingot
COPY app /srv/app
WORKDIR /srv
RUN lingot check app && mkdir data && chown 65534:65534 data
USER 65534
VOLUME /srv/data
EXPOSE 8080
CMD ["lingot", "serve", "app", "--port", "8080"]
```

- `lingot check` à la construction : une source fautive ne donne pas d'image.
- `[data] path = "data/<nom>.redb"` se lit depuis le dossier de lancement (`WORKDIR`) : le volume est `/srv/data`.
- La glibc de l'image doit être au moins celle de la machine qui a compilé `lingot` (`ldd --version`) : trixie (2.41) convient.

Mise à jour, dans cet ordre :

```sh
docker build -t app:2 .
docker stop -t 15 app && docker rm app
docker run --rm -v app-data:/srv/data app:2 lingot migrate app --dry-run
docker run --rm -v app-data:/srv/data app:2 lingot migrate app
docker run -d --name app --restart unless-stopped -p 127.0.0.1:8080:8080 -v app-data:/srv/data app:2
curl -fsS 127.0.0.1:8080/_lingot/health
```

- `docker stop` envoie SIGTERM : les requêtes en cours finissent (10 s au plus, `LINGOT_STOP_SECONDS`), puis la base se ferme.
- La migration exige le serveur arrêté. Sans changement de schéma : `nothing to migrate`, code 0.
- `/_lingot/health` répond `ok`, ou 503 avec `storage_closed` ou `storage_broken` : à relancer.
- Premier jeu, serveur arrêté : `docker run --rm -v app-data:/srv/data -v "$PWD/seed:/seed:ro" app:2 lingot import app --dir /seed`.
- Sauvegarde à chaud : `docker exec app lingot backup app /srv/data/backup.lingot` (par le serveur), puis la copier hors du volume. Restauration, serveur arrêté : `lingot restore app <fichier>` ; l'ancienne base est gardée à côté.
- Devant : Caddy et `[server] proxies = 1` (recette `production`). En conteneur, une mise à jour coupe le temps du redémarrage. Sans coupure : systemd et SIGUSR2 (recette `production`).
- Mémoire : le cache suit la limite du conteneur (`--memory`), ou `LINGOT_CACHE_MB`.
