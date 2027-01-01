# Journal : Notes en Django

Heures : horloge du serveur, `date -u`.

- **Début : 2026-12-31 15:20 UTC.** Lecture du cahier, versions courantes relevées sur PyPI (Django 6.1.4, psycopg 3.3.11, granian 3.0.0, Jinja2 3.1.6, orjson 3.13.0, argon2-cffi 25.1.0). Python 3.14 par `uv`.
- 15:25-15:40 : conception puis écriture. Décisions : la version courante vit dans `notes`, les dépassées dans `note_versions` (rien à importer pour l'historique) ; `lower()` du fournisseur C.UTF-8 intégré à PostgreSQL 18 est la conversion simple du cahier et trie par point de code ; compteurs tenus sous verrou de ligne ; trigrammes seulement pour les carnets de 2 000 notes et plus ; lectures en SQL préparé, écritures par l'ORM ; gabarits Jinja2 ; pièces jointes en base (atomiques avec la note).
- Erreur : `Index("-champ")` refusé (E012), il faut `fields=[...]` pour un ordre décroissant. 1 min.
- `BtreeGinExtension` à placer à la main avant l'index mixte dans la migration générée.
- 15:31 : premier essai de bout en bout (script `curl`-équivalent en Python, 249 contrôles : F1 à F11, rôles, requêtes forgées, concurrence, octets d'une pièce jointe). 249 réussis ; le seul échec était un défaut du script.
- 15:32 : import d'un grand jeu fabriqué (50 000 / 100 000 / 300 000 / 1 000 000 / 1 500 000) : 44 s. `csv.writer` coûtait 11 s à lui seul ; COPY au format texte écrit à la main : 35 s, dont 10 s pour l’index de trigrammes ; 52 s lors d’un second passage, machine plus chargée. 3 min.
- 15:35-15:41 : lenteurs sous charge. Trois causes, 6 min :
  1. le relais de port de Docker (`docker-proxy`) : conteneur passé sur le réseau de l'hôte ;
  2. PostgreSQL replanifiait chaque requête (1,2 ms pour lire une note) : `plan_cache_mode=force_generic_plan` ;
  3. sans effet d'abord, car Django met `prepare_threshold` à `None`, ce qui neutralise aussi `prepare=True` : réglé à 2. Lire une note passe de 1,3 à 0,28 ms.
- Filtres par mot-clé du carnet mis en cache par contenu : page de 6,3 à 1,4 ms (400 mots-clés).
- 15:44 : essais de 3 ou 4 processus, 1 ou 2 fils : 4 × 2 gardé.
- 15:45 : dossier `var/` et volume effacés, import puis start à neuf : import du petit jeu 6,6 s, installation comprise ; première réponse 1,1 s après `start`.
- 15:46 : vérification dans Chrome : un `<form>` dans un `<p>` fermait le paragraphe et sortait le premier bouton `keyword-remove` de son mot-clé ; `<div>` à la place. 2 min.

Recherche de documentation : aucune page web lue ; lecture du code installé de Django (`multipartparser`, `request`, `deletion`) et de `granian --help`. Versions lues sur PyPI.

## Mesures (grand jeu fabriqué, 64 connexions, `oha`, machine partagée, charge 6 à 8 sur 4 cœurs)

| Page | Requêtes/s | p50 | p99 |
|---|---|---|---|
| `/` | 2 274 | 27 ms | 51 ms |
| Grand carnet (200 000 notes, 400 mots-clés) | 997 | 60 ms | 108 ms |
| Note | 2 162 | 31 ms | 56 ms |
| Rappels | 1 297 | 48 ms | 90 ms |
| Recherche, mélange, grand carnet | 413 | 151 ms | 301 ms |
| Modification par l'API | 797 à 892 | 51 à 68 ms | 144 à 303 ms |

Une requête seule : recherche de 4 à 50 ms (résultats comparés à un parcours complet en SQL, identiques), page de carnet 1,4 ms, note 0,9 ms dans le processus. Mémoire : 75 à 110 Mo par processus, 4 processus ; conteneur PostgreSQL 670 Mo.

## Bilan

- **Fin : 2027-01-01 21:31 UTC** à l'horloge, début le 2026-12-31 à 15:20. La session est restée suspendue entre la dernière vérification (vers 15:50 le 31) et le ménage final (21:31 le 1er) : environ 30 minutes de travail effectif. L'heure exacte de la suspension n'a pas été relevée.
- Écrit à la main : 37 fichiers non vides. Python 2 101 lignes (18 fichiers), gabarits HTML 303 (15 fichiers), CSS 38, shell 77, SQL dans le Python, configuration 9 (`requirements.in`, `.gitignore`), JavaScript 0. Documents en plus : ce journal et `LIVRAISON.md`.
- Généré : migration initiale (165 lignes, dont 2 ajoutées à la main), `requirements.txt` (550 lignes).
- Dépendances Python : 6 directes, 14 au total. Environnement installé : 93 Mo.
- Non vérifié : jeu de l'équipe d'évaluation, installation sans `uv`, PostgreSQL externe par `PGHOST`, envoi de plus de 50 Mio, exécution prolongée. L'outil d'essai n'est pas livré.
