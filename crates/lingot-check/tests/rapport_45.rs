//! Rapport n° 45 (8 décembre 2026, D8) : `[uploads] max_request_bytes`
//! redevient une borne dure. Une action qui réduit une image doit pouvoir
//! recevoir son formulaire entier sous cette borne ; sinon E0130 sur la clé
//! fautive, avec la valeur qui convient.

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
page \"/login\" () render \"login.html\";
";

const ONE_IMAGE: &str = "
action publish(body text, photo file as image(1600) = null) as
begin
  insert into posts (body, photo) values (:body, :photo);
end;
policy publish: authenticated;
";

const TWO_IMAGES: &str = "
action publish(body text, photo file as image(1600) = null, scan file as image(800) = null) as
begin
  insert into posts (body, photo, scan) values (:body, :photo, :scan);
end;
policy publish: authenticated;
";

const NO_IMAGE: &str = "
action publish(body text, photo file = null, scan file = null) as
begin
  insert into posts (body, photo, scan) values (:body, :photo, :scan);
end;
policy publish: authenticated;
";

fn errors(source: &str, uploads: &str) -> Vec<(&'static str, String, String, u32)> {
    let res = check(&SourceSet {
        toml: Some(format!("{TOML}[uploads]\n{uploads}\n")),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{source}"))],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        ..Default::default()
    });
    res.errors
        .iter()
        .map(|e| (e.code, e.message.clone(), e.fix.clone(), e.line))
        .collect()
}

#[test]
fn an_image_form_must_fit_under_the_hard_bound() {
    // 64 Mio d'image, borne par défaut de 32 Mio : refusé, la clé désignée,
    // la valeur juste proposée (65 Mio).
    let got = errors(ONE_IMAGE, "max_image_input_bytes = 67108864");
    assert_eq!(got.len(), 1, "{got:?}");
    let (code, msg, fix, line) = &got[0];
    assert_eq!(*code, "E0130");
    assert!(
        msg.contains("action `publish`") && msg.contains("max_request_bytes"),
        "{msg}"
    );
    assert!(fix.contains("max_request_bytes = 68157440"), "{fix}");
    assert_eq!(*line, 10, "the line of `max_image_input_bytes`");
    // Avec la borne relevée : admis. Juste à la borne : admis.
    assert!(
        errors(
            ONE_IMAGE,
            "max_image_input_bytes = 67108864\nmax_request_bytes = 68157440"
        )
        .is_empty()
    );
    assert!(errors(ONE_IMAGE, "max_image_input_bytes = 33488896").is_empty());
    let got = errors(ONE_IMAGE, "max_image_input_bytes = 33488897");
    assert_eq!(got.len(), 1, "{got:?}");
    // La clé `max_request_bytes` écrite : c'est elle qui est désignée.
    let got = errors(ONE_IMAGE, "max_request_bytes = 4194304");
    assert_eq!((got[0].0, got[0].3), ("E0130", 10), "{got:?}");
    assert!(got[0].2.contains("max_request_bytes = 17825792"), "{}", got[0].2);
}

/// Deux images de 16 Mio (le défaut) : 32 Mio et 64 Kio, plus que la borne
/// par défaut.
#[test]
fn every_file_of_the_action_counts() {
    let got = errors(TWO_IMAGES, "");
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].1.contains("33619968"), "{}", got[0].1);
    assert!(errors(TWO_IMAGES, "max_request_bytes = 34603008").is_empty());
}

/// Sans image à réduire, rien ne change : la borne du formulaire reste
/// celle de `max_file_bytes`, et la borne dure peut être plus basse.
#[test]
fn actions_without_images_are_not_concerned() {
    assert!(errors(NO_IMAGE, "max_request_bytes = 1048576").is_empty());
    assert!(errors(NO_IMAGE, "max_image_input_bytes = 67108864").is_empty());
}
