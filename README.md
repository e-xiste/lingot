# Lingot : dossier de démarrage

Ce dossier contient tout ce qu'un agent Claude Code doit lire pour développer Lingot v0. Place-le à la racine d'un dépôt vide et lance l'agent : il lit `CLAUDE.md` en premier.

| Fichier | Contenu |
|---|---|
| `CLAUDE.md` | Mission, ordre de lecture, règles, définition de « terminé » |
| `docs/01-vision.md` | Thèse et principes |
| `docs/02-langage-v0.md` | Spécification du langage |
| `docs/03-architecture-v0.md` | Crates, stockage, exécution, serveur |
| `docs/04-todo-cahier-des-charges.md` | Cahier des charges remis aux deux agents du POC, avec son contrat de test |
| `docs/05-tests-et-mesures.md` | Suite d'acceptation, jeu de données, mesures |
| `docs/06-mcp.md` | Serveur MCP de documentation |
| `docs/07-jalons.md` | Ordre de construction et critères de sortie |
| `docs/08-decisions.md` | Décisions prises, points à vérifier, journal à tenir |
| `reference/todo/` | La Todo écrite en Lingot : cible du v0, jamais montrée aux agents du POC |

Une consigne de lancement possible :

> Lis `CLAUDE.md`, puis les documents dans l'ordre qu'il indique. Commence au jalon 0 et avance jalon par jalon jusqu'au jalon 9. Tiens le journal de bord et le fichier des décisions.
