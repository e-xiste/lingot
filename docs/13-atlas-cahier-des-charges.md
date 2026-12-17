# Cahier des charges : application Atlas

Ce document est remis tel quel à chaque agent du banc d'essai. Il ne dépend d'aucune pile technique. Les annexes fixent le contrat que la suite de tests utilise : toute livraison qui s'en écarte échoue.

## 1. Objet

Un atlas public des pays et des villes du monde, dont l'intérêt est l'interface : tableau de données trié, filtré et paginé, onglets, menu, dialogue, tiroir, accordéon, infobulle, liste de suggestions, notification, graphique, thème clair ou sombre. Les visiteurs, sans compte, proposent des corrections sur une ville et peuvent retirer les leurs.

Les pages sont rendues côté serveur. Le JavaScript est permis pour les composants, mais **chaque fonction marche aussi sans JavaScript** (amélioration progressive) : les tests passent une partie des parcours avec JavaScript désactivé. Les composants suivent les motifs du guide WAI-ARIA Authoring Practices (APG) cités en 3.4.

## 2. Fonctionnalités

| N° | Fonctionnalité | Détail |
|---|---|---|
| F1 | Pays | Liste des pays, page d'un pays avec ses chiffres et le graphique de ses dix plus grandes villes |
| F2 | Villes | Tableau des villes : filtre par nom et par pays, tri, pagination, taille de page, nombre exact de résultats |
| F3 | Ville | Page d'une ville en trois onglets : aperçu, chiffres, propositions |
| F4 | Export | Menu d'export du tableau courant, en CSV ou en JSON |
| F5 | Aller à | Champ de recherche de l'en-tête, avec suggestions de villes |
| F6 | Propositions | Proposer une correction sur une ville ; la retirer, après confirmation, depuis le navigateur qui l'a faite |
| F7 | Thème | Clair, sombre ou celui du système, retenu d'une visite à l'autre |
| F8 | Navigation | Menu principal en barre sur grand écran, en tiroir sur petit écran |
| F9 | À propos | Une page de questions fréquentes en accordéon |
| F10 | API JSON | Les villes, les suggestions, un pays, en lecture |

## 3. Règles métier

### 3.1 Généralités

- **Longueur** d'un texte : nombre de points de code Unicode, après retrait des espaces, tabulations et sauts de ligne de début et de fin (`\r\n` et `\r` deviennent `\n`). Un texte est enregistré après ce retrait.
- **Minuscules** : conversion Unicode simple, caractère par caractère ; les accents ne sont pas retirés (`É` devient `é`, pas `e`).
- **Ordre alphabétique** : ordre des points de code, puis identifiant croissant à égalité.
- **Nombres affichés** en français : espace insécable fine (U+202F) ou insécable (U+00A0) entre les milliers (`1 234 567`), virgule décimale. Les attributs `data-*` portent la valeur brute, sans séparateur.
- Le texte saisi est du texte brut. Le balisage qu'il contient s'affiche tel quel.
- Un instant s'écrit `AAAA-MM-JJTHH:MM:SSZ` (UTC).
- Un **paramètre d'URL vide** (`page=`, `size=`, `sort=`) vaut absent. Un nombre attendu entier et écrit autrement (`25.0`, `2e1`, ` 3`) est refusé.
- Un **code de pays** s'écrit en majuscules : `fr` est un code inconnu (`form-error` pour un filtre, 404 pour une adresse).

### 3.2 Villes : filtre, tri, pagination

- `q` : la ville est gardée si son nom, en minuscules, **contient** `q` en minuscules (2 à 50 caractères après retrait des blancs ; vide ou absent : pas de filtre ; 1 ou plus de 50 : `form-error`, aucune ligne).
- `country` : code ISO à deux lettres en majuscules ; inconnu : `form-error`, aucune ligne.
- `sort` : `name`, `-name`, `population` ou `-population` (`-` : décroissant) ; défaut `-population`. À égalité, identifiant croissant. Autre valeur : `form-error`.
- `size` : 25, 50 ou 100 lignes par page ; défaut 25. Autre valeur : `form-error`.
- `page` : numéro de page à partir de 1 ; défaut 1. Une page au-delà de la dernière montre zéro ligne, sans erreur. Non entier ou inférieur à 1 : `form-error`.
- Le **nombre de résultats** est exact pour le filtre courant. L'état (filtre, tri, taille, page) est entièrement dans l'URL : recharger ou partager l'adresse rend la même vue.
- Changer le filtre, le tri ou la taille ramène à la page 1. Le formulaire de filtre garde le tri en cours.

### 3.3 Propositions

- Une proposition porte sur une ville : un **champ** parmi `name`, `population`, `country` ; une **valeur** (1 à 100 caractères ; pour `population`, un entier de 0 à 99 999 999 écrit en chiffres ; pour `country`, un code connu) ; un **commentaire** facultatif (0 à 500 caractères) ; une **date de constat** facultative (`AAAA-MM-JJ`, pas dans le futur).
- À l'envoi, l'application la date (instant), lui donne un identifiant entier et l'attache au navigateur qui l'envoie, par un cookie `HttpOnly` que le navigateur garde au moins un an. Une proposition ne change jamais la ville elle-même.
- Seul le navigateur qui a fait une proposition peut la retirer (cookie). Tout autre navigateur, ou une requête forgée, est refusé (403 ou 404, page de confirmation comprise) et rien n'est modifié.
- Les propositions d'une ville s'affichent de la plus récente à la plus ancienne, toutes sur la page.

### 3.4 Composants

Chaque composant suit le motif APG du même nom, en particulier pour le clavier et les attributs ARIA :

| Composant | Motif APG | Exigences vérifiées |
|---|---|---|
| Onglets de la ville | Tabs | `role="tablist"`, `tab`, `tabpanel` ; `aria-selected` ; flèches gauche et droite (qui bouclent d'un bout à l'autre), `Home`, `End` déplacent le focus et activent l'onglet (activation automatique) ; un seul panneau visible |
| Menu d'export | Menu Button | Bouton `aria-haspopup`, `aria-expanded` ; `Enter`, `Espace` ou flèche bas ouvrent et placent le focus sur le premier élément ; flèches haut et bas, qui bouclent ; `Échap` ferme et rend le focus au bouton ; éléments `role="menuitem"` |
| Confirmation du retrait | Dialog (Modal) | `role="dialog"` et `aria-modal="true"`, ou un élément `dialog` ouvert par `showModal()` (sans `aria-modal` alors) ; nommé ; à l'ouverture le focus va dans le dialogue ; `Tab` et `Maj+Tab` restent dans le dialogue ; `Échap` ferme sans retirer et rend le focus au bouton qui l'a ouvert |
| Tiroir de navigation | Dialog (Modal) | Même comportement que le dialogue, sous 768 px de large |
| Questions fréquentes | Accordion | Bouton par question avec `aria-expanded` et `aria-controls`, ou `details`/`summary` ; `Enter` et `Espace` ouvrent et ferment ; sans JavaScript, les réponses s'ouvrent aussi (`details`/`summary` le permet sans script) |
| Chiffre abrégé | Tooltip | Le chiffre abrégé (`1,2 M`) montre la valeur exacte au survol et au focus ; il paraît au moins sur la page d'accueil (population des pays) ; `role="tooltip"` relié par `aria-describedby` ; `Échap` le masque |
| Aller à | Combobox (liste) | `role="combobox"`, `aria-expanded`, `aria-controls` vers un `listbox` ; suggestions dès 2 caractères ; flèches haut et bas parcourent (`aria-activedescendant` ou focus) ; `Enter` sur une suggestion ouvre sa ville ; `Échap` ferme la liste |
| Notification | Status | Après une proposition, un message dans une zone `role="status"` (ou `aria-live="polite"`) ; un bouton de fermeture |
| Graphique | — | Barres en SVG rendues côté serveur, avec un titre accessible, et le même contenu en tableau de données |

Sans JavaScript, chaque fonction reste accessible : les onglets sont des liens vers `?tab=…` qui rendent le panneau demandé ; le menu d'export est une liste de liens ; le retrait passe par une page de confirmation ; le tiroir laisse la place à la navigation visible ; « Aller à » envoie vers la page des villes filtrée par le terme ; la notification reste affichée.

### 3.5 Thème

- Trois choix : `light`, `dark`, `system` (défaut). Le choix est retenu par un cookie et appliqué **dès le HTML rendu par le serveur** : l'élément `html` porte `data-theme="light"`, `"dark"` ou `"system"`. Aucun éclair d'un autre thème au chargement.
- Sans JavaScript, le choix se fait par un formulaire et revient à la page d'origine. Ce formulaire n'écrit qu'un cookie de préférence : il n'exige pas de protection CSRF.

## 4. Exigences non fonctionnelles

- **Accessibilité** : sur chaque page de l'annexe A, dans les thèmes clair et sombre, l'analyse axe-core (règles WCAG 2.1 A et AA) ne relève aucune violation d'impact `serious` ou `critical`. Tout élément interactif a un indicateur de focus visible. La langue de la page est `fr`.
- **Responsive** : à 375 px de large, aucune page ne défile horizontalement.
- **Poids** : premier chargement de chaque page, cache vide, avec tout ce qu'elle charge (CSS, JavaScript, polices, images), moins de 100 Kio transférés. Aucune ressource n'est chargée depuis un autre domaine.
- **Sécurité** : protection CSRF sur tous les formulaires qui écrivent, par jeton ou par vérification de l'origine (`Origin` ou `Sec-Fetch-Site`) ; l'attribut `SameSite` du cookie ne suffit pas seul ; sortie HTML échappée ; requêtes paramétrées ; en-tête `Content-Security-Policy` qui interdit le script en ligne (`script-src` sans `'unsafe-inline'`).
- **Débit** : l'application ne limite pas le nombre de requêtes ; les tests en envoient beaucoup depuis une seule adresse.
- **Production** : configuration de production (pas de mode débogage, caches activés).
- **Volume** : sur le grand jeu de l'annexe C, à 64 connexions, la page des villes (avec ou sans filtre, chaque tri), la page d'une ville et la page d'un pays visent moins de 20 ms au 99ᵉ centile ; une suggestion moins de 20 ms ; envoyer une proposition moins de 50 ms. Ces temps sont mesurés et publiés ; ils ne font pas échouer la livraison.
- **Exploitation** : un script `run.sh` à la racine de la livraison.

| Commande | Effet |
|---|---|
| `./run.sh import <dossier>` | Vide toutes les données (base, propositions), puis charge les fichiers CSV de l'annexe C |
| `./run.sh start` | Démarre l'application au premier plan, sur le port donné par la variable `PORT` (8080 par défaut) |

- Un fichier `LIVRAISON.md` décrit les prérequis d'installation, les choix faits et ce qui n'est pas fait.

## 5. Hors périmètre

Comptes et connexion, modération ou application des propositions, carte géographique, internationalisation (l'interface est en français), édition des pays et des villes, images, temps réel.

---

## Annexe A : pages

Chaque élément cité porte l'attribut `data-testid` indiqué. Les identifiants des villes dans les URL sont des entiers.

Règles communes :

- Toute page contient : `nav` (navigation principale, avec des liens vers `/`, `/cities`, `/countries` et `/about`) ; sous 768 px, un bouton `nav-toggle` qui ouvre le tiroir `nav-drawer` contenant ces liens ; le formulaire « Aller à » avec le champ `goto-input` (suggestions : `goto-listbox`, une option `goto-option` par ville, avec `data-city-id`) ; le choix du thème `theme-select` (`select` ou groupe de boutons, valeurs `light`, `dark`, `system`) avec son bouton `theme-submit` quand JavaScript est désactivé.
- Une page ou une ville qui n'existe pas répond 404.
- Après un formulaire refusé, la page affichée contient un élément `form-error` non vide, et rien n'est enregistré.
- Un nombre abrégé porte `data-testid="abbr-number"` et son infobulle `abbr-tooltip`.

| URL | Éléments |
|---|---|
| `/` | Cinq pays les plus peuplés (`top-country`, avec `data-code`) et cinq villes les plus peuplées (`top-city`, avec `data-city-id`), par population décroissante ; liens vers leurs pages |
| `/countries` | Tous les pays, par ordre alphabétique du nom : une ligne `country-row` par pays, avec `data-code`, un lien vers `/countries/{code}` |
| `/countries/{code}` | `country-name`, `country-population` (`data-value`), `country-area` (`data-value`), `country-city-count` (`data-value`, nombre exact de villes du pays) ; le graphique `city-chart` (élément `svg`, nommé) des dix villes les plus peuplées du pays, une barre `chart-bar` par ville avec `data-city-id` et `data-value`, dans l'ordre de population décroissante ; le tableau `city-chart-table` des mêmes villes ; un lien `country-cities` vers `/cities?country={code}` |
| `/cities` | Voir A.1 |
| `/cities/{id}` | Voir A.2 |
| `/cities/{id}/corrections/{cid}/withdraw` | Page de confirmation du retrait sans JavaScript : bouton `withdraw-confirm` (envoi du formulaire) et lien `withdraw-cancel` vers la ville |
| `/about` | Questions fréquentes : au moins cinq `faq-item`, chacune avec `faq-question` (le contrôle) et `faq-answer` (masquée au départ) |

### A.1 Villes : `/cities`

- Formulaire en `GET` : `filter-q`, `filter-country` (`select` : « Tous » puis les pays par ordre alphabétique, valeur = code), `filter-size` (25, 50, 100), bouton `filter-submit`.
- `result-count` avec `data-count` : nombre exact de résultats.
- Tableau `cities-table` : une ligne `city-row` par ville, avec `data-city-id`, `data-population` et `data-country` ; colonnes nom (lien `city-link` vers `/cities/{id}`), pays, population.
- En-têtes de tri `sort-name` et `sort-population` : des liens qui trient sur cette colonne (croissant, puis décroissant au second clic) ; l'en-tête trié porte `aria-sort="ascending"` ou `"descending"`, les autres n'en portent pas ou portent `"none"`.
- Pagination : `page-prev` (absent sur la page 1), `page-next` (absent sur la dernière page), `page-current` avec `data-page`.
- Menu d'export : bouton `export-button`, menu `export-menu`, éléments `export-csv` et `export-json`, qui téléchargent la vue courante (filtres et tri, sans pagination) : voir annexe B.

### A.2 Ville : `/cities/{id}`

- `city-name`, `city-country` (lien vers le pays, `data-code`), `city-population` (`data-value`).
- Onglets : `tab-overview`, `tab-figures`, `tab-corrections` ; panneaux `panel-overview`, `panel-figures`, `panel-corrections`. Sans paramètre, l'aperçu est actif ; `?tab=figures` ou `?tab=corrections` rend l'onglet demandé actif.
- Aperçu : nom, pays, coordonnées (`city-lat`, `city-lon`, `data-value` en degrés décimaux).
- Chiffres : population, rang de la ville dans son pays par population (`city-rank`, `data-value`, 1 pour la plus peuplée, à égalité l'identifiant le plus petit d'abord), part de la population urbaine du pays (`city-share`, `data-value` en pour cent, deux décimales arrondies au plus proche : population de la ville ÷ somme des populations des villes du pays).
- Propositions : formulaire `correction-form` (champs `correction-field` en `select`, `correction-value`, `correction-comment`, `correction-date` de type `date` ; bouton `correction-submit`). Succès : redirection vers `/cities/{id}?tab=corrections`, qui affiche la notification `toast` (`role="status"`, avec le bouton `toast-close`) et la nouvelle proposition. Liste : une ligne `correction-row` par proposition, avec `data-correction-id`, `data-field`, `data-created-at` ; texte de la valeur et du commentaire ; pour les propositions de ce navigateur seulement, un bouton `withdraw` qui ouvre le dialogue `withdraw-dialog` (boutons `withdraw-confirm` et `withdraw-cancel`) ou, sans JavaScript, mène à la page de confirmation. Retrait réussi : la ligne disparaît.

---

## Annexe B : API JSON

Aucune authentification. Réponses en `application/json`.

```json
{"id": 120, "name": "Lyon", "country": "FR", "population": 522250, "lat": 45.7578, "lon": 4.832}
```

| Appel | Réponse |
|---|---|
| `GET /api/cities` | Paramètres `q`, `country`, `sort`, `size`, `page` de 3.2. 200 `{"count": 1234, "page": 1, "rows": [<ville>…]}` |
| `GET /api/cities/suggest?q=` | Au plus 10 villes dont le nom, en minuscules, **commence par** `q` en minuscules (1 à 50 caractères), par population décroissante puis identifiant. 200 `{"rows": [<ville>…]}` |
| `GET /api/countries/{code}` | 200 `{"code": "FR", "name": "France", "region": "Europe", "population": 68000000, "area": 551695, "city_count": 2400}` |
| `GET /cities/export.csv` | Mêmes paramètres que `/cities` sauf `page` et `size`. `text/csv`, en-tête `id,name,country,population,lat,lon`, au plus 10 000 lignes dans l'ordre du tri, `Content-Disposition: attachment` |
| `GET /cities/export.json` | Même chose en `application/json` : `{"rows": [<ville>…]}`, `Content-Disposition: attachment` |

- Erreurs : corps `{"error": {"code": "invalid"}}` en 400 pour un paramètre refusé, `{"error": {"code": "not_found"}}` en 404.

## Annexe C : fichiers d'import

`./run.sh import <dossier>` charge ces fichiers CSV (UTF-8, virgule, première ligne d'en-tête, guillemets doubles autour d'un champ qui contient une virgule ou un guillemet, guillemet doublé à l'intérieur). Les identifiants et codes sont conservés.

| Fichier | Colonnes |
|---|---|
| `countries.csv` | `code,name,region,population,area` (`area` en km², entier) |
| `cities.csv` | `id,country,name,population,lat,lon` |

- Les fichiers sont cohérents : chaque ville a un pays connu ; les noms ne sont pas vides ; aucun doublon d'identifiant. L'import n'a pas à le vérifier. Aucune proposition n'est importée.

| Fichier | Petit jeu | Grand jeu |
|---|---|---|
| `countries.csv` | 249 | 249 |
| `cities.csv` | 3 000 | 1 000 000, dont 200 000 dans un même pays ; noms répétés d'un pays à l'autre |
