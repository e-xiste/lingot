//! `photo file as image(n)` : la déclaration d'une image réduite à l'envoi,
//! et le réglage `[uploads] max_image_input_bytes` (8 décembre 2026).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"fil\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n";

const SOURCE: &str = "
table posts (
  id id primary key,
  author id not null default session.user_id references auth_user(id) on delete cascade,
  body text not null,
  photo file,
  scan file
);
table image (id id primary key, image text not null);
view post(id id) returns one as
  select p.id, p.body from posts p where p.id = :id and p.author = session.user_id;
policy post: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () authenticated render \"home.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str, toml: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{extra}"))],
        templates: vec![
            ("login.html".into(), LOGIN.into()),
            ("home.html".into(), "<p>home</p>".into()),
        ],
        ..Default::default()
    }
}

fn errors(extra: &str, toml: &str) -> Vec<(&'static str, String, String, u32, u32)> {
    let res = check(&app(extra, toml));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code, e.message.clone(), e.fix.clone(), e.line, e.column))
        .collect()
}

const PUBLISH: &str = "
action publish(body text, photo file as image(1600) = null, scan file = null) as
begin
  let id = insert into posts (body, photo, scan) values (:body, :photo, :scan) returning id;
  return :id as id;
end;
policy publish: authenticated;
expose action publish as post \"/api/posts\" status 201 returns post(id => id);
";

#[test]
fn a_file_parameter_declares_its_reduction() {
    let res = check(&app(PUBLISH, TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let a = &p.actions[p.action("publish").unwrap()];
    // Seule `photo` est réduite ; `scan` reste un fichier reçu tel quel.
    assert_eq!(a.images, vec![(1, 1600)]);
    assert_eq!(a.image_side(1), Some(1600));
    assert_eq!(a.image_side(2), None);
    // Lingot rend `not_an_image` pour une image illisible, en plus des
    // codes des fichiers ; le code n'est pas répété si l'action l'écrit.
    for code in ["file_too_large", "file_empty", "not_an_image"] {
        assert_eq!(a.error_codes.iter().filter(|c| *c == code).count(), 1, "{code}");
    }
    let checked = "
action avatar(pic file as image(256)) as
begin
  check file_type(:pic) in ('png', 'jpeg') else 'not_an_image';
  insert into posts (body, photo) values ('avatar', :pic);
end;
policy avatar: authenticated;";
    let p = check(&app(checked, TOML)).program.unwrap();
    let a = &p.actions[p.action("avatar").unwrap()];
    assert_eq!(a.images, vec![(0, 256)]);
    assert_eq!(a.error_codes.iter().filter(|c| *c == "not_an_image").count(), 1);
    // `image` reste un nom libre : table, colonne.
    assert!(p.schema.tables.iter().any(|t| t.name == "image"));
}

#[test]
fn bounds_and_misplaced_forms_are_refused_with_a_fix() {
    let action = |param: &str| {
        format!("action a({param}) as begin insert into posts (body) values ('x'); end;\npolicy a: authenticated;")
    };
    for (param, needle) in [
        ("photo file as image(15)", "is not a side"),
        ("photo file as image(4097)", "is not a side"),
        ("photo file as image(0)", "is not a side"),
        ("photo file as image", "expected `(`"),
        ("photo file as image()", "expected a side in pixels"),
        ("photo file as image(1600, 1200)", "expected `)`"),
        ("photo file as picture(1600)", "expected `image(n)`"),
        ("photo text as image(1600)", "follows a `file` parameter"),
        ("photo file as image('1600')", "expected a side in pixels"),
    ] {
        let got = errors(&action(param), TOML);
        let e = got
            .iter()
            .find(|e| e.0 == "E0101")
            .unwrap_or_else(|| panic!("{param}: {got:?}"));
        assert!(e.1.contains(needle), "{param}: {e:?}");
        assert!(e.2.contains("as image(1600)"), "{param}: {e:?}");
    }
    // La correction compile.
    let fixed = "action a(photo file as image(1600) = null) as begin insert into posts (body, photo) values ('x', :photo); end;\npolicy a: authenticated;";
    assert!(errors(fixed, TOML).is_empty());
    // Bornes : 16 et 4096 admis.
    for side in [16, 4096] {
        let ok = format!(
            "action a(photo file as image({side})) as begin insert into posts (body, photo) values ('x', :photo); end;\npolicy a: authenticated;"
        );
        assert!(errors(&ok, TOML).is_empty(), "{side}");
    }
    // Un `file` n'est le paramètre ni d'une vue ni d'une page : E0219, comme
    // sans `as image`.
    let view = "view v(photo file as image(64)) as select p.id from posts p where p.author = session.user_id order by p.id limit 5;\npolicy v: authenticated;";
    assert!(
        errors(view, TOML).iter().any(|e| e.0 == "E0219"),
        "{:?}",
        errors(view, TOML)
    );
}

#[test]
fn the_input_bound_of_an_image_is_a_setting() {
    let p = check(&app("", TOML)).program.unwrap();
    assert_eq!(p.config.max_image_input_bytes, 16 << 20);
    let with = |line: &str| format!("{TOML}[uploads]\n{line}\n");
    for (line, want) in [
        ("max_image_input_bytes = 1", 1),
        ("max_image_input_bytes = 12582912", 12 << 20),
        ("max_image_input_bytes = 67108864", 64 << 20),
    ] {
        let p = check(&app("", &with(line))).program.unwrap();
        assert_eq!(p.config.max_image_input_bytes, want, "{line}");
    }
    for bad in [
        "max_image_input_bytes = 0",
        "max_image_input_bytes = 67108865",
        "max_image_input_bytes = \"12MB\"",
    ] {
        let got = errors("", &with(bad));
        assert!(
            got.iter()
                .any(|e| e.0 == "E0130" && e.1.contains("max_image_input_bytes") && e.2.contains("16777216")),
            "{bad}: {got:?}"
        );
    }
    let p = check(&app("", &with("max_image_input_bytes = 12582912")))
        .program
        .unwrap();
    let s = lingot_check::report::settings(&p);
    assert!(
        s.iter()
            .any(|s| s.name == "[uploads] max_image_input_bytes" && s.value == "12582912" && s.default == "16777216"),
        "{s:?}"
    );
}
