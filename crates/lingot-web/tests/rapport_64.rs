//! Rapport du testeur n° 64 (12 décembre 2026), tranche 6 des composants :
//! ce que le serveur écrit d'un agenda (heures de la donnée, couloirs
//! bornés, dates extrêmes, vue pleine, heure double), d'une étape courante,
//! d'une note absente, et la forme locale d'un `timestamp`.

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

// Paris : UTC+1 en janvier, recul d'heure le 31 octobre 2027 à 01:00Z.
const TOML: &str = "name = \"plan\"\n[server]\nport = 8080\ntimezone = \"Europe/Paris\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table meetings (id id primary key, title text not null, starts_at timestamp not null, ends_at timestamp,
  score decimal(1));
view agenda() as
  select m.id, m.title, m.starts_at, m.ends_at, m.score from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
view few() as
  select m.id, m.title, m.starts_at, m.ends_at from meetings m
  order by m.starts_at, m.id limit 3
  scan (meetings);
policy few: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (day date = null, view text = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
page \"/fixed\" ()
  load meetings = agenda()
  render \"fixed.html\" layout \"base.html\";
page \"/few\" (day date = null, view text = null)
  load meetings = few()
  render \"few.html\" layout \"base.html\";
page \"/few7\" (day date = null, view text = null)
  load meetings = few()
  render \"few7.html\" layout \"base.html\";
page \"/stars\" ()
  load meetings = agenda()
  render \"stars.html\" layout \"base.html\";
page \"/st\" (step int = 1) render \"st.html\" layout \"base.html\";
page \"/at\" (t timestamp = null) render \"at.html\" layout \"base.html\";
";

fn agenda(attrs: &str, labels: &str) -> String {
    format!(
        "<h1>Agenda</h1>
<div ui=\"scheduler\" lang=\"fr\" aria-label=\"Agenda\"{attrs} data-scheduler-labels=\"{labels}\">
{{{{#each meetings.rows as m}}}}<a href=\"/m/{{{{m.id}}}}\" data-start=\"{{{{m.starts_at}}}}\" data-end=\"{{{{m.ends_at}}}}\">{{{{m.title}}}}</a>{{{{/each}}}}
</div>"
    )
}

const PARAMS: &str = " data-scheduler-date=\"{{params.day}}\" data-scheduler-view=\"{{params.view}}\"";
const SEVEN: &str = "Avant|Après|Aujourd'hui|Jour|Semaine|Mois|Rien";

const STARS: &str = "<h1>Stars</h1><ul>{{#each meetings.rows as m}}<li><span ui=\"rating\" aria-label=\"{{m.title}}\" data-rating=\"{{m.score}}\"></span></li>{{/each}}</ul>";

const STEPS: &str = "<h1>Steps</h1>
<ol ui=\"steps\" id=\"q\"><li><a href=\"/st?step=1\">One</a></li><li><a href=\"/st?step=2\">Two</a></li><li><a href=\"/st?step=3\">Three</a></li></ol>
<ol ui=\"steps\" id=\"d\"><li><a href=\"/st\">Start</a></li><li><a href=\"/st?step=2&amp;x=1\">Then</a></li></ol>";

// Mardi 12 janvier 2027, heures de Paris entre parenthèses.
const ROWS: &str = "id,title,starts_at,ends_at,score
1,Court,2027-01-12T09:00:00Z,2027-01-12T09:05:00Z,0
2,Nul,2027-01-12T10:00:00Z,2027-01-12T10:00:00Z,
3,Envers,2027-01-12T12:00:00Z,2027-01-12T10:00:00Z,2.3
4,Soir,2027-01-12T22:50:00Z,2027-01-12T22:58:00Z,5
5,Minuit,2027-01-12T22:55:00Z,2027-01-12T23:05:00Z,5
6,Secondes,2027-01-12T13:59:59Z,2027-01-12T14:00:01Z,5
20,Salon,2027-01-19T23:00:00Z,2027-01-21T23:00:00Z,5
30,Double,2027-10-31T00:30:00Z,2027-10-31T01:30:00Z,5
31,Avant le recul,2027-10-31T00:15:00Z,2027-10-31T00:45:00Z,5
32,Hiver,2027-10-31T03:00:00Z,2027-10-31T04:00:00Z,5
40,Fin des temps,9999-12-31T10:00:00Z,9999-12-31T11:00:00Z,5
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
    let dir = std::env::temp_dir().join(format!("lingot-web-r64-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    let base = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>P</title></head><body>{{> content}}</body></html>";
    for (file, html) in [
        ("base.html", base.to_string()),
        ("login.html", "<h1>In</h1>".to_string()),
        ("home.html", agenda(PARAMS, SEVEN)),
        ("fixed.html", agenda("", SEVEN)),
        ("few.html", agenda(PARAMS, &format!("{SEVEN}|Tout n'est pas montré"))),
        ("few7.html", agenda(PARAMS, SEVEN)),
        ("stars.html", STARS.to_string()),
        ("st.html", STEPS.to_string()),
        ("at.html", "<h1>At</h1><p id=\"t\">{{params.t}}</p>".to_string()),
    ] {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    // Sept événements de front le jeudi 14 janvier, et sept à midi (UTC)
    // aujourd'hui et demain : la semaine en cours, quelle que soit l'heure.
    let mut rows = ROWS.to_string();
    for i in 0..7 {
        rows.push_str(&format!(
            "{},Front {i},2027-01-14T09:00:00Z,2027-01-14T10:00:00Z,5\n",
            50 + i
        ));
    }
    let today = lingot_store::value::now_micros().div_euclid(86_400_000_000) as i32;
    for (k, day) in [today, today + 1].into_iter().enumerate() {
        let mut d = String::new();
        lingot_store::value::format_date(day, &mut d);
        for i in 0..7 {
            rows.push_str(&format!("{},Ici {i},{d}T12:00:00Z,{d}T13:00:00Z,5\n", 100 + k * 10 + i));
        }
    }
    let seed = dir.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    std::fs::write(seed.join("meetings.csv"), rows).unwrap();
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

/// L'élément `<li>` de l'événement nommé.
fn event<'a>(col: &'a str, title: &str) -> &'a str {
    let end = col
        .find(&format!(">{title}</a>"))
        .unwrap_or_else(|| panic!("no {title} in {col}"));
    &col[col[..end].rfind("<li").unwrap()..end]
}

/// M1 : le minimum dessiné ne change ni l'heure écrite ni le jour.
#[tokio::test(flavor = "multi_thread")]
async fn a_short_event_keeps_its_hours_and_its_day_in_the_four_forms() {
    let s = start("m1").await;
    for view in ["day", "week"] {
        let (status, body) = get(s.port, &format!("/?day=2027-01-12&view={view}")).await;
        assert_eq!(status, 200);
        let tue = day(&body, "2027-01-12");
        // L'heure de fin est celle de la ligne ; le bloc fait une demi-heure.
        let short = event(tue, "Court");
        assert!(short.contains("10:00 – 10:05</time>"), "{view}: {short}");
        assert!(
            short.contains("data-n=\"02\"") && short.contains("ui-scheduler-short"),
            "{short}"
        );
        assert!(event(tue, "Secondes").contains("14:59 – 15:00</time>"), "{tue}");
        // Une durée nulle, une fin avant le début : un instant, à son début.
        assert!(
            event(tue, "Nul").contains("<time datetime=\"2027-01-12T11:00\">11:00</time>"),
            "{tue}"
        );
        assert!(
            event(tue, "Envers").contains("<time datetime=\"2027-01-12T13:00\">13:00</time>"),
            "{tue}"
        );
        // 23:50–23:58 reste le 12 ; 23:55–00:05 est coupé à minuit.
        assert!(event(tue, "Soir").contains("23:50 – 23:58</time>"), "{tue}");
        assert!(event(tue, "Minuit").contains("23:55 – 00:00</time>"), "{tue}");
        assert!(!tue.contains("10:15") && !tue.contains("00:05"), "{tue}");
        // Le bloc du soir tient dans la grille : il ne dépasse pas minuit.
        let late = event(tue, "Soir");
        let at: i64 = cut(late, "data-s=\"", "\" ")[8..10].parse().unwrap();
        let hours = cut(&body, "ui-scheduler-hours", "</ol>").matches("<li>").count() as i64;
        assert!(at + 2 <= hours * 4, "{late}, {hours} hours");
    }
    for view in ["day", "week", "month"] {
        let (_, body) = get(s.port, &format!("/?day=2027-01-13&view={view}")).await;
        let wed = day(&body, "2027-01-13");
        assert!(!wed.contains("Soir"), "{view}: a ghost of the evening before: {wed}");
        assert!(wed.contains("Minuit"), "{view}: {wed}");
        if view != "month" {
            assert!(event(wed, "Minuit").contains("00:00 – 00:05</time>"), "{wed}");
        }
    }
    // Le mois : l'heure de début seule ; rien n'apparaît deux fois.
    let (_, body) = get(s.port, "/?day=2027-01-12&view=month").await;
    assert_eq!(body.matches(">Soir</a>").count(), 1, "{body}");
    assert_eq!(body.matches(">Nul</a>").count(), 1);
    assert_eq!(body.matches(">Minuit</a>").count(), 2);
    assert!(event(day(&body, "2027-01-12"), "Court").contains(">10:00</time>"));
}

/// M2 : au-delà de quatre de front, trois couloirs et un lien « +N » vers
/// le jour, qui se montre en liste.
#[tokio::test(flavor = "multi_thread")]
async fn more_than_four_abreast_are_bounded_and_reachable() {
    let s = start("m2").await;
    let (_, body) = get(s.port, "/?day=2027-01-14&view=week").await;
    let thu = day(&body, "2027-01-14");
    assert!(
        thu.contains("<ol class=\"ui-scheduler-events\" data-cols=\"4\">"),
        "{thu}"
    );
    assert_eq!(thu.matches("ui-scheduler-over").count(), 4, "{thu}");
    assert_eq!(
        thu.matches(">Front ").count(),
        7,
        "every event is written, for the narrow list"
    );
    assert!(
        // Rapport n° 65, n3 (changement délibéré) : le lien dit son jour.
        thu.contains("<li class=\"ui-scheduler-event ui-scheduler-more\" data-s=\"40\" data-n=\"04\"><a href=\"/?day=2027-01-14&amp;view=day\" aria-label=\"+4, 14 janvier 2027\">+4</a></li>"),
        "{thu}"
    );
    // Un autre jour de la même semaine garde ses couloirs.
    assert!(!day(&body, "2027-01-12").contains("ui-scheduler-more"));
    assert!(!body.contains("ui-scheduler-list"));
    // Le jour : une liste, tous les événements, aucune place de grille.
    let (_, body) = get(s.port, "/?day=2027-01-14&view=day").await;
    assert!(
        body.contains("class=\"ui-scheduler ui-scheduler-day ui-scheduler-list\""),
        "{body}"
    );
    let thu = day(&body, "2027-01-14");
    assert_eq!(thu.matches(">Front ").count(), 7);
    assert!(
        !thu.contains("data-s=") && !thu.contains("ui-scheduler-over") && !thu.contains("ui-scheduler-more"),
        "{thu}"
    );
    assert!(thu.contains("10:00 – 11:00</time>"), "{thu}");
    // Quatre de front ou moins : la grille du jour.
    let (_, body) = get(s.port, "/?day=2027-01-12&view=day").await;
    assert!(
        !body.contains("ui-scheduler-list") && body.contains("data-s="),
        "{body}"
    );
    // Sans paramètres de page, « +N » n'aurait pas d'adresse : la semaine
    // se montre en liste, tout y est.
    let (_, body) = get(s.port, "/fixed").await;
    assert!(
        body.contains("class=\"ui-scheduler ui-scheduler-week ui-scheduler-list\""),
        "{body}"
    );
    assert!(!body.contains("ui-scheduler-more") && !body.contains("ui-scheduler-over") && !body.contains("data-cols"));
    assert!(body.matches(">Ici ").count() >= 7, "{body}");
}

/// m1 : tout jour que le type `date` écrit se montre ; aux bornes, le lien
/// qui en sortirait n'a pas d'adresse.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_and_the_last_day_of_the_calendar_are_shown() {
    let s = start("dates").await;
    let (status, body) = get(s.port, "/?day=9999-12-31&view=day").await;
    assert_eq!(status, 200);
    assert!(day(&body, "9999-12-31").contains("Fin des temps"), "{body}");
    let nav = cut(&body, "ui-scheduler-nav", "</div>");
    assert!(
        nav.contains("<a rel=\"next\" aria-disabled=\"true\" aria-label=\"Après\"></a>"),
        "{nav}"
    );
    assert!(nav.contains("day=9999-12-30"), "{nav}");
    assert!(!body.contains("10000"), "{body}");
    for view in ["week", "month"] {
        let (status, body) = get(s.port, &format!("/?day=9999-12-31&view={view}")).await;
        assert_eq!(status, 200, "{view}");
        assert!(
            body.contains("Fin des temps") && !body.contains("10000"),
            "{view}: {body}"
        );
    }
    // L'an 0 est une date du type (`0000-01-01` à `9999-12-31`).
    for view in ["day", "week", "month"] {
        let (status, body) = get(s.port, &format!("/?day=0000-01-01&view={view}")).await;
        assert_eq!(status, 200, "{view}");
        assert!(body.contains("<time datetime=\"0000-01-01\">"), "{view}: {body}");
        assert!(
            cut(&body, "ui-scheduler-nav", "</div>").contains("<a rel=\"prev\" aria-disabled=\"true\""),
            "{view}"
        );
    }
    let (_, body) = get(s.port, "/?day=0001-01-01&view=day").await;
    assert!(body.contains("<time datetime=\"0001-01-01\">"), "{body}");
}

/// m2 : une vue qui a rendu autant de lignes que sa borne le dit.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_view_says_that_events_may_be_missing() {
    let s = start("full").await;
    let (_, body) = get(s.port, "/few?day=2027-01-12&view=day").await;
    assert!(
        body.contains("<p class=\"ui-scheduler-empty\" role=\"status\">Tout n'est pas montré</p>"),
        "{body}"
    );
    // Sans huitième texte : une marque tout de même.
    let (_, body) = get(s.port, "/few7?day=2027-01-12&view=day").await;
    assert!(
        body.contains("<p class=\"ui-scheduler-empty\" role=\"status\">…</p>"),
        "{body}"
    );
    // Une vue qui n'atteint pas sa borne ne dit rien.
    let (_, body) = get(s.port, "/?day=2027-01-12&view=day").await;
    assert!(!body.contains("role=\"status\""), "{body}");
}

/// m3 : une heure locale qui existe deux fois porte son décalage.
#[tokio::test(flavor = "multi_thread")]
async fn an_hour_that_exists_twice_carries_its_offset() {
    let s = start("dst").await;
    let (_, body) = get(s.port, "/?day=2027-10-31&view=day").await;
    let sun = day(&body, "2027-10-31");
    assert!(
        event(sun, "Double").contains("02:30 UTC+2 – 02:30 UTC+1</time>"),
        "{sun}"
    );
    assert!(
        event(sun, "Avant le recul").contains("02:15 UTC+2 – 02:45 UTC+2</time>"),
        "{sun}"
    );
    // Hors de l'heure double, rien de plus.
    assert!(event(sun, "Hiver").contains("04:00 – 05:00</time>"), "{sun}");
    let (_, body) = get(s.port, "/?day=2027-01-12&view=day").await;
    assert!(!body.contains("UTC"), "{body}");
}

/// m6 : aujourd'hui est dit par un lien, une journée entière par ses jours,
/// et aucune liste vide n'est annoncée.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_screen_reader_meets_in_an_agenda() {
    let s = start("a11y").await;
    let (_, body) = get(s.port, "/").await;
    assert_eq!(body.matches("aria-current=\"date\"").count(), 1, "{body}");
    assert!(!body.contains("ui-scheduler-today\" aria-current"), "{body}");
    let cur = &body[..body.find(" aria-current=\"date\"").unwrap()];
    assert!(
        cur[cur.rfind('<').unwrap()..].starts_with("<a href=\"/?day="),
        "on the link of the day"
    );
    assert!(!body.contains("<ul class=\"ui-scheduler-allday\"></ul>"), "{body}");
    assert!(!body.contains("<ol class=\"ui-scheduler-events\"></ol>"), "{body}");
    // Sans lien vers le jour : sur le titre du jour.
    let (_, body) = get(s.port, "/fixed").await;
    assert!(
        body.contains("<h3 class=\"ui-scheduler-date\" aria-current=\"date\">"),
        "{body}"
    );
    // Mercredi 20 et jeudi 21 janvier, jours entiers (00:00 à 00:00, Paris).
    let (_, body) = get(s.port, "/?day=2027-01-20&view=week").await;
    for d in ["2027-01-20", "2027-01-21"] {
        let all = cut(day(&body, d), "ui-scheduler-allday", "</ul>");
        assert!(
            all.contains("<span>20 janvier 2027 – 21 janvier 2027</span> <a href=\"/m/20\">Salon</a>"),
            "{d}: {all}"
        );
    }
    assert!(day(&body, "2027-01-19").contains("<ol class=\"ui-scheduler-events\" aria-hidden=\"true\"></ol>"));
}

/// M3 : une seule étape courante, choisie par l'adresse et sa requête.
#[tokio::test(flavor = "multi_thread")]
async fn one_current_step_by_the_address_and_its_query() {
    let s = start("steps").await;
    for (path, q, d) in [
        // Sans `step`, sa valeur par défaut (1) désigne la première.
        ("/st", "One", "Start"),
        ("/st?step=1", "One", "Start"),
        ("/st?step=2", "Two", "Start"),
        ("/st?step=3", "Three", "Start"),
        // Le lien qui nomme le plus de paramètres de l'adresse l'emporte.
        ("/st?step=2&x=1", "Two", "Then"),
        ("/st?step=9", "", "Start"),
    ] {
        let (status, body) = get(s.port, path).await;
        assert_eq!(status, 200);
        let lists: Vec<&str> = body.split("<ol").skip(1).collect();
        for (list, want) in [(lists[0], q), (lists[1], d)] {
            let marks = list.matches("aria-current=\"step\"").count();
            assert_eq!(marks, usize::from(!want.is_empty()), "{path}: {list}");
            if !want.is_empty() {
                assert!(
                    list.contains(&format!(" aria-current=\"step\">{want}</a>")),
                    "{path}: {list}"
                );
            }
        }
    }
}

/// m19 : une note absente n'est pas un zéro.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_rating_is_not_a_zero() {
    let s = start("stars").await;
    let (_, body) = get(s.port, "/stars").await;
    assert!(
        body.contains("aria-label=\"Court\" class=\"ui-rating ui-rating-read\" role=\"img\" data-stars=\"0\""),
        "{body}"
    );
    assert!(
        body.contains("aria-label=\"Nul\" class=\"ui-rating ui-rating-read\" role=\"img\" data-stars=\"\""),
        "{body}"
    );
}

/// Hors lot : ce qu'envoie un champ `datetime-local` est lu dans le fuseau
/// de l'application (Paris, UTC+1 en janvier ; UTC+2 en juillet).
#[tokio::test(flavor = "multi_thread")]
async fn a_datetime_local_field_fills_a_timestamp_in_the_application_time_zone() {
    let s = start("local").await;
    for (sent, read) in [
        ("2027-01-12T10:00", "2027-01-12T09:00:00Z"),
        ("2027-07-12T10:00", "2027-07-12T08:00:00Z"),
        ("2027-01-12T10:00:30", "2027-01-12T09:00:30Z"),
        ("2027-01-12T10:00:00%2B05:00", "2027-01-12T05:00:00Z"),
    ] {
        let (status, body) = get(s.port, &format!("/at?t={sent}")).await;
        assert_eq!(status, 200, "{sent}");
        assert!(body.contains(&format!("<p id=\"t\">{read}</p>")), "{sent}: {body}");
    }
    let (status, _) = get(s.port, "/at?t=2027-01-12T25:00").await;
    assert_eq!(status, 400);
}
