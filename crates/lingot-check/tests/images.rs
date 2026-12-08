//! Images envoyées affichées dans une page : `download ... as image`, le
//! cache partagé réservé aux images que tout appelant voit pareilles, et
//! E0513 pour un `<img src>` vers un téléchargement en pièce jointe.

use lingot_check::ir::*;
use lingot_check::report::routes;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"pics\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table photos (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  pic file not null
);

action add_photo(pic file) as
begin
  check file_type(:pic) in ('png', 'jpeg', 'gif', 'webp') else 'not_an_image';
  insert into photos (pic) values (:pic);
end;
policy add_photo: authenticated;

view my_photos() as
  select p.id from photos p where p.owner = session.user_id order by p.id limit 20;
policy my_photos: authenticated;

view photo_file(id id) returns one as
  select p.pic from photos p where p.id = :id;
policy photo_file: exists (select 1 from photos p where p.id = :id and p.owner = session.user_id);

page \"/login\" () render \"login.html\";
page \"/photos\" () load photos = my_photos() render \"photos.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn photos_page(img: &str) -> String {
    format!(
        "{{{{#each photos.rows as p}}}}{img}{{{{/each}}}}
<form lingot-action=\"add_photo\"><input type=\"file\" name=\"pic\"><button>ok</button></form>"
    )
}

fn app(extra: &str, page: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{extra}"))],
        templates: vec![
            ("login.html".into(), LOGIN.into()),
            ("photos.html".into(), photos_page(page)),
        ],
        ..Default::default()
    }
}

#[track_caller]
fn program(extra: &str, page: &str) -> Program {
    let res = check(&app(extra, page));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

const IMAGE: &str = "download \"/photos/{id}\" (id id) from photo_file(id => :id) as image;";
const ATTACHMENT: &str = "download \"/photos/{id}\" (id id) from photo_file(id => :id);";
const IMG: &str = "<img src=\"/photos/{{p.id}}\" alt=\"\">";

#[test]
fn an_image_route_compiles_and_is_private_by_default() {
    let p = program(IMAGE, IMG);
    assert_eq!(p.downloads.len(), 1);
    let d = &p.downloads[0];
    assert!(d.image);
    // Règle qui dépend de l'appelant : jamais de cache partagé.
    assert!(!d.shared);
    // `lingot access` la nomme.
    let r = routes(&p);
    let r = r.iter().find(|r| r.path == "/photos/{id}").unwrap();
    assert_eq!(r.via, "image");
    assert_eq!(r.method, "get");
    // Sans `as image` : un téléchargement, jamais partagé.
    let p = program(ATTACHMENT, "<a href=\"/photos/{{p.id}}\">file</a>");
    assert!(!p.downloads[0].image && !p.downloads[0].shared);
}

/// Un cache partagé ne garde qu'une image que tout appelant voit pareille :
/// vue `public`, et `session.user_id` lu nulle part.
#[test]
fn only_a_public_image_that_ignores_the_caller_is_shared() {
    let view = |body: &str, policy: &str, args: &str| {
        format!(
            "view cover(id id = null) returns one as select p.pic from photos p where {body};
policy cover: {policy};
download \"/covers/{{id}}\" (id id) from cover({args}) as image;"
        )
    };
    let shared = |src: &str| program(src, IMG).downloads[0].shared;
    assert!(shared(&view("p.id = :id", "public", "id => :id")));
    // Règle qui n'est pas `public`.
    assert!(!shared(&view("p.id = :id", "authenticated", "id => :id")));
    // La requête lit l'appelant.
    assert!(!shared(&view(
        "p.id = :id and p.owner = session.user_id",
        "public",
        "id => :id"
    )));
    // Un `check` lit l'appelant.
    assert!(!shared(
        "view cover(id id) returns one as check session.user_id is not null else 'nope' select p.pic from photos p where p.id = :id;
policy cover: public;
download \"/covers/{id}\" (id id) from cover(id => :id) as image;"
    ));
}

#[test]
fn an_img_to_an_attachment_is_refused_with_a_fix_that_compiles() {
    for img in [
        IMG,
        "<img alt=\"\" src=\"/photos/{{p.id}}?v=2\">",
        "<img src=\"/photos/7\">",
        "<img src=\"/photos/{{p.id}}#top\">",
    ] {
        let res = check(&app(ATTACHMENT, img));
        assert_eq!(res.errors.len(), 1, "{img}: {:#?}", res.errors);
        let e = &res.errors[0];
        assert_eq!(e.code, "E0513");
        assert_eq!(e.file, "templates/photos.html");
        assert_eq!(e.line, 1);
        assert!(e.column > 1, "{e:?}");
        assert!(
            e.message.contains("/photos/{id}") && e.message.contains("attachment"),
            "{e:?}"
        );
        assert!(e.fix.contains("as image"), "{e:?}");
        // La correction proposée : `as image` à la fin de la déclaration.
        let fixed = check(&app(IMAGE, img));
        assert!(fixed.errors.is_empty(), "{:#?}", fixed.errors);
    }
}

#[test]
fn other_images_and_links_are_not_judged() {
    for page in [
        // Un lien vers la pièce jointe.
        "<a href=\"/photos/{{p.id}}\">file</a>",
        // Une autre route : pas un `download`.
        "<img src=\"/photos\" alt=\"\">",
        "<img src=\"/photos/{{p.id}}/large\" alt=\"\">",
        // Segment interpolé face à un segment littéral : pas sûr.
        "<img src=\"/{{p.id}}/1\" alt=\"\">",
        "<img src=\"https://example.com/a.png\" alt=\"\">",
    ] {
        program(ATTACHMENT, page);
    }
}

#[test]
fn only_as_image_follows_the_view() {
    for decl in [
        "download \"/photos/{id}\" (id id) from photo_file(id => :id) as picture;",
        "download \"/photos/{id}\" (id id) from photo_file(id => :id) as;",
        "download \"/photos/{id}\" (id id) from photo_file(id => :id) image;",
    ] {
        let res = check(&app(decl, "<a href=\"/x\">x</a>"));
        let e = res.errors.first().unwrap_or_else(|| panic!("{decl}"));
        assert_eq!(e.code, "E0101", "{decl}: {:#?}", res.errors);
        assert!(e.line > 0 && !e.fix.is_empty(), "{e:?}");
    }
    // Le mot `image` n'est pas réservé : une colonne ou une vue le portent.
    program(
        "table images (id id primary key, image text not null);
view image(id id) returns one as select i.image from images i where i.id = :id;
policy image: authenticated;",
        "",
    );
}
