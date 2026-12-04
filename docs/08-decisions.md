# Décisions

Ce fichier porte les décisions prises avant le développement, puis celles que tu prends en chemin. Ajoute une ligne à chaque choix non trivial : dépendance ajoutée, ambiguïté tranchée, écart à la spécification, test corrigé.

## Décisions de départ (4 décembre 2026)

| N° | Sujet | Décision | Raison |
|---|---|---|---|
| D1 | Nom | Lingot | Un bloc dense coulé d'une seule pièce |
| D2 | Langage d'implémentation | Rust stable | Performance, pas de ramasse-miettes, binaire unique |
| D3 | Stockage | redb, dans le processus | Moteur clé-valeur en Rust pur, transactionnel, lecteurs et écrivain en parallèle. Pas de SQLite |
| D4 | Serveur HTTP | hyper, sans framework web | Routes connues à la compilation ; le routeur est écrit à la main |
| D5 | Analyseurs | Écrits à la main | Dialecte propre et erreurs avec correction proposée |
| D6 | Exécution | Plans interprétés | La génération de Rust vient après le POC |
| D7 | Vues | Calculées à la lecture sur index déduits | La maintenance à l'écriture (DBSP) vient après le POC ; le gain mesuré est un plancher |
| D8 | Actions | SQL d'écriture avec `check`, `let`, `return` | Simplification du POC ; un sous-ensemble de TypeScript est prévu ensuite |
| D9 | Authentification | Intégrée, non écrite par l'application | Principe de sécurité du projet |
| D10 | Navigateur | HTML rendu côté serveur, zéro JavaScript | Le temps réel vient après le POC |
| D11 | Tests écrits en Lingot | Reportés | Le v0 est jugé par la suite d'acceptation externe |
| D12 | Messages du compilateur | Anglais | Convention des outils ; à réévaluer selon les traces du POC |
| D13 | Documentation MCP | Français | Même langue que le cahier des charges ; à réévaluer |
| D14 | Licence | Double licence MIT et Apache-2.0 | Orientation, à confirmer par un juriste avant publication |

## À vérifier avant de coder

Ne te fie pas à ta mémoire pour ces points. Vérifie, puis consigne la version retenue ci-dessous.

| Sujet | Ce qu'il faut vérifier |
|---|---|
| redb | Version stable courante et API des transactions. Une version 5.0.0 était visible sur docs.rs le 4 décembre 2026 |
| hyper, tokio | Versions courantes ; API serveur de hyper |
| Hachage de mot de passe | Crate Argon2id maintenu |
| Aléa cryptographique, SHA-256, comparaison en temps constant | Crates maintenus |
| Sérialisation des lignes | Format compact ; un encodage maison simple est acceptable et évite une dépendance |
| JSON | serde_json ou équivalent |
| MCP | SDK Rust officiel du Model Context Protocol et sa version |
| Playwright, outil de charge | Disponibilité dans ton environnement |

## Questions ouvertes pour le porteur du projet

Elles ne te bloquent pas. Si l'une te gêne, tranche au plus strict et consigne.

- Disponibilité du nom Lingot : crate, domaine, marque.
- Pile de l'agent B du POC : Symfony, Doctrine et PostgreSQL par hypothèse.
- Budget par exécution du POC, en tokens et en durée.
- Machine de mesure.

## Dépendances retenues

| Crate | Version | Utilisé par | Raison |
|---|---|---|---|
| | | | |

## Journal des décisions

| Date | Sujet | Décision | Raison |
|---|---|---|---|
| | | | |
