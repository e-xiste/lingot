# Vision

## Thèse

Quand une IA écrit le code, le confort d'écriture ne vaut plus rien. Toute abstraction payée à l'exécution pour épargner du travail à un humain (ORM, réflexion, sérialiseurs génériques, runtime front) peut donc disparaître.

Dans Lingot, l'IA écrit une source déclarative courte. Un compilateur déterministe en tire un seul binaire qui contient le serveur web, la base de données et l'application. L'humain pilote, relit les règles d'accès et audite la source.

## Principes

Quand deux options s'opposent, celle qui respecte le principe le plus haut l'emporte.

1. **Décider à la compilation.** Tout ce qui est connaissable avant l'exécution est résolu avant l'exécution.
2. **Spécifique plutôt que générique.** Chaque écran a sa requête, chaque route son pipeline.
3. **L'IA écrit la source, le compilateur écrit le code.**
4. **Une seule source de vérité.** Schéma, vues, actions, pages et règles d'accès sont vus ensemble par le compilateur.
5. **L'erreur ne compile pas.** Une vue sans règle d'accès, un parcours complet de table, un champ de formulaire inconnu bloquent la compilation.
6. **Des syntaxes déjà connues des LLM.** SQL et HTML. La spécification tient en quelques milliers de tokens.
7. **Écrit par l'IA, vérifiable par l'humain.** La source reste lisible ; les règles d'accès sont courtes et regroupées.
8. **La topologie n'est pas dans la source.**
9. **Binaire à l'intérieur, lisible aux frontières.**
10. **Ne pas réécrire ce qui n'apporte rien.** HTTP, TLS et le moteur de stockage viennent de bibliothèques existantes.

Un corollaire guide la conception du langage : **une seule façon de faire chaque chose**. Si deux syntaxes sont possibles, le langage n'en accepte qu'une, et l'erreur indique laquelle.

## Les quatre concepts

| Concept | Rôle | Dans le v0 |
|---|---|---|
| Journal | Suite ordonnée et durable de toutes les écritures | Présent : une entrée par action réussie |
| Vues | Requêtes SQL nommées, une par besoin d'écran | Calculées à la lecture, sur des index déduits |
| Actions | Mutations transactionnelles avec leurs validations | Présentes |
| Effets | Appels vers l'extérieur, durables et rejouables | Absents |

## Ce que le v0 doit prouver

- Un agent sans connaissance préalable sait écrire une application Lingot à partir de la documentation.
- L'application obtenue est plus rapide et plus sûre que son équivalent sur une pile classique, alors même que les vues ne sont pas encore maintenues à l'écriture.

## Ce que le v0 ne cherche pas

La scalabilité horizontale, les vues maintenues (DBSP), le temps réel, la génération de Rust optimisé et les connecteurs viennent après. Le v0 interprète des plans ; il ne génère pas de code.
