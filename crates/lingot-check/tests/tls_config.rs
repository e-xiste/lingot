//! `[server] tls_cert`, `tls_key`, `http_redirect_port`, `hsts_max_age`,
//! `acme_webroot` (TLS natif, 9 décembre 2026) : lues, et refusées (E0130,
//! avec une correction) quand elles ne vont pas ensemble.

use lingot_check::{SourceSet, check};

fn app(server: &str) -> SourceSet {
    let toml = format!(
        "name = \"tls\"\n[server]\nport = 443\n{server}\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/app.redb\"\n"
    );
    SourceSet {
        toml: Some(toml),
        files: vec![(
            "app.lingot".into(),
            "page \"/login\" () render \"login.html\";\n".into(),
        )],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

const PAIR: &str = "tls_cert = \"/etc/lingot/fullchain.pem\"\ntls_key = \"/etc/lingot/privkey.pem\"";

#[test]
fn without_the_keys_lingot_serves_plain_http() {
    let res = check(&app(""));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    assert_eq!(res.program.unwrap().config.tls, None);
}

#[test]
fn the_keys_are_read_with_their_defaults() {
    let res = check(&app(PAIR));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let tls = res.program.unwrap().config.tls.unwrap();
    assert_eq!(tls.cert, "/etc/lingot/fullchain.pem");
    assert_eq!(tls.key, "/etc/lingot/privkey.pem");
    assert_eq!(tls.redirect_port, None);
    assert_eq!(tls.hsts_max_age, 31_536_000, "one year by default");
    assert_eq!(tls.acme_webroot, None);

    let res = check(&app(&format!(
        "{PAIR}\nhttp_redirect_port = 80\nhsts_max_age = 0\nacme_webroot = \"/var/lib/lingot/acme\""
    )));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let tls = res.program.unwrap().config.tls.unwrap();
    assert_eq!(tls.redirect_port, Some(80));
    assert_eq!(tls.hsts_max_age, 0);
    assert_eq!(tls.acme_webroot.as_deref(), Some("/var/lib/lingot/acme"));
}

#[test]
fn keys_that_do_not_go_together_are_refused_with_a_fix() {
    for (server, says) in [
        ("tls_cert = \"/c.pem\"", "`tls_cert` and `tls_key` go together"),
        ("tls_key = \"/k.pem\"", "`tls_cert` and `tls_key` go together"),
        (
            "http_redirect_port = 80",
            "`http_redirect_port` needs `tls_cert` and `tls_key`",
        ),
        ("hsts_max_age = 10", "`hsts_max_age` needs `tls_cert` and `tls_key`"),
        ("acme_webroot = \"/a\"", "`acme_webroot` needs `tls_cert` and `tls_key`"),
        (
            &format!("{PAIR}\nhttp_redirect_port = 443"),
            "`http_redirect_port` is the HTTPS `port`",
        ),
        (
            &format!("{PAIR}\nacme_webroot = \"/a\""),
            "`acme_webroot` needs `http_redirect_port`",
        ),
        (
            &format!("{PAIR}\nhsts_max_age = 63072001"),
            "`hsts_max_age` must be a number of seconds",
        ),
        (
            &format!("{PAIR}\nhttp_redirect_port = 0"),
            "`http_redirect_port` must be a number",
        ),
        (
            "tls_cert = /c.pem\ntls_key = \"/k.pem\"",
            "`tls_cert` must be a quoted file path",
        ),
        (
            "tls_cert = \"\"\ntls_key = \"/k.pem\"",
            "`tls_cert` must be a quoted file path",
        ),
    ] {
        let res = check(&app(server));
        assert_eq!(res.errors.len(), 1, "{server}: {:#?}", res.errors);
        let e = &res.errors[0];
        assert_eq!(e.code, "E0130", "{server}");
        assert!(e.message.contains(says), "{server}: {}", e.message);
        assert!(!e.fix.is_empty(), "{server}");
    }
}

#[test]
fn a_misspelt_key_is_pointed_to_its_neighbour() {
    let res = check(&app("tls_crt = \"/c.pem\""));
    let e = &res.errors[0];
    assert!(e.fix.contains("did you mean `tls_cert`"), "{}", e.fix);
}
