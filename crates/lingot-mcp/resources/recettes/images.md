# Recette : image envoyée, affichée dans la page

```sql
table photos (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  pic file not null
);

action add_photo(pic file as image(1600)) as
begin
  insert into photos (pic) values (:pic);
end;
policy add_photo: authenticated;

view my_photos() as
  select p.id, file_name(p.pic) as name from photos p
  where p.owner = session.user_id order by p.id limit 50;
policy my_photos: authenticated;

view photo_file(id id) returns one as select p.pic from photos p where p.id = :id;
policy photo_file: exists (select 1 from photos p where p.id = :id and p.owner = session.user_id);
download "/photos/{id}" (id id) from photo_file(id => :id) as image;
```

```html
{{#each photos.rows as p}}<img src="/photos/{{p.id}}" alt="{{p.name}}" width="160">{{/each}}
<form lingot-action="add_photo"><input type="file" name="pic"><button>Envoyer</button></form>
```

- `pic file as image(1600)` : Lingot réduit l'image reçue (JPEG, PNG, WebP ; jusqu'à `[uploads] max_image_input_bytes`, 16 Mio) pour tenir dans 1600 × 1600 px, la redresse, retire EXIF et position GPS, range un JPEG (PNG si transparente) de `max_file_bytes` au plus : un PNG opaque envoyé ressort `image/jpeg`, nom en `.jpg` ; un essai attend ce type, pas celui du fichier envoyé. Sinon : `not_an_image`, `file_too_large`. Avatar : `as image(256)`. De 16 à 4096. Formulaire entier ≤ `max_request_bytes` (E0130).
- `as image` (route) : servie en ligne, seulement png, jpeg, gif ou webp reconnus au contenu ; sinon 404 `not_an_image`. Sans `as image(n)`, vérifie le type à l'envoi.
- La règle de la vue est jugée à chaque requête : anonyme renvoyé à la connexion, 403, 404.
- Cache : `ETag` et `no-cache` ; le navigateur revalide, 304 si l'image n'a pas changé. `private`, sauf vue `public` qui ne lit pas `session.user_id` (`public`).
- `<img src>` vers un `download` sans `as image` : E0513. Un lien `<a href>` reste libre.
- Taille d'affichage : `width` ou `static/app.css`.
