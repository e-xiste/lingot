//! Section `[monitor.alerts]` (8 décembre 2026) : facultative, lue et
//! contrôlée par `lingot check` ; la supervision elle-même n'a aucune
//! configuration.

use lingot_check::{SourceSet, check};

const PLAIN: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n";

fn src(toml: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![(
            "app.lingot".into(),
            "page \"/login\" () render \"login.html\";".into(),
        )],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>".into(),
        )],
        ..Default::default()
    }
}

fn errors(extra: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&src(&format!("{PLAIN}{extra}")));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty(), "{e:?}");
        assert!(e.line > 0 && e.column > 0, "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code, e.message.clone(), e.fix.clone()))
        .collect()
}

#[test]
fn without_the_section_nothing_is_configured() {
    let res = check(&src(PLAIN));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    assert!(res.program.unwrap().config.monitor_alerts.is_none());
}

#[test]
fn a_complete_section_is_read() {
    let res = check(&src(&format!(
        "{PLAIN}[monitor.alerts]\nwebhook = \"https://hooks.example.com/services/abc\"\nsecret = \"ALERT_HOOK\"\nerror_rate_percent = 5\np95_ms = 800\njobs_pending = 1000\n"
    )));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let program = res.program.unwrap();
    let a = program.config.monitor_alerts.clone().unwrap();
    assert!(a.https);
    assert_eq!(a.host, "hooks.example.com");
    assert_eq!(a.port, 443);
    assert_eq!(a.path, "/services/abc");
    assert_eq!(a.secret.as_deref(), Some("ALERT_HOOK"));
    assert_eq!(
        (a.error_rate_percent, a.p95_ms, a.jobs_pending),
        (Some(5), Some(800), Some(1000))
    );
    // Le secret est un secret déclaré comme les autres (`LINGOT_SECRET_*`).
    assert!(program.secret_names().contains(&"ALERT_HOOK"));
}

#[test]
fn a_bad_section_is_refused_with_a_fix() {
    // Ni adresse ni seuil.
    let e = errors("[monitor.alerts]\np95_ms = 500\n");
    assert!(e.iter().any(|(_, m, _)| m.contains("no `webhook`")), "{e:?}");
    let e = errors("[monitor.alerts]\nwebhook = \"https://h.example.com/x\"\n");
    assert!(e.iter().any(|(_, m, _)| m.contains("no threshold")), "{e:?}");
    // Bornes et formes.
    for bad in [
        "error_rate_percent = 0",
        "error_rate_percent = 101",
        "p95_ms = 0",
        "jobs_pending = -1",
        "secret = \"lower\"",
        "colour = \"red\"",
    ] {
        let e = errors(&format!(
            "[monitor.alerts]\nwebhook = \"https://h.example.com/x\"\np95_ms = 500\n{bad}\n"
        ));
        assert!(!e.is_empty(), "{bad} accepted");
    }
    // Une adresse qui n'est pas une URL http(s).
    let e = errors("[monitor.alerts]\nwebhook = \"ftp://h.example.com/x\"\np95_ms = 500\n");
    assert!(!e.is_empty());
    // `[monitor]` seul n'existe pas : la correction le dit.
    let e = errors("[monitor]\nenabled = true\n");
    assert!(
        e.iter()
            .any(|(_, _, f)| f.contains("monitor.alerts") || f.contains("no configuration")),
        "{e:?}"
    );
}
