# Recipe: deploy in a container (image, migration, health, backup)

Next to `app/`: the `lingot` binary (the one of the MCP) and this `Dockerfile`.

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

- `lingot check` at build time: a faulty source gives no image.
- `[data] path = "data/<name>.redb"` is read from the folder lingot is started in (`WORKDIR`): the volume is `/srv/data`.
- The image's glibc must be at least that of the machine that compiled `lingot` (`ldd --version`): trixie (2.41) is fine.

Update, in this order:

```sh
docker build -t app:2 .
docker stop -t 15 app && docker rm app
docker run --rm -v app-data:/srv/data app:2 lingot migrate app --dry-run
docker run --rm -v app-data:/srv/data app:2 lingot migrate app
docker run -d --name app --restart unless-stopped -p 127.0.0.1:8080:8080 -v app-data:/srv/data app:2
curl -fsS 127.0.0.1:8080/_lingot/health
```

- `docker stop` sends SIGTERM: requests in progress finish (10 s at most, `LINGOT_STOP_SECONDS`), then the database closes.
- Migration requires the server stopped. Without a schema change: `nothing to migrate`, code 0.
- `/_lingot/health` answers `ok`, or 503 with `storage_closed` or `storage_broken`: restart it.
- First data set, server stopped: `docker run --rm -v app-data:/srv/data -v "$PWD/seed:/seed:ro" app:2 lingot import app --dir /seed`.
- Hot backup: `docker exec app lingot backup app /srv/data/backup.lingot` (through the server), then copy it out of the volume. Restore, server stopped: `lingot restore app <file>`; the old database is kept next to it.
- In front: Caddy and `[server] proxies = 1` (recipe `production`). In a container, an update cuts service for the restart time. Without downtime: systemd and SIGUSR2 (recipe `production`).
- Memory: the cache follows the container's limit (`--memory`), or `LINGOT_CACHE_MB`.
