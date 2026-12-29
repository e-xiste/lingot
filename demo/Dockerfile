# Applications de démonstration servies sur *.lingot.run par le binaire courant.
# Contexte de construction : la racine du dépôt ; jeux préparés par demo/prepare-seeds.py.
FROM rust:1.94-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# Réglage de compilation de mimalloc (issue #2).
COPY .cargo .cargo
COPY crates crates
COPY vendor vendor
COPY examples examples
COPY kit/lingot-kit kit/lingot-kit
RUN cargo build --release --locked -p lingot-cli

FROM debian:trixie-slim
COPY --from=build /src/target/release/lingot /usr/local/bin/lingot
COPY demo/reservations/app /apps/reservations/app
COPY demo/fil/app /apps/fil/app
COPY demo/notes/app /apps/notes/app
COPY examples/ui/app /apps/ui/app
# La vitrine en ligne montre un vrai fond de carte : les tuiles d'OpenStreetMap,
# admises pour une démonstration à faible trafic, avec leur attribution. Une
# application en production déclare son propre fournisseur dans `[map]`.
RUN sed -i 's#^tiles = .*#tiles = "https://tile.openstreetmap.org/{z}/{x}/{y}.png"#' /apps/ui/app/lingot.toml
COPY examples/lingot-run/app /apps/site/app
# La Todo du POC (livraison A, telle que rendue le 5 décembre 2026), servie par le binaire courant.
COPY poc/a/app /apps/todo/app
# Atlas : la livraison Lingot écrite à l'aveugle pour la comparaison (jumeaux/atlas-lingot), servie telle quelle.
COPY jumeaux/atlas-lingot/app /apps/atlas/app
COPY demo/seed/reservations /seed/reservations
COPY demo/seed/fil /seed/fil
COPY demo/seed/notes /seed/notes
COPY examples/ui/seed /seed/ui
COPY demo/seed/todo /seed/todo
COPY demo/seed/atlas /seed/atlas
COPY demo/start.sh /start.sh
# Derrière Caddy : un mandataire, et le port 8080 pour toutes.
RUN mkdir /prebuilt && chown 65534:65534 /prebuilt && for a in reservations fil notes ui site todo atlas; do \
      sed -i -e '/^proxies = /d' -e 's/^port = .*/port = 8080\nproxies = 1/' /apps/$a/app/lingot.toml; \
      grep -q '^proxies = 1$' /apps/$a/app/lingot.toml; \
      mkdir -p /apps/$a/data && chown 65534:65534 /apps/$a/data; \
    done
USER 65534:65534
ENV LINGOT_CACHE_MB=64 LINGOT_LOG=off
# Le jeu de démonstration s'importe ici, une fois, à la construction : au
# démarrage il ne reste qu'une copie de fichiers (l'import du Fil prenait
# 7 s, pendant lesquelles la démo répondait 502 à chaque livraison).
RUN for a in reservations fil notes ui todo atlas; do \
      cd /apps/$a && lingot migrate app && lingot import app --dir /seed/$a \
      && cp -a data /prebuilt/$a && rm -rf /apps/$a/data/* || exit 1; \
    done
EXPOSE 8080
CMD ["/start.sh"]
