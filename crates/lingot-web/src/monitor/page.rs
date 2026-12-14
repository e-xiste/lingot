//! Le tableau de bord (`/_lingot/monitor`), son journal
//! (`/_lingot/monitor/logs`) et ses mesures en JSON
//! (`/_lingot/monitor/json`, et `/_lingot/monitor.json` pour l'en-tête de
//! l'opérateur).
//!
//! HTML et CSS seulement : aucun script. Les graphiques sont des SVG rendus
//! ici ; une info-bulle native (`<title>`) donne la valeur de chaque
//! colonne. La page se recharge seule (`<meta http-equiv="refresh">`).
//!
//! Accès : jamais public. L'en-tête de l'opérateur (`[operator]`), ou le
//! cookie `lingot_monitor` obtenu par un ticket de `lingot monitor <app>`.
//! Sans l'un ni l'autre : la réponse d'une route inconnue. Politique de
//! contenu fermée : aucune source, la seule feuille de style admise est
//! celle de la page, par son empreinte.

use super::journal::{self, Filter};
use super::series::{self, G, Ring};
use super::{Monitor, hist};
use crate::app::{App, Live, Resp};
use crate::router::Target;
use crate::text::{cookie, esc_attr, esc_text, parse_pairs};
use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::header::{self, HeaderValue};
use hyper::{Request, Response, StatusCode};
use lingot_store::value::{ColType, Value, now_micros, write_text};
use lingot_syntax::diag::json_str;
use std::fmt::Write as _;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

/// Une recherche du journal s'arrête après ce délai (elle rend ce qu'elle a
/// trouvé et le dit).
pub const SEARCH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// Décide de l'accès, puis sert. `None` : pas d'accès, l'appelant répond
/// comme à une route inconnue.
pub async fn serve(
    app: &Arc<App>,
    live: &Arc<Live>,
    target: Target,
    req: &Request<Incoming>,
    conn: std::net::IpAddr,
) -> Option<Resp> {
    let headers = req.headers();
    let pairs = parse_pairs(req.uri().query().unwrap_or("")).unwrap_or_default();
    let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let key = app.monitor_key();
    let by_cookie = || {
        let raw = headers.get(header::COOKIE).map_or(&[][..], |v| v.as_bytes());
        cookie(raw, super::access::COOKIE).is_some_and(|c| app.monitor.access.session_ok(key, c))
    };
    // Le ticket d'un humain : `GET` (ou `HEAD`) ne le consomme jamais. Une
    // page demande de confirmer ; son formulaire `POST` fait l'échange.
    if target == Target::Monitor
        && let Some(ticket) = get("ticket")
    {
        if !app.monitor.access.ticket_ok(key, ticket) {
            return None;
        }
        if !exchange_allowed(headers, trusted_proto(&live.program.config), conn) {
            return Some(insecure_page());
        }
        return Some(ticket_page(ticket));
    }
    let allowed = app.is_operator(live, headers) || by_cookie();
    if !allowed {
        return None;
    }
    let range = Range::parse(get("range").unwrap_or("1h"));
    Some(match target {
        Target::MonitorJson => {
            let with_series = get("series") != Some("0");
            respond(StatusCode::OK, "application/json", json(app, live, range, with_series))
        }
        Target::MonitorLogs => {
            let filter = Filter::from_pairs(&pairs, now_micros());
            // La recherche lit des fichiers : hors des fils du serveur,
            // `SEARCHES` à la fois, `SEARCH_DEADLINE` au plus.
            let Ok(_slot) = app.monitor.searches.acquire().await else {
                return None;
            };
            let (a, l) = (app.clone(), live.clone());
            let body = tokio::task::spawn_blocking(move || logs_html(&a, &l, &filter))
                .await
                .unwrap_or_default();
            respond(StatusCode::OK, "text/html; charset=utf-8", body)
        }
        _ => respond(StatusCode::OK, "text/html; charset=utf-8", html(app, live, range)),
    })
}

/// `X-Forwarded-Proto` est-il cru ? Avec un mandataire déclaré
/// (`[server] proxies`), ou avec TLS natif : Lingot pose alors lui-même
/// `https` sur chaque requête reçue en TLS (9 décembre 2026).
fn trusted_proto(config: &lingot_check::ir::Config) -> bool {
    config.proxies > 0 || config.tls.is_some()
}

/// La requête peut-elle recevoir le cookie `Secure` ? `proxied` : la
/// configuration déclare un mandataire de confiance (`[server] proxies`),
/// seul cas où `X-Forwarded-Proto` est cru (rapport n° 44, B4). `conn` :
/// l'adresse de la connexion elle-même.
fn exchange_allowed(headers: &hyper::HeaderMap, proxied: bool, conn: std::net::IpAddr) -> bool {
    let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    super::access::exchange_allowed_on(h("host"), h("x-forwarded-proto"), proxied, conn)
}

/// `POST /_lingot/monitor` : échange le ticket du formulaire contre le
/// cookie du tableau de bord. `None` : ticket absent, faux, déjà servi ou
/// expiré, corps qui n'est pas un formulaire, ou requête venue d'un autre
/// site (rapport n° 44, B5) ; l'appelant répond comme à une route inconnue.
/// `client` : l'adresse du client (après les mandataires déclarés), notée
/// avec l'échange.
pub fn redeem(
    app: &App,
    headers: &hyper::HeaderMap,
    body: &[u8],
    proxied: bool,
    conn: std::net::IpAddr,
    client: std::net::IpAddr,
) -> Option<Resp> {
    let proxied = proxied || trusted_proto(&app.live().program.config);
    let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !super::access::form_body(h("content-type")) || !super::access::same_origin(headers) {
        return None;
    }
    let form = std::str::from_utf8(body).ok()?;
    let pairs = parse_pairs(form)?;
    let ticket = pairs.iter().find(|(k, _)| k == "ticket").map(|(_, v)| v.as_str())?;
    let key = app.monitor_key();
    if !app.monitor.access.ticket_ok(key, ticket) {
        return None;
    }
    // Le navigateur refuserait le cookie : le ticket reste valable.
    if !exchange_allowed(headers, proxied, conn) {
        return Some(insecure_page());
    }
    let session = app.monitor.access.redeem(key, ticket)?;
    // Qui a fait l'échange : un ticket qui a fui se reconnaît au journal.
    app.monitor.journal.event(
        super::journal::Level::Info,
        super::journal::EntryKind::Server,
        "POST /_lingot/monitor",
        "ticket_redeemed",
        &format!(
            "a dashboard ticket was exchanged for a 12 h session cookie by client {}, agent \"{}\"",
            super::access::client_block(client),
            super::access::agent(&String::from_utf8_lossy(
                headers.get(header::USER_AGENT).map_or(&[][..], |v| v.as_bytes())
            ))
        ),
    );
    let mut r = respond(StatusCode::SEE_OTHER, "text/html; charset=utf-8", String::new());
    r.headers_mut()
        .insert(header::LOCATION, HeaderValue::from_static("/_lingot/monitor"));
    if let Ok(v) = HeaderValue::from_str(&super::access::set_cookie(&session)) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    Some(r)
}

/// La page d'un ticket : un bouton, un formulaire `POST`, aucun script.
fn ticket_page(ticket: &str) -> Resp {
    let mut o = String::with_capacity(4096);
    head(&mut o, "Open the dashboard", None);
    o.push_str("<main><h2>Lingot monitor</h2><p>This link opens the dashboard once. Open it to set a session cookie for 12 hours; the link then stops working.</p><form method=\"post\" action=\"/_lingot/monitor\"><input type=\"hidden\" name=\"ticket\" value=\"");
    esc_attr(ticket, &mut o);
    o.push_str("\"><button>Open the dashboard</button></form></main></body></html>");
    respond(StatusCode::OK, "text/html; charset=utf-8", o)
}

/// La réponse à un ticket ouvert sur `http://` hors de la boucle locale :
/// le navigateur refuserait le cookie `Secure`. Le ticket n'est pas servi.
fn insecure_page() -> Resp {
    let mut o = String::with_capacity(2048);
    head(&mut o, "HTTPS needed", None);
    o.push_str("<main><h2>HTTPS needed</h2><p>The dashboard cookie is <code>Secure</code>: a browser drops it on plain <code>http://</code> outside localhost. The ticket was not used and stays valid until it expires.</p><p>Fix: open the link through an SSH tunnel (<code>ssh -L 8080:localhost:8080 &lt;server&gt;</code>, then <code>http://localhost:8080/...</code>), or behind your HTTPS proxy.</p></main></body></html>");
    respond(StatusCode::BAD_REQUEST, "text/html; charset=utf-8", o)
}

/// En-têtes de toute réponse de la supervision.
fn respond(status: StatusCode, ctype: &'static str, body: String) -> Resp {
    let mut r = Response::new(Full::new(Bytes::from(body)));
    *r.status_mut() = status;
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if let Ok(v) = HeaderValue::from_str(csp()) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    r
}

/// `Content-Security-Policy` : rien n'est chargé, aucun script ; seule la
/// feuille de style de la page, par son empreinte SHA-256.
pub fn csp() -> &'static str {
    static CSP: OnceLock<String> = OnceLock::new();
    CSP.get_or_init(|| {
        let digest = lingot_exec::auth::sha256(STYLE.as_bytes());
        format!(
            "default-src 'none'; style-src 'sha256-{}'; img-src 'none'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
            b64_std(&digest)
        )
    })
}

/// Base64 standard, avec remplissage (ce qu'attend une empreinte CSP).
fn b64_std(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Range {
    Hour,
    Day,
    Month,
}

impl Range {
    pub fn parse(s: &str) -> Range {
        match s {
            "24h" => Range::Day,
            "30d" => Range::Month,
            _ => Range::Hour,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Range::Hour => "1h",
            Range::Day => "24h",
            Range::Month => "30d",
        }
    }
    /// Résolution des séries du serveur.
    fn res(self) -> usize {
        match self {
            Range::Hour => 0,
            Range::Day => 1,
            Range::Month => 2,
        }
    }
    /// (anneau des routes, nombre de cases) pour la même fenêtre.
    fn route_window(self) -> (usize, usize) {
        match self {
            Range::Hour => (0, 60),
            Range::Day => (1, 24),
            Range::Month => (1, 168),
        }
    }
    fn refresh(self) -> u32 {
        match self {
            Range::Hour => 10,
            Range::Day => 60,
            Range::Month => 300,
        }
    }
}

fn ts(micros: i64) -> String {
    let mut s = String::new();
    write_text(&Value::Ts(micros), ColType::Timestamp, &[], &mut s);
    s
}

/// Un morceau d'une date mise en texte, sans jamais paniquer : une date
/// extrême (fichier `.monitor` forgé) donne un morceau vide ou tronqué.
fn part(s: &str, r: std::ops::Range<usize>) -> &str {
    s.get(r).unwrap_or("")
}

pub fn fmt_us(us: u64) -> String {
    if us < 1_000 {
        format!("{us} µs")
    } else if us < 1_000_000 {
        format!("{:.1} ms", us as f64 / 1e3)
    } else {
        format!("{:.2} s", us as f64 / 1e6)
    }
}

pub fn fmt_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

pub fn fmt_count(n: f64) -> String {
    if n >= 1e6 {
        format!("{:.1}M", n / 1e6)
    } else if n >= 1e4 {
        format!("{:.1}k", n / 1e3)
    } else if n >= 100.0 || n == n.trunc() {
        format!("{n:.0}")
    } else {
        format!("{n:.2}")
    }
}

/// Somme d'une valeur sur les `n` dernières cases closes.
fn sum_last(ring: &Ring<G>, last: u64, n: usize, i: usize) -> (u64, usize) {
    let w = ring.window(last, n);
    let present = w.iter().filter(|(_, v)| v.is_some()).count();
    (w.iter().flat_map(|(_, v)| v).map(|v| v[i]).sum(), present)
}

/// Ce que montre le tableau de bord, relevé sous le verrou des séries.
struct View {
    /// (début, valeurs) des cases de la fenêtre, de la plus ancienne.
    points: Vec<(u64, Option<[u64; G]>)>,
    step: u64,
    /// Dernière minute : requêtes, 5xx, p95, p99, écritures, commit p95.
    minute: Option<[u64; G]>,
    /// Cinq dernières minutes : requêtes et 5xx.
    five: (u64, u64),
    /// Par route (nom) : cases de la fenêtre.
    routes: Vec<(String, Vec<Option<[u64; series::R]>>)>,
    series_bytes: usize,
}

fn view(m: &Monitor, range: Range) -> View {
    let s = m.series.lock().unwrap_or_else(|p| p.into_inner());
    let secs = (now_micros() / 1_000_000) as u64;
    let r = range.res();
    let (step, cap) = series::RES[r];
    let last = s.last_closed(r, secs);
    let points = s.global.get(r).map(|g| g.window(last, cap)).unwrap_or_default();
    let mlast = s.last_closed(1, secs);
    let minute = s.global.get(1).and_then(|g| g.get(mlast).copied());
    let five = s.global.get(1).map_or((0, 0), |g| {
        (
            sum_last(g, mlast, 5, series::REQUESTS).0,
            sum_last(g, mlast, 5, series::ERRORS_5XX).0,
        )
    });
    let (ri, n) = range.route_window();
    let rstep = series::ROUTE_RES[ri].0;
    let rlast = (secs / rstep).saturating_sub(1);
    let routes = s
        .routes
        .iter()
        .map(|rs| {
            (
                rs.name.clone(),
                rs.rings[ri].window(rlast, n).into_iter().map(|(_, v)| v).collect(),
            )
        })
        .collect();
    View {
        points,
        step,
        minute,
        five,
        routes,
        series_bytes: s.bytes(),
    }
}

/// Mémoire tenue par la supervision, en octets (ordre de grandeur) :
/// séries, histogrammes des routes, erreurs et lentes.
fn memory_bytes(live: &Live, series_bytes: usize) -> usize {
    series_bytes
        + live.routes.list.len() * super::RouteStats::BYTES
        + super::ERRORS_KEEP * 400
        + super::SLOW_KEEP * 2 * 200
}

/// Les mesures en JSON (`/_lingot/monitor.json`, `lingot monitor --json`).
pub fn json(app: &App, live: &Live, range: Range, with_series: bool) -> String {
    let m = &app.monitor;
    let g = &m.gauges;
    let w = &m.writes;
    let v = view(m, range);
    let ld = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
    let mut o = String::with_capacity(16 * 1024);
    let _ = write!(
        o,
        "{{\"app\":{},\"version\":\"{}\",\"now\":{},\"started\":{},\"uptime_s\":{}",
        json_str(&live.program.config.name),
        env!("CARGO_PKG_VERSION"),
        json_str(&ts(now_micros())),
        json_str(&ts(m.started_at)),
        m.uptime_secs()
    );
    let _ = write!(
        o,
        ",\"process\":{{\"rss_bytes\":{},\"cpu_percent\":{:.1},\"threads\":{}}}",
        ld(&g.rss_bytes),
        ld(&g.cpu_permille) as f64 / 10.0,
        ld(&g.threads)
    );
    let _ = write!(
        o,
        ",\"store\":{{\"db_bytes\":{},\"cache_bytes\":{},\"sessions\":{}}},\"live_streams\":{}",
        ld(&g.db_bytes),
        crate::cache_bytes(),
        ld(&g.sessions),
        app.live_streams.load(Ordering::Relaxed)
    );
    let _ = write!(
        o,
        ",\"jobs\":{{\"effects\":{{\"pending\":{},\"done\":{},\"failed\":{},\"attempts\":{},\"retries\":{},\"failures\":{}}},\"batches\":{{\"pending\":{},\"done\":{},\"failed\":{}}},\"schedules\":{{\"runs\":{},\"failures\":{}}}}}",
        ld(&g.effects_pending),
        ld(&g.effects_done),
        ld(&g.effects_failed),
        ld(&m.effect_attempts),
        ld(&m.effect_retries),
        ld(&m.effect_failures),
        ld(&g.batches_pending),
        ld(&g.batches_done),
        ld(&g.batches_failed),
        app.schedule_runs.load(Ordering::Relaxed),
        app.schedule_failures.load(Ordering::Relaxed),
    );
    let ch = w.commit_hist.counts();
    let _ = write!(
        o,
        ",\"writes\":{{\"commits\":{},\"commit_failures\":{},\"writes\":{},\"write_failures\":{},\"commit_p50_us\":{},\"commit_p95_us\":{},\"commit_p99_us\":{}}}",
        ld(&w.commits),
        ld(&w.commit_failures),
        ld(&w.writes),
        ld(&w.write_failures),
        hist::percentile(&ch, 0.5),
        hist::percentile(&ch, 0.95),
        hist::percentile(&ch, 0.99)
    );
    // Rapport n° 68 (m8, M2) : ce que les lectures de vues dépensent en
    // appels d'extension, et la part des fils qu'elles tiennent.
    if !live.program.externs.is_empty() {
        let (running, waiting) = app.ext_views_now();
        let _ = write!(
            o,
            ",\"extensions\":{{\"view_fuel\":{},\"views_running\":{},\"views_waiting\":{},\"views_places\":{},\"views_busy\":{}}}",
            app.ext_view_fuel(),
            running,
            waiting,
            app.ext_view_places(live.program.config.ext.view_share_percent),
            app.ext_view_busy()
        );
    }
    // Totaux depuis le démarrage, puis par route.
    let snaps: Vec<_> = live.routes.list.iter().map(|r| (r, r.snap())).collect();
    let mut all = vec![0u64; hist::BUCKETS];
    let mut tot = [0u64; 8];
    let mut failed = 0;
    for (_, s) in &snaps {
        hist::add(&mut all, &s.hist);
        for (t, x) in tot.iter_mut().zip(s.status) {
            *t += x;
        }
        failed += s.failed;
    }
    let _ = write!(
        o,
        ",\"totals\":{{\"requests\":{},\"status\":{},\"failed\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{}}}",
        tot.iter().sum::<u64>(),
        status_json(&tot),
        failed,
        hist::percentile(&all, 0.5),
        hist::percentile(&all, 0.95),
        hist::percentile(&all, 0.99)
    );
    if let Some(p) = v.minute {
        let _ = write!(
            o,
            ",\"last_minute\":{{\"requests\":{},\"errors_5xx\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"writes\":{},\"commit_p95_us\":{}}}",
            p[series::REQUESTS],
            p[series::ERRORS_5XX],
            p[series::P50],
            p[series::P95],
            p[series::P99],
            p[series::WRITES],
            p[series::COMMIT_P95]
        );
    }
    o.push_str(",\"routes\":[");
    for (i, (r, s)) in snaps.iter().filter(|(_, s)| s.requests() > 0).enumerate() {
        if i > 0 {
            o.push(',');
        }
        let n = s.requests().max(1);
        let _ = write!(
            o,
            "{{\"route\":{},\"kind\":\"{}\",\"requests\":{},\"status\":{},\"failed\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"avg_us\":{},\"avg_read_us\":{},\"avg_write_us\":{},\"codes\":{{",
            json_str(&r.name),
            r.kind.name(),
            s.requests(),
            status_json(&s.status),
            s.failed,
            hist::percentile(&s.hist, 0.5),
            hist::percentile(&s.hist, 0.95),
            hist::percentile(&s.hist, 0.99),
            s.total_us / n,
            s.read_us / n,
            s.write_us / n
        );
        for (j, (c, k)) in r.codes().iter().enumerate() {
            let _ = write!(o, "{}{}:{k}", if j > 0 { "," } else { "" }, json_str(c));
        }
        o.push_str("}}");
    }
    o.push_str("],\"errors\":[");
    for (i, e) in m.errors().iter().enumerate() {
        let _ = write!(
            o,
            "{}{{\"route\":{},\"status\":{},\"code\":{},\"message\":{},\"count\":{},\"first\":{},\"last\":{},\"request_id\":\"{}\"}}",
            if i > 0 { "," } else { "" },
            json_str(&e.route),
            e.status,
            json_str(&e.code),
            json_str(&e.message),
            e.count,
            json_str(&ts(e.first)),
            json_str(&ts(e.last)),
            journal::id_hex(e.request)
        );
    }
    o.push_str("],\"slow\":[");
    for (i, s) in m.slow().iter().enumerate() {
        let _ = write!(
            o,
            "{}{{\"route\":{},\"status\":{},\"total_us\":{},\"read_us\":{},\"write_us\":{},\"other_us\":{},\"at\":{},\"request_id\":\"{}\"}}",
            if i > 0 { "," } else { "" },
            json_str(&s.route),
            s.status,
            s.total_us,
            s.read_us,
            s.write_us,
            s.other_us,
            json_str(&ts(s.at)),
            journal::id_hex(s.request)
        );
    }
    o.push(']');
    let jdir = m.journal.dir();
    let _ = write!(
        o,
        ",\"monitor\":{{\"memory_bytes\":{},\"file_bytes\":{},\"journal_bytes\":{},\"journal_written\":{},\"journal_dropped\":{},\"journal_sampled\":{},\"journal_sampled_warn\":{},\"journal_sampled_error\":{},\"journal_sampled_jobs\":{}}}",
        memory_bytes(live, v.series_bytes),
        ld(&g.monitor_file_bytes),
        jdir.map_or(0, journal::disk_bytes),
        ld(&m.journal.written),
        ld(&m.journal.dropped),
        m.journal.sampled_total(),
        m.journal.sampled_warn_total(),
        m.journal.sampled_error_total(),
        m.journal.sampled_job_total()
    );
    if with_series {
        let _ = write!(
            o,
            ",\"series\":{{\"range\":\"{}\",\"step_s\":{},\"metrics\":[",
            range.name(),
            v.step
        );
        for (i, name) in series::METRICS.iter().enumerate() {
            let _ = write!(o, "{}\"{name}\"", if i > 0 { "," } else { "" });
        }
        o.push_str("],\"points\":[");
        let mut first = true;
        for (t, p) in &v.points {
            let Some(p) = p else { continue };
            if !first {
                o.push(',');
            }
            first = false;
            let _ = write!(o, "[{t}");
            for x in p {
                let _ = write!(o, ",{x}");
            }
            o.push(']');
        }
        o.push_str("]}");
    }
    o.push('}');
    o
}

fn status_json(s: &[u64; 8]) -> String {
    let mut o = String::from("{");
    for (i, (n, v)) in super::STATUS_NAMES.iter().zip(s).enumerate() {
        let _ = write!(o, "{}\"{n}\":{v}", if i > 0 { "," } else { "" });
    }
    o.push('}');
    o
}

/// Feuille de style de la page (son empreinte est dans la CSP).
const STYLE: &str = "
:root{color-scheme:light;--bg:#f6f6f4;--card:#fff;--ink:#191919;--ink2:#666;--line:#e3e3df;--grid:#ececea;--s1:#257de0;--s2:#f47230;--s3:#00b894;--bad:#d93a3b;--warn:#b26b00;--ok:#008a17}
@media (prefers-color-scheme:dark){:root{color-scheme:dark;--bg:#111;--card:#191919;--ink:#efefef;--ink2:#9c9c9c;--line:#2c2c2c;--grid:#262626;--s1:#338ced;--s2:#e76624;--s3:#00a888;--bad:#eb6263;--warn:#d28e05;--ok:#0aac23}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:13px/1.4 ui-sans-serif,system-ui,-apple-system,'Segoe UI',sans-serif}
header{display:flex;flex-wrap:wrap;gap:6px 18px;align-items:baseline;padding:12px 20px;border-bottom:1px solid var(--line);background:var(--card)}
header h1{font-size:15px;margin:0;font-weight:600}
header .meta{color:var(--ink2)}
nav a{color:var(--ink2);text-decoration:none;padding:2px 8px;border:1px solid var(--line);border-radius:4px;margin-right:4px}
nav a.on{color:var(--ink);border-color:var(--ink2);font-weight:600}
main{padding:14px 20px;max-width:1500px}
h2{font-size:13px;text-transform:uppercase;letter-spacing:.04em;color:var(--ink2);margin:22px 0 8px;font-weight:600}
.kpis{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:8px}
.kpi{background:var(--card);border:1px solid var(--line);border-radius:6px;padding:8px 10px}
.kpi b{display:block;font-size:20px;font-weight:600;font-variant-numeric:tabular-nums}
.kpi span{color:var(--ink2);font-size:12px}
.kpi.bad b{color:var(--bad)}
.charts{display:grid;grid-template-columns:repeat(auto-fill,minmax(440px,1fr));gap:8px}
figure{margin:0;background:var(--card);border:1px solid var(--line);border-radius:6px;padding:8px 10px}
figcaption{display:flex;justify-content:space-between;gap:8px;font-weight:600;font-size:12px}
figcaption small{font-weight:400;color:var(--ink2)}
.legend i{display:inline-block;width:10px;height:3px;border-radius:2px;margin:0 4px 2px 10px;vertical-align:middle}
svg{display:block;width:100%;height:auto}
svg text{fill:var(--ink2);font-size:10px;font-variant-numeric:tabular-nums}
.grid{stroke:var(--grid);stroke-width:1}
.axis{stroke:var(--line);stroke-width:1}
.l1{fill:none;stroke:var(--s1);stroke-width:2;stroke-linejoin:round}
.l2{fill:none;stroke:var(--s2);stroke-width:2;stroke-linejoin:round}
.l3{fill:none;stroke:var(--s3);stroke-width:2;stroke-linejoin:round}
.lbad{fill:none;stroke:var(--bad);stroke-width:2;stroke-linejoin:round}
.a1{fill:var(--s1);opacity:.14}
.hit{fill:transparent}
.hit:hover{fill:var(--ink);opacity:.06}
.b1{background:var(--s1)}.b2{background:var(--s2)}.b3{background:var(--s3)}.bbad{background:var(--bad)}
table{border-collapse:collapse;width:100%;background:var(--card);border:1px solid var(--line);border-radius:6px;font-variant-numeric:tabular-nums}
th,td{padding:4px 8px;border-bottom:1px solid var(--line);text-align:right;white-space:nowrap}
th{color:var(--ink2);font-weight:600;font-size:12px;position:sticky;top:0;background:var(--card)}
td.t,th.t{text-align:left}
td.w{white-space:normal;text-align:left;max-width:520px;overflow-wrap:anywhere}
tr:hover td{background:var(--bg)}
.mono{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:12px}
.bad{color:var(--bad)}.warn{color:var(--warn)}.muted{color:var(--ink2)}
.spark{width:120px;height:22px}
.spark polyline{fill:none;stroke:var(--s1);stroke-width:1.5}
.empty{color:var(--ink2);padding:10px;background:var(--card);border:1px dashed var(--line);border-radius:6px}
form.f{display:flex;flex-wrap:wrap;gap:8px;align-items:end;background:var(--card);border:1px solid var(--line);border-radius:6px;padding:10px;margin-bottom:10px}
form.f label{display:flex;flex-direction:column;font-size:12px;color:var(--ink2);gap:2px}
form.f input,form.f select{font:inherit;padding:3px 6px;border:1px solid var(--line);border-radius:4px;background:var(--bg);color:var(--ink)}
form.f button{font:inherit;padding:4px 12px;border-radius:4px;border:1px solid var(--ink2);background:var(--ink);color:var(--bg);cursor:pointer}
footer{color:var(--ink2);padding:16px 20px;font-size:12px}
a{color:var(--s1)}
";

fn head(out: &mut String, title: &str, refresh: Option<u32>) {
    out.push_str("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    if let Some(r) = refresh {
        let _ = write!(out, "<meta http-equiv=\"refresh\" content=\"{r}\">");
    }
    out.push_str("<meta name=\"robots\" content=\"noindex\"><title>");
    esc_text(title, out);
    out.push_str("</title><style>");
    out.push_str(STYLE);
    out.push_str("</style></head><body>");
}

fn header_bar(out: &mut String, app: &App, live: &Live, range: Option<Range>, logs: bool) {
    let m = &app.monitor;
    out.push_str("<header><h1>");
    esc_text(&live.program.config.name, out);
    out.push_str(" <span class=\"muted\">· monitor</span></h1><span class=\"meta\">");
    let up = m.uptime_secs();
    let _ = write!(
        out,
        "{} · up {}d {:02}h{:02}m · {} UTC",
        if app.dev { "dev" } else { "production" },
        up / 86_400,
        up % 86_400 / 3600,
        up % 3600 / 60,
        part(&ts(now_micros()), 0..16).replace('T', " ")
    );
    out.push_str("</span><nav>");
    for r in [Range::Hour, Range::Day, Range::Month] {
        let on = range == Some(r) && !logs;
        let _ = write!(
            out,
            "<a href=\"/_lingot/monitor?range={}\"{}>{}</a>",
            r.name(),
            if on { " class=\"on\"" } else { "" },
            r.name()
        );
    }
    let _ = write!(
        out,
        "<a href=\"/_lingot/monitor/logs\"{}>journal</a>",
        if logs { " class=\"on\"" } else { "" }
    );
    out.push_str("</nav></header>");
}

fn kpi(out: &mut String, value: &str, label: &str, bad: bool) {
    let _ = write!(out, "<div class=\"kpi{}\"><b>", if bad { " bad" } else { "" });
    esc_text(value, out);
    out.push_str("</b><span>");
    esc_text(label, out);
    out.push_str("</span></div>");
}

/// Comment regrouper les cases d'une colonne de graphique.
#[derive(Clone, Copy)]
enum Agg {
    /// Somme, ramenée à la seconde.
    Rate,
    /// Plus grande valeur (percentiles, jauges qui comptent au pire).
    Max,
    /// Dernière valeur (jauges).
    Last,
}

/// Une courbe : nom, classe CSS, indice de la valeur, regroupement,
/// facteur d'affichage.
struct Line {
    name: &'static str,
    class: &'static str,
    metric: usize,
    agg: Agg,
    scale: f64,
}

/// Colonnes au plus par graphique : les cases sont regroupées au-delà.
const COLUMNS: usize = 180;

/// Un graphique SVG : axes, grille, courbes, info-bulle par colonne.
fn chart(out: &mut String, title: &str, unit: &str, v: &View, lines: &[Line], area: bool) {
    let n = v.points.len().max(1);
    let group = n.div_ceil(COLUMNS).max(1);
    let cols = n.div_ceil(group);
    // Valeurs par colonne et par courbe (None : aucune case présente).
    let mut vals: Vec<Vec<Option<f64>>> = vec![vec![None; cols]; lines.len()];
    for (c, chunk) in v.points.chunks(group).enumerate() {
        let present: Vec<&[u64; G]> = chunk.iter().filter_map(|(_, p)| p.as_ref()).collect();
        if present.is_empty() {
            continue;
        }
        for (li, l) in lines.iter().enumerate() {
            let x = match l.agg {
                Agg::Rate => {
                    present.iter().map(|p| p[l.metric] as f64).sum::<f64>() / (present.len() as f64 * v.step as f64)
                }
                Agg::Max => present.iter().map(|p| p[l.metric]).max().unwrap_or(0) as f64,
                Agg::Last => present.last().map_or(0, |p| p[l.metric]) as f64,
            };
            vals[li][c] = Some(x * l.scale);
        }
    }
    let max = vals.iter().flatten().flatten().fold(0.0f64, |a, b| a.max(*b));
    let top = nice(max);
    let (w, h, left, right, top_pad, bottom) = (600.0, 150.0, 44.0, 8.0, 8.0, 18.0);
    let pw = w - left - right;
    let ph = h - top_pad - bottom;
    let x = |c: usize| left + (c as f64 + 0.5) * pw / cols as f64;
    let y = |val: f64| top_pad + ph - (val / top).min(1.0) * ph;
    out.push_str("<figure><figcaption><span>");
    esc_text(title, out);
    if !unit.is_empty() {
        out.push_str(" <small>(");
        esc_text(unit, out);
        out.push_str(")</small>");
    }
    out.push_str("</span>");
    if lines.len() > 1 {
        out.push_str("<small class=\"legend\">");
        for l in lines {
            let _ = write!(out, "<i class=\"b{}\"></i>{}", &l.class[1..], l.name);
        }
        out.push_str("</small>");
    }
    let _ = write!(
        out,
        "</figcaption><svg viewBox=\"0 0 {w} {h}\" role=\"img\" aria-label=\"{}\">",
        esc_attr_owned(title)
    );
    for i in 0..=3 {
        let val = top * i as f64 / 3.0;
        let yy = y(val);
        let _ = write!(
            out,
            "<line class=\"{}\" x1=\"{left}\" x2=\"{}\" y1=\"{yy:.1}\" y2=\"{yy:.1}\"/><text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\">{}</text>",
            if i == 0 { "axis" } else { "grid" },
            w - right,
            left - 4.0,
            yy + 3.0,
            fmt_count(val)
        );
    }
    // Heures : début, milieu, fin.
    for (c, anchor) in [(0, "start"), (cols / 2, "middle"), (cols.saturating_sub(1), "end")] {
        if let Some((t, _)) = v.points.get(c * group) {
            let label = time_label(*t, v.step);
            let _ = write!(
                out,
                "<text x=\"{:.1}\" y=\"{}\" text-anchor=\"{anchor}\">{label}</text>",
                if anchor == "start" {
                    left
                } else if anchor == "end" {
                    w - right
                } else {
                    x(c)
                },
                h - 4.0
            );
        }
    }
    for (li, l) in lines.iter().enumerate() {
        // Une suite de colonnes présentes par polyligne : un trou reste un trou.
        let mut runs: Vec<Vec<(f64, f64)>> = vec![Vec::new()];
        for (c, val) in vals[li].iter().enumerate() {
            match val {
                Some(val) => runs.last_mut().unwrap_or(&mut Vec::new()).push((x(c), y(*val))),
                None => runs.push(Vec::new()),
            }
        }
        for run in runs.iter().filter(|r| !r.is_empty()) {
            let pts: String = run.iter().map(|(a, b)| format!("{a:.1},{b:.1} ")).collect();
            if area && li == 0 && run.len() > 1 {
                let base = top_pad + ph;
                let _ = write!(
                    out,
                    "<polygon class=\"a1\" points=\"{:.1},{base} {pts}{:.1},{base}\"/>",
                    run[0].0,
                    run[run.len() - 1].0
                );
            }
            if run.len() == 1 {
                let _ = write!(
                    out,
                    "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"2\" class=\"{}\"/>",
                    run[0].0, run[0].1, l.class
                );
            } else {
                let _ = write!(out, "<polyline class=\"{}\" points=\"{pts}\"/>", l.class);
            }
        }
    }
    // Info-bulles natives, une par colonne.
    let cw = pw / cols as f64;
    for c in 0..cols {
        if vals.iter().all(|vs| vs[c].is_none()) {
            continue;
        }
        let Some((t, _)) = v.points.get(c * group) else {
            continue;
        };
        let mut tip = time_label_full(*t);
        for (li, l) in lines.iter().enumerate() {
            if let Some(val) = vals[li][c] {
                let _ = write!(tip, "\n{}: {}", l.name, fmt_count(val));
            }
        }
        let _ = write!(
            out,
            "<rect class=\"hit\" x=\"{:.1}\" y=\"{top_pad}\" width=\"{cw:.2}\" height=\"{ph}\"><title>{}</title></rect>",
            left + c as f64 * cw,
            esc_text_owned(&tip)
        );
    }
    out.push_str("</svg></figure>");
}

fn esc_attr_owned(s: &str) -> String {
    let mut o = String::new();
    esc_attr(s, &mut o);
    o
}

fn esc_text_owned(s: &str) -> String {
    let mut o = String::new();
    esc_text(s, &mut o);
    o
}

/// Un sommet d'axe rond : 1, 2, 2,5 ou 5 fois une puissance de dix.
fn nice(max: f64) -> f64 {
    if max <= 0.0 {
        return 1.0;
    }
    let p = 10f64.powf(max.log10().floor());
    for k in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if k * p >= max {
            return k * p;
        }
    }
    10.0 * p
}

fn time_label(secs: u64, step: u64) -> String {
    let t = ts(secs as i64 * 1_000_000);
    if step >= 3600 {
        part(&t, 5..10).to_string()
    } else {
        part(&t, 11..16).to_string()
    }
}

fn time_label_full(secs: u64) -> String {
    part(&ts(secs as i64 * 1_000_000), 0..16).replace('T', " ")
}

fn spark(out: &mut String, vals: &[Option<[u64; series::R]>]) {
    let max = vals.iter().flatten().map(|v| v[0]).max().unwrap_or(0).max(1) as f64;
    let n = vals.len().max(2) as f64;
    let pts: String = vals
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let y = 20.0 - v.map_or(0, |v| v[0]) as f64 / max * 18.0;
            format!("{:.1},{y:.1} ", i as f64 * 118.0 / (n - 1.0) + 1.0)
        })
        .collect();
    let _ = write!(
        out,
        "<svg class=\"spark\" viewBox=\"0 0 120 22\" aria-hidden=\"true\"><polyline points=\"{pts}\"/></svg>"
    );
}

/// Le tableau de bord.
pub fn html(app: &App, live: &Live, range: Range) -> String {
    let m = &app.monitor;
    let g = &m.gauges;
    let ld = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
    let v = view(m, range);
    let mut o = String::with_capacity(96 * 1024);
    head(
        &mut o,
        &format!("{} · monitor", live.program.config.name),
        Some(range.refresh()),
    );
    header_bar(&mut o, app, live, Some(range), false);
    o.push_str(
        "<main><h2>Now <small class=\"muted\">(last minute, errors over 5 minutes)</small></h2><div class=\"kpis\">",
    );
    let minute = v.minute.unwrap_or([0; G]);
    let rate = minute[series::REQUESTS] as f64 / 60.0;
    kpi(&mut o, &fmt_count(rate), "requests / s", false);
    let (req5, err5) = v.five;
    let pct = if req5 > 0 {
        err5 as f64 * 100.0 / req5 as f64
    } else {
        0.0
    };
    kpi(
        &mut o,
        &format!("{pct:.2} %"),
        &format!("5xx ({err5} of {req5})"),
        err5 > 0,
    );
    kpi(&mut o, &fmt_us(minute[series::P50]), "latency p50", false);
    kpi(&mut o, &fmt_us(minute[series::P95]), "latency p95", false);
    kpi(&mut o, &fmt_us(minute[series::P99]), "latency p99", false);
    kpi(
        &mut o,
        &fmt_count(minute[series::WRITES] as f64 / 60.0),
        "writes / s",
        false,
    );
    kpi(&mut o, &fmt_us(minute[series::COMMIT_P95]), "commit p95", false);
    kpi(
        &mut o,
        &app.live_streams.load(Ordering::Relaxed).to_string(),
        "live streams",
        false,
    );
    kpi(&mut o, &ld(&g.sessions).to_string(), "sessions stored", false);
    let pending = ld(&g.effects_pending) + ld(&g.batches_pending);
    kpi(&mut o, &pending.to_string(), "jobs pending", false);
    let failed_jobs = ld(&g.effects_failed) + ld(&g.batches_failed);
    kpi(
        &mut o,
        &failed_jobs.to_string(),
        "jobs failed (7 days)",
        failed_jobs > 0,
    );
    kpi(
        &mut o,
        &format!("{:.1} %", ld(&g.cpu_permille) as f64 / 10.0),
        "CPU (one core = 100 %)",
        false,
    );
    kpi(&mut o, &fmt_bytes(ld(&g.rss_bytes)), "memory (RSS)", false);
    kpi(&mut o, &fmt_bytes(ld(&g.db_bytes)), "data file", false);
    o.push_str("</div>");

    let _ = write!(
        o,
        "<h2>Over {} <small class=\"muted\">(step {} s)</small></h2>",
        range.name(),
        v.step
    );
    if v.points.iter().all(|(_, p)| p.is_none()) {
        o.push_str("<p class=\"empty\">No closed interval yet: the first points appear after 10 seconds (1 minute for 24h, 1 hour for 30d).</p>");
    } else {
        o.push_str("<div class=\"charts\">");
        chart(
            &mut o,
            "Requests",
            "per second",
            &v,
            &[
                Line {
                    name: "all",
                    class: "l1",
                    metric: series::REQUESTS,
                    agg: Agg::Rate,
                    scale: 1.0,
                },
                Line {
                    name: "5xx",
                    class: "lbad",
                    metric: series::ERRORS_5XX,
                    agg: Agg::Rate,
                    scale: 1.0,
                },
            ],
            true,
        );
        chart(
            &mut o,
            "Latency",
            "ms",
            &v,
            &[
                Line {
                    name: "p50",
                    class: "l1",
                    metric: series::P50,
                    agg: Agg::Max,
                    scale: 1e-3,
                },
                Line {
                    name: "p95",
                    class: "l2",
                    metric: series::P95,
                    agg: Agg::Max,
                    scale: 1e-3,
                },
                Line {
                    name: "p99",
                    class: "l3",
                    metric: series::P99,
                    agg: Agg::Max,
                    scale: 1e-3,
                },
            ],
            false,
        );
        chart(
            &mut o,
            "Refused and failed",
            "per second",
            &v,
            &[
                Line {
                    name: "401/403/429",
                    class: "l2",
                    metric: series::REFUSED,
                    agg: Agg::Rate,
                    scale: 1.0,
                },
                Line {
                    name: "action codes",
                    class: "l1",
                    metric: series::FAILED,
                    agg: Agg::Rate,
                    scale: 1.0,
                },
            ],
            false,
        );
        chart(
            &mut o,
            "Writes",
            "per second",
            &v,
            &[Line {
                name: "writes",
                class: "l1",
                metric: series::WRITES,
                agg: Agg::Rate,
                scale: 1.0,
            }],
            true,
        );
        chart(
            &mut o,
            "Commit duration p95",
            "ms",
            &v,
            &[Line {
                name: "commit p95",
                class: "l2",
                metric: series::COMMIT_P95,
                agg: Agg::Max,
                scale: 1e-3,
            }],
            false,
        );
        chart(
            &mut o,
            "CPU",
            "% of one core",
            &v,
            &[Line {
                name: "cpu",
                class: "l1",
                metric: series::CPU,
                agg: Agg::Max,
                scale: 0.1,
            }],
            true,
        );
        chart(
            &mut o,
            "Memory",
            "MiB, resident",
            &v,
            &[Line {
                name: "rss",
                class: "l1",
                metric: series::RSS,
                agg: Agg::Max,
                scale: 1.0 / 1_048_576.0,
            }],
            true,
        );
        chart(
            &mut o,
            "Jobs pending",
            "count",
            &v,
            &[
                Line {
                    name: "effects",
                    class: "l1",
                    metric: series::EFFECTS_PENDING,
                    agg: Agg::Last,
                    scale: 1.0,
                },
                Line {
                    name: "batches",
                    class: "l2",
                    metric: series::BATCHES_PENDING,
                    agg: Agg::Last,
                    scale: 1.0,
                },
            ],
            false,
        );
        chart(
            &mut o,
            "Live streams and sessions",
            "count",
            &v,
            &[
                Line {
                    name: "live streams",
                    class: "l1",
                    metric: series::LIVE,
                    agg: Agg::Max,
                    scale: 1.0,
                },
                Line {
                    name: "sessions",
                    class: "l2",
                    metric: series::SESSIONS,
                    agg: Agg::Last,
                    scale: 1.0,
                },
            ],
            false,
        );
        o.push_str("</div>");
    }

    // Routes.
    let window = match range {
        Range::Hour => "last hour",
        Range::Day => "last 24 h",
        Range::Month => "last 7 days",
    };
    let _ = write!(
        o,
        "<h2>Routes <small class=\"muted\">(counts: {window}; latency: since start)</small></h2>"
    );
    let snaps: Vec<_> = live.routes.list.iter().map(|r| (r, r.snap())).collect();
    let mut rows: Vec<(u64, String)> = Vec::new();
    for (r, s) in &snaps {
        let win = v
            .routes
            .iter()
            .find(|(n, _)| **n == *r.name)
            .map(|(_, w)| w.as_slice())
            .unwrap_or(&[]);
        let sum = |i: usize| win.iter().flatten().map(|p| p[i]).sum::<u64>();
        let (wreq, w5, wref, wfail) = (sum(0), sum(1), sum(2), sum(3));
        if s.requests() == 0 && wreq == 0 {
            continue;
        }
        let n = s.requests().max(1);
        let mut row = String::new();
        row.push_str("<tr><td class=\"t mono\">");
        esc_text(&r.name, &mut row);
        let _ = write!(
            row,
            "</td><td class=\"t muted\">{}</td><td>{}</td><td class=\"{}\">{}</td><td>{}</td><td class=\"{}\">{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>",
            r.kind.name(),
            fmt_count(wreq as f64),
            if w5 > 0 { "bad" } else { "muted" },
            w5,
            wref,
            if wfail > 0 { "warn" } else { "muted" },
            wfail,
            fmt_us(hist::percentile(&s.hist, 0.5)),
            fmt_us(hist::percentile(&s.hist, 0.95)),
            fmt_us(hist::percentile(&s.hist, 0.99)),
            fmt_us(s.read_us / n),
            fmt_us(s.write_us / n),
        );
        spark(&mut row, win);
        row.push_str("</td></tr>");
        rows.push((wreq.max(s.requests()), row));
    }
    rows.sort_by_key(|a| std::cmp::Reverse(a.0));
    if rows.is_empty() {
        o.push_str("<p class=\"empty\">No request yet.</p>");
    } else {
        o.push_str("<table><tr><th class=\"t\">route</th><th class=\"t\">kind</th><th>requests</th><th>5xx</th><th>refused</th><th>failed</th><th>p50</th><th>p95</th><th>p99</th><th>avg read</th><th>avg write</th><th>trend</th></tr>");
        for (_, r) in rows {
            o.push_str(&r);
        }
        o.push_str("</table>");
    }

    // Échecs d'action par code.
    o.push_str(
        "<h2>Failure codes <small class=\"muted\">(since start: `check ... else`, refusals, parameters)</small></h2>",
    );
    let mut codes: Vec<(String, String, u64)> = Vec::new();
    for (r, _) in &snaps {
        for (c, n) in r.codes() {
            codes.push((r.name.to_string(), c, n));
        }
    }
    codes.sort_by_key(|a| std::cmp::Reverse(a.2));
    if codes.is_empty() {
        o.push_str("<p class=\"empty\">No failure code.</p>");
    } else {
        o.push_str("<table><tr><th class=\"t\">route</th><th class=\"t\">code</th><th>count</th></tr>");
        for (route, code, n) in codes.iter().take(60) {
            o.push_str("<tr><td class=\"t mono\">");
            esc_text(route, &mut o);
            o.push_str("</td><td class=\"t mono\">");
            esc_text(code, &mut o);
            let _ = write!(o, "</td><td>{n}</td></tr>");
        }
        o.push_str("</table>");
    }

    // Erreurs 5xx.
    o.push_str("<h2>Server errors <small class=\"muted\">(5xx, grouped)</small></h2>");
    let errors = m.errors();
    if errors.is_empty() {
        o.push_str("<p class=\"empty\">No server error.</p>");
    } else {
        o.push_str("<table><tr><th class=\"t\">last seen</th><th>count</th><th class=\"t\">route</th><th>status</th><th class=\"t\">code</th><th class=\"t\">message</th><th class=\"t\">first seen</th><th class=\"t\">request</th></tr>");
        for e in &errors {
            let _ = write!(
                o,
                "<tr><td class=\"t\">{}</td><td class=\"bad\">{}</td><td class=\"t mono\">",
                time_label_full((e.last / 1_000_000) as u64),
                e.count
            );
            esc_text(&e.route, &mut o);
            let _ = write!(o, "</td><td>{}</td><td class=\"t mono\">", e.status);
            esc_text(&e.code, &mut o);
            o.push_str("</td><td class=\"w mono\">");
            esc_text(&e.message, &mut o);
            let _ = write!(
                o,
                "</td><td class=\"t muted\">{}</td><td class=\"t\">",
                time_label_full((e.first / 1_000_000) as u64)
            );
            request_link(&mut o, e.request);
            o.push_str("</td></tr>");
        }
        o.push_str("</table>");
    }

    // Requêtes lentes.
    o.push_str("<h2>Slowest requests <small class=\"muted\">(this hour and the previous one)</small></h2>");
    let slow = m.slow();
    if slow.is_empty() {
        o.push_str("<p class=\"empty\">No request yet.</p>");
    } else {
        o.push_str("<table><tr><th class=\"t\">at</th><th class=\"t\">route</th><th>status</th><th>total</th><th>read</th><th>write</th><th>other</th><th class=\"t\">request</th></tr>");
        for s in &slow {
            let _ = write!(
                o,
                "<tr><td class=\"t\">{}</td><td class=\"t mono\">",
                part(&ts(s.at), 11..19)
            );
            esc_text(&s.route, &mut o);
            let _ = write!(
                o,
                "</td><td>{}</td><td><b>{}</b></td><td>{}</td><td>{}</td><td>{}</td><td class=\"t\">",
                s.status,
                fmt_us(s.total_us),
                fmt_us(s.read_us),
                fmt_us(s.write_us),
                fmt_us(s.other_us)
            );
            request_link(&mut o, s.request);
            o.push_str("</td></tr>");
        }
        o.push_str("</table>");
    }

    // Pied : ce que coûte la supervision elle-même.
    let jdir = m.journal.dir();
    let _ = write!(
        o,
        "</main><footer>Monitor memory ≈ {} · series file {} · journal {} on disk ({} lines written; not written over the per-second caps: {} successes, {} warnings, {} errors, {} job lines; {} dropped) · data cache {} · refreshes every {} s · {} threads</footer></body></html>",
        fmt_bytes(memory_bytes(live, v.series_bytes) as u64),
        fmt_bytes(ld(&g.monitor_file_bytes)),
        fmt_bytes(jdir.map_or(0, journal::disk_bytes)),
        ld(&m.journal.written),
        m.journal.sampled_total(),
        m.journal.sampled_warn_total(),
        m.journal.sampled_error_total(),
        m.journal.sampled_job_total(),
        ld(&m.journal.dropped),
        fmt_bytes(crate::cache_bytes() as u64),
        range.refresh(),
        ld(&g.threads)
    );
    o
}

fn request_link(o: &mut String, id: u64) {
    if id == 0 {
        o.push_str("<span class=\"muted\">-</span>");
        return;
    }
    let hex = journal::id_hex(id);
    let _ = write!(
        o,
        "<a class=\"mono\" href=\"/_lingot/monitor/logs?id={hex}&amp;since=30d\">{hex}</a>"
    );
}

/// Le journal, filtré.
pub fn logs_html(app: &App, live: &Live, f: &Filter) -> String {
    let mut o = String::with_capacity(64 * 1024);
    head(&mut o, &format!("{} · journal", live.program.config.name), None);
    header_bar(&mut o, app, live, None, true);
    o.push_str("<main><form class=\"f\" method=\"get\" action=\"/_lingot/monitor/logs\">");
    o.push_str("<label>level<select name=\"level\">");
    for l in ["info", "warn", "error"] {
        let _ = write!(
            o,
            "<option{}>{l}</option>",
            if f.level.name() == l { " selected" } else { "" }
        );
    }
    o.push_str("</select></label><label>kind<select name=\"kind\"><option value=\"\">all</option>");
    for k in ["request", "job", "server"] {
        let _ = write!(
            o,
            "<option{}>{k}</option>",
            if f.kind.is_some_and(|x| x.name() == k) {
                " selected"
            } else {
                ""
            }
        );
    }
    o.push_str("</select></label>");
    let input = |o: &mut String, name: &str, label: &str, value: &str, size: u32, hint: &str| {
        let _ = write!(
            o,
            "<label>{label}<input name=\"{name}\" size=\"{size}\" placeholder=\"{hint}\" value=\""
        );
        esc_attr(value, o);
        o.push_str("\"></label>");
    };
    input(&mut o, "route", "route contains", &f.route, 22, "GET /items");
    input(&mut o, "status", "status", &f.status, 4, "5xx");
    o.push_str("<label>since<select name=\"since\">");
    let since_now = f.since.map(|s| now_micros() - s);
    for (v, label) in [
        ("", "any"),
        ("15m", "15 min"),
        ("1h", "1 h"),
        ("24h", "24 h"),
        ("7d", "7 days"),
        ("30d", "30 days"),
    ] {
        let sel = !v.is_empty()
            && since_now.is_some_and(|d| journal::parse_since(v).is_some_and(|x| (x - d).abs() < 5_000_000));
        let _ = write!(
            o,
            "<option value=\"{v}\"{}>{label}</option>",
            if sel { " selected" } else { "" }
        );
    }
    o.push_str("</select></label>");
    input(&mut o, "id", "request id", &f.id, 17, "16 hex digits");
    input(&mut o, "q", "search", &f.q, 18, "text");
    o.push_str("<button>filter</button></form>");
    let Some(dir) = app.monitor.journal.dir() else {
        o.push_str("<p class=\"empty\">The journal is not kept on disk by this server.</p></main></body></html>");
        return o;
    };
    app.monitor.journal.flush();
    let deadline = std::time::Instant::now() + SEARCH_DEADLINE;
    let results = journal::search(dir, f, Some(deadline));
    let found = &results.found;
    let _ = write!(
        o,
        "<h2>{} entr{} <small class=\"muted\">(newest first, {} at most)</small></h2>",
        found.len(),
        if found.len() == 1 { "y" } else { "ies" },
        f.limit
    );
    if results.truncated {
        let _ = write!(
            o,
            "<p class=\"warn\">The search stopped after {} s before reading the whole journal: narrow it with <i>since</i>, <i>request id</i> or <i>route</i>.</p>",
            SEARCH_DEADLINE.as_secs()
        );
    }
    if results.unreadable > 0 {
        let _ = write!(
            o,
            "<p class=\"warn\">{} unreadable line(s) skipped (not UTF-8: a line cut by a crash, or a damaged disk).</p>",
            results.unreadable
        );
    }
    if found.is_empty() {
        o.push_str("<p class=\"empty\">No entry matches.</p>");
    } else {
        o.push_str("<table><tr><th class=\"t\">time</th><th class=\"t\">level</th><th class=\"t\">kind</th><th class=\"t\">request</th><th class=\"t\">route</th><th>status</th><th>duration</th><th>db</th><th>user</th><th class=\"t\">code</th><th class=\"t\">message</th></tr>");
        for e in found {
            let class = match e.level.as_str() {
                "error" => "bad",
                "warn" => "warn",
                _ => "muted",
            };
            // Tout ce qui vient du fichier est échappé, même ce que le
            // serveur seul y écrit.
            let _ = write!(
                o,
                "<tr><td class=\"t mono\">{}</td><td class=\"t {class}\">{}</td><td class=\"t muted\">{}</td><td class=\"t\">",
                esc_text_owned(&e.time.get(..19).unwrap_or(&e.time).replace('T', " ")),
                esc_text_owned(&e.level),
                esc_text_owned(&e.kind)
            );
            if !e.id.is_empty() {
                let _ = write!(
                    o,
                    "<a class=\"mono\" href=\"/_lingot/monitor/logs?id={0}&amp;since=30d\">{0}</a>",
                    esc_attr_owned(&e.id)
                );
            }
            o.push_str("</td><td class=\"t mono\">");
            esc_text(&e.route, &mut o);
            let _ = write!(
                o,
                "</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"t mono\">",
                if e.status > 0 {
                    e.status.to_string()
                } else {
                    String::new()
                },
                if e.kind == "request" {
                    fmt_us(e.dur_us)
                } else {
                    String::new()
                },
                if e.kind == "request" {
                    fmt_us(e.db_us)
                } else {
                    String::new()
                },
                e.user.map_or(String::new(), |u| u.to_string())
            );
            esc_text(&e.code, &mut o);
            o.push_str("</td><td class=\"w\">");
            esc_text(&e.msg, &mut o);
            o.push_str("</td></tr>");
        }
        o.push_str("</table>");
    }
    o.push_str("</main></body></html>");
    o
}

/// Le résumé de `lingot monitor <app>` en terminal, lu dans le JSON.
pub fn summary_text(doc: &str) -> Option<String> {
    use lingot_syntax::json::{self as js, Json};
    let j = js::parse(doc.as_bytes())?;
    let num = |path: &[&str]| -> f64 {
        let mut cur = &j;
        for p in path {
            match cur.get(p) {
                Some(n) => cur = n,
                None => return 0.0,
            }
        }
        match cur {
            Json::Num(t) => t.parse().unwrap_or(0.0),
            _ => 0.0,
        }
    };
    let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    let mut o = String::new();
    let up = num(&["uptime_s"]) as u64;
    let _ = writeln!(
        o,
        "{} (lingot {}), up {}d {:02}h{:02}m, now {}",
        s("app"),
        s("version"),
        up / 86_400,
        up % 86_400 / 3600,
        up % 3600 / 60,
        s("now")
    );
    let _ = writeln!(
        o,
        "last minute  {} req/s, 5xx {}, p50 {}, p95 {}, p99 {}, {} writes/s, commit p95 {}",
        fmt_count(num(&["last_minute", "requests"]) / 60.0),
        num(&["last_minute", "errors_5xx"]),
        fmt_us(num(&["last_minute", "p50_us"]) as u64),
        fmt_us(num(&["last_minute", "p95_us"]) as u64),
        fmt_us(num(&["last_minute", "p99_us"]) as u64),
        fmt_count(num(&["last_minute", "writes"]) / 60.0),
        fmt_us(num(&["last_minute", "commit_p95_us"]) as u64),
    );
    let _ = writeln!(
        o,
        "since start  {} requests, 5xx {}, refused {}, p95 {}, p99 {}",
        num(&["totals", "requests"]),
        num(&["totals", "status", "5xx"]),
        num(&["totals", "status", "401"]) + num(&["totals", "status", "403"]) + num(&["totals", "status", "429"]),
        fmt_us(num(&["totals", "p95_us"]) as u64),
        fmt_us(num(&["totals", "p99_us"]) as u64),
    );
    let _ = writeln!(
        o,
        "process      cpu {:.1} %, memory {}, data file {}, sessions {}, live streams {}",
        num(&["process", "cpu_percent"]),
        fmt_bytes(num(&["process", "rss_bytes"]) as u64),
        fmt_bytes(num(&["store", "db_bytes"]) as u64),
        num(&["store", "sessions"]),
        num(&["live_streams"]),
    );
    let _ = writeln!(
        o,
        "jobs         effects pending {} failed {} retries {}; batches pending {} failed {}",
        num(&["jobs", "effects", "pending"]),
        num(&["jobs", "effects", "failed"]),
        num(&["jobs", "effects", "retries"]),
        num(&["jobs", "batches", "pending"]),
        num(&["jobs", "batches", "failed"]),
    );
    if j.get("extensions").is_some() {
        let _ = writeln!(
            o,
            "extensions   view calls: {} fuel since start, reads running {}/{} waiting {}, refused busy {}",
            num(&["extensions", "view_fuel"]),
            num(&["extensions", "views_running"]),
            num(&["extensions", "views_places"]),
            num(&["extensions", "views_waiting"]),
            num(&["extensions", "views_busy"]),
        );
    }
    if let Some(Json::Arr(routes)) = j.get("routes") {
        let mut rs: Vec<&Json> = routes.iter().collect();
        let req = |r: &Json| match r.get("requests") {
            Some(Json::Num(t)) => t.parse::<u64>().unwrap_or(0),
            _ => 0,
        };
        rs.sort_by_key(|r| std::cmp::Reverse(req(r)));
        let _ = writeln!(
            o,
            "\n{:<44} {:>9} {:>6} {:>10} {:>10}",
            "route", "requests", "5xx", "p95", "p99"
        );
        for r in rs.iter().take(15) {
            let n = |k: &str| match r.get(k) {
                Some(Json::Num(t)) => t.parse::<u64>().unwrap_or(0),
                _ => 0,
            };
            let e5 = match r.get("status").and_then(|s| s.get("5xx")) {
                Some(Json::Num(t)) => t.clone(),
                _ => "0".into(),
            };
            let name = r.get("route").and_then(Json::as_str).unwrap_or("");
            let _ = writeln!(
                o,
                "{:<44} {:>9} {:>6} {:>10} {:>10}",
                name.chars().take(44).collect::<String>(),
                n("requests"),
                e5,
                fmt_us(n("p95_us")),
                fmt_us(n("p99_us"))
            );
        }
    }
    if let Some(Json::Arr(errors)) = j.get("errors")
        && !errors.is_empty()
    {
        let _ = writeln!(o, "\nserver errors (5xx), most recent first");
        for e in errors.iter().take(5) {
            let g = |k: &str| e.get(k).and_then(Json::as_str).unwrap_or("").to_string();
            let count = match e.get("count") {
                Some(Json::Num(t)) => t.clone(),
                _ => "0".into(),
            };
            let _ = writeln!(
                o,
                "  {} x{} {} {} {} (request {})",
                g("last"),
                count,
                g("route"),
                g("code"),
                g("message"),
                g("request_id")
            );
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Kind;

    #[test]
    fn the_style_hash_is_standard_base64() {
        assert_eq!(b64_std(b"abc"), "YWJj");
        assert_eq!(b64_std(b"ab"), "YWI=");
        assert_eq!(b64_std(b"a"), "YQ==");
        assert!(csp().starts_with("default-src 'none'; style-src 'sha256-"));
        assert!(!csp().contains("script"));
    }

    #[test]
    fn numbers_read_well() {
        assert_eq!(fmt_us(850), "850 µs");
        assert_eq!(fmt_us(12_345), "12.3 ms");
        assert_eq!(fmt_us(1_200_000), "1.20 s");
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(3 * 1_048_576), "3.0 MiB");
        assert_eq!(nice(0.0), 1.0);
        assert_eq!(nice(7.3), 10.0);
        assert_eq!(nice(180.0), 200.0);
        assert_eq!(nice(0.21), 0.25);
    }

    #[test]
    fn kind_names_round_trip() {
        for k in [
            Kind::Page,
            Kind::Action,
            Kind::Api,
            Kind::Download,
            Kind::Static,
            Kind::Lingot,
            Kind::Unmatched,
        ] {
            assert_eq!(Kind::from_name(k.name()), k);
        }
    }
}
