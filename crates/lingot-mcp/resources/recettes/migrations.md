# Recette : changer le schéma d'une base remplie

La source est la vérité : pas de fichier de migration. Tu modifies les `table` et les `enum` ; Lingot compare au schéma de la base.

- `lingot migrate <app> --dry-run` affiche le plan et le contrôle sur les lignes sans rien écrire ; `lingot migrate <app>` l'applique, en une transaction : tout ou rien.
- `lingot serve` ne migre jamais : si le schéma diffère, il refuse et affiche le plan. `lingot dev` (et `lingot_dev`) l'applique seul.
- Passe seul : table nouvelle ; colonne nouvelle, remplie par son défaut (littéral ; `now()`, `today()` : l'instant de la migration, le même pour toutes les lignes), sinon `null` ; valeur ajoutée en fin d'`enum` ; `not null` ou `references` retiré.
- Demande une déclaration dans la source, qui peut y rester ensuite :

```lingot
migrate drop table drafts;
migrate drop column notes.body;
migrate rename table lists to notebooks;
migrate rename column notes.title to name;
```

`drop` nomme ce que la source n'a plus ; `rename` va d'un nom qu'elle n'a plus vers un nom qu'elle déclare. Identifiants, lignes et index suivent. Un second renommage s'ajoute au premier (`title to name;` puis `name to label;`) : une base en retard suit la chaîne.

- Refusé, avec la ligne fautive en exemple : colonne nouvelle `not null` sans défaut littéral sur une table remplie ; `not null` ajouté alors qu'une ligne porte `null` ; `references` ou `unique` ajouté que des lignes violent ; valeur d'`enum` retirée, renommée ou déplacée.
- Changer un type : refusé. Ajoute une colonne du nouveau type, migre, recopie par une action, retire l'ancienne et déclare son `migrate drop column`.
- `auth_user` ne se renomme ni ne se supprime.
- Ne redonne pas à une table ou à une colonne le nom d'une autre que tu as supprimée tant qu'une base n'a pas reçu cette suppression : elle prendrait l'ancienne pour la nouvelle et garderait ses lignes.
