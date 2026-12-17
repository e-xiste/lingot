# Suite d'acceptation de l'application Atlas

Suite « boîte noire » : elle ne connaît que le contrat, `docs/13-atlas-cahier-des-charges.md`, et juge une
livraison par HTTP et par un vrai navigateur (Chrome). Elle ne suppose rien d'une pile. Les agents du banc d'essai
ne la voient pas : seuls les noms des tests en échec leur sont transmis, d'où des noms stables et parlants.

## Prérequis

- Node 22 et Chrome (`/usr/bin/google-chrome`, ou `CHROME=<chemin>`).
- Une application importée avec `data/petit` et démarrée (tous les groupes sauf `volume`), ou avec `data/grand`
  (groupe `volume`).

### Dépendances : deux résolutions

1. **Installation propre** (recommandée) : `npm ci` dans ce dossier. `node_modules/` contient alors Playwright,
   TypeScript et `@axe-core/playwright` (version figée dans `package.json`, 4.14.1).
2. **Réutilisation de la suite Todo** : si `node_modules/` est absent et que `../acceptance/node_modules` existe,
   `run.sh` le lie (comme la suite Notes). Cette installation n'a pas axe : `run.sh` installe alors
   `@axe-core/playwright` seul dans `axe_modules/` (`npm install --prefix axe_modules`, une fois, réseau requis).
   `lib/axe.ts` cherche axe dans `node_modules/`, puis dans `axe_modules/`. Le paquet n'importe pas Playwright à
   l'exécution : les deux arbres cohabitent sans conflit.

`axe_modules/`, `node_modules/`, `data/`, `test-results/` et `report*.json` sont ignorés par git.

## Jeux de données

```
tools/gen-data --out data/petit --small        # 249 pays, 3 000 villes (instantané)
node --max-old-space-size=6000 tools/gen-data --out data/grand          # 249 pays, 1 000 000 de villes (12 s, 43 Mo)
tools/check-data data/petit                    # contrôle indépendant du générateur
node --max-old-space-size=6000 tools/check-data data/grand              # (30 s)
tools/gen-data --out data/reduit --reduction 20   # grand jeu au vingtième, pour essayer le groupe volume
```

Même graine (`--seed`, 42 par défaut) et même taille : fichiers identiques octet pour octet. À côté du dossier,
`<dossier>.cas.json` nomme les cas ; l'import ne le voit pas. `check-data` relit les CSV avec son propre analyseur,
vérifie volumes, unicité, références et bornes, et recalcule par d'autres moyens (ordre par octets UTF-8, filtres
naïfs) toutes les attentes du grand jeu.

Pays : les 249 codes ISO et noms de `examples/ui/seed/countries.csv` (copiés dans le générateur), régions en
français, population et superficie générées (les cinq premiers distincts et fixés). Noms à virgule
(`Bolivia, Plurinational State of`), accentués (`Côte d'Ivoire`, `Réunion`), hors ASCII en tête (`Åland Islands`).

Petit jeu : la France a 487 villes (dernière page incomplète à toute taille) ; `MC`, `VA`, `PN`, `NU`, `TK` moins de
dix (graphique incomplet) ; `AQ`, `BV`, `HM` aucune. Villes nommées (clés de `petit.cas.json`) : trois `Paris`, quatre
`Springfield` (noms répétés entre pays), `Évreux`, `Étampes` et `Etampes` (accents), `Saint-Étienne` et quatorze
`Saint-…` (plus de dix suggestions), `<b>Bourg</b>`, `<img src=x onerror="window.__xss=1">`, `<script>…</script>`,
`Le "Petit" Bourg`, `Bourg, la Ville`, `Washington, D.C.`, `Ville_Haute` et `VilleXHaute`, `100% Ville` et `1000 Ville`
(jokers SQL littéraux), `Cité 🏙🏙 Neuve` (hors du plan de base), `Ｚénith` (pleine chasse), `zèbre-sur-Mer`,
`1er Arrondissement`, `'s-Hertogenbosch`, `Москва`, `東京`, `_Base Polaire` ; trois villes françaises à égalité de
population aux identifiants 12, 4321 et 8500 ; deux villes à égalité au cinquième rang mondial (l'identifiant 30
passe). Quarante villes `Proposville n` (Allemagne) sont réservées aux tests qui écrivent des propositions.
Les identifiants sont tirés au hasard, avec des trous, sans rapport avec l'ordre du fichier ni des noms.

Grand jeu : 1 000 000 de villes dont 200 000 en Inde, noms tirés d'un vivier de 125 000 (chaque nom revient dans
plusieurs pays), populations arrondies (beaucoup d'égalités), les mêmes villes nommées. Ses attentes (pages lointaines
de chaque tri, comptes filtrés, exports plafonnés, suggestions, rangs) sont dans `grand.cas.json`.

Les tests n'écrivent que des propositions, sur les villes réservées ; ils se relancent sans réimporter.

## Lancer

```
<livraison>/run.sh import <chemin absolu de data/petit>
PORT=8080 <livraison>/run.sh start

./run.sh functional [base_url]   # F1 à F10 : fonctions, règles 3.1 à 3.5, annexes A et B, sans JavaScript
./run.sh components [base_url]   # K1 à K10 : clavier et ARIA des motifs de 3.4, focus visible, tiroir à 375 px
./run.sh a11y [base_url]         # A1 à A5 : axe-core clair et sombre, langue, défilement à 375 px
./run.sh weight [base_url]       # W1, W2 : moins de 100 Kio au premier chargement, aucun autre domaine
./run.sh security [base_url]     # S1 à S5 : échappement, CSRF, retrait d'autrui, CSP, paramètres hostiles
./run.sh concurrence [base_url]  # C1 à C3 : propositions et retraits simultanés
./run.sh all [base_url]          # les six groupes ci-dessus (2 min 30 sur le témoin)
./run.sh volume [base_url]       # V1, exige data/grand importé
```

| Variable | Défaut | Rôle |
|---|---|---|
| `BASE_URL` (ou 2ᵉ argument) | `http://localhost:8080` | L'application jugée |
| `DATA_DIR` | `data/petit`, `data/grand` pour `volume` | Le jeu importé |
| `CHROME` | `/usr/bin/google-chrome` | Navigateur |
| `TARGET_WAIT_MS` | 2 000 | Attente de la cible au démarrage |

Rapport JSON par exigence (préfixe du nom de test) sur la sortie standard et dans `report-<groupe>.json` (`all` le
copie aussi dans `report.json`) : `failed_tests` donne les noms à transmettre. Code de sortie non nul au moindre échec.

## Groupes et tests (144, plus 8 pour `volume`)

| Groupe | Tests | Exigences |
|---|---|---|
| `functional` | 83 | F1 pays (accueil, liste, page, graphique SVG et tableau), F2 villes (filtre, tri, pagination, taille, nombre exact, URL), F3 ville (onglets par liens, coordonnées, rang, part), F4 export (liens, CSV, JSON, filtres sans pagination), F5 « Aller à » (sans JavaScript, API de suggestions), F6 propositions (règles 3.3, retrait par page de confirmation, cookie), F7 thème (3.5), F8 navigation et règles communes, F9 questions fréquentes, F10 API |
| `components` | 30 | K1 onglets, K2 menu d'export, K3 dialogue de retrait, K4 tiroir à 375 px, K5 accordéon, K6 infobulle, K7 combobox, K8 notification, K9 thème avec JavaScript, K10 focus visible (clair et sombre) |
| `a11y` | 8 | A1 clair, A2 sombre : axe-core (wcag2a, wcag2aa, wcag21a, wcag21aa) sur chaque page de l'annexe A, à 1 280 et 375 px, et composants ouverts ; A4 `lang="fr"` ; A5 pas de défilement horizontal à 375 px, JavaScript actif et coupé |
| `weight` | 3 | W1 premier chargement, cache vide, moins de 102 400 octets (grand écran et 375 px) ; W2 aucun autre domaine |
| `security` | 16 | S1 échappement (noms importés, propositions, paramètres renvoyés, suggestions rendues par script), S2 CSRF (proposition, retrait), S3 retrait par un autre navigateur ou sans cookie, S4 CSP (en-tête et effet), S5 paramètres hostiles |
| `concurrence` | 4 | C1 quarante propositions de huit navigateurs, C2 vingt d'un même navigateur, C3 retraits et propositions mêlés, plusieurs villes |
| `volume` | 8 | V1 grand jeu : comptes, pages lointaines de chaque tri, export plafonné à 10 000, suggestions, rang et part, accueil |

## Lectures tolérantes

- Sans JavaScript (`functional`, `security` sauf S1, `concurrence`), la suite navigue JavaScript coupé : chaque
  fonction doit marcher ainsi. `components`, `a11y`, `weight` et S1 ouvrent les pages JavaScript actif.
- Un champ JSON en plus de ceux de l'annexe B est admis. `lat` et `lon` sont comparés à 10⁻⁶ près.
- Un refus par formulaire peut avoir n'importe quel statut, si `form-error` est affiché et que rien n'est enregistré.
  Une action refusée (CSRF, retrait d'autrui) est jugée à son effet seulement.
- Un nombre affiché est admis écrit en entier (`1 234 567`, séparateur U+202F ou U+00A0), ou abrégé (`abbr-number`)
  avec la valeur exacte dans son infobulle.
- `city-share` : `data-value` à deux décimales avec un point (valeur brute), à 0,005 près de la part exacte (le mode
  d'arrondi n'est pas fixé) ; l'affichage porte une virgule décimale.
- Dialogue et tiroir : `role="dialog"` ou élément `dialog`, et `aria-modal="true"` ou un `dialog` ouvert en modal
  (`showModal`, pseudo-classe `:modal`). Nom par `aria-label` ou `aria-labelledby`.
- Accordéon : `details`/`summary`, ou bouton (`button` ou `role="button"`, dans `faq-question` ou lui-même) à
  `aria-expanded` et `aria-controls`.
- Infobulle : le contrat ne dit pas où paraît un nombre abrégé ; K6 prend le premier `abbr-number` visible sur
  l'accueil, la page du pays le plus peuplé, celle du pays principal, celle de la ville la plus peuplée, la liste des
  pays, puis celle des villes.
- Combobox : l'option active est désignée par `aria-activedescendant` ou porte le focus.
- Après une proposition, la redirection est jugée sur le chemin et `tab=corrections` (d'autres paramètres sont admis).
  Une proposition faite avec JavaScript peut l'être sans navigation, si la notification paraît.
- Thème : `theme-select` est un `select` (puis `theme-submit` s'il est visible) ou un groupe de boutons ou de cases
  de valeurs `light`, `dark`, `system`. Le thème est lu dans le HTML reçu du serveur (`<html … data-theme>`).
- Poids : octets reçus sur le réseau (en-têtes compris, `encodedDataLength` de Chrome), cache désactivé, tout ce que
  la page charge jusqu'à une seconde de calme après `load`.
- Focus visible (K10) : chaque élément atteint par Tab doit porter un contour, ou différer visiblement de son état sans
  focus (ombre, bordure, fond, couleur, soulignement).
- Concurrence : chaque envoi simultané rejoue un formulaire lu juste avant (le jeton peut être à usage unique) ; chaque
  navigateur a déjà fait une proposition, pour que son cookie existe.

## Ce qui n'est pas testé (contrat ambigu, ou hors d'une boîte noire)

- Accordéon sans JavaScript : « masquée au départ » et « chaque fonction marche sans JavaScript » ne disent pas comment
  un bouton `aria-expanded` s'ouvre sans script. Seul « masquée au départ » est jugé (avec et sans JavaScript).
- CSRF du formulaire de thème (il n'écrit qu'un cookie du navigateur) ; codes en minuscules (`country=fr`) ;
  paramètres présents mais vides (`page=`, `size=`, `sort=`) ; conservation du tri par le formulaire de filtre ;
  bouclage des flèches aux extrémités des onglets et du menu ; affichage d'un onglet inconnu (`?tab=x`).
- Statut d'une page de confirmation ouverte par un autre navigateur (seul l'effet est jugé).
- Requêtes paramétrées, configuration de production, `LIVRAISON.md`, `run.sh import` et `start` : à relire, ou mis
  en œuvre par le banc. Les latences de la section 4 : mesurées à part.

## Validation de la suite

Un témoin jetable (Node sans framework, hors du dépôt : `essais/atlas-temoin/`) passe toute la suite et le groupe
`volume`. Sa campagne `fautes.sh` y glisse une faute à la fois (variable `FAUTE`) et relance les tests concernés : voir
« Fautes glissées » ci-dessous.

### Fautes glissées

`essais/atlas-temoin/fautes.sh` (liste dans `fautes.list`) démarre le témoin avec `FAUTE=<nom>`, sur le port 8102
(8103 pour le grand jeu), et lance les fichiers de tests qui la concernent. Résultat du 17 décembre 2026 :
**81 fautes attrapées sur 81** (100 %), chacune par au moins un test nommé.

| Domaine | Fautes | Exemples (tests qui échouent) |
|---|---|---|
| Sécurité | 11 | CSRF absent ou jeton global (S2-01, S2-02), échappement d'un nom, d'une proposition, de `q`, d'une suggestion (S1-01 à S1-04), `'unsafe-inline'` (S4), retrait de n'importe quelle proposition ou par GET (S3-01, F6-12), cookie lisible par script ou de session (F6-10) |
| Liste des villes | 19 | égalités en ordre décroissant, tri selon la langue, tri par défaut, compte de la page seule, accents et casse, contient au lieu de commence par, UTF-16, jokers `%` `_`, taille quelconque, page 0, page au-delà en erreur, « Suivant » sur la dernière page ou sans le filtre, en-tête sans bascule ni `aria-sort`, pays inconnu ignoré, nombres à l'anglaise, `data-value` formaté |
| Export, « Aller à », API | 11 | export paginé, plafond à 1 000, guillemets CSV, pas de pièce jointe, suggestions par contenu, par nom, au nombre de 11, jokers, 200 sur paramètre refusé |
| Pays, ville, propositions | 18 | rang sans départage, part du monde, compte plafonné, graphique croissant, 404 en 200, onglets et export et tiroir qui exigent JavaScript, bornes de population, date future, longueur UTF-16, retour chariot, ordre des propositions, ville modifiée, notification sans `status`, accordéon ouvert, identifiants en double, propositions perdues |
| Thème | 3 | thème appliqué par script seulement, cookie de session, pas de retour à la page |
| Composants | 13 | flèches des onglets, ARIA des onglets, Échap du menu et retour du focus, flèches du menu, piège du focus, `aria-modal`, Échap qui retire, Échap du tiroir et de l'infobulle, infobulle au focus, Entrée et `aria-expanded` de la combobox, focus invisible |
| Accessibilité, poids | 6 | contraste sombre, champ sans étiquette, `lang="en"`, défilement horizontal à 375 px, page trop lourde, domaine externe |
| Volume | 1 | export non plafonné (V1-05, grand jeu seulement) |

Une faute s'est d'abord révélée sans effet observable (`export-paginated` ne changeait que le lien, que l'export ignore
déjà) : elle a été rendue réelle (l'export applique la pagination) avant d'être comptée.
