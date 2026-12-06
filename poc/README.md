# Les deux livraisons du POC

Les applications rendues par les deux agents du POC du 5 décembre 2026 (voir `docs/journal-de-bord.md`), telles quelles.

- `a/` : livraison A, écrite en Lingot avec le serveur MCP pour seule source.
- `b/` : livraison B, Symfony 8.2, Doctrine, PostgreSQL 18, FrankenPHP. Seule retouche : la valeur de `APP_SECRET` dans `.env` est vidée ; les dossiers `vendor/` et `var/` ne sont pas versionnés.
- `demo/` : l'empaquetage qui les sert en ligne, sur https://todo-lingot.lingot.run et https://todo-symfony.lingot.run.

## Démonstration en ligne

Les deux tournent sur la VM mutualisée `mutu-1` (dossier `/var/www/lingot-poc`, ports 8800 et 8801, Caddy devant). Aucune donnée durable : les bases sont en mémoire, chaque démarrage recharge le jeu réduit (`gen-data --small --seed 42`, à déposer dans `demo/seed/`, non versionné), et une tâche planifiée recrée les conteneurs chaque nuit à 3 h 15.

Le code des applications n'est pas modifié. `demo/start-symfony.sh` reprend les étapes du `run.sh` de B sans `docker exec`, PostgreSQL étant un conteneur voisin ; FrankenPHP est limité à 4 workers et PostgreSQL à 128 Mo de tampons, la machine étant partagée.

```sh
# depuis la racine du dépôt
docker build -f poc/demo/Dockerfile.lingot  -t lingot-poc/lingot:1  .
docker build -f poc/demo/Dockerfile.symfony -t lingot-poc/symfony:1 .
docker save lingot-poc/lingot:1 lingot-poc/symfony:1 | gzip | ssh root@mutu-1 'gunzip | docker load'
# sur le serveur
cd /var/www/lingot-poc && docker compose -p lingot-poc -f compose.prod.yml up -d --force-recreate
```

Les deux images passent les 95 tests de la suite d'acceptation.
