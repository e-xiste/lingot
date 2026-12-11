//! Composants d'interface, tranche 6 (12 décembre 2026) : ce que le serveur
//! écrit d'un agenda (jours, heures du fuseau de l'application, événements
//! côte à côte, liens de l'en-tête), d'une note lue et d'une étape courante.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn get(port: u16, path: &str) -> (u16, String) {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    (head[9..12].parse().unwrap(), body.to_string())
}

// Paris est à UTC+1 en décembre : 08:00Z se lit 09:00.
const TOML: &str = "name = \"plan\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
enum kind ('call', 'visit', 'trip');
table meetings (id id primary key, title text not null, starts_at timestamp not null, ends_at timestamp,
  kind kind not null, score decimal(1) not null);
view agenda() as
  select m.id, m.title, m.starts_at, m.ends_at, m.kind, m.score from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (day date = null, view text = null, q text = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
page \"/fr\" (day date = null, view text = null)
  load meetings = agenda()
  render \"fr.html\" layout \"base.html\";
page \"/stars\" ()
  load meetings = agenda()
  render \"stars.html\" layout \"base.html\";
page \"/cart\" () render \"steps.html\" layout \"base.html\";
page \"/pay\" () render \"steps.html\" layout \"base.html\";
";

const HOME: &str = "<h1>Agenda</h1>
<div ui=\"scheduler\" lang=\"en\" aria-label=\"Agenda\" data-scheduler-date=\"{{params.day}}\" data-scheduler-view=\"{{params.view}}\" data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\">
{{#each meetings.rows as m}}<a href=\"/m/{{m.id}}\" data-start=\"{{m.starts_at}}\" data-end=\"{{m.ends_at}}\" data-category=\"{{m.kind}}\">{{m.title}}</a>{{/each}}
</div>";

const FR: &str = "<h1>Agenda</h1>
<section ui=\"scheduler day sunday\" lang=\"fr\" aria-label=\"Agenda\" data-scheduler-date=\"{{params.day}}\" data-scheduler-view=\"{{params.view}}\" data-scheduler-labels=\"Avant|Après|Aujourd'hui|Jour|Semaine|Mois|Rien\">
{{#each meetings.rows as m}}<a href=\"/m/{{m.id}}\" data-start=\"{{m.starts_at}}\">{{m.title}}</a>{{/each}}
</section>";

const STARS: &str = "<h1>Stars</h1><ul>{{#each meetings.rows as m}}<li><span ui=\"rating\" aria-label=\"{{m.title}}\" data-rating=\"{{m.score}}\"></span></li>{{/each}}</ul>";

const STEPS: &str = "<h1>Steps</h1><ol ui=\"steps\"><li><a href=\"/cart\">Cart</a></li><li><a href=\"/pay\">Pay</a></li><li><a href=\"/done\">Done</a></li></ol>";

// La semaine du lundi 14 décembre 2026.
const ROWS: &str = "id,title,starts_at,ends_at,kind,score
1,Stand-up,2026-12-14T08:00:00Z,2026-12-14T08:30:00Z,call,0
2,Review,2026-12-14T09:00:00Z,2026-12-14T10:30:00Z,visit,2.2
3,Notes <b>,2026-12-14T09:30:00Z,2026-12-14T10:00:00Z,call,2.3
4,Late,2026-12-15T22:30:00Z,2026-12-16T00:30:00Z,trip,4.5
5,Fair,2026-12-16T23:00:00Z,2026-12-18T23:00:00Z,trip,5
6,Open end,2026-12-18T13:00:00Z,,call,7
7,January,2027-01-04T09:00:00Z,2027-01-04T10:00:00Z,call,-1
";

struct Served {
    port: u16,
    _app: Arc<App>,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-t6-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>P</title></head><body>{{> content}}</body></html>";
    for (file, html) in [
        ("base.html", base),
        ("login.html", "<h1>In</h1>"),
        ("home.html", HOME),
        ("fr.html", FR),
        ("stars.html", STARS),
        ("steps.html", STEPS),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("meetings.csv"), ROWS).unwrap();
    lingot_store::import::import_dir(&store, &program.schema, &seed, &|p: &[String]| p.to_vec()).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        dir,
        server,
    }
}

/// Le texte entre `from` et le `to` qui suit.
fn cut<'a>(body: &'a str, from: &str, to: &str) -> &'a str {
    let i = body.find(from).unwrap_or_else(|| panic!("no {from} in {body}"));
    let rest = &body[i..];
    &rest[..rest.find(to).map_or(rest.len(), |j| j + to.len())]
}

/// La colonne d'un jour.
fn day<'a>(body: &'a str, date: &str) -> &'a str {
    cut(body, &format!("<time datetime=\"{date}\">"), "class=\"ui-scheduler-col")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_week_is_seven_days_with_its_events_at_their_local_hours() {
    let s = start("week").await;
    let (status, body) = get(s.port, "/?day=2026-12-16").await;
    assert_eq!(status, 200);
    assert!(
        body.contains(
            "<div lang=\"en\" aria-label=\"Agenda\" class=\"ui-scheduler ui-scheduler-week\" role=\"group\">"
        ),
        "{body}"
    );
    assert_eq!(body.matches("class=\"ui-scheduler-col").count(), 7);
    // Du lundi 14 au dimanche 20, dans l'ordre.
    let days: Vec<&str> = body
        .match_indices("<time datetime=\"2026-12-")
        .map(|(i, _)| &body[i + 16..i + 26])
        .filter(|d| !d.contains('T'))
        .collect();
    let mut once = days.clone();
    once.dedup();
    assert_eq!(
        once,
        [
            "2026-12-14",
            "2026-12-15",
            "2026-12-16",
            "2026-12-17",
            "2026-12-18",
            "2026-12-19",
            "2026-12-20"
        ]
    );
    assert!(
        body.contains("<h2 class=\"ui-scheduler-title\">December 14, 2026 – December 20, 2026</h2>"),
        "{}",
        cut(&body, "ui-scheduler-title", "</h")
    );
    // Lundi : 08:00Z est 9 h à Paris. Deux événements se chevauchent.
    let mon = day(&body, "2026-12-14");
    assert!(mon.contains("9:00 AM – 9:30 AM"), "{mon}");
    assert!(
        mon.contains("10:00 AM – 11:30 AM") && mon.contains("10:30 AM – 11:00 AM"),
        "{mon}"
    );
    assert!(mon.contains("data-cols=\"2\""), "{mon}");
    // Le texte d'une ligne est échappé, le lien de l'auteur est gardé.
    assert!(mon.contains("<a href=\"/m/3\">Notes &lt;b&gt;</a>"), "{mon}");
    assert!(!body.contains("Notes <b>"));
    // Une couleur par valeur de l'énumération, dans son ordre.
    assert!(
        cut(mon, "Stand-up", "</li>").len() > 1 && mon.contains("ui-scheduler-c1") && mon.contains("ui-scheduler-c2"),
        "{mon}"
    );
    assert!(day(&body, "2026-12-15").contains("ui-scheduler-c3"));
    // Mardi 23:30 → mercredi 01:30 (Paris) : coupé à minuit.
    let tue = day(&body, "2026-12-15");
    let wed = day(&body, "2026-12-16");
    assert!(tue.contains("Late") && wed.contains("Late"), "{tue}\n{wed}");
    // Jeudi 00:00 → samedi 00:00 : deux jours entiers, dans la ligne du haut.
    for d in ["2026-12-17", "2026-12-18"] {
        let col = day(&body, d);
        assert!(cut(col, "ui-scheduler-allday", "</ul>").contains("Fair"), "{d}: {col}");
    }
    assert!(!day(&body, "2026-12-19").contains("Fair"));
    // Sans fin : une heure.
    assert!(
        day(&body, "2026-12-18").contains("2:00 PM – 3:00 PM"),
        "{}",
        day(&body, "2026-12-18")
    );
    // Hors de la semaine : pas écrit.
    assert!(!body.contains("January"));
    // Aucun script, aucun style en ligne.
    assert!(!body.contains("<script") || !body.contains("scheduler."), "{body}");
    assert!(!body.contains("style=\""));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_header_links_keep_the_other_parameters_and_move_by_one_period() {
    let s = start("nav").await;
    let (_, body) = get(s.port, "/?day=2026-12-16&q=a%26b").await;
    let nav = cut(&body, "ui-scheduler-header", "</header>");
    for link in [
        "<a rel=\"prev\" href=\"/?q=a%26b&amp;day=2026-12-09\" aria-label=\"Previous\"></a>",
        "<a rel=\"next\" href=\"/?q=a%26b&amp;day=2026-12-23\" aria-label=\"Next\"></a>",
        "<a href=\"/?q=a%26b\">Today</a>",
        "<a href=\"/?day=2026-12-16&amp;q=a%26b&amp;view=day\">Day</a>",
        "<a href=\"/?day=2026-12-16&amp;q=a%26b&amp;view=month\">Month</a>",
    ] {
        assert!(nav.contains(link), "{link} in {nav}");
    }
    assert_eq!(nav.matches("aria-current=\"true\"").count(), 1);
    assert!(cut(nav, "aria-current=\"true\"", "</a>").contains("Week"), "{nav}");
    // Le jour : un jour d'écart. Le mois : le premier du mois voisin.
    let (_, body) = get(s.port, "/?day=2026-12-31&view=day").await;
    let nav = cut(&body, "ui-scheduler-header", "</header>");
    assert!(
        nav.contains("href=\"/?view=day&amp;day=2026-12-30\"")
            && nav.contains("href=\"/?view=day&amp;day=2027-01-01\""),
        "{nav}"
    );
    assert!(nav.contains("<a href=\"/?view=day\">Today</a>"), "{nav}");
    assert_eq!(body.matches("class=\"ui-scheduler-col").count(), 1);
    let (_, body) = get(s.port, "/?day=2027-01-31&view=month").await;
    let nav = cut(&body, "ui-scheduler-header", "</header>");
    assert!(
        nav.contains("href=\"/?view=month&amp;day=2026-12-01\"")
            && nav.contains("href=\"/?view=month&amp;day=2027-02-01\""),
        "{nav}"
    );
    assert!(body.contains("ui-scheduler ui-scheduler-month"));
    assert_eq!(body.matches("class=\"ui-scheduler-col").count() % 7, 0);
    assert!(
        body.contains("January 2027") && day(&body, "2027-01-04").contains("January"),
        "{nav}"
    );
    // Une vue inconnue, un jour mal écrit : la vue de départ, aujourd'hui.
    let (status, body) = get(s.port, "/?view=year").await;
    assert_eq!(status, 200);
    assert!(body.contains("ui-scheduler ui-scheduler-week"));
    assert_eq!(body.matches("aria-current=\"date\"").count(), 1);
    let (status, _) = get(s.port, "/?day=tomorrow").await;
    assert_eq!(status, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn options_and_language_change_the_first_view_and_the_words() {
    let s = start("fr").await;
    let (_, body) = get(s.port, "/fr?day=2026-12-14").await;
    assert!(
        body.contains(
            "<section lang=\"fr\" aria-label=\"Agenda\" class=\"ui-scheduler ui-scheduler-day ui-scheduler-sunday\">"
        ),
        "{body}"
    );
    assert!(
        body.contains("<h2 class=\"ui-scheduler-title\">lun. 14 décembre 2026</h2>"),
        "{}",
        cut(&body, "ui-scheduler-title", "</h")
    );
    // Heures sur 24 h en français ; sans fin, une heure.
    assert!(
        day(&body, "2026-12-14").contains("09:00 – 10:00"),
        "{}",
        day(&body, "2026-12-14")
    );
    assert!(
        body.contains(">Semaine</a>") && body.contains(">Aujourd'hui</a>") && body.contains("aria-label=\"Avant\""),
        "{body}"
    );
    // `sunday` : la semaine commence le dimanche 13.
    let (_, body) = get(s.port, "/fr?day=2026-12-14&view=week").await;
    let first = body.find("<time datetime=\"2026-12-13\">").expect("sunday first");
    assert!(first < body.find("<time datetime=\"2026-12-14\">").unwrap());
    assert!(!body.contains("<time datetime=\"2026-12-20\">"));
    // Une période vide le dit.
    let (_, body) = get(s.port, "/fr?day=2026-11-02").await;
    assert!(body.contains("ui-scheduler-empty") && body.contains("Rien"), "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_rating_is_rounded_to_the_half_star_and_kept_in_range() {
    let s = start("stars").await;
    let (_, body) = get(s.port, "/stars").await;
    let stars: Vec<&str> = body
        .match_indices("data-stars=\"")
        .map(|(i, _)| {
            let rest = &body[i + 12..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect();
    // 0 · 2,2 → 2 · 2,3 → 2,5 · 4,5 · 5 · 7 → 5 · -1 → 0, dans l'ordre des lignes.
    assert_eq!(stars, ["0", "4", "5", "9", "10", "10", "0"]);
    assert_eq!(
        body.matches("class=\"ui-rating ui-rating-read\" role=\"img\"").count(),
        7
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_step_of_the_served_page_is_the_current_one() {
    let s = start("steps").await;
    for (path, current) in [("/cart", "Cart"), ("/pay", "Pay")] {
        let (_, body) = get(s.port, path).await;
        assert_eq!(body.matches("aria-current=\"step\"").count(), 1, "{body}");
        assert!(
            body.contains(&format!("<a href=\"{path}\" aria-current=\"step\">{current}</a>")),
            "{body}"
        );
        assert!(!body.contains("aria-current=\"page\""), "{body}");
    }
}
