# Feuille de route

La feuille de route vit sur GitHub : un jalon par release, avec ses critères de sortie, et une issue par objectif.
<https://github.com/e-xiste/lingot/milestones>

| Release | Sortie |
|---|---|
| v0.1 — Robustesse et parité | Aucune requête lente ne bloque les autres ; la mémoire se rend après un pic ; l'agent Lingot atteint au moins le score de l'agent Symfony sur les cinq démos comparées |
| v0.2 — Contrat stable et déploiement | Langage versionné et outil de passage ; tests déclarés dans la source ; documentation MCP en anglais ; chaîne de déploiement de référence |
| v1.0 — Production | Une application cible écrite par un agent neuf et en service ; POC répété trois à cinq fois par pile ; revue de sécurité indépendante |
| Après la v1 | Haute disponibilité, Rust spécialisé, vues maintenues à l'écriture, modules Lingot |

## Règles

- Une release se ferme quand ses issues `critere` sont fermées, preuves à l'appui (mesure, suite, comparaison).
- Ce qu'une application ou une comparaison révèle devient une issue `manque`, rangée dans la release qui la traitera. Ce qui déborde de la release en cours passe à la suivante, au fil du travail.
- Chaque décision reste écrite dans `docs/08-decisions.md` avec son paragraphe « Face à l'objectif. » ; la page Avancement de lingot.run résume.
