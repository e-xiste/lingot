//! Envois de fichiers, suite du 8 décembre 2026 : la borne dure
//! `[uploads] max_request_bytes`, et `expose` d'une action dont chaque
//! paramètre `file` est facultatif (E0603 sinon).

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

/// (code, message, correction, ligne) de chaque erreur.
fn errors(extra: &str, toml: &str) -> Vec<(&'static str, String, String, u32)> {
    let res = check(&app(extra, toml));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code, e.message.clone(), e.fix.clone(), e.line))
        .collect()
}

const PUBLISH: &str = "
action publish(body text, photo file = null, reply_to id = null) as
begin
  check file_size(:photo) is null or file_type(:photo) in ('png', 'jpeg', 'gif', 'webp') else 'not_an_image';
  let id = insert into posts (body, photo) values (:body, :photo) returning id;
  return :id as id;
end;
policy publish: authenticated;
";

#[test]
fn the_hard_bound_of_a_form_body_is_a_setting() {
    let p = check(&app("", TOML)).program.unwrap();
    assert_eq!(p.config.max_request_bytes, 32 << 20);
    let with = |line: &str| format!("{TOML}[uploads]\n{line}\n");
    for (line, want) in [
        ("max_request_bytes = 1048576", 1 << 20),
        ("max_request_bytes = 268435456", 256 << 20),
        ("max_request_bytes = 4194304", 4 << 20),
    ] {
        let p = check(&app("", &with(line))).program.unwrap();
        assert_eq!(p.config.max_request_bytes, want, "{line}");
    }
    for bad in [
        "max_request_bytes = 1048575",
        // Plafond relevé de 256 Mio à 4 Gio + 1 Mio le 10 décembre 2026
        // (magasin d'objets) : changement de règle délibéré.
        "max_request_bytes = 4296015873",
        "max_request_bytes = \"32MB\"",
        "max_request_bytes = -1",
        "max_request_bytes = 0",
    ] {
        let got = errors("", &with(bad));
        assert!(
            got.iter()
                .any(|e| e.0 == "E0130" && e.1.contains("max_request_bytes") && e.2.contains("33554432")),
            "{bad}: {got:?}"
        );
    }
    // Un écart au défaut paraît dans les réglages de `lingot access`.
    let p = check(&app("", &with("max_request_bytes = 4194304"))).program.unwrap();
    let s = lingot_check::report::settings(&p);
    assert!(
        s.iter()
            .any(|s| s.name == "[uploads] max_request_bytes" && s.value == "4194304" && s.default == "33554432"),
        "{s:?}"
    );
    let p = check(&app("", &with("max_request_bytes = 33554432"))).program.unwrap();
    assert!(lingot_check::report::settings(&p).is_empty());
}

#[test]
fn an_action_whose_files_are_optional_is_exposed() {
    let exposed = "expose action publish as post \"/api/posts\" status 201 returns post(id => id);";
    let res = check(&app(&format!("{PUBLISH}{exposed}"), TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(p.apis.len(), 1);
    let a = &p.actions[p.action("publish").unwrap()];
    assert_eq!(a.file_params(), 1);
    // Deux fichiers facultatifs : admis aussi.
    let two = "
action two(body text, photo file = null, scan file = null) as
begin
  insert into posts (body, photo, scan) values (:body, :photo, :scan);
end;
policy two: authenticated;
expose action two as post \"/api/two\";";
    let res = check(&app(two, TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn an_action_that_requires_a_file_is_not_exposed() {
    for (src, name) in [
        (
            "action attach(body text, photo file) as begin insert into posts (body, photo) values (:body, :photo); end;
policy attach: authenticated;
expose action attach as post \"/api/attach\";",
            "photo",
        ),
        // Un seul fichier obligatoire suffit, même avec un facultatif.
        (
            "action attach(body text, photo file = null, scan file) as begin insert into posts (body, photo, scan) values (:body, :photo, :scan); end;
policy attach: authenticated;
expose action attach as post \"/api/attach\";",
            "scan",
        ),
    ] {
        let got = errors(src, TOML);
        let e = got
            .iter()
            .find(|e| e.0 == "E0603")
            .unwrap_or_else(|| panic!("{src}\n-> {got:#?}"));
        assert_eq!(
            e.1,
            format!("action `attach` requires the file `{name}` and cannot be exposed")
        );
        assert!(e.2.contains(&format!("`{name} file = null`")), "{}", e.2);
        // La correction proposée compile.
        let fixed = src.replace(&format!("{name} file)"), &format!("{name} file = null)"));
        let fixed = fixed.replace(&format!("{name} file,"), &format!("{name} file = null,"));
        let res = check(&app(&fixed, TOML));
        assert!(res.errors.is_empty(), "{fixed}\n-> {:#?}", res.errors);
    }
    // Ni planifiée (E0604, inchangé), même si le fichier est facultatif.
    let got = errors(
        "action purge(doc file = null) as begin delete from posts; end; policy purge: operator; schedule purge every interval '1 hour';",
        &format!("{TOML}[operator]\ntoken_env = \"T\"\nheader = \"X-T\"\n"),
    );
    assert!(got.iter().any(|e| e.0 == "E0604"), "{got:#?}");
}
