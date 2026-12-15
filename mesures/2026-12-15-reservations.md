# Réservations : Lingot et Symfony, mesure comparée du 2026-12-15

Deux livraisons du même cahier des charges (`docs/09-reservations-cahier-des-charges.md`), mesurées l'une après l'autre sur la même machine, par le même outil (`mesures/comparer/`), avec les mêmes scénarios, les mêmes comptes et les mêmes paramètres.

- **Lingot** : binaire lingot seul (serveur HTTP, moteur, stockage redb dans le même processus).
- **Symfony** : Symfony 8.2 + Doctrine DBAL, FrankenPHP 1.14 en mode worker (8 workers), PostgreSQL 18 en conteneur Docker.
- **Machine** : AMD EPYC 7543 32-Core Processor, 4 cœurs, 15 988 Mo, Ubuntu 24.04.5 LTS, noyau 6.8.0-155-generic. Le générateur de charge (k6 v2.4.0) tourne sur cette même machine.
- **Jeu** : 20 042 comptes, 50 prestations, 100 codes, 200 000 réservations (graine 42).
- **Tirs** : 15 s d'échauffement, 30 s de mesure, 3 répétitions par niveau (1, 16, 64 connexions). Valeur donnée : médiane des répétitions. Écart : (max − min) / médiane. Une mesure à plus de 0,1 % d'erreurs est invalide.
- **Sessions** : 64 client, 8 staff, 2 admin, ouvertes par le formulaire réel de connexion dans Chromium ; jetons d'API créés par la page des réglages.
- **Charge de la machine, Lingot** : 0,9 % de processeur occupé avant la campagne (moyenne de charge 3,99 ; 3,38 ; 2,36), 1,6 % avant les tirs. Durée de la campagne : 78 min, dont 75 min de tirs.
- **Charge de la machine, Symfony** : 1,4 % de processeur occupé avant la campagne (moyenne de charge 2,20 ; 3,03 ; 3,80), 0,3 % avant les tirs. Durée de la campagne : 75 min, dont 74 min de tirs.
- **Colonnes** : « Rapport » est la plus grande valeur divisée par la plus petite ; « Mieux » nomme la livraison favorisée, « ≈ » en dessous de 5 % d'écart. « n. m. » : non mesuré.
- Résultats bruts : `mesures/2026-12-15-reservations-lingot.json`, `mesures/2026-12-15-reservations-symfony.json`.

## Résumé

| Mesure | Lingot | Symfony | Rapport | Mieux |
| --- | --- | --- | --- | --- |
| Import du grand jeu (s) | 146,2 | 9,3 | ×16 | Symfony |
| Données sur disque après import (Mo) | 69,0 | 192,4 | ×2,8 | Lingot |
| Démarrage à froid — Symfony : base arrêtée (conteneur PostgreSQL à relancer) (ms) | 32 | 933 | ×29 | Lingot |
| Démarrage à froid — Symfony : base déjà lancée (ms) | 32 | 298 | ×9,3 | Lingot |
| Mémoire résidente au repos, somme des RSS (Mo) | 127,7 | 378,8 | ×3,0 | Lingot |
| Mémoire résidente au repos, sans double compte (Mo) | 127,7 | 217,4 | ×1,70 | Lingot |
| Mémoire résidente sous charge, tous scénarios (maximum relevé), somme des RSS (Mo) | 383,1 | 2 455,7 | ×6,4 | Lingot |
| Mémoire résidente sous charge, tous scénarios (maximum relevé), sans double compte (Mo) | 383,1 | 470,2 | ×1,23 | Lingot |
| Nombre de processus au repos | 1 | 17 | ×17 | Lingot |
| P1 Page publique `/` : latence médiane à 1 connexion (ms) | 0,22 | 0,84 | ×3,8 | Lingot |
| P2 Liste du client `/bookings` : latence médiane à 1 connexion (ms) | 0,22 | 1,34 | ×6,0 | Lingot |
| P3 Détail `/bookings/{id}` : latence médiane à 1 connexion (ms) | 0,17 | 1,17 | ×7,1 | Lingot |
| P4 Créneaux `/services/{id}/slots` : latence médiane à 1 connexion (ms) | 0,34 | 1,42 | ×4,2 | Lingot |
| P5 Liste du personnel filtrée `/staff/bookings?status=` : latence médiane à 1 connexion (ms) | 0,43 | 1,83 | ×4,3 | Lingot |
| P6 Recherche, terme fréquent : latence médiane à 1 connexion (ms) | 1,80 | 5,05 | ×2,8 | Lingot |
| P7 Recherche, aucun résultat : latence médiane à 1 connexion (ms) | 231 | 0,91 | ×254 | Symfony |
| P8 Chiffre d'affaires sur un an `/admin/stats` : latence médiane à 1 connexion (ms) | 65,5 | 7,05 | ×9,3 | Symfony |
| A1 API `GET /api/bookings` (client) : latence médiane à 1 connexion (ms) | 0,24 | 1,24 | ×5,2 | Lingot |
| A2 API `GET /api/bookings` (personnel) : latence médiane à 1 connexion (ms) | 0,46 | 1,64 | ×3,6 | Lingot |
| A3 API `POST /api/bookings` (création) : latence médiane à 1 connexion (ms) | 4,74 | 2,71 | ×1,75 | Symfony |
| P1 Page publique `/` : débit à 64 connexions (req/s) | 12 620 | 3 334 | ×3,8 | Lingot |
| P2 Liste du client `/bookings` : débit à 64 connexions (req/s) | 12 303 | 2 218 | ×5,5 | Lingot |
| P3 Détail `/bookings/{id}` : débit à 64 connexions (req/s) | 15 299 | 2 656 | ×5,8 | Lingot |
| P4 Créneaux `/services/{id}/slots` : débit à 64 connexions (req/s) | 8 246 | 2 084 | ×4,0 | Lingot |
| P5 Liste du personnel filtrée `/staff/bookings?status=` : débit à 64 connexions (req/s) | 5 767 | 1 285 | ×4,5 | Lingot |
| P6 Recherche, terme fréquent : débit à 64 connexions (req/s) | 1 238 | 440 | ×2,8 | Lingot |
| P7 Recherche, aucun résultat : débit à 64 connexions (req/s) | 12 | 3 355 | ×275 | Symfony |
| P8 Chiffre d'affaires sur un an `/admin/stats` : débit à 64 connexions (req/s) | 40 | 304 | ×7,5 | Symfony |
| A1 API `GET /api/bookings` (client) : débit à 64 connexions (req/s) | 12 097 | 2 423 | ×5,0 | Lingot |
| A2 API `GET /api/bookings` (personnel) : débit à 64 connexions (req/s) | 5 416 | 1 690 | ×3,2 | Lingot |
| A3 API `POST /api/bookings` (création) : débit à 64 connexions (req/s) | 1 545 | 1 269 | ×1,22 | Lingot |
| Poids transmis de Page publique `/` (octets compressés, HTML + CSS) | 2 639 | 2 482 | ×1,06 | Symfony |
| Lignes écrites (hors dépendances et code généré) | 1 103 | 2 380 | ×2,2 | Lingot |
| Dépendances : nombre (paquets, binaires, images) | 1 | 39 | ×39 | Lingot |
| Dépendances : taille (Mo) | 15,5 | 307,2 | ×20 | Lingot |

## 1. Import et données sur disque

| Mesure | Lingot | Symfony | Rapport | Mieux |
| --- | --- | --- | --- | --- |
| Import du grand jeu (s) | 146,2 | 9,3 | ×16 | Symfony |
| Données sur disque après import (Mo) | 69,0 | 192,4 | ×2,8 | Lingot |

Sortie de l'import, Lingot :

```
auth_user: 20042 rows
profiles: 20042 rows
defaults: 1 rows
services: 50 rows
codes: 100 rows
bookings: 200000 rows
imported in 145.5 s
```

Disque, Lingot : data/ (base redb, journaux ; sans la copie de l'application faite pour le port) : 69,0 Mo.

Sortie de l'import, Symfony :

```
Import terminé.
  base prête                    2.29 s
  CSV chargés                   2.91 s
  mots de passe hachés          7.98 s
  index et statistiques          9.28 s
```

Disque, Symfony : volume PostgreSQL (/var/lib/postgresql : base, journaux de transactions) : 192,4 Mo ; dont base resa (pg_database_size) : 73,6 Mo.

## 2. Démarrage à froid

De `./run.sh start` à la première réponse 200 sur `/`, 3 fois par variante. Les fichiers sont déjà dans le cache du système (pas de purge du cache disque).

| Mesure | Lingot | Symfony | Rapport | Mieux |
| --- | --- | --- | --- | --- |
| Démarrage à froid — Symfony : base arrêtée (conteneur PostgreSQL à relancer) (ms) | 32 (écart 31,3 %) | 933 (écart 7,8 %) | ×29 | Lingot |
| Démarrage à froid — Symfony : base déjà lancée (ms) | 32 (écart 31,3 %) | 298 (écart 1,3 %) | ×9,3 | Lingot |

Lingot : démarrage à froid (un seul processus, pas de base à part) : 39, 29, 32 ms.

Symfony : démarrage à froid, base arrêtée (conteneur postgresql à relancer) : 933, 911, 984 ms ; démarrage à froid, base déjà lancée : 298, 296, 300 ms.

## 3. Mémoire et processus

« Somme des RSS » : somme des mémoires résidentes de tous les processus de la pile (protocole du POC d'origine) ; elle compte plusieurs fois la mémoire partagée entre processus (tampons partagés de PostgreSQL). « Sans double compte » : Pss des processus lisibles, et, pour un conteneur, mémoire anonyme et partagée de son cgroup (cache de fichiers exclu).

| Mesure | Lingot | Symfony | Rapport | Mieux |
| --- | --- | --- | --- | --- |
| Mémoire résidente au repos, somme des RSS (Mo) | 127,7 | 378,8 | ×3,0 | Lingot |
| Mémoire résidente au repos, sans double compte (Mo) | 127,7 | 217,4 | ×1,70 | Lingot |
| Mémoire résidente sous charge, tous scénarios (maximum relevé), somme des RSS (Mo) | 383,1 | 2 455,7 | ×6,4 | Lingot |
| Mémoire résidente sous charge, tous scénarios (maximum relevé), sans double compte (Mo) | 383,1 | 470,2 | ×1,23 | Lingot |
| Mémoire résidente sous charge de lecture (maximum à 64 connexions), somme des RSS (Mo) | 137,4 | 853,6 | ×6,2 | Lingot |
| Mémoire résidente sous charge de lecture (maximum à 64 connexions), sans double compte (Mo) | 137,4 | 292,0 | ×2,1 | Lingot |
| Mémoire résidente après la charge, au repos, somme des RSS (Mo) | 383,2 | 2 414,9 | ×6,3 | Lingot |
| Mémoire résidente après la charge, au repos, sans double compte (Mo) | 383,2 | 468,6 | ×1,22 | Lingot |
| Nombre de processus au repos | 1 | 17 | ×17 | Lingot |

Lingot, au repos : application 1 processus, 127,7 Mo RSS, 127,7 Mo sans double compte. Processus : lingot-7b91dd0 × 1.
Lingot, maximum sous charge (A3 à 64 connexions) : application 1 processus, 383,1 Mo RSS, 383,1 Mo sans double compte.

Symfony, au repos : application 4 processus, 165,2 Mo RSS, 156,1 Mo sans double compte ; base 13 processus, 213,6 Mo RSS, 61,3 Mo sans double compte. Processus : bash × 2, frankenphp × 1, sleep × 1, postgres × 1, postgres: io × 3, postgres: checkpointer × 1, postgres: background × 1, postgres: walwriter × 1, postgres: autovacuum × 1, postgres: logical × 1, postgres: resa × 4.
Symfony, maximum sous charge (A3 à 64 connexions) : application 4 processus, 167,2 Mo RSS, 157,8 Mo sans double compte ; base 18 processus, 2 288,5 Mo RSS, 312,4 Mo sans double compte.

## 4. Débit et latence

### 1 connexion

| Scénario | Débit Lingot (req/s) | Débit Symfony (req/s) | Rapport | Mieux | Écart Lingot | Écart Symfony |
| --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 3 241 | 1 077 | ×3,0 | Lingot | 0,7 % | 0,4 % |
| P2 Liste du client `/bookings` | 3 162 | 687 | ×4,6 | Lingot | 0,2 % | 0,5 % |
| P3 Détail `/bookings/{id}` | 3 909 | 783 | ×5,0 | Lingot | 0,5 % | 0,2 % |
| P4 Créneaux `/services/{id}/slots` | 2 242 | 649 | ×3,5 | Lingot | 0,3 % | 0,5 % |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 1 867 | 520 | ×3,6 | Lingot | 2,4 % | 0,7 % |
| P6 Recherche, terme fréquent | 505 | 191 | ×2,6 | Lingot | 3,2 % | 0,5 % |
| P7 Recherche, aucun résultat | 4 | 984 | ×229 | Symfony | 1,6 % | 0,2 % |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 15 | 138 | ×9,2 | Symfony | 4,2 % | 0,4 % |
| A1 API `GET /api/bookings` (client) | 3 075 | 744 | ×4,1 | Lingot | 0,4 % | 0,6 % |
| A2 API `GET /api/bookings` (personnel) | 1 820 | 580 | ×3,1 | Lingot | 0,2 % | 2,6 % |
| A3 API `POST /api/bookings` (création) | 141 | 347 | ×2,5 | Symfony | 1,9 % | 1,9 % |

| Scénario | p50 Lingot (ms) | p50 Symfony (ms) | p50 : rapport, mieux | p95 Lingot | p95 Symfony | p95 : rapport, mieux | p99 Lingot | p99 Symfony | p99 : rapport, mieux |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 0,22 | 0,84 | ×3,8 Lingot | 0,25 | 0,93 | ×3,7 Lingot | 0,29 | 1,07 | ×3,6 Lingot |
| P2 Liste du client `/bookings` | 0,22 | 1,34 | ×6,0 Lingot | 0,27 | 1,53 | ×5,6 Lingot | 0,44 | 1,90 | ×4,4 Lingot |
| P3 Détail `/bookings/{id}` | 0,17 | 1,17 | ×7,1 Lingot | 0,20 | 1,29 | ×6,4 Lingot | 0,23 | 1,44 | ×6,2 Lingot |
| P4 Créneaux `/services/{id}/slots` | 0,34 | 1,42 | ×4,2 Lingot | 0,40 | 1,64 | ×4,1 Lingot | 0,48 | 1,82 | ×3,8 Lingot |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 0,43 | 1,83 | ×4,3 Lingot | 0,55 | 2,03 | ×3,7 Lingot | 0,60 | 2,23 | ×3,7 Lingot |
| P6 Recherche, terme fréquent | 1,80 | 5,05 | ×2,8 Lingot | 2,75 | 5,48 | ×1,99 Lingot | 2,81 | 6,84 | ×2,4 Lingot |
| P7 Recherche, aucun résultat | 231 | 0,91 | ×254 Symfony | 257 | 1,02 | ×253 Symfony | 266 | 1,16 | ×229 Symfony |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 65,5 | 7,05 | ×9,3 Symfony | 70,5 | 7,56 | ×9,3 Symfony | 73,3 | 8,86 | ×8,3 Symfony |
| A1 API `GET /api/bookings` (client) | 0,24 | 1,24 | ×5,2 Lingot | 0,29 | 1,41 | ×4,8 Lingot | 0,48 | 1,71 | ×3,6 Lingot |
| A2 API `GET /api/bookings` (personnel) | 0,46 | 1,64 | ×3,6 Lingot | 0,55 | 1,82 | ×3,3 Lingot | 0,64 | 2,01 | ×3,1 Lingot |
| A3 API `POST /api/bookings` (création) | 4,74 | 2,71 | ×1,75 Symfony | 24,3 | 3,13 | ×7,8 Symfony | 29,2 | 3,96 | ×7,4 Symfony |

### 16 connexions

| Scénario | Débit Lingot (req/s) | Débit Symfony (req/s) | Rapport | Mieux | Écart Lingot | Écart Symfony |
| --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 12 061 | 3 128 | ×3,9 | Lingot | 1,0 % | 1,3 % |
| P2 Liste du client `/bookings` | 11 595 | 2 198 | ×5,3 | Lingot | 0,1 % | 0,6 % |
| P3 Détail `/bookings/{id}` | 14 149 | 2 576 | ×5,5 | Lingot | 0,9 % | 9,1 % |
| P4 Créneaux `/services/{id}/slots` | 7 854 | 2 067 | ×3,8 | Lingot | 1,3 % | 0,6 % |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 5 734 | 1 479 | ×3,9 | Lingot | 6,8 % | 0,9 % |
| P6 Recherche, terme fréquent | 1 301 | 438 | ×3,0 | Lingot | 2,9 % | 2,3 % |
| P7 Recherche, aucun résultat | 11 | 3 175 | ×286 | Symfony | 3,3 % | 0,5 % |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 33 | 303 | ×9,1 | Symfony | 25,3 % | 0,4 % |
| A1 API `GET /api/bookings` (client) | 11 313 | 2 403 | ×4,7 | Lingot | 0,4 % | 1,5 % |
| A2 API `GET /api/bookings` (personnel) | 5 312 | 1 695 | ×3,1 | Lingot | 0,5 % | 0,3 % |
| A3 API `POST /api/bookings` (création) | 718 | 1 290 | ×1,80 | Symfony | 4,5 % | 1,3 % |

| Scénario | p50 Lingot (ms) | p50 Symfony (ms) | p50 : rapport, mieux | p95 Lingot | p95 Symfony | p95 : rapport, mieux | p99 Lingot | p99 Symfony | p99 : rapport, mieux |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 1,07 | 4,70 | ×4,4 Lingot | 2,65 | 8,20 | ×3,1 Lingot | 4,22 | 10,4 | ×2,5 Lingot |
| P2 Liste du client `/bookings` | 1,14 | 6,85 | ×6,0 Lingot | 2,57 | 11,0 | ×4,3 Lingot | 4,09 | 13,6 | ×3,3 Lingot |
| P3 Détail `/bookings/{id}` | 0,93 | 5,78 | ×6,2 Lingot | 2,05 | 9,66 | ×4,7 Lingot | 3,13 | 12,0 | ×3,9 Lingot |
| P4 Créneaux `/services/{id}/slots` | 1,81 | 7,28 | ×4,0 Lingot | 3,50 | 11,6 | ×3,3 Lingot | 4,84 | 14,1 | ×2,9 Lingot |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 2,53 | 10,4 | ×4,1 Lingot | 4,81 | 15,5 | ×3,2 Lingot | 6,54 | 18,5 | ×2,8 Lingot |
| P6 Recherche, terme fréquent | 12,1 | 35,8 | ×3,0 Lingot | 19,4 | 46,7 | ×2,4 Lingot | 22,9 | 52,6 | ×2,3 Lingot |
| P7 Recherche, aucun résultat | 1 450 | 4,63 | ×313 Symfony | 2 270 | 8,04 | ×283 Symfony | 2 577 | 10,1 | ×255 Symfony |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 482 | 51,9 | ×9,3 Symfony | 799 | 68,3 | ×12 Symfony | 965 | 76,1 | ×13 Symfony |
| A1 API `GET /api/bookings` (client) | 1,23 | 6,25 | ×5,1 Lingot | 2,49 | 10,1 | ×4,0 Lingot | 3,67 | 12,4 | ×3,4 Lingot |
| A2 API `GET /api/bookings` (personnel) | 2,81 | 9,05 | ×3,2 Lingot | 5,06 | 13,4 | ×2,7 Lingot | 6,39 | 16,1 | ×2,5 Lingot |
| A3 API `POST /api/bookings` (création) | 16,5 | 11,7 | ×1,41 Symfony | 37,7 | 16,4 | ×2,3 Symfony | 44,8 | 20,1 | ×2,2 Symfony |

### 64 connexions

| Scénario | Débit Lingot (req/s) | Débit Symfony (req/s) | Rapport | Mieux | Écart Lingot | Écart Symfony |
| --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 12 620 | 3 334 | ×3,8 | Lingot | 1,3 % | 1,2 % |
| P2 Liste du client `/bookings` | 12 303 | 2 218 | ×5,5 | Lingot | 0,4 % | 0,2 % |
| P3 Détail `/bookings/{id}` | 15 299 | 2 656 | ×5,8 | Lingot | 0,5 % | 0,2 % |
| P4 Créneaux `/services/{id}/slots` | 8 246 | 2 084 | ×4,0 | Lingot | 4,2 % | 0,7 % |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 5 767 | 1 285 | ×4,5 | Lingot | 4,5 % | 35,8 % |
| P6 Recherche, terme fréquent | 1 238 | 440 | ×2,8 | Lingot | 0,5 % | 1,0 % |
| P7 Recherche, aucun résultat | 12 | 3 355 | ×275 | Symfony | 3,3 % | 1,9 % |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 40 | 304 | ×7,5 | Symfony | 1,0 % | 0,5 % |
| A1 API `GET /api/bookings` (client) | 12 097 | 2 423 | ×5,0 | Lingot | 0,5 % | 0,8 % |
| A2 API `GET /api/bookings` (personnel) | 5 416 | 1 690 | ×3,2 | Lingot | 0,4 % | 0,4 % |
| A3 API `POST /api/bookings` (création) | 1 545 | 1 269 | ×1,22 | Lingot | 2,5 % | 1,0 % |

| Scénario | p50 Lingot (ms) | p50 Symfony (ms) | p50 : rapport, mieux | p95 Lingot | p95 Symfony | p95 : rapport, mieux | p99 Lingot | p99 Symfony | p99 : rapport, mieux |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| P1 Page publique `/` | 4,29 | 18,4 | ×4,3 Lingot | 10,7 | 26,5 | ×2,5 Lingot | 15,4 | 35,8 | ×2,3 Lingot |
| P2 Liste du client `/bookings` | 4,46 | 28,1 | ×6,3 Lingot | 10,8 | 36,1 | ×3,3 Lingot | 15,2 | 46,4 | ×3,1 Lingot |
| P3 Détail `/bookings/{id}` | 3,52 | 23,2 | ×6,6 Lingot | 8,89 | 32,1 | ×3,6 Lingot | 12,8 | 43,4 | ×3,4 Lingot |
| P4 Créneaux `/services/{id}/slots` | 6,78 | 29,8 | ×4,4 Lingot | 15,1 | 38,6 | ×2,5 Lingot | 21,2 | 51,4 | ×2,4 Lingot |
| P5 Liste du personnel filtrée `/staff/bookings?status=` | 10,4 | 45,2 | ×4,3 Lingot | 19,3 | 70,2 | ×3,6 Lingot | 25,6 | 79,5 | ×3,1 Lingot |
| P6 Recherche, terme fréquent | 50,9 | 144 | ×2,8 Lingot | 85,4 | 168 | ×1,97 Lingot | 103 | 180 | ×1,75 Lingot |
| P7 Recherche, aucun résultat | 5 652 | 18,1 | ×312 Symfony | 8 960 | 28,1 | ×318 Symfony | 10 259 | 38,0 | ×270 Symfony |
| P8 Chiffre d'affaires sur un an `/admin/stats` | 1 630 | 209 | ×7,8 Symfony | 2 571 | 229 | ×11 Symfony | 2 813 | 284 | ×9,9 Symfony |
| A1 API `GET /api/bookings` (client) | 4,58 | 25,6 | ×5,6 Lingot | 11,0 | 33,4 | ×3,0 Lingot | 15,4 | 44,5 | ×2,9 Lingot |
| A2 API `GET /api/bookings` (personnel) | 11,5 | 37,2 | ×3,2 Lingot | 19,1 | 43,9 | ×2,3 Lingot | 24,1 | 48,9 | ×2,0 Lingot |
| A3 API `POST /api/bookings` (création) | 42,7 | 48,7 | ×1,14 Lingot | 51,0 | 58,6 | ×1,15 Lingot | 82,9 | 72,6 | ×1,14 Symfony |

## 5. Poids des pages

Chromium, cache vide, grand jeu. Corps seuls (en-têtes à part), en octets : HTML + CSS + JS. « Transmis » : tels que reçus, compressés quand le serveur compresse.

| Page | Brut Lingot | Brut Symfony | Brut : rapport, mieux | Transmis Lingot | Transmis Symfony | Transmis : rapport, mieux | Requêtes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Page publique `/` | 16 253 + 1 164 + 0 | 17 504 + 2 275 + 0 | ×1,14 Lingot | 1 475 + 1 164 + 0 | 1 514 + 968 + 0 | ×1,06 Symfony | 2 / 2 |
| Connexion `/login` | 1 000 + 1 164 + 0 | 939 + 2 275 + 0 | ×1,49 Lingot | 1 000 + 1 164 + 0 | 508 + 968 + 0 | ×1,47 Symfony | 2 / 2 |
| Liste du client `/bookings` | 24 255 + 1 164 + 0 | 23 420 + 2 275 + 0 | ×1,01 ≈ | 2 738 + 1 164 + 0 | 2 857 + 968 + 0 | ×1,02 ≈ | 2 / 2 |
| Détail `/bookings/{id}` | 2 181 + 1 164 + 0 | 1 896 + 2 275 + 0 | ×1,25 Lingot | 916 + 1 164 + 0 | 873 + 968 + 0 | ×1,13 Symfony | 2 / 2 |
| Créneaux `/services/{id}/slots` | 3 815 + 1 164 + 0 | 3 499 + 2 275 + 0 | ×1,16 Lingot | 1 178 + 1 164 + 0 | 1 128 + 968 + 0 | ×1,12 Symfony | 2 / 2 |
| Liste du personnel `/staff/bookings` | 24 707 + 1 164 + 0 | 23 678 + 2 275 + 0 | ×1,00 ≈ | 2 778 + 1 164 + 0 | 2 889 + 968 + 0 | ×1,02 ≈ | 2 / 2 |
| Recherche `/staff/bookings?q=` | 24 697 + 1 164 + 0 | 23 643 + 2 275 + 0 | ×1,00 ≈ | 2 829 + 1 164 + 0 | 2 920 + 968 + 0 | ×1,03 ≈ | 2 / 2 |
| Planning `/staff/planning` | 4 441 + 1 164 + 0 | 4 224 + 2 275 + 0 | ×1,16 Lingot | 1 389 + 1 164 + 0 | 1 379 + 968 + 0 | ×1,09 Symfony | 2 / 2 |
| Chiffre d'affaires `/admin/stats` | 1 595 + 1 164 + 0 | 1 430 + 2 275 + 0 | ×1,34 Lingot | 781 + 1 164 + 0 | 727 + 968 + 0 | ×1,15 Symfony | 2 / 2 |

Lingot : compression gzip ; en-têtes de réponse de la page publique : 786 octets.
Symfony : compression zstd ; en-têtes de réponse de la page publique : 694 octets.

## 6. Taille du livrable

Lignes des fichiers suivis par git dans le dossier de la livraison, sans `LIVRAISON.md` ni `journal.md`. Entre parenthèses : nombre de fichiers.

| Mesure | Lingot | Symfony | Rapport | Mieux |
| --- | --- | --- | --- | --- |
| Lignes écrites, tous types | 1 103 (25 fichiers) | 2 380 (48 fichiers) | ×2,2 | Lingot |
| — dont Lingot (.lingot) | 696 (4) | 0 |  |  |
| — dont Configuration (YAML, TOML, Caddyfile) | 28 (1) | 85 (5) |  |  |
| — dont CSS | 21 (1) | 34 (1) |  |  |
| — dont Gabarits (HTML) | 269 (18) | 0 |  |  |
| — dont Shell (run.sh) | 89 (1) | 160 (1) |  |  |
| — dont PHP | 0 | 1 693 (20) |  |  |
| — dont Gabarits (Twig) | 0 | 284 (17) |  |  |
| — dont SQL | 0 | 124 (4) |  |  |
| Fichiers générés par un outil, comptés à part (lignes) | 1 (1) | 5 779 (12) |  |  |
| Dépendances : nombre (paquets, binaires, images) | 1 | 39 | ×39 | Lingot |
| Dépendances : taille (Mo) | 15,5 | 307,2 | ×20 | Lingot |
| — binaire lingot | 15,5 Mo |  |  |  |
| — vendor/ (Composer) |  | 11,0 Mo, 37 paquets |  |  |
| — binaire FrankenPHP (PHP 8.6 et Caddy embarqués) |  | 178,9 Mo |  |  |
| — image Docker postgres:18-alpine |  | 117,3 Mo (449MB selon `docker images`) |  |  |

Lingot — prérequis sur la machine : sh, sed, python3 (bibliothèque standard, pour préparer les CSV à l'import). Fichiers générés comptés à part : `.gitignore`.

Symfony — prérequis sur la machine : Docker, PHP ≥ 8.4 en ligne de commande et Composer 2 (installation de vendor/), bash, curl, bc, sed. Fichiers générés comptés à part : `.gitignore`, `app/.gitignore`, `app/bin/console`, `app/composer.json`, `app/composer.lock`, `app/config/bundles.php`, `app/config/reference.php`, `app/config/routes.yaml`, `app/config/schema.json`, `app/public/index.php`, `app/src/Kernel.php`, `app/symfony.lock`.

## Là où Symfony fait mieux

- P7 Recherche, aucun résultat, débit à 16 connexions : 3 175 req/s contre 11 req/s (×286).
- P7 Recherche, aucun résultat, débit à 64 connexions : 3 355 req/s contre 12 req/s (×275).
- P7 Recherche, aucun résultat, latence au 99e centile à 64 connexions : 38,0 ms contre 10 259 ms (×270).
- P7 Recherche, aucun résultat, latence médiane à 1 connexion : 0,91 ms contre 231 ms (×254).
- P7 Recherche, aucun résultat, débit à 1 connexion : 984 req/s contre 4 req/s (×229).
- Import du grand jeu : 9,3 s contre 146,2 s (×16).
- P8 Chiffre d'affaires sur un an `/admin/stats`, latence au 99e centile à 64 connexions : 284 ms contre 2 813 ms (×9,9).
- P8 Chiffre d'affaires sur un an `/admin/stats`, latence médiane à 1 connexion : 7,05 ms contre 65,5 ms (×9,3).
- P8 Chiffre d'affaires sur un an `/admin/stats`, débit à 1 connexion : 138 req/s contre 15 req/s (×9,2).
- P8 Chiffre d'affaires sur un an `/admin/stats`, débit à 16 connexions : 303 req/s contre 33 req/s (×9,1).
- P8 Chiffre d'affaires sur un an `/admin/stats`, débit à 64 connexions : 304 req/s contre 40 req/s (×7,5).
- A3 API `POST /api/bookings` (création), débit à 1 connexion : 347 req/s contre 141 req/s (×2,5).
- A3 API `POST /api/bookings` (création), débit à 16 connexions : 1 290 req/s contre 718 req/s (×1,80).
- A3 API `POST /api/bookings` (création), latence médiane à 1 connexion : 2,71 ms contre 4,74 ms (×1,75).
- Poids transmis (compressé) de Connexion `/login` : 1 476 octets contre 2 164 octets (×1,47).
- Poids transmis (compressé) de Chiffre d'affaires `/admin/stats` : 1 695 octets contre 1 945 octets (×1,15).
- A3 API `POST /api/bookings` (création), latence au 99e centile à 64 connexions : 72,6 ms contre 82,9 ms (×1,14).
- Poids transmis (compressé) de Détail `/bookings/{id}` : 1 841 octets contre 2 080 octets (×1,13).
- Poids transmis (compressé) de Créneaux `/services/{id}/slots` : 2 096 octets contre 2 342 octets (×1,12).
- Poids transmis (compressé) de Planning `/staff/planning` : 2 347 octets contre 2 553 octets (×1,09).
- Poids transmis (compressé) de Page publique `/` : 2 482 octets contre 2 639 octets (×1,06).

## Là où Lingot fait mieux

- Nombre de dépendances (paquets, binaires, images) : 1 contre 39 (×39).
- Démarrage à froid — Symfony : base arrêtée (conteneur PostgreSQL à relancer) : 32 ms contre 933 ms (×29).
- Taille des dépendances : 15,5 Mo contre 307,2 Mo (×20).
- Nombre de processus de la pile au repos : 1 contre 17 (×17).
- Démarrage à froid — Symfony : base déjà lancée : 32 ms contre 298 ms (×9,3).
- P3 Détail `/bookings/{id}`, latence médiane à 1 connexion : 0,17 ms contre 1,17 ms (×7,1).
- Mémoire résidente sous charge, tous scénarios (maximum relevé), somme des RSS : 383,1 Mo contre 2 455,7 Mo (×6,4).
- Mémoire résidente après la charge, au repos, somme des RSS : 383,2 Mo contre 2 414,9 Mo (×6,3).
- Mémoire résidente sous charge de lecture (maximum, 64 connexions), somme des RSS : 137,4 Mo contre 853,6 Mo (×6,2).
- P2 Liste du client `/bookings`, latence médiane à 1 connexion : 0,22 ms contre 1,34 ms (×6,0).
- P3 Détail `/bookings/{id}`, débit à 64 connexions : 15 299 req/s contre 2 656 req/s (×5,8).
- P2 Liste du client `/bookings`, débit à 64 connexions : 12 303 req/s contre 2 218 req/s (×5,5).
- P3 Détail `/bookings/{id}`, débit à 16 connexions : 14 149 req/s contre 2 576 req/s (×5,5).
- P2 Liste du client `/bookings`, débit à 16 connexions : 11 595 req/s contre 2 198 req/s (×5,3).
- A1 API `GET /api/bookings` (client), latence médiane à 1 connexion : 0,24 ms contre 1,24 ms (×5,2).
- A1 API `GET /api/bookings` (client), débit à 64 connexions : 12 097 req/s contre 2 423 req/s (×5,0).
- P3 Détail `/bookings/{id}`, débit à 1 connexion : 3 909 req/s contre 783 req/s (×5,0).
- A1 API `GET /api/bookings` (client), débit à 16 connexions : 11 313 req/s contre 2 403 req/s (×4,7).
- P2 Liste du client `/bookings`, débit à 1 connexion : 3 162 req/s contre 687 req/s (×4,6).
- P5 Liste du personnel filtrée `/staff/bookings?status=`, débit à 64 connexions : 5 767 req/s contre 1 285 req/s (×4,5).
- P5 Liste du personnel filtrée `/staff/bookings?status=`, latence médiane à 1 connexion : 0,43 ms contre 1,83 ms (×4,3).
- P4 Créneaux `/services/{id}/slots`, latence médiane à 1 connexion : 0,34 ms contre 1,42 ms (×4,2).
- A1 API `GET /api/bookings` (client), débit à 1 connexion : 3 075 req/s contre 744 req/s (×4,1).
- P4 Créneaux `/services/{id}/slots`, débit à 64 connexions : 8 246 req/s contre 2 084 req/s (×4,0).
- P5 Liste du personnel filtrée `/staff/bookings?status=`, débit à 16 connexions : 5 734 req/s contre 1 479 req/s (×3,9).
- P1 Page publique `/`, débit à 16 connexions : 12 061 req/s contre 3 128 req/s (×3,9).
- P4 Créneaux `/services/{id}/slots`, débit à 16 connexions : 7 854 req/s contre 2 067 req/s (×3,8).
- P1 Page publique `/`, latence médiane à 1 connexion : 0,22 ms contre 0,84 ms (×3,8).
- P1 Page publique `/`, débit à 64 connexions : 12 620 req/s contre 3 334 req/s (×3,8).
- A2 API `GET /api/bookings` (personnel), latence médiane à 1 connexion : 0,46 ms contre 1,64 ms (×3,6).
- P5 Liste du personnel filtrée `/staff/bookings?status=`, débit à 1 connexion : 1 867 req/s contre 520 req/s (×3,6).
- P4 Créneaux `/services/{id}/slots`, débit à 1 connexion : 2 242 req/s contre 649 req/s (×3,5).
- P3 Détail `/bookings/{id}`, latence au 99e centile à 64 connexions : 12,8 ms contre 43,4 ms (×3,4).
- A2 API `GET /api/bookings` (personnel), débit à 64 connexions : 5 416 req/s contre 1 690 req/s (×3,2).
- A2 API `GET /api/bookings` (personnel), débit à 1 connexion : 1 820 req/s contre 580 req/s (×3,1).
- A2 API `GET /api/bookings` (personnel), débit à 16 connexions : 5 312 req/s contre 1 695 req/s (×3,1).
- P5 Liste du personnel filtrée `/staff/bookings?status=`, latence au 99e centile à 64 connexions : 25,6 ms contre 79,5 ms (×3,1).
- P2 Liste du client `/bookings`, latence au 99e centile à 64 connexions : 15,2 ms contre 46,4 ms (×3,1).
- P1 Page publique `/`, débit à 1 connexion : 3 241 req/s contre 1 077 req/s (×3,0).
- P6 Recherche, terme fréquent, débit à 16 connexions : 1 301 req/s contre 438 req/s (×3,0).
- Mémoire résidente au repos, somme des RSS : 127,7 Mo contre 378,8 Mo (×3,0).
- A1 API `GET /api/bookings` (client), latence au 99e centile à 64 connexions : 15,4 ms contre 44,5 ms (×2,9).
- P6 Recherche, terme fréquent, débit à 64 connexions : 1 238 req/s contre 440 req/s (×2,8).
- P6 Recherche, terme fréquent, latence médiane à 1 connexion : 1,80 ms contre 5,05 ms (×2,8).
- Données sur disque après import : 69,0 Mo contre 192,4 Mo (×2,8).
- P6 Recherche, terme fréquent, débit à 1 connexion : 505 req/s contre 191 req/s (×2,6).
- P4 Créneaux `/services/{id}/slots`, latence au 99e centile à 64 connexions : 21,2 ms contre 51,4 ms (×2,4).
- P1 Page publique `/`, latence au 99e centile à 64 connexions : 15,4 ms contre 35,8 ms (×2,3).
- Lignes écrites (hors dépendances, hors fichiers générés, hors documents de livraison) : 1 103 lignes contre 2 380 lignes (×2,2).
- Mémoire résidente sous charge de lecture (maximum, 64 connexions), sans double compte : 137,4 Mo contre 292,0 Mo (×2,1).
- A2 API `GET /api/bookings` (personnel), latence au 99e centile à 64 connexions : 24,1 ms contre 48,9 ms (×2,0).
- P6 Recherche, terme fréquent, latence au 99e centile à 64 connexions : 103 ms contre 180 ms (×1,75).
- Mémoire résidente au repos, sans double compte : 127,7 Mo contre 217,4 Mo (×1,70).
- Poids brut de Connexion `/login` : 2 164 octets contre 3 214 octets (×1,49).
- Poids brut de Chiffre d'affaires `/admin/stats` : 2 759 octets contre 3 705 octets (×1,34).
- Poids brut de Détail `/bookings/{id}` : 3 345 octets contre 4 171 octets (×1,25).
- Mémoire résidente sous charge, tous scénarios (maximum relevé), sans double compte : 383,1 Mo contre 470,2 Mo (×1,23).
- Mémoire résidente après la charge, au repos, sans double compte : 383,2 Mo contre 468,6 Mo (×1,22).
- A3 API `POST /api/bookings` (création), débit à 64 connexions : 1 545 req/s contre 1 269 req/s (×1,22).
- Poids brut de Créneaux `/services/{id}/slots` : 4 979 octets contre 5 774 octets (×1,16).
- Poids brut de Planning `/staff/planning` : 5 605 octets contre 6 499 octets (×1,16).
- Poids brut de Page publique `/` : 17 417 octets contre 19 779 octets (×1,14).

## Équivalent (moins de 5 % d'écart)

- Poids brut de Liste du client `/bookings` : 25 419 octets (Lingot) et 25 695 octets (Symfony).
- Poids transmis (compressé) de Liste du client `/bookings` : 3 902 octets (Lingot) et 3 825 octets (Symfony).
- Poids brut de Liste du personnel `/staff/bookings` : 25 871 octets (Lingot) et 25 953 octets (Symfony).
- Poids transmis (compressé) de Liste du personnel `/staff/bookings` : 3 942 octets (Lingot) et 3 857 octets (Symfony).
- Poids brut de Recherche `/staff/bookings?q=` : 25 861 octets (Lingot) et 25 918 octets (Symfony).
- Poids transmis (compressé) de Recherche `/staff/bookings?q=` : 3 993 octets (Lingot) et 3 888 octets (Symfony).

## Mesures invalides ou non faites

Aucune mesure invalide (aucune répétition à plus de 0,1 % d'erreurs), aucune mesure prévue non faite.

Points dont le débit varie de plus de 10 % entre répétitions (à lire avec prudence) :

- P8 à 16 connexions, Lingot : débits des répétitions 40, 31, 33 req/s (écart 25,3 %).
- P5 à 64 connexions, Symfony : débits des répétitions 1 464, 1 004, 1 285 req/s (écart 35,8 %).

## Observations de cette campagne

- **Durées réduites.** 15 s d'échauffement et 30 s de mesure, au lieu des 20 s et 40 s prévus : avec 11 scénarios, 3 niveaux et 3 répétitions (99 tirs par livraison), les durées prévues donnaient environ 105 minutes par livraison. Les 3 répétitions et les 3 niveaux sont gardés partout. Campagnes : Lingot de 03:09 à 04:27 UTC (78 min), Symfony de 04:27 à 05:43 UTC (75 min).
- **Mêmes données rendues.** Contrôle fait à la main après les campagnes, sur les URL des scénarios : les deux livraisons rendent les mêmes lignes (même nombre, mêmes identifiants en tête et en fin de page, même présence du lien suivant) pour P2, P5 (les trois états), P6, A1 et A2 ; aucune ligne pour P7 des deux côtés ; les mêmes chiffres pour P8 (77 859 réservations confirmées, 2 086 851 989 centimes de chiffre d'affaires, 157 018 927 de remises, panier moyen 26 803) ; 46 cartes sur la page publique.
- **Machine.** Serveur partagé : plusieurs sessions d'agent ouvertes mais au repos, et le démon du poste de pilotage (4,6 % d'un cœur relevé avant les tirs de Lingot). Rien d'autre n'a été lancé pendant les campagnes ; l'autre livraison et sa base étaient arrêtées.
- **Recherche sans résultat (P7) et chiffre d'affaires (P8).** Ce sont les deux lectures les plus lentes de Lingot. Sa livraison écrit que `contains` ne s'indexe pas et qu'un terme rare parcourt toute la table (200 000 réservations) ; pour le chiffre d'affaires d'un an, son journal relevait déjà 64 ms par requête. La livraison Symfony écrit servir la recherche par un index trigramme sur le nom des comptes et le chiffre d'affaires par un parcours d'index seul. À 64 connexions, P7 côté Lingot ne compte qu'environ 370 requêtes par répétition : ses centiles hauts reposent sur peu de points.
- **Création (A3).** Symfony fait mieux à 1 et 16 connexions, Lingot à 64 : côté Lingot le débit croît avec le nombre de connexions (141, 718, 1 545 req/s), côté Symfony il plafonne dès 16 (347, 1 290, 1 269 req/s).
- **Mémoire.** Lingot reste entre 131 et 137 Mo sur toutes les lectures à 64 connexions et monte à 383 Mo pendant les créations, sans redescendre ensuite. Symfony : 227 à 292 Mo sans double compte sur les lectures, 470 Mo pendant les créations. Le Pss du processus `lingot serve` n'est pas lisible (processus non inspectable) : pour lui, « sans double compte » reprend sa mémoire résidente, ce qui est exact pour un processus seul.
- **Image PostgreSQL.** 117 Mo est la taille rendue par `docker image inspect` ; `docker images` affiche 449 Mo (contenu compressé plus couches dépliées). Le total des dépendances retient la première valeur, la plus favorable à Symfony.

## Limites de la mesure

- Le générateur de charge tourne sur la machine mesurée (4 cœurs) : il prend une part du processeur, plus grande quand l'application répond vite. Les débits absolus sont donc inférieurs à ceux d'une machine dédiée, et les rapports de débit sont comprimés pour les pages les plus rapides.
- Une seule machine, une seule campagne par livraison, les deux campagnes l'une après l'autre : l'écart entre répétitions est donné, pas un intervalle de confiance.
- k6 ne demande pas de compression (pas d'en-tête `Accept-Encoding`), comme dans le protocole du POC d'origine : le coût de la compression à la volée n'est pas dans les débits. Le poids des pages, lui, est relevé dans un navigateur qui la demande.
- Démarrage à froid : le cache disque du système n'est pas purgé ; le premier lancement d'une livraison (téléchargements, installation des dépendances, construction des caches) n'est pas mesuré.
- Mémoire : les processus du moteur Docker (dockerd, containerd-shim) ne sont pas comptés ; le cache de fichiers du système non plus.
- Les livraisons sont mesurées telles que livrées, avec leurs réglages (nombre de workers, tampons de la base, coût de hachage des mots de passe) : la mesure compare deux livraisons, pas deux technologies réglées au mieux.
- Import : les deux livraisons ne hachent pas les mots de passe au même coût. Symfony importe en bcrypt de coût 4 (le minimum) et refait le hachage au coût 10 à la première connexion ; Lingot hache chaque compte à l'import au coût fixe de son moteur, environ 30 ms de processeur par compte (`LIVRAISON.md` des deux livraisons). La durée d'import mesure donc surtout ce choix.
- Mémoire sous charge : maximum de relevés pris chaque seconde pendant les tirs ; un pic plus court qu'une seconde peut manquer.
- L'horloge de l'application est fixée pendant la charge (date de référence du jeu, 1er mars 2027, comme dans la suite d'acceptation) : la tâche planifiée automatique est donc suspendue des deux côtés et ne pèse pas dans les mesures.
- Création par l'API : chaque requête vise un créneau distinct de la prestation la plus courte (15 minutes), dans une plage de jours vide située après la fin du jeu ; l'horloge de test avance de 30 jours chaque fois que 30 jours d'agenda sont remplis. Le coût d'un conflit (409) et celui d'un agenda déjà chargé ne sont pas mesurés. Les réservations créées restent en base : ce scénario passe en dernier.
- Recherche : un seul terme fréquent (le nom de famille le plus porté) et un seul terme absent ; les termes rares mais présents ne sont pas mesurés.
- Les pièces jointes, l'inscription, la connexion et les formulaires d'écriture ne sont pas mesurés en charge.

