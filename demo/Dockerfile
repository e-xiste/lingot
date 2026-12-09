# Applications de démonstration servies sur *.lingot.run par le binaire courant.
# Contexte de construction : la racine du dépôt ; jeux préparés par demo/prepare-seeds.py.
FROM rust:1.94-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY examples examples
RUN cargo build --release --locked -p lingot-cli

FROM debian:trixie-slim
COPY --from=build /src/target/release/lingot /usr/local/bin/lingot
COPY reference/reservations/app /apps/reservations/app
COPY demo/fil/app /apps/fil/app
COPY examples/notes/app /apps/notes/app
COPY examples/ui/app /apps/ui/app
COPY examples/lingot-run/app /apps/site/app
COPY demo/seed/reservations /seed/reservations
COPY demo/seed/fil /seed/fil
COPY demo/seed/notes /seed/notes
COPY examples/ui/seed /seed/ui
COPY demo/start.sh /start.sh
# Derrière Caddy : un mandataire, et le port 8080 pour toutes.
RUN for a in reservations fil notes ui site; do \
      sed -i -e '/^proxies = /d' -e 's/^port = .*/port = 8080\nproxies = 1/' /apps/$a/app/lingot.toml; \
      grep -q '^proxies = 1$' /apps/$a/app/lingot.toml; \
      mkdir -p /apps/$a/data && chown 65534:65534 /apps/$a/data; \
    done
USER 65534:65534
ENV LINGOT_CACHE_MB=64 LINGOT_LOG=off
EXPOSE 8080
CMD ["/start.sh"]
