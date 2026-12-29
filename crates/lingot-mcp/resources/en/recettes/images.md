# Recipe: uploaded image, displayed in the page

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

- `pic file as image(1600)`: Lingot shrinks the image received (JPEG, PNG, WebP; up to `[uploads] max_image_input_bytes`, 16 MiB) to fit in 1600 × 1600 px, straightens it, removes EXIF and GPS position, stores a JPEG (PNG if transparent) of `max_file_bytes` at most: an opaque PNG sent comes out as `image/jpeg`, name ending in `.jpg`; a test expects that type, not the one of the file sent. Otherwise: `not_an_image`, `file_too_large`. Avatar: `as image(256)`. From 16 to 4096. Whole form ≤ `max_request_bytes` (E0130).
- `as image` (route): served inline, only png, jpeg, gif or webp recognized from the content; otherwise 404 `not_an_image`. Without `as image(n)`, check the type at upload.
- The view's policy is judged on each request: anonymous sent to login, 403, 404.
- Cache: `ETag` and `no-cache`; the browser revalidates, 304 if the image has not changed. `private`, except a `public` view that does not read `session.user_id` (`public`).
- `<img src>` to a `download` without `as image`: E0513. An `<a href>` link stays free.
- Display size: `width` or `static/app.css`.
