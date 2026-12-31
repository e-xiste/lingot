# Atlas en Lingot, v04

## Prérequis

- Le binaire `lingot`, donné par la variable `LINGOT` (défaut : `lingot` dans le `PATH`).
- `python3` (bibliothèque standard), pour l'import seulement.
- `flock` (util-linux), facultatif : il évite d'importer sous un serveur en marche.

## Commandes

```sh
LINGOT=/chemin/lingot ./run.sh import <dossier>          # vide tout, puis charge countries.csv et cities.csv
LINGOT=/chemin/lingot PORT=8080 ./run.sh start           # premier plan
```

Arrêtez le serveur avant un import. Sinon, `run.sh` le refuse sans rien toucher.

## Choix

- `prepare.py` ajoute aux fichiers ce que les villes, fixes entre deux imports, permettent de calculer une fois : nom en minuscules, rang dans le pays, nombre de villes et population urbaine du pays.
- `app/client/ui.js` est le seul JavaScript (onglets, menu, dialogues, suggestions, thème). Sans lui, chaque commande est un lien ou un formulaire.
- Les propositions et le thème sont attachés au cookie `HttpOnly` du navigateur, gardé 400 jours.
- Une page de villes en erreur répond 200, avec `form-error` et aucune ligne.

## Écarts connus au cahier

- **Exports simultanés** : Lingot sert 2 exports à la fois par adresse ou compte et 8 en tout. Au-delà, il répond 503 `busy`. Ce n'est pas réglable.
- **Export CSV** : un nom qui commence par `=`, `+`, `-` ou `@` sort précédé d'une apostrophe (protection contre les formules). Ce n'est pas réglable.
- **Export, paramètre refusé** : statut 400, mais corps JSON seulement si la requête porte `Accept: application/json`. Sinon, page HTML.
- **API, paramètre refusé** : `error.code` vaut `invalid` ; Lingot ajoute parfois `param` et `expected`. Un paramètre inconnu est aussi refusé.
- **Numéro de page au-delà d'un entier de 64 bits** : refusé, au lieu d'une page vide.
- **Pages 404** : le module client n'y est pas chargé. Tiroir, « Aller à » (sans suggestions) et thème (avec bouton) y marchent.
- **Première recherche d'un terme fréquent, grand jeu** : de 0,15 à 0,3 s sur `/cities`, de 0,45 à 1,4 s sur `/api/cities?q=`. Les suivantes : environ 1 ms. Si 64 clients cherchent ensemble des termes jamais demandés, certains reçoivent 503 `busy`.
- **Pages très lointaines** (`page=40000`) : 1,6 s la première fois.
- **Propositions d'une ville** : 10 000 affichées au plus.

## Manques de Lingot rencontrés

1. Pas de réponse `{count, page, rows}` qui emploie l'index de trigrammes.
2. Dans `a when (...) or b`, seule la réponse de la dernière vue est gardée en mémoire (non documenté).
3. Limite d'exports simultanés et préfixe anti-formule non réglables ; erreurs d'un `download` en HTML par défaut.
4. `lower()` dépend du contexte pour le sigma final.
5. `[ui]` ne permet pas un thème clair ou sombre choisi par le visiteur ; pas de cookie de préférence.
6. `ui="tabs"`, `menu` et `tooltip` ne posent pas les rôles APG demandés (`tablist`, `menuitem`, `role="tooltip"`).
7. L'import exige une colonne `id` et ne calcule aucune colonne.
