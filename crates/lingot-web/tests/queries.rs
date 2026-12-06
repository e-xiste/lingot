//! Requêtes de bout en bout : un catalogue public (`scan`), la liste
//! d'administration paginée avec recherche (`scan`, `contains`), les créneaux
//! libres d'une journée (`generate_series`).

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(": "))
    }
    fn cookie(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let v = l.strip_prefix("set-cookie: ")?.strip_prefix(name)?.strip_prefix('=')?;
            Some(v.split(';').next().unwrap_or("").to_string())
        })
    }
    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self.body.find(&key).unwrap_or_else(|| panic!("no field {name}")) + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
    /// Ce qui suit `label=` jusqu'au prochain `<`.
    fn shown(&self, label: &str) -> String {
        let key = format!("{label}=");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no {label} in {}", self.body))
            + key.len();
        self.body[at..].split('<').next().unwrap().to_string()
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !body.is_empty() {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let lowered: Vec<String> = head
        .lines()
        .map(|l| match l.split_once(": ") {
            Some((k, v)) => format!("{}: {v}", k.to_lowercase()),
            None => l.to_string(),
        })
        .collect();
    Resp {
        status: head[9..12].parse().unwrap(),
        head: lowered.join("\n"),
        body: body.to_string(),
    }
}

const SECRET: &str = "s3cret-de-test";
const OP: (&str, &str) = ("x-test-token", SECRET);
const JSON: (&str, &str) = ("content-type", "application/json");

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table staff (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table services (id id primary key, name text not null, price int not null, active bool not null default true);
table bookings (
  id id primary key,
  staff_id id not null references staff(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  client text not null,
  start timestamp not null,
  duration_min int not null
);
predicate is_staff() as exists (select 1 from staff s where s.user_id = session.user_id);

-- Catalogue public : toutes les prestations actives.
view catalogue() as
  select s.id, s.name, (s.price / 100) || ',' || lpad(s.price % 100, 2, '0') || ' €' as price
  from services s where s.active = true
  order by s.name, s.id limit 200 scan (services);
policy catalogue: public;
expose view catalogue as get \"/api/services\";

-- Liste d'administration : toutes les réservations, paginée, avec recherche.
view all_bookings(q text = null) as
  select b.id, b.client, s.name as service, b.start
  from bookings b join services s on s.id = b.service_id
  where (:q is null or contains(lower(b.client), lower(:q)) or contains(lower(s.name), lower(:q)))
  order by b.start desc, b.id page 2 scan (bookings);
policy all_bookings: is_staff();

-- Créneaux libres d'un membre du personnel, un jour donné.
view free_slots(staff_id id, day date, minutes int) as
  select :day + interval '9 hours' + g.value * interval '15 minutes' as start
  from generate_series(0, 35) g
  where :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute' <= :day + interval '18 hours'
    and not exists (select 1 from bookings b
      where b.staff_id = :staff_id
        and b.start < :day + interval '9 hours' + g.value * interval '15 minutes' + :minutes * interval '1 minute'
        and b.start > :day + interval '9 hours' + g.value * interval '15 minutes' - interval '4 hours'
        and b.start + b.duration_min * interval '1 minute' > :day + interval '9 hours' + g.value * interval '15 minutes')
  order by g.value limit 36;
policy free_slots: public;
expose view free_slots as get \"/api/staff/{staff_id}/slots\";

view numbers(n int) as select g.value from generate_series(1, :n) g order by g.value limit 1000;
policy numbers: public;
expose view numbers as get \"/api/numbers\";

-- Jeu de données, par l'opérateur.
action add_service(name text, price int, active bool = true) as
begin
  let id = insert into services (name, price, active) values (:name, :price, :active) returning id;
  return :id as id;
end;
policy add_service: operator;
expose action add_service as post \"/_test/services\";
action make_staff(email text) as
begin
  insert into staff (user_id) select u.id from auth_user u where u.email = :email;
  let id = select s.id from staff s join auth_user u on u.id = s.user_id where u.email = :email;
  return :id as id;
end;
policy make_staff: operator;
expose action make_staff as post \"/_test/staff\";
action add_booking(staff_id id, service_id id, client text, start timestamp, duration_min int = 30) as
begin
  insert into bookings (staff_id, service_id, client, start, duration_min)
    values (:staff_id, :service_id, :client, :start, :duration_min);
end;
policy add_booking: operator;
expose action add_booking as post \"/_test/bookings\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/\" () load services = catalogue() render \"home.html\";
page \"/admin\" (q text = null, cursor text = null)
  load bookings = all_bookings(q => :q, cursor => :cursor)
  render \"admin.html\";
";

const TEMPLATES: [(&str, &str); 4] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "home.html",
        "<ul>{{#each services.rows as s}}<li>{{s.name}} {{s.price}}</li>{{else}}<li>rien</li>{{/each}}</ul>",
    ),
    (
        "admin.html",
        "<form method=\"get\" action=\"/admin\"><input name=\"q\" value=\"{{params.q}}\"></form><ol>{{#each bookings.rows as b}}<li>{{b.client}} / {{b.service}}</li>{{else}}<li>aucune</li>{{/each}}</ol><p>next={{bookings.next_cursor}}</p>",
    ),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    _dir: PathBuf,
    _server: tokio::task::JoinHandle<std::io::Result<()>>,
}

async fn start(name: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-queries-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, Some(SECRET.to_string())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        _app: app,
        _dir: dir,
        _server: server,
    }
}

/// Appelle une action de l'opérateur et rend la valeur `id` de sa réponse.
async fn op(port: u16, path: &str, body: &str) -> String {
    let r = send(port, "POST", path, &[OP, JSON], body).await;
    assert_eq!(r.status, 200, "{path} {body}: {}", r.body);
    r.body
        .split("\"id\":")
        .nth(1)
        .map(|s| s.trim_end_matches('}'))
        .unwrap_or("")
        .to_string()
}

async fn signup(port: u16, email: &str) -> String {
    let form = ("content-type", "application/x-www-form-urlencoded");
    let page = send(port, "GET", "/signup", &[], "").await;
    assert_eq!(page.status, 200);
    let anon = page.cookie("lingot_anon").unwrap();
    let body = format!(
        "_csrf={}&_back=%2Fsignup&_then=%2F&email={email}&password=motdepasse",
        page.hidden("_csrf")
    );
    let done = send(
        port,
        "POST",
        "/_action/auth_signup",
        &[form, ("cookie", &format!("lingot_anon={anon}"))],
        &body,
    )
    .await;
    assert_eq!(done.status, 303, "{}", done.head);
    format!("lingot_session={}", done.cookie("lingot_session").unwrap())
}

/// Les éléments `<li>` d'une page.
fn items(r: &Resp) -> Vec<String> {
    r.body
        .split("<li>")
        .skip(1)
        .map(|s| s.split("</li>").next().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_public_catalogue_lists_every_active_service() {
    let s = start("catalogue").await;
    let port = s.port;
    // Vide d'abord : la page et l'API répondent sans session ni jeton.
    let home = send(port, "GET", "/", &[], "").await;
    assert_eq!((home.status, items(&home)), (200, vec!["rien".to_string()]));
    let api = send(port, "GET", "/api/services", &[], "").await;
    assert_eq!(
        (api.status, api.body.as_str()),
        (200, "{\"rows\":[],\"next_cursor\":null}")
    );

    for (name, price, active) in [
        ("Soin", 4500, true),
        ("Barbe", 1250, true),
        ("Ancienne coupe", 900, false),
        ("Coupe", 3005, true),
    ] {
        let body = format!("{{\"name\":\"{name}\",\"price\":{price},\"active\":{active}}}");
        op(port, "/_test/services", &body).await;
    }
    let home = send(port, "GET", "/", &[], "").await;
    assert_eq!(home.status, 200, "{}", home.body);
    assert_eq!(items(&home), ["Barbe 12,50 €", "Coupe 30,05 €", "Soin 45,00 €"]);
    let api = send(port, "GET", "/api/services", &[], "").await;
    assert_eq!(api.status, 200);
    assert!(
        api.body.contains("\"name\":\"Barbe\",\"price\":\"12,50 €\"")
            && api.body.find("Barbe") < api.body.find("Coupe")
            && api.body.find("Coupe") < api.body.find("Soin")
            && !api.body.contains("Ancienne"),
        "{}",
        api.body
    );
    // Un catalogue n'a pas de curseur.
    let bad = send(port, "GET", "/api/services?cursor=AAAA", &[], "").await;
    assert_eq!(bad.status, 400, "{}", bad.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn staff_page_through_every_booking_and_search_it() {
    let s = start("admin").await;
    let port = s.port;
    let cut = op(port, "/_test/services", "{\"name\":\"Coupe\",\"price\":3000}").await;
    let care = op(port, "/_test/services", "{\"name\":\"Soin du visage\",\"price\":4500}").await;

    // Anonyme : renvoyé à la connexion. Connecté sans être du personnel : 403.
    let anon = send(port, "GET", "/admin", &[], "").await;
    assert_eq!(
        (anon.status, anon.header("location")),
        (303, Some("/login")),
        "{}",
        anon.head
    );
    let alice = signup(port, "alice%40example.com").await;
    let cookie = [("cookie", alice.as_str())];
    let denied = send(port, "GET", "/admin", &cookie, "").await;
    assert_eq!(denied.status, 403, "{}", denied.body);

    let staff = op(port, "/_test/staff", "{\"email\":\"alice@example.com\"}").await;
    assert!(!staff.is_empty());
    let empty = send(port, "GET", "/admin", &cookie, "").await;
    assert_eq!(
        (empty.status, items(&empty), empty.shown("next")),
        (200, vec!["aucune".to_string()], String::new())
    );

    // Cinq réservations, de 09:00 à 13:00.
    for (i, (client, service)) in [
        ("Ana", &cut),
        ("Bob", &care),
        ("Hana", &cut),
        ("Carl", &cut),
        ("ANABELLE", &cut),
    ]
    .into_iter()
    .enumerate()
    {
        let body = format!(
            "{{\"staff_id\":{staff},\"service_id\":{service},\"client\":\"{client}\",\"start\":\"2026-12-07T{:02}:00:00Z\"}}",
            9 + i
        );
        op(port, "/_test/bookings", &body).await;
    }

    // Toutes, de la plus récente à la plus ancienne, deux par page.
    let mut seen = Vec::new();
    let mut path = "/admin".to_string();
    let mut sizes = Vec::new();
    loop {
        let page = send(port, "GET", &path, &cookie, "").await;
        assert_eq!(page.status, 200, "{path}: {}", page.body);
        sizes.push(items(&page).len());
        seen.extend(items(&page));
        let next = page.shown("next");
        if next.is_empty() {
            break;
        }
        path = format!("/admin?cursor={next}");
        assert!(sizes.len() < 10);
    }
    assert_eq!(sizes, [2, 2, 1]);
    assert_eq!(
        seen,
        [
            "ANABELLE / Coupe",
            "Carl / Coupe",
            "Hana / Coupe",
            "Bob / Soin du visage",
            "Ana / Coupe"
        ]
    );

    // Recherche sans casse dans le nom du client : trois résultats, deux pages,
    // le curseur passe par-dessus les lignes écartées.
    let first = send(port, "GET", "/admin?q=aNa", &cookie, "").await;
    assert_eq!(items(&first), ["ANABELLE / Coupe", "Hana / Coupe"]);
    assert!(first.body.contains("name=\"q\" value=\"aNa\""), "{}", first.body);
    let next = first.shown("next");
    assert!(!next.is_empty());
    let second = send(port, "GET", &format!("/admin?q=aNa&cursor={next}"), &cookie, "").await;
    assert_eq!(
        (items(&second), second.shown("next")),
        (vec!["Ana / Coupe".to_string()], String::new())
    );
    // Dans le nom de la prestation.
    let by_service = send(port, "GET", "/admin?q=VISAGE", &cookie, "").await;
    assert_eq!(
        (items(&by_service), by_service.shown("next")),
        (vec!["Bob / Soin du visage".to_string()], String::new())
    );
    // Les caractères de motif ne sont que des caractères.
    for q in ["%25", "_", "*", "A%25"] {
        let none = send(port, "GET", &format!("/admin?q={q}"), &cookie, "").await;
        assert_eq!((none.status, items(&none)), (200, vec!["aucune".to_string()]), "{q}");
    }
    // Recherche vide : comme sans recherche.
    let blank = send(port, "GET", "/admin?q=", &cookie, "").await;
    assert_eq!(items(&blank), ["ANABELLE / Coupe", "Carl / Coupe"]);
    // Un curseur illisible est une mauvaise requête, pas une première page.
    let bad = send(port, "GET", "/admin?cursor=%21%21", &cookie, "").await;
    assert_eq!(bad.status, 400, "{}", bad.body);

    // Les créneaux libres de ce membre, par l'API publique : la matinée est
    // prise de 09:00 à 14:00 (cinq réservations d'une demi-heure, toutes les
    // heures), donc 09:30 touche sans chevaucher.
    let slots = send(
        port,
        "GET",
        &format!("/api/staff/{staff}/slots?day=2026-12-07&minutes=30"),
        &[],
        "",
    )
    .await;
    assert_eq!(slots.status, 200, "{}", slots.body);
    let starts: Vec<&str> = slots.body.split("\"start\":\"").skip(1).map(|s| &s[11..16]).collect();
    assert_eq!(&starts[..6], ["09:30", "10:30", "11:30", "12:30", "13:30", "13:45"]);
    // 09:00 écarte deux créneaux, chacune des quatre autres en écarte trois.
    assert_eq!(starts.len(), 35 - 2 - 3 * 4);
    assert_eq!(starts.last(), Some(&"17:30"));
    // Trop de valeurs : `overflow`, une erreur de la requête.
    let ok = send(port, "GET", "/api/numbers?n=1000", &[], "").await;
    assert_eq!(ok.status, 200);
    let over = send(port, "GET", "/api/numbers?n=1001", &[], "").await;
    assert_eq!(over.status, 400, "{}", over.body);
    assert!(over.body.contains("\"code\":\"overflow\""), "{}", over.body);
}
