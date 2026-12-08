//! Connexion par un fournisseur d'identité : sections `[oidc.<nom>]` de
//! `lingot.toml` et liens de connexion des gabarits (E0514). Chaque refus
//! dit quoi écrire.

use lingot_check::{SourceSet, check};

const BASE: &str = "name = \"app\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/app.redb\"\n";

const GOOGLE: &str = "[oidc.google]\nissuer = \"https://accounts.google.com\"\nclient_id = \"123.apps.example\"\nclient_secret = \"GOOGLE_CLIENT\"\nredirect_uri = \"https://app.example.com/_lingot/oidc/google/callback\"\n";

fn run(toml: &str, login: &str) -> lingot_check::Checked {
    check(&SourceSet {
        toml: Some(toml.to_string()),
        files: vec![(
            "app.lingot".into(),
            "page \"/login\" () render \"login.html\";\n".into(),
        )],
        templates: vec![("login.html".into(), login.into())],
        ..Default::default()
    })
}

fn errors(toml: &str, login: &str) -> Vec<(String, String, String)> {
    run(toml, login)
        .errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

#[test]
fn a_declared_provider_is_read_and_its_link_compiles() {
    let toml = format!("{BASE}{GOOGLE}");
    let link = "<a href=\"/_lingot/oidc/google/start\">Google</a><a href=\"/_lingot/oidc/google/start?then=/x/{{request.path}}\">Back</a>";
    let c = run(&toml, link);
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    let p = c.program.unwrap();
    let o = &p.config.oidc[0];
    assert_eq!(o.name, "google");
    assert_eq!(o.issuer, "https://accounts.google.com");
    assert_eq!(o.secret, "GOOGLE_CLIENT");
    assert_eq!(o.scopes, ["openid", "email"]);
    assert!(!o.allow_http);
    // Le secret du client se lit comme celui d'un effet.
    assert_eq!(p.secret_names(), ["GOOGLE_CLIENT"]);
    // `lingot access` le liste parmi les réglages de sécurité, avec le nom
    // de la variable du secret.
    let s = lingot_check::report::settings(&p);
    let oidc = s.iter().find(|s| s.name == "[oidc]").expect("an [oidc] setting");
    assert!(
        oidc.value.contains("\"secret_env\":\"LINGOT_SECRET_GOOGLE_CLIENT\""),
        "{}",
        oidc.value
    );
}

#[test]
fn a_link_to_an_unknown_provider_does_not_compile() {
    let e = errors(
        &format!("{BASE}{GOOGLE}"),
        "<a href=\"/_lingot/oidc/github/start\">x</a>",
    );
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "E0514");
    assert!(e[0].1.contains("`github`"), "{e:?}");
    assert!(e[0].2.contains("`google`"), "{e:?}");
    let e = errors(BASE, "<a href=\"/_lingot/oidc/github/start\">x</a>");
    assert!(e[0].2.contains("[oidc.github]"), "{e:?}");
    // Un chemin interpolé, ou autre que `start`.
    for bad in [
        "<a href=\"/_lingot/oidc/{{request.path}}/start\">x</a>",
        "<a href=\"/_lingot/oidc/google/callback\">x</a>",
        "<a href=\"/_lingot/oidc/google/start{{request.path}}\">x</a>",
    ] {
        let e = errors(&format!("{BASE}{GOOGLE}"), bad);
        assert_eq!(
            e.iter().map(|e| e.0.as_str()).collect::<Vec<_>>(),
            ["E0514"],
            "{bad}: {e:?}"
        );
    }
}

#[test]
fn a_provider_section_is_complete_and_safe() {
    let cases: &[(&str, &str)] = &[
        // Clé manquante.
        (
            "[oidc.google]\nissuer = \"https://accounts.google.com\"\nclient_id = \"x\"\nclient_secret = \"G\"\n",
            "has no `redirect_uri`",
        ),
        // Le secret en clair à la place de son nom.
        ("[oidc.google]\nclient_secret = \"gOcSpX-abc\"\n", "must name a secret"),
        // `http://` hors de la boucle locale, même avec `allow_http`.
        (
            "[oidc.google]\nissuer = \"http://accounts.example.com\"\nclient_id = \"x\"\nclient_secret = \"G\"\nredirect_uri = \"https://a.example/_lingot/oidc/google/callback\"\nallow_http = true\n",
            "outside the local machine",
        ),
        // `http://` local sans `allow_http`.
        (
            "[oidc.google]\nissuer = \"http://127.0.0.1:9000\"\nclient_id = \"x\"\nclient_secret = \"G\"\nredirect_uri = \"https://a.example/_lingot/oidc/google/callback\"\n",
            "add `allow_http = true`",
        ),
        // Retour qui n'est pas la route du fournisseur.
        (
            "[oidc.google]\nissuer = \"https://accounts.google.com\"\nclient_id = \"x\"\nclient_secret = \"G\"\nredirect_uri = \"https://a.example/auth/callback\"\n",
            "whose path is `/_lingot/oidc/google/callback`",
        ),
        // Portées sans `email`.
        ("[oidc.google]\nscopes = \"openid profile\"\n", "`openid` and `email`"),
        ("[oidc.Google]\n", "lowercase identifier"),
        ("[oidc.google]\ncolour = \"red\"\n", "unknown key `colour`"),
        (
            "[oidc.google]\nissuer = \"https://accounts.google.com\"\nclient_id = \"x\"\nclient_secret = \"G\"\nredirect_uri = \"https://a.example/_lingot/oidc/google/callback\"\nallow_http = true\n",
            "remove `allow_http`",
        ),
    ];
    for (section, wanted) in cases {
        let e = errors(&format!("{BASE}{section}"), "");
        assert!(
            e.iter()
                .any(|(code, msg, fix)| code == "E0130" && (msg.contains(wanted) || fix.contains(wanted))),
            "{section}: {e:?}"
        );
        assert!(e.iter().all(|(_, _, fix)| !fix.is_empty()), "{e:?}");
    }
    // Deux sections du même nom.
    let e = errors(&format!("{BASE}{GOOGLE}{GOOGLE}"), "");
    assert!(e.iter().any(|(_, m, _)| m.contains("appears twice")), "{e:?}");
    // Un fournisseur local d'essai, explicitement admis.
    let local = "[oidc.dev]\nissuer = \"http://127.0.0.1:9000\"\nclient_id = \"x\"\nclient_secret = \"DEV\"\nredirect_uri = \"http://localhost:8080/_lingot/oidc/dev/callback\"\nallow_http = true\nscopes = \"openid email profile email\"\n";
    let c = run(&format!("{BASE}{local}"), "");
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    assert_eq!(c.program.unwrap().config.oidc[0].scopes, ["openid", "email", "profile"]);
}
