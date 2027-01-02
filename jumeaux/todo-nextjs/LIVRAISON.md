# Todo en Next.js : livraison

Next.js 16.5.3 (Pages Router), React 19.3.1, TypeScript 7.1.2, pilote `postgres` 4.4.0, `@node-rs/argon2` 2.2.2, PostgreSQL 18. Essayé avec Node.js 22.24.0.

## Prérequis

- Linux, Docker (image `postgres:18-alpine`), Node.js 22.18 ou plus récent (les scripts sont en TypeScript, que Node exécute directement), npm, `openssl`.
- Accès à npm et à Docker Hub au premier lancement seulement.

## Commandes

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Installe les dépendances et prépare la base s'ils manquent, puis remplace toutes les données par les CSV de l'annexe C |
| `./run.sh start` | Installe, compile et prépare la base s'il le faut, puis sert au premier plan. `SIGTERM` ou `Ctrl+C` arrête |

| Variable | Défaut | Rôle |
|---|---|---|
| `PORT` | 8080 | Port de l'application |
| `BIND` | 0.0.0.0 | Adresse d'écoute |
| `DB_PORT` | 5440 | Port de PostgreSQL, en écoute locale. Fixé à la création du conteneur |
| `WEB_CONCURRENCY` | nombre de cœurs | Processus Next.js |
| `DB_POOL` | 5 | Connexions par processus (le serveur en admet 50) |

La base vit dans le conteneur `jumeau-todo-nextjs-db` et le volume `jumeau-todo-nextjs-data`. Elle reste allumée après l'arrêt de l'application. Son mot de passe, tiré au hasard, est dans `.data/` (hors de git).

## Choix

- **Pages Router plutôt qu'App Router.** L'application est faite de pages rendues au serveur et de formulaires, sans interaction côté client. Essai préalable sur une page de 50 lignes sans base, un processus, huit connexions :

  | | Requêtes/s | HTML | HTML gzip | JavaScript gzip |
  |---|---|---|---|---|
  | App Router | 115 | 127 Ko | 5,2 Ko | 176 Ko |
  | Pages Router, `unstable_runtimeJS: false` | 265 | 46 Ko | 1,4 Ko | 0 |

- **Aucun JavaScript envoyé** : avec ou sans script, l'application se comporte pareil, et la CSP n'autorise aucun script. L'option `unstable_runtimeJS` est peu documentée et porte le préfixe « unstable » : à surveiller aux montées de version. La retirer rendrait les pages plus lourdes et demanderait d'ouvrir la CSP aux scripts.
- **Formulaires** : chacun se poste à l'adresse de sa page. Un envoi accepté redirige (303) ; un envoi refusé réaffiche la page avec `form-error` et la saisie, en statut 422.
- **CSRF** : jeton dérivé du cookie de session (ou d'un cookie de visiteur pour la connexion et l'inscription), plus contrôle d'`Origin` et de `Sec-Fetch-Site`. Refus : 403.
- **Sessions et jetons d'API** en base, sous forme d'empreinte SHA-256. La déconnexion supprime la session côté serveur.
- **Mots de passe** : Argon2id, 19 Mio, 2 passes, 1 fil (minimum conseillé par l'OWASP). **Coût identique à l'inscription et à l'import**, sans allègement : 1 000 comptes demandent environ 8 s, soit l'essentiel du temps d'import.
- **Import** : chargement par `COPY` dans un schéma à part, index posés ensuite, puis échange en une transaction. Un fichier fautif laisse les données en place, et l'application peut rester allumée.
- **Échéance absente** stockée `infinity` : tri et curseur `(due, id)` suivent un index. Les compteurs du tableau de bord se calculent dans un index seul.
- **PostgreSQL** : `synchronous_commit` reste actif. `wal_level=minimal` accélère l'import mais exclut réplication et archivage continu ; à relever si on en veut.
- **Processus** : `node:cluster`, un processus par cœur sur la sortie `standalone` de Next.js.

## Lectures du cahier

- **Tri par nom** selon l'ordre des points de code Unicode : « École » vient après « Zoo ».
- Liste ou tâche inaccessible : 404. Membre sans le droit voulu : 403.
- Filtre mal formé (`done=oui`, curseur altéré) : 400, sur la page comme dans l'API.
- Noms et titres perdent leurs blancs de bord. Le nom d'une liste va jusqu'à 200 caractères (le cahier ne fixe rien).
- Un import efface aussi les sessions et les jetons d'API.
- Une étiquette retirée de toutes ses tâches reste dans la liste.

## Écarts connus au cahier

Aucun écart connu aux annexes A, B et C. Limites :

- pas de limitation du nombre d'essais de connexion ;
- pas de confirmation avant de supprimer une liste ou une tâche ;
- un jeton d'API ne se révoque pas depuis l'interface ;
- derrière un relais HTTPS, transmettre `X-Forwarded-Proto` (attribut `Secure` des cookies) et `Host` ou `X-Forwarded-Host`.
