# Lingot

[![ci](https://github.com/e-xiste/lingot/actions/workflows/ci.yml/badge.svg)](https://github.com/e-xiste/lingot/actions/workflows/ci.yml)

**Un framework web conçu pour être écrit par des agents IA.** L'agent écrit une source déclarative courte (tables, vues, actions, règles d'accès, pages) ; Lingot la vérifie, puis sert l'application entière depuis un seul binaire Rust : base de données, serveur HTTP, pages HTML et API JSON.

*A web framework designed to be written by AI agents. The site and its documentation are available in English: [lingot.run](https://lingot.run).*

- Site et documentation : [lingot.run](https://lingot.run/fr/)
- Résultats du premier POC, Lingot contre Symfony : [lingot.run/fr/poc](https://lingot.run/fr/poc/)
- Avancement et feuille de route : [lingot.run/fr/progress](https://lingot.run/fr/progress/)

Lingot est un premier jet (version 0.0.1). Un premier site l'utilise en production (https://lingot.run/fr/references/), mais le langage changera encore avant la v1.

## Essayer

Il faut Rust 1.94 ou plus récent.

```sh
git clone https://github.com/e-xiste/lingot
cd lingot
cargo build --release
cd examples/notes
../../target/release/lingot check app
../../target/release/lingot dev app     # http://localhost:8081/signup
```

Pour brancher un agent, le binaire embarque un serveur MCP qui lui donne le langage, un exemple complet et les outils de vérification :

```sh
claude mcp add lingot -- /chemin/vers/lingot mcp
```

## Le dépôt

| Dossier | Contenu |
|---|---|
| `crates/` | Le framework : analyse (`lingot-syntax`), vérification (`lingot-check`), stockage (`lingot-store`), exécution (`lingot-exec`), serveur (`lingot-web`), ligne de commande (`lingot-cli`), serveur MCP (`lingot-mcp`) |
| `examples/notes/` | L'application d'exemple servie aux agents |
| `reference/todo/` | L'application de référence, cible de la suite d'acceptation |
| `acceptance/` | La suite d'acceptation gelée (95 tests), le générateur de données et les scénarios de charge |
| `poc/` | Les deux livraisons du POC et leur démonstration en ligne |
| `mesures/` | Les mesures brutes des campagnes de charge |
| `site/` | Le site lingot.run |
| `docs/` | Vision, spécification du langage, architecture, décisions, journal de bord |

## Documents

| Fichier | Contenu |
|---|---|
| `docs/01-vision.md` | Thèse et principes |
| `docs/02-langage-v0.md` | Spécification du langage |
| `docs/03-architecture-v0.md` | Crates, stockage, exécution, serveur |
| `docs/04-todo-cahier-des-charges.md` | Cahier des charges remis aux agents du POC |
| `docs/05-tests-et-mesures.md` | Suite d'acceptation, jeu de données, mesures |
| `docs/06-mcp.md` | Serveur MCP de documentation |
| `docs/08-decisions.md` | Registre des décisions |
| `docs/journal-de-bord.md` | Journal de bord : ce qui est fait, mesures, questions ouvertes |
| `CLAUDE.md` | Consignes de l'agent qui développe Lingot |

## Licence

MIT. Voir `LICENSE`.
