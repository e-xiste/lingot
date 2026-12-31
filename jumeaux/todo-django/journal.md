# Journal — Todo en Django

Heures : horloge du serveur, UTC (`date -u`).

- **13:38** Début. Lecture du cahier des charges.
- **13:40** Versions relevées sur PyPI (Django 6.1.4, psycopg 3.3.11, granian 3.0.0 / 2.8.9…). Documentation lue : notes de version 6.1, CSP, bases de données (pool, liaison côté serveur), `DB_CASCADE` et `GeneratedField`, README et `--help` de granian.
- **13:41** Environnement installé, `--help` de granian et source du backend PostgreSQL de Django lus sur place. granian 3.0.0 a deux jours : version 2.8.9 retenue.
- **13:42 – 13:45** Écriture de l'application, des gabarits, de l'import et de `run.sh`.
- **13:45** Erreur : `makemigrations` exige une base joignable (le champ calculé interroge la version du serveur). Commande `run.sh manage` ajoutée. ~1 min.
- **13:46** Erreurs : l'image PostgreSQL s'approprie le dossier de la socket, `chmod` refusé (retiré) ; contrôle `auth.E003` (unicité par index sur `UPPER(email)`, non reconnue) mis en sourdine. ~1 min.
- **13:46** Petit jeu (3 000 tâches) et grand jeu (1 000 000) importés : 12,8 s pour le grand.
- **13:47** Suite de vérification en boîte noire écrite hors livraison (208 contrôles : pages, droits, requêtes forgées, CSRF, API, pagination, concurrence). Un défaut trouvé : `entered` non défini dans la page de liste. ~1 min.
- **13:48** Profil. Les requêtes prennent moins de 1 ms, l'ORM les recompile à chaque page. Lectures passées en SQL.
- **13:50** L'outil de charge (oha 1.17) a changé ses noms de champs JSON : une série perdue, ~1 min. Fils par processus : 1, 2 et 4 comparés, 2 retenu.
- **13:53** Session et utilisateur lus sans l'ORM. Processeur par page, sur les deux étapes : tableau de bord 2,5 → 1,0 ms, liste 4,0 → 2,0 ms, API 2,5 → 1,3 ms.
- **13:54** Mesures de charge bruitées : d'autres travaux (compilations) saturent la machine.
- **13:55** Copie propre : import, démarrage, vérification, `destroy`. Démarrage à froid : 1,0 s base allumée, 1,4 s base éteinte, processus Python compris.
- **13:55** Chrome sans interface, avec et sans JavaScript : parcours complet, captures relues, aucune violation de CSP.
- **13:56** Import en CRLF et en LF, fichier fautif (base intacte, message court ajouté), base coupée (500 propre, reprise au retour).
- **13:57** Mise en forme (ruff), documents, comptes.

## Recherches de documentation

Django : notes de version 6.1, CSP, bases de données, champs de modèle. granian : README. Le reste a été lu dans les sources installées (middleware gzip, sessions, backends d'authentification, connexion PostgreSQL).

## Mesures relevées (indicatives, machine partagée et chargée)

Grand jeu, 16 connexions, 4 processus, gzip : tableau de bord 1 482 req/s, liste 905, liste filtrée 940, aujourd'hui 596, tâche 1 399, création 1 599. Mémoire après charge : 264 Mio (PSS des processus Python), 316 Mio pour le conteneur PostgreSQL.
- **13:58** Essai sans uv (Python 3.12) : `typing-extensions` manquait au verrou, compilé pour 3.14 seulement. Verrou refait en mode universel, les deux chemins repassent la vérification. ~2 min.

## Bilan

- **Fin : 13:58** (début 13:38), horloge du serveur, UTC.
- Écrit à la main : 1 361 lignes de Python (15 fichiers non vides, 5 `__init__.py` vides), SQL compris ; 286 de gabarits (11 fichiers) ; 71 de CSS ; 136 de shell (2 fichiers) ; 10 de configuration (`.gitignore`, `requirements.in`). Aucun JavaScript. Documents à part.
- Généré : `migrations/0001_initial.py` et `requirements.txt`.
- Dépendances Python : 5 directes, 13 paquets installés. Environnement : 91 Mo, plus 107 Mo pour l'interpréteur.
- Le script de vérification (208 contrôles) et le générateur de jeux n'ont pas été livrés.
