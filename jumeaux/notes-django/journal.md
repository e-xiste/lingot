# Journal : Notes en Django

Heures : horloge du serveur, `date -u`.

- **Début : 2026-12-31 15:20 UTC.** Lecture du cahier, versions courantes relevées sur PyPI (Django 6.1.4, psycopg 3.3.11, granian 3.0.0, Jinja2 3.1.6, orjson 3.13.0, argon2-cffi 25.1.0). Python 3.14 par `uv`.
- 15:25-15:40 : conception puis écriture. Décisions : la version courante vit dans `notes`, les dépassées dans `note_versions` (rien à importer pour l'historique) ; `lower()` du fournisseur C.UTF-8 intégré à PostgreSQL 18 est la conversion simple du cahier et trie par point de code ; compteurs tenus sous verrou de ligne ; trigrammes seulement pour les carnets de 2 000 notes et plus ; lectures en SQL préparé, écritures par l'ORM ; gabarits Jinja2 ; pièces jointes en base (atomiques avec la note).
- Erreur : `Index("-champ")` refusé (E012), il faut `fields=[...]` pour un ordre décroissant. 1 min.
- `BtreeGinExtension` à placer à la main avant l'index mixte dans la migration générée.
