//! Alertes simples (`[monitor.alerts]`) : un webhook prévenu quand un seuil
//! est franchi, puis quand il ne l'est plus.
//!
//! Jugées à chaque minute close, sur les séries :
//! - `error_rate_percent` : part des réponses 5xx sur les 5 dernières
//!   minutes (20 requêtes au moins) ;
//! - `p95_ms` : p95 d'une route sur la dernière minute (10 requêtes au
//!   moins), route par route, hors routes du serveur (supervision,
//!   `/_lingot/jobs`, santé, mode `dev`) et « (no route) » : consulter le
//!   journal ne déclenche pas d'alerte (rapport n° 42). Elles restent dans
//!   les mesures ;
//! - `jobs_pending` : appels sortants et travaux par lots en attente.
//!
//! Anti-rebond : une alerte part après `STREAK` jugements consécutifs au
//! delà du seuil, et sa fin après `STREAK` jugements consécutifs en deçà.
//! Un seul message par changement d'état. Le corps ne porte ni URL, ni
//! paramètre, ni donnée : le nom de l'application, de l'alerte, de la route
//! déclarée, la valeur et le seuil. L'envoi passe par le client des appels
//! sortants (TLS vérifié) ; le secret vient de `LINGOT_SECRET_<NOM>` et
//! part en `Authorization: Bearer`. Un échec est écrit au journal, sans
//! nouvel essai.

use super::journal::{EntryKind, Level};
use super::series::{self, Series};
use crate::app::App;
use lingot_check::ir::{Method, MonitorAlerts};
use lingot_syntax::diag::json_str;
use std::sync::Arc;
use std::time::Duration;

pub const STREAK: u32 = 3;
const MIN_REQUESTS_RATE: u64 = 20;
const MIN_REQUESTS_P95: u64 = 10;

/// État d'une alerte : (clé, en cours, jugements consécutifs contraires).
#[derive(Default)]
pub struct State {
    alerts: Vec<(String, bool, u32)>,
}

/// Une alerte qui change d'état.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub alert: &'static str,
    pub route: String,
    pub firing: bool,
    pub value: u64,
    pub threshold: u64,
}

impl State {
    /// Note un jugement ; rend `true` si l'alerte change d'état.
    fn judge(&mut self, key: &str, over: bool) -> bool {
        let i = match self.alerts.iter().position(|a| a.0 == key) {
            Some(i) => i,
            None => {
                if !over {
                    return false;
                }
                self.alerts.push((key.to_string(), false, 0));
                self.alerts.len() - 1
            }
        };
        let a = &mut self.alerts[i];
        if over != a.1 {
            a.2 += 1;
        } else {
            a.2 = 0;
        }
        if a.2 >= STREAK {
            a.1 = over;
            a.2 = 0;
            if !over {
                self.alerts.swap_remove(i);
            }
            return true;
        }
        false
    }
}

/// Juge les seuils sur la dernière minute close `last`.
pub fn evaluate(cfg: &MonitorAlerts, s: &Series, last: u64, jobs: u64, state: &mut State) -> Vec<Change> {
    let mut out = Vec::new();
    let minute = &s.global[1];
    if let Some(t) = cfg.error_rate_percent {
        let w = minute.window(last, 5);
        let (req, err) = w
            .iter()
            .flat_map(|(_, v)| v)
            .fold((0, 0), |(r, e), v| (r + v[series::REQUESTS], e + v[series::ERRORS_5XX]));
        let pct = if req > 0 { err * 100 / req } else { 0 };
        let over = req >= MIN_REQUESTS_RATE && pct >= u64::from(t);
        if state.judge("error_rate", over) {
            out.push(Change {
                alert: "error_rate",
                route: String::new(),
                firing: over,
                value: pct,
                threshold: u64::from(t),
            });
        }
    }
    if let Some(t) = cfg.p95_ms {
        for r in s.routes.iter().filter(|r| judged(r.kind, &r.name)) {
            let v = r.rings[0].get(last).copied().unwrap_or_default();
            let p95_ms = v[4] / 1000;
            let over = v[0] >= MIN_REQUESTS_P95 && p95_ms >= t;
            if state.judge(&format!("p95\0{}", r.name), over) {
                out.push(Change {
                    alert: "p95",
                    route: r.name.clone(),
                    firing: over,
                    value: p95_ms,
                    threshold: t,
                });
            }
        }
    }
    if let Some(t) = cfg.jobs_pending
        && state.judge("jobs_pending", jobs >= t)
    {
        out.push(Change {
            alert: "jobs_pending",
            route: String::new(),
            firing: jobs >= t,
            value: jobs,
            threshold: t,
        });
    }
    out
}

/// La route est-elle jugée par l'alerte `p95` ? Non pour « (no route) »
/// et les routes du serveur, sauf la connexion par un fournisseur
/// d'identité, que les comptes de l'application empruntent.
pub fn judged(kind: crate::monitor::Kind, name: &str) -> bool {
    use crate::monitor::Kind;
    match kind {
        Kind::Unmatched => false,
        Kind::Lingot => name.starts_with("GET /_lingot/oidc/"),
        _ => true,
    }
}

/// Le corps JSON envoyé au webhook.
pub fn body(app_name: &str, c: &Change, at: &str) -> String {
    format!(
        "{{\"app\":{},\"alert\":\"{}\",\"state\":\"{}\",\"route\":{},\"value\":{},\"threshold\":{},\"at\":{}}}",
        json_str(app_name),
        c.alert,
        if c.firing { "firing" } else { "resolved" },
        if c.route.is_empty() {
            "null".to_string()
        } else {
            json_str(&c.route)
        },
        c.value,
        c.threshold,
        json_str(at)
    )
}

/// Écrit le changement au journal et l'envoie au webhook, sans attendre.
pub fn notify(app: &Arc<App>, cfg: &MonitorAlerts, c: Change) {
    let live = app.live();
    let mut at = String::new();
    lingot_store::value::write_text(
        &lingot_store::value::Value::Ts(lingot_store::value::now_micros()),
        lingot_store::value::ColType::Timestamp,
        &[],
        &mut at,
    );
    let text = body(&live.program.config.name, &c, &at);
    let state = if c.firing { "firing" } else { "resolved" };
    app.monitor.journal.event(
        if c.firing { Level::Warn } else { Level::Info },
        EntryKind::Server,
        if c.route.is_empty() { "alert" } else { &c.route },
        c.alert,
        &format!("alert {} {state}: {} (threshold {})", c.alert, c.value, c.threshold),
    );
    let mut headers = Vec::new();
    if let Some(name) = &cfg.secret {
        match live.secret(name) {
            Some(v) => headers.push(("authorization".to_string(), format!("Bearer {v}"))),
            // `lingot serve` ne démarre pas sans ce secret ; en `dev`, le
            // manque est dit, pas tu.
            None => {
                let why = format!("secret {}{name} is not set", lingot_check::ir::SECRET_ENV_PREFIX);
                eprintln!("lingot: monitor alert not delivered: {why}");
                app.monitor
                    .journal
                    .event(Level::Warn, EntryKind::Server, "alert", "alert_not_delivered", &why);
                return;
            }
        }
    }
    let out = lingot_exec::effects::Outgoing {
        method: Method::Post,
        https: cfg.https,
        host: cfg.host.clone(),
        port: cfg.port,
        target: cfg.path.clone(),
        headers,
        body: Some(text.into_bytes()),
    };
    let app = app.clone();
    tokio::spawn(async move {
        let client = crate::client::Client::new();
        let id = app.monitor.journal.request_id();
        let res = client.call(&out, id, Duration::from_secs(10)).await;
        let failed = match res {
            Ok(a) if (200..300).contains(&a.status) => None,
            Ok(a) => Some(format!("webhook answered {}", a.status)),
            Err(why) => Some(format!("webhook unreachable: {why}")),
        };
        if let Some(why) = failed {
            eprintln!("lingot: monitor alert not delivered: {why}");
            app.monitor
                .journal
                .event(Level::Warn, EntryKind::Server, "alert", "alert_not_delivered", &why);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::series::{G, R, RouteSeries};

    fn cfg() -> MonitorAlerts {
        MonitorAlerts {
            webhook: "https://hooks.example.com/x".into(),
            https: true,
            host: "hooks.example.com".into(),
            port: 443,
            path: "/x".into(),
            secret: None,
            error_rate_percent: Some(5),
            p95_ms: Some(500),
            jobs_pending: Some(100),
        }
    }

    #[test]
    fn an_alert_fires_after_three_minutes_and_resolves_after_three_more() {
        let mut s = Series::empty();
        let mut route = RouteSeries::new("GET /slow".into(), crate::monitor::Kind::Page);
        let mut state = State::default();
        let mut changes = Vec::new();
        for m in 100..112u64 {
            let bad = (100..106).contains(&m);
            let mut v = [0u64; G];
            v[series::REQUESTS] = 100;
            v[series::ERRORS_5XX] = if bad { 10 } else { 0 };
            s.global[1].put(m, v);
            let mut r = [0u64; R];
            r[0] = 50;
            r[4] = if bad { 900_000 } else { 1_000 };
            route.rings[0].put(m, r);
            s.routes = vec![route.clone()];
            for c in evaluate(&cfg(), &s, m, if bad { 500 } else { 0 }, &mut state) {
                changes.push((m, c.alert, c.firing));
            }
        }
        // p95 et file : trois minutes au-delà, puis trois en deçà. Le taux
        // d'erreurs porte sur cinq minutes : il tarde davantage à retomber.
        assert!(changes.contains(&(102, "p95", true)));
        assert!(changes.contains(&(102, "jobs_pending", true)));
        assert!(changes.contains(&(102, "error_rate", true)));
        assert!(changes.contains(&(108, "p95", false)));
        assert!(changes.contains(&(108, "jobs_pending", false)));
        assert!(changes.iter().any(|c| c.1 == "error_rate" && !c.2));
        assert_eq!(changes.len(), 6, "{changes:?}");
    }

    /// Rapport n° 42, défaut 13 : une page de supervision lente (une
    /// recherche dans le journal) ne déclenche pas d'alerte p95 ; une
    /// route de l'application, si.
    #[test]
    fn server_routes_do_not_raise_p95_alerts() {
        use crate::monitor::Kind;
        let mut s = Series::empty();
        let mut state = State::default();
        let slow = |name: &str, kind| {
            let mut r = RouteSeries::new(name.into(), kind);
            let mut v = [0u64; R];
            v[0] = 50;
            v[4] = 900_000;
            for m in 100..104u64 {
                r.rings[0].put(m, v);
            }
            r
        };
        s.routes = vec![
            slow("GET /_lingot/monitor", Kind::Lingot),
            slow("/_lingot/jobs", Kind::Lingot),
            slow("(no route)", Kind::Unmatched),
            slow("GET /_lingot/oidc/idp/callback", Kind::Lingot),
            slow("GET /items/{id}", Kind::Page),
        ];
        let mut fired = Vec::new();
        for m in 100..104u64 {
            for c in evaluate(&cfg(), &s, m, 0, &mut state) {
                fired.push(c.route);
            }
        }
        fired.sort();
        assert_eq!(fired, ["GET /_lingot/oidc/idp/callback", "GET /items/{id}"]);
    }

    #[test]
    fn a_short_spike_does_not_fire() {
        let mut state = State::default();
        assert!(!state.judge("x", true));
        assert!(!state.judge("x", true));
        assert!(!state.judge("x", false));
        assert!(!state.judge("x", true));
        assert!(!state.judge("x", true));
        assert!(state.judge("x", true));
    }

    #[test]
    fn the_body_carries_no_value_of_the_application() {
        let c = Change {
            alert: "p95",
            route: "GET /items/{id}".into(),
            firing: true,
            value: 900,
            threshold: 500,
        };
        let b = body("shop", &c, "2026-12-08T10:00:00Z");
        assert_eq!(
            b,
            "{\"app\":\"shop\",\"alert\":\"p95\",\"state\":\"firing\",\"route\":\"GET /items/{id}\",\"value\":900,\"threshold\":500,\"at\":\"2026-12-08T10:00:00Z\"}"
        );
    }
}
