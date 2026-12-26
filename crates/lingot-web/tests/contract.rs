//! Contrat des réponses de l'API, de bout en bout et octet pour octet : une
//! application de réservation commune à tous les tests de ce fichier.
//!
//! Organisation : `SOURCE` et `TEMPLATES` décrivent l'application (ajoute-y
//! tables, vues, actions et pages) ; `start` la sert sur un port libre ;
//! `get`, `post_op` et `seed` font les requêtes. Chaque test monte sa propre
//! base par `start("<nom unique>")`, puis `seed` y met le jeu de données
//! commun. Un test par construction du contrat.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Outils HTTP ----

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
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

/// `GET` anonyme : statut et corps.
async fn get(port: u16, path: &str) -> (u16, String) {
    let r = send(port, "GET", path, &[], "").await;
    (r.status, r.body)
}

const SECRET: &str = "s3cret-de-test";

/// `GET` avec la session d'un compte.
async fn get_as(port: u16, path: &str, session: &str) -> (u16, String) {
    let r = send(port, "GET", path, &[("cookie", session)], "").await;
    (r.status, r.body)
}

/// Crée un compte par le formulaire d'inscription ; rend son cookie de
/// session et son identifiant.
async fn signup(port: u16, email: &str) -> (String, u64) {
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
    let session = format!("lingot_session={}", done.cookie("lingot_session").unwrap());
    let (status, me) = get_as(port, "/me", &session).await;
    assert_eq!(status, 200, "{me}");
    let uid = me.trim_start_matches("uid=").parse().unwrap_or_else(|_| panic!("{me}"));
    (session, uid)
}

/// Page d'erreur de Lingot : statut, raison et phrase.
fn error_html(title: &str, reason: &str, hint: &str) -> String {
    let status = match title {
        "Bad Request" => "400",
        "Forbidden" => "403",
        "Not Found" => "404",
        "Unprocessable Entity" => "422",
        other => panic!("{other}"),
    };
    error_html_status(status, title, reason, hint)
}

fn error_html_status(status: &str, title: &str, reason: &str, hint: &str) -> String {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body><h1 data-lingot-status=\"{status}\" data-lingot-reason=\"{reason}\">{status} {title}</h1><p>{hint}</p></body></html>"
    )
}

/// Appelle une action de l'opérateur (routes `/_test/...`) et rend la valeur
/// `id` de sa réponse.
async fn post_op(port: u16, path: &str, body: &str) -> u64 {
    let headers = [("x-test-token", SECRET), ("content-type", "application/json")];
    let r = send(port, "POST", path, &headers, body).await;
    assert_eq!(r.status, 200, "{path} {body}: {}", r.body);
    r.body
        .split("\"id\":")
        .nth(1)
        .map(|s| s.trim_end_matches('}'))
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no id in {}", r.body))
}

// ---- Application commune ----

const TOML: &str = "name = \"resa\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/resa.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table staff (id id primary key, name text not null);
table services (id id primary key, name text not null, minutes int not null, active bool not null default true);
table clients (id id primary key, name text not null);
table bookings (
  id id primary key,
  staff_id id not null references staff(id) on delete cascade,
  service_id id not null references services(id) on delete restrict,
  client_id id references clients(id) on delete cascade,
  start timestamp not null
);

-- Objets imbriqués, vue paginée : `service` et `client` (jointure à gauche).
view staff_bookings(staff_id id) as
  select b.id, s.id as service.id, c.id as client.id, s.name as service.name, b.start, c.name as client.name
  from bookings b join services s on s.id = b.service_id left join clients c on c.id = b.client_id
  where b.staff_id = :staff_id
  order by b.start, b.id page 2;
policy staff_bookings: public;
expose view staff_bookings as get \"/api/staff/{staff_id}/bookings\";

-- Les mêmes, triés par un alias pointé, avec `limit`.
view staff_bookings_by_service(staff_id id) as
  select b.id, s.name as service.name, s.minutes as service.minutes
  from bookings b join services s on s.id = b.service_id
  where b.staff_id = :staff_id
  order by service.name, b.id limit 10;
policy staff_bookings_by_service: public;
expose view staff_bookings_by_service as get \"/api/staff/{staff_id}/by-service\";

-- Un objet, ses objets imbriqués et un tableau de lignes à objet imbriqué.
view booking(id id) returns one as
  select b.id, s.id as service.id, s.name as service.name, c.id as client.id, c.name as client.name,
         array(select x.id, k.name as client.name from bookings x left join clients k on k.id = x.client_id
               where x.staff_id = b.staff_id order by x.start, x.id limit 10) as same_staff
  from bookings b join services s on s.id = b.service_id left join clients c on c.id = b.client_id
  where b.id = :id;
policy booking: public;
expose view booking as get \"/api/bookings/{id}\";

-- Créneaux d'une prestation : une suite dans `array(...)`. Quatre heures
-- pleines dès 9 h ; la prestation doit finir à 13 h au plus tard.
view service_slots(service_id id, staff_id id, day date) returns one as
  select array(select :day + interval '9 hours' + g.value * interval '1 hour' as starts_at
               from generate_series(0, 3) g
               where :day + interval '9 hours' + g.value * interval '1 hour' + s.minutes * interval '1 minute'
                       <= :day + interval '13 hours'
                 and not exists (select 1 from bookings b
                   where b.staff_id = :staff_id
                     and b.start = :day + interval '9 hours' + g.value * interval '1 hour')
               order by g.value limit 4) as slots
  from services s where s.id = :service_id and s.active = true;
policy service_slots: public;
expose view service_slots as get \"/api/services/{service_id}/slots\";

-- Jeu de données, par l'opérateur.
action add_staff(name text) as
begin
  let id = insert into staff (name) values (:name) returning id;
  return :id as id;
end;
policy add_staff: operator;
expose action add_staff as post \"/_test/staff\";
action add_service(name text, minutes int, active bool = true) as
begin
  let id = insert into services (name, minutes, active) values (:name, :minutes, :active) returning id;
  return :id as id;
end;
policy add_service: operator;
expose action add_service as post \"/_test/services\";
action add_client(name text) as
begin
  let id = insert into clients (name) values (:name) returning id;
  return :id as id;
end;
policy add_client: operator;
expose action add_client as post \"/_test/clients\";
action add_booking(staff_id id, service_id id, start timestamp, client_id id = null) as
begin
  let id = insert into bookings (staff_id, service_id, client_id, start)
    values (:staff_id, :service_id, :client_id, :start) returning id;
  return :id as id;
end;
policy add_booking: operator;
expose action add_booking as post \"/_test/bookings\";

-- Taille de page choisie par l'appelant : 2 par défaut, 3 au plus.
view staff_agenda(staff_id id) as
  select b.id from bookings b where b.staff_id = :staff_id order by b.start, b.id page 2 max 3;
policy staff_agenda: public;
expose view staff_agenda as get \"/api/staff/{staff_id}/agenda\";
page \"/agenda/{staff_id}\" (staff_id id, cursor text = null, limit int = null)
  load a = staff_agenda(staff_id => :staff_id, cursor => :cursor, limit => :limit)
  render \"agenda.html\";

-- Conditions d'entrée d'une vue : 400 par défaut, 404 et 422 déclarés.
view staff_day(staff_id id, day date, n int = null) returns one as
  check :day between '2027-03-01' and '2027-03-31' else 'day_out_of_range'
  check exists (select 1 from staff s where s.id = :staff_id) else 'unknown_staff' status 404
  check :n > 0 else 'bad_n' status 422
  select count(*) as bookings from bookings b
  where b.staff_id = :staff_id and b.start >= :day + interval '0 seconds' and b.start < :day + 1 + interval '0 seconds';
policy staff_day: public;
expose view staff_day as get \"/api/staff/{staff_id}/day\";
page \"/day/{staff_id}\" (staff_id id, day date, n int = null)
  load d = staff_day(staff_id => :staff_id, day => :day, n => :n) render \"day.html\";

-- La règle passe avant les conditions d'entrée.
table owners (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
view owner_day(day date) returns one as
  check :day >= '2027-03-01' else 'too_early' status 409
  select o.id, :day as day from owners o where o.user_id = session.user_id;
policy owner_day: exists (select 1 from owners o where o.user_id = session.user_id);
expose view owner_day as get \"/api/owner/day\";
page \"/owner\" (day date) load d = owner_day(day => :day) render \"owner.html\";
action add_owner(user_id id) as
begin
  let id = insert into owners (user_id) values (:user_id) returning id;
  return :id as id;
end;
policy add_owner: operator;
expose action add_owner as post \"/_test/owners\";
page \"/signup\" () render \"signup.html\";
page \"/me\" () authenticated render \"me.html\";
page \"/tokens\" () authenticated render \"tokens.html\";

-- Réponse d'une action par une vue : `returns <vue>(...)`.
action book(staff_id id, service_id id, start timestamp, client_id id = null) as
begin
  check :start >= '2027-01-01T00:00:00Z' else 'too_early' status 409;
  let id = insert into bookings (staff_id, service_id, client_id, start)
    values (:staff_id, :service_id, :client_id, :start) returning id;
  return :id as id;
end;
policy book: authenticated;
expose action book as post \"/api/bookings\" status 201 returns booking(id => id);
-- La même action, sans `returns` : sa réponse est son `return`.
expose action book as put \"/api/bookings\" status 201;

-- Une vue qui peut refuser (règle), échouer (`check`) ou ne rien trouver
-- (prestation inactive) : l'action, elle, est validée.
view owned_booking(id id, day date = null) returns one as
  check :day is null or :day >= '2027-03-01' else 'too_early' status 409
  select b.id, s.name as service.name
  from bookings b join services s on s.id = b.service_id
  where b.id = :id and s.active = true;
policy owned_booking: exists (select 1 from owners o where o.user_id = session.user_id);
action book_owned(staff_id id, service_id id, start timestamp, day date = null) as
begin
  let id = insert into bookings (staff_id, service_id, start) values (:staff_id, :service_id, :start) returning id;
  return :id as id;
end;
policy book_owned: authenticated;
expose action book_owned as post \"/api/owned-bookings\" status 201 returns owned_booking(id => id, day => day);

-- Un `check` dont le code porte le nom d'un code du serveur.
view staff_card(staff_id id) returns one as
  check exists (select 1 from staff s where s.id = :staff_id) else 'not_found' status 404
  select s.id, s.name from staff s where s.id = :staff_id;
policy staff_card: public;
expose view staff_card as get \"/api/staff/{staff_id}/card\";

-- `download` sur une vue à `check`.
table docs (id id primary key, owner id not null references auth_user(id) on delete cascade, doc file not null);
view doc_file(id id, v int = null) returns one as
  check :v is null or :v = 1 else 'bad_version' status 422
  select d.doc from docs d where d.id = :id and d.owner = session.user_id;
policy doc_file: authenticated;
download \"/docs/{id}\" (id id, v int = null) from doc_file(id => :id, v => :v);

page \"/login\" () render \"login.html\";
page \"/staff/{staff_id}\" (staff_id id) load bookings = staff_bookings(staff_id => :staff_id) render \"staff.html\";
page \"/bookings/{id}\" (id id) load booking = booking(id => :id) render \"booking.html\";
";

const TEMPLATES: [(&str, &str); 9] = [
    (
        "tokens.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/tokens\"><input name=\"label\"><button>ok</button></form>",
    ),
    ("login.html", "<p>login</p>"),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    ("me.html", "uid={{session.user_id}}"),
    (
        "agenda.html",
        "{{#each a.rows as b}}<i>{{b.id}}</i>{{/each}}{{#if a.next_cursor}}<a href=\"/agenda/{{params.staff_id}}?limit={{params.limit}}&amp;cursor={{a.next_cursor}}\">suite</a>{{/if}}",
    ),
    ("day.html", "<p>{{d.bookings}}</p>"),
    ("owner.html", "<p>{{d.id}} {{d.day}}</p>"),
    (
        "staff.html",
        "<ul>{{#each bookings.rows as b}}<li><a href=\"/services/{{b.service.id}}\">{{b.service.name}}</a> {{#if b.client.id}}{{b.client.name}}{{else}}libre{{/if}}</li>{{/each}}</ul>",
    ),
    (
        "booking.html",
        "<h1>{{booking.service.name}}</h1><p>{{booking.client.name}}</p>{{#each booking.same_staff as x}}<i>{{x.id}}:{{x.client.name}}</i>{{/each}}",
    ),
];

struct Served {
    port: u16,
    _app: Arc<App>,
    _dir: PathBuf,
    _server: tokio::task::JoinHandle<std::io::Result<()>>,
}

/// Sert l'application commune sur une base neuve. `name` : unique par test.
async fn start(name: &str) -> Served {
    start_with(name, TOML).await
}

/// Comme `start`, avec un autre `lingot.toml`.
async fn start_with(name: &str, toml: &str) -> Served {
    let dir = std::env::temp_dir().join(format!("lingot-web-contract-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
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

/// Identifiants du jeu de données commun.
struct Seed {
    staff: u64,
    /// « Révision », 60 minutes.
    service: u64,
    /// « Diagnostic », 120 minutes.
    long: u64,
    /// Prestation inactive.
    retired: u64,
    client: u64,
    /// Réservation de 09:00 le 2027-03-02, avec client.
    first: u64,
    /// Réservation de 11:00 le même jour, sans client.
    second: u64,
}

async fn seed(port: u16) -> Seed {
    let staff = post_op(port, "/_test/staff", "{\"name\":\"Lou\"}").await;
    let service = post_op(port, "/_test/services", "{\"name\":\"Révision\",\"minutes\":60}").await;
    let long = post_op(port, "/_test/services", "{\"name\":\"Diagnostic\",\"minutes\":120}").await;
    let retired = post_op(
        port,
        "/_test/services",
        "{\"name\":\"Ancienne\",\"minutes\":30,\"active\":false}",
    )
    .await;
    let client = post_op(port, "/_test/clients", "{\"name\":\"Ana <b>\"}").await;
    let first = post_op(
        port,
        "/_test/bookings",
        &format!("{{\"staff_id\":{staff},\"service_id\":{service},\"start\":\"2027-03-02T09:00:00Z\",\"client_id\":{client}}}"),
    )
    .await;
    let second = post_op(
        port,
        "/_test/bookings",
        &format!("{{\"staff_id\":{staff},\"service_id\":{long},\"start\":\"2027-03-02T11:00:00Z\"}}"),
    )
    .await;
    Seed {
        staff,
        service,
        long,
        retired,
        client,
        first,
        second,
    }
}

// ---- Objets imbriqués : alias pointé ----

#[tokio::test(flavor = "multi_thread")]
async fn a_dotted_alias_nests_an_object_in_rows_and_in_one() {
    let s = start("nested").await;
    let port = s.port;
    let d = seed(port).await;
    let Seed {
        staff,
        service,
        long,
        client,
        first,
        second,
        ..
    } = d;

    // Vue `page` : l'objet à la place de sa première clé, ses clés dans
    // l'ordre du `select`. Jointure à gauche sans ligne : l'objet reste, ses
    // valeurs sont `null`.
    assert_eq!(
        get(port, &format!("/api/staff/{staff}/bookings")).await,
        (
            200,
            format!(
                "{{\"rows\":[{{\"id\":{first},\"service\":{{\"id\":{service},\"name\":\"Révision\"}},\"client\":{{\"id\":{client},\"name\":\"Ana <b>\"}},\"start\":\"2027-03-02T09:00:00Z\"}},{{\"id\":{second},\"service\":{{\"id\":{long},\"name\":\"Diagnostic\"}},\"client\":{{\"id\":null,\"name\":null}},\"start\":\"2027-03-02T11:00:00Z\"}}],\"next_cursor\":null}}"
            )
        )
    );
    // Vue `limit`, triée par l'alias pointé `service.name`.
    assert_eq!(
        get(port, &format!("/api/staff/{staff}/by-service")).await,
        (
            200,
            format!(
                "{{\"rows\":[{{\"id\":{second},\"service\":{{\"name\":\"Diagnostic\",\"minutes\":120}}}},{{\"id\":{first},\"service\":{{\"name\":\"Révision\",\"minutes\":60}}}}],\"next_cursor\":null}}"
            )
        )
    );
    // `returns one`, avec un tableau dont les lignes portent un objet.
    assert_eq!(
        get(port, &format!("/api/bookings/{first}")).await,
        (
            200,
            format!(
                "{{\"id\":{first},\"service\":{{\"id\":{service},\"name\":\"Révision\"}},\"client\":{{\"id\":{client},\"name\":\"Ana <b>\"}},\"same_staff\":[{{\"id\":{first},\"client\":{{\"name\":\"Ana <b>\"}}}},{{\"id\":{second},\"client\":{{\"name\":null}}}}]}}"
            )
        )
    );
    assert_eq!(
        get(port, &format!("/api/bookings/{second}")).await,
        (
            200,
            format!(
                "{{\"id\":{second},\"service\":{{\"id\":{long},\"name\":\"Diagnostic\"}},\"client\":{{\"id\":null,\"name\":null}},\"same_staff\":[{{\"id\":{first},\"client\":{{\"name\":\"Ana <b>\"}}}},{{\"id\":{second},\"client\":{{\"name\":null}}}}]}}"
            )
        )
    );
    assert_eq!(
        get(port, "/api/bookings/999").await,
        (404, "{\"error\":{\"code\":\"not_found\"}}".to_string())
    );

    // Gabarits : `{{b.service.name}}`, dans une boucle, une condition, une
    // URL, un `returns one` et les lignes d'un `array`.
    assert_eq!(
        get(port, &format!("/staff/{staff}")).await,
        (
            200,
            format!(
                "<ul><li><a href=\"/services/{service}\">Révision</a> Ana &lt;b&gt;</li><li><a href=\"/services/{long}\">Diagnostic</a> libre</li></ul>"
            )
        )
    );
    assert_eq!(
        get(port, &format!("/bookings/{first}")).await,
        (
            200,
            format!("<h1>Révision</h1><p>Ana &lt;b&gt;</p><i>{first}:Ana &lt;b&gt;</i><i>{second}:</i>")
        )
    );
}

// ---- Suite dans `array(...)` ----

#[tokio::test(flavor = "multi_thread")]
async fn a_series_in_an_array_lists_the_free_slots_of_a_service() {
    let s = start("slots").await;
    let port = s.port;
    let d = seed(port).await;
    let slots = |service: u64, day: &str| format!("/api/services/{service}/slots?staff_id={}&day={day}", d.staff);

    // Un `array` à une colonne est une liste d'objets à une clé. Une heure de
    // prestation : 9 h, 10 h, 11 h, 12 h, moins les créneaux pris (9 h, 11 h).
    assert_eq!(
        get(port, &slots(d.service, "2027-03-02")).await,
        (
            200,
            "{\"slots\":[{\"starts_at\":\"2027-03-02T10:00:00Z\"},{\"starts_at\":\"2027-03-02T12:00:00Z\"}]}"
                .to_string()
        )
    );
    // Deux heures : la durée, lue sur la ligne externe, écarte midi.
    assert_eq!(
        get(port, &slots(d.long, "2027-03-02")).await,
        (
            200,
            "{\"slots\":[{\"starts_at\":\"2027-03-02T10:00:00Z\"}]}".to_string()
        )
    );
    // Un jour sans réservation.
    assert_eq!(
        get(port, &slots(d.long, "2027-03-03")).await,
        (
            200,
            "{\"slots\":[{\"starts_at\":\"2027-03-03T09:00:00Z\"},{\"starts_at\":\"2027-03-03T10:00:00Z\"},{\"starts_at\":\"2027-03-03T11:00:00Z\"}]}"
                .to_string()
        )
    );
    // La prestation manque ou n'est plus active : 404, pas une liste vide.
    for missing in [d.retired, 999] {
        assert_eq!(
            get(port, &slots(missing, "2027-03-02")).await,
            (404, "{\"error\":{\"code\":\"not_found\"}}".to_string())
        );
    }
}

// ---- Taille de page choisie par l'appelant : `page n max m` ----

fn invalid_limit() -> (u16, String) {
    (
        400,
        "{\"error\":{\"code\":\"invalid_param\",\"param\":\"limit\",\"expected\":\"an integer from 1 to 3\"}}"
            .to_string(),
    )
}

/// `next_cursor` d'une réponse `{"rows": ..., "next_cursor": "..."}`.
fn next_cursor(body: &str) -> String {
    let at = body.find("\"next_cursor\":\"").unwrap_or_else(|| panic!("{body}")) + 15;
    body[at..].split('"').next().unwrap().to_string()
}

fn ids(rows: &[u64]) -> String {
    rows.iter()
        .map(|n| format!("{{\"id\":{n}}}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_caller_chooses_the_page_size_with_limit() {
    let s = start("limit").await;
    let port = s.port;
    let d = seed(port).await;
    // Cinq réservations, dans l'ordre de leur début.
    let mut all = vec![d.first, d.second];
    for hour in [12, 13, 14] {
        all.push(
            post_op(
                port,
                "/_test/bookings",
                &format!(
                    "{{\"staff_id\":{},\"service_id\":{},\"start\":\"2027-03-02T{hour}:00:00Z\"}}",
                    d.staff, d.service
                ),
            )
            .await,
        );
    }
    let agenda = format!("/api/staff/{}/agenda", d.staff);
    let page = |query: String| {
        let path = format!("{agenda}{query}");
        async move { get(port, &path).await }
    };
    // Défaut : la taille déclarée, 2.
    let (status, body) = page(String::new()).await;
    let after2 = next_cursor(&body);
    assert_eq!(
        (status, body),
        (
            200,
            format!("{{\"rows\":[{}],\"next_cursor\":\"{after2}\"}}", ids(&all[..2]))
        )
    );
    // `limit` vide : 400. Règle changée le 26 décembre 2026 (agent neuf de
    // Notes) : avant, le défaut ; une valeur vide n'est pas un entier, et
    // l'absence donne déjà le défaut.
    assert_eq!(page("?limit=".into()).await.0, 400);
    // `limit=1`, puis le maximum.
    let (status, body) = page("?limit=1".into()).await;
    let after1 = next_cursor(&body);
    assert_eq!(
        (status, body),
        (
            200,
            format!("{{\"rows\":[{}],\"next_cursor\":\"{after1}\"}}", ids(&all[..1]))
        )
    );
    let (status, body) = page("?limit=3".into()).await;
    let after3 = next_cursor(&body);
    assert_eq!(
        (status, body),
        (
            200,
            format!("{{\"rows\":[{}],\"next_cursor\":\"{after3}\"}}", ids(&all[..3]))
        )
    );
    // Hors bornes ou mal formé : 400, le paramètre et ce qui est attendu.
    for bad in ["0", "4", "abc", "-1", "1.5", "+2", "99999999999999999999", "%20"] {
        assert_eq!(page(format!("?limit={bad}")).await, invalid_limit(), "{bad}");
    }
    // Donné deux fois : paramètre inconnu, comme `cursor`.
    assert_eq!(
        page("?limit=1&limit=2".into()).await,
        (
            400,
            "{\"error\":{\"code\":\"invalid_param\",\"param\":\"limit\",\"expected\":\"a declared parameter, given once\"}}"
                .to_string()
        )
    );
    // Un curseur suivi avec des tailles différentes : 1, puis 3, puis le
    // défaut ; `next_cursor` est `null` à la fin.
    let (status, body) = page(format!("?limit=3&cursor={after1}")).await;
    let after4 = next_cursor(&body);
    assert_eq!(
        (status, body),
        (
            200,
            format!("{{\"rows\":[{}],\"next_cursor\":\"{after4}\"}}", ids(&all[1..4]))
        )
    );
    assert_eq!(
        page(format!("?cursor={after4}")).await,
        (200, format!("{{\"rows\":[{}],\"next_cursor\":null}}", ids(&all[4..])))
    );
    // La dernière page, exactement pleine : pas de suite annoncée.
    assert_eq!(
        page(format!("?cursor={after3}&limit=2")).await,
        (200, format!("{{\"rows\":[{}],\"next_cursor\":null}}", ids(&all[3..])))
    );
    // Un curseur illisible reste refusé, quelle que soit la taille.
    assert_eq!(
        page("?limit=2&cursor=!!".into()).await,
        (400, "{\"error\":{\"code\":\"invalid_cursor\"}}".to_string())
    );

    // Sans `max`, `limit` n'est pas un paramètre de la vue.
    assert_eq!(
        get(port, &format!("/api/staff/{}/bookings?limit=1", d.staff)).await,
        (
            400,
            "{\"error\":{\"code\":\"invalid_param\",\"param\":\"limit\",\"expected\":\"a declared parameter, given once\"}}"
                .to_string()
        )
    );

    // Page HTML : `limit` est un paramètre de la page, passé au `load`.
    let html = |query: &str| {
        let path = format!("/agenda/{}{query}", d.staff);
        async move { get(port, &path).await }
    };
    let items = |rows: &[u64]| rows.iter().map(|n| format!("<i>{n}</i>")).collect::<String>();
    assert_eq!(
        html("").await,
        (
            200,
            format!(
                "{}<a href=\"/agenda/{}?limit=&amp;cursor={after2}\">suite</a>",
                items(&all[..2]),
                d.staff
            )
        )
    );
    assert_eq!(
        html("?limit=1").await,
        (
            200,
            format!(
                "{}<a href=\"/agenda/{}?limit=1&amp;cursor={after1}\">suite</a>",
                items(&all[..1]),
                d.staff
            )
        )
    );
    assert_eq!(
        html(&format!("?limit=3&cursor={after2}")).await,
        (200, items(&all[2..]))
    );
    // Mal formé : comme tout paramètre de page ; hors bornes : de même.
    assert_eq!(
        html("?limit=abc").await,
        (
            400,
            error_html("Bad Request", "invalid_param", "parameter `limit`: expected int")
        )
    );
    for bad in ["0", "4", "-1"] {
        assert_eq!(
            html(&format!("?limit={bad}")).await,
            (
                400,
                error_html(
                    "Bad Request",
                    "invalid_param",
                    "parameter `limit`: expected an integer from 1 to 3"
                )
            ),
            "{bad}"
        );
    }
}

// ---- Conditions d'entrée d'une vue : `check ... else 'code'` ----

#[tokio::test(flavor = "multi_thread")]
async fn a_view_check_answers_with_its_code_and_status() {
    let s = start("view-check").await;
    let port = s.port;
    let d = seed(port).await;
    let code = |status: u16, code: &str| (status, format!("{{\"error\":{{\"code\":\"{code}\"}}}}"));
    let day = |staff: u64, query: &str| {
        let path = format!("/api/staff/{staff}/day?{query}");
        async move { get(port, &path).await }
    };
    // Tout passe : la requête répond.
    assert_eq!(
        day(d.staff, "day=2027-03-02&n=1").await,
        (200, "{\"bookings\":2}".to_string())
    );
    assert_eq!(
        day(d.staff, "day=2027-03-03&n=1").await,
        (200, "{\"bookings\":0}".to_string())
    );
    // 400 par défaut, avec le code choisi.
    assert_eq!(day(d.staff, "day=2027-04-01&n=1").await, code(400, "day_out_of_range"));
    // `status 404`, puis `status 422`.
    assert_eq!(day(999, "day=2027-03-02&n=1").await, code(404, "unknown_staff"));
    assert_eq!(day(d.staff, "day=2027-03-02&n=0").await, code(422, "bad_n"));
    // Une condition `null` échoue : `n` absent vaut `null`.
    assert_eq!(day(d.staff, "day=2027-03-02").await, code(422, "bad_n"));
    // Dans l'ordre de la source : la première qui échoue répond.
    assert_eq!(day(999, "day=2027-04-01&n=0").await, code(400, "day_out_of_range"));
    assert_eq!(day(999, "day=2027-03-02&n=0").await, code(404, "unknown_staff"));
    // Un paramètre mal formé est refusé avant toute condition.
    assert_eq!(
        day(999, "day=demain").await,
        (
            400,
            "{\"error\":{\"code\":\"invalid_param\",\"param\":\"day\",\"expected\":\"date (YYYY-MM-DD), required\"}}"
                .to_string()
        )
    );

    // Page HTML : la page d'erreur du statut, le code pour raison.
    let hint = "a `check` of view `staff_day` refused these parameters";
    let html = |staff: u64, query: &str| {
        let path = format!("/day/{staff}?{query}");
        async move { get(port, &path).await }
    };
    assert_eq!(html(d.staff, "day=2027-03-02&n=1").await, (200, "<p>2</p>".to_string()));
    assert_eq!(
        html(d.staff, "day=2027-04-01&n=1").await,
        (400, error_html("Bad Request", "day_out_of_range", hint))
    );
    assert_eq!(
        html(999, "day=2027-03-02&n=1").await,
        (404, error_html("Not Found", "unknown_staff", hint))
    );
    assert_eq!(
        html(d.staff, "day=2027-03-02").await,
        (422, error_html("Unprocessable Entity", "bad_n", hint))
    );
    // L'en-tête d'erreur porte le code.
    let r = send(port, "GET", &format!("/day/{}?day=2027-04-01&n=1", d.staff), &[], "").await;
    assert!(r.head.contains("x-lingot-error: day_out_of_range"), "{}", r.head);
    let r = send(port, "GET", "/api/staff/999/day?day=2027-03-02&n=1", &[], "").await;
    assert!(r.head.contains("x-lingot-error: unknown_staff"), "{}", r.head);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_policy_of_a_view_is_judged_before_its_checks() {
    let s = start("view-check-policy").await;
    let port = s.port;
    let (owner, owner_id) = signup(port, "owner%40example.com").await;
    let (guest, _) = signup(port, "guest%40example.com").await;
    let made = post_op(port, "/_test/owners", &format!("{{\"user_id\":{owner_id}}}")).await;

    // Anonyme : le refus de la règle, jamais le code de la condition.
    assert_eq!(
        get(port, "/api/owner/day?day=2020-01-01").await,
        (401, "{\"error\":{\"code\":\"unauthenticated\"}}".to_string())
    );
    let r = send(port, "GET", "/owner?day=2020-01-01", &[], "").await;
    assert_eq!(r.status, 303);
    assert!(r.head.contains("location: /login"), "{}", r.head);
    // Un compte que la règle refuse : 403 de la règle, que la condition
    // tienne ou non.
    for day in ["2020-01-01", "2027-03-02"] {
        assert_eq!(
            get_as(port, &format!("/owner?day={day}"), &guest).await,
            (
                403,
                error_html("Forbidden", "policy", "the policy of `owner_day` refused this user")
            )
        );
    }
    // Le compte admis : la condition répond, avec son statut.
    assert_eq!(
        get_as(port, "/owner?day=2020-01-01", &owner).await,
        (
            409,
            error_html_status(
                "409",
                "Conflict",
                "too_early",
                "a `check` of view `owner_day` refused these parameters"
            )
        )
    );
    assert_eq!(
        get_as(port, "/owner?day=2027-03-02", &owner).await,
        (200, format!("<p>{made} 2027-03-02</p>"))
    );
}

// ---- Réponse d'une action par une vue : `returns <vue>(...)` ----

/// Crée un jeton d'API pour la session donnée ; rend la valeur de l'en-tête
/// `Authorization`.
async fn bearer(port: u16, session: &str) -> String {
    let page = send(port, "GET", "/tokens", &[("cookie", session)], "").await;
    assert_eq!(page.status, 200, "{}", page.body);
    let body = format!(
        "_csrf={}&_back=%2Ftokens&_then=%2Ftokens&label=api",
        page.hidden("_csrf")
    );
    let form = ("content-type", "application/x-www-form-urlencoded");
    let made = send(
        port,
        "POST",
        "/_action/auth_create_token",
        &[form, ("cookie", session)],
        &body,
    )
    .await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/tokens", &[("cookie", &flash)], "").await;
    let token = shown
        .body
        .split("<code id=\"t\">")
        .nth(1)
        .unwrap_or_else(|| panic!("{}", shown.body));
    format!("Bearer {}", token.split('<').next().unwrap())
}

/// Appel JSON avec un jeton : statut et corps.
async fn call(port: u16, method: &str, path: &str, auth: &str, body: &str) -> (u16, String) {
    let r = send(
        port,
        method,
        path,
        &[("authorization", auth), ("content-type", "application/json")],
        body,
    )
    .await;
    (r.status, r.body)
}

fn code(status: u16, code: &str) -> (u16, String) {
    (status, format!("{{\"error\":{{\"code\":\"{code}\"}}}}"))
}

/// Nombre de réservations d'un membre de l'équipe, lu par l'API.
async fn bookings_of(port: u16, staff: u64) -> usize {
    let (status, body) = get(port, &format!("/api/staff/{staff}/by-service")).await;
    assert_eq!(status, 200, "{body}");
    body.matches("\"service\":").count()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_exposed_action_answers_with_a_view() {
    let s = start("returns").await;
    let port = s.port;
    let d = seed(port).await;
    let (session, _) = signup(port, "ana%40example.com").await;
    let auth = bearer(port, &session).await;
    let body = format!(
        "{{\"staff_id\":{},\"service_id\":{},\"start\":\"2027-03-02T10:00:00Z\",\"client_id\":{}}}",
        d.staff, d.service, d.client
    );

    // 201 et l'objet de la vue, objets imbriqués et tableau compris.
    let (status, made) = call(port, "POST", "/api/bookings", &auth, &body).await;
    let id = d.second + 1;
    assert_eq!(
        (status, made.as_str()),
        (
            201,
            format!(
                "{{\"id\":{id},\"service\":{{\"id\":{},\"name\":\"Révision\"}},\"client\":{{\"id\":{},\"name\":\"Ana <b>\"}},\"same_staff\":[{{\"id\":{},\"client\":{{\"name\":\"Ana <b>\"}}}},{{\"id\":{id},\"client\":{{\"name\":\"Ana <b>\"}}}},{{\"id\":{},\"client\":{{\"name\":null}}}}]}}",
                d.service, d.client, d.first, d.second
            )
            .as_str()
        )
    );
    // Octet pour octet la réponse de `GET` sur la vue.
    assert_eq!(get(port, &format!("/api/bookings/{id}")).await, (200, made));

    // Sans `returns`, la réponse est le `return` de l'action, inchangée.
    assert_eq!(
        call(port, "PUT", "/api/bookings", &auth, &body).await,
        (201, format!("{{\"id\":{}}}", id + 1))
    );
    // L'action refuse : son erreur, la vue n'est pas lue, rien n'est écrit.
    let early = body.replace("2027-03-02", "2026-03-02");
    assert_eq!(
        call(port, "POST", "/api/bookings", &auth, &early).await,
        code(409, "too_early")
    );
    assert_eq!(
        send(
            port,
            "POST",
            "/api/bookings",
            &[("content-type", "application/json")],
            &body
        )
        .await
        .status,
        401
    );
    assert_eq!(bookings_of(port, d.staff).await, 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_view_of_an_answer_may_refuse_after_the_write() {
    let s = start("returns-refused").await;
    let port = s.port;
    let d = seed(port).await;
    let (owner, owner_id) = signup(port, "owner%40example.com").await;
    let (guest, _) = signup(port, "guest%40example.com").await;
    post_op(port, "/_test/owners", &format!("{{\"user_id\":{owner_id}}}")).await;
    let owner = bearer(port, &owner).await;
    let guest = bearer(port, &guest).await;
    let book = |service: u64, extra: &str| {
        format!(
            "{{\"staff_id\":{},\"service_id\":{service},\"start\":\"2027-03-02T15:00:00Z\"{extra}}}",
            d.staff
        )
    };
    let path = "/api/owned-bookings";
    assert_eq!(bookings_of(port, d.staff).await, 2);

    // La règle de la vue refuse l'appelant : 403, et la réservation existe.
    assert_eq!(
        call(port, "POST", path, &guest, &book(d.service, "")).await,
        code(403, "forbidden")
    );
    assert_eq!(bookings_of(port, d.staff).await, 3);
    // Un `check` de la vue échoue : son code et son statut ; l'écriture reste.
    assert_eq!(
        call(port, "POST", path, &owner, &book(d.service, ",\"day\":\"2020-01-01\"")).await,
        code(409, "too_early")
    );
    assert_eq!(bookings_of(port, d.staff).await, 4);
    // La vue ne trouve pas la ligne (prestation inactive) : 404, écriture faite.
    assert_eq!(
        call(port, "POST", path, &owner, &book(d.retired, "")).await,
        code(404, "not_found")
    );
    assert_eq!(bookings_of(port, d.staff).await, 5);
    // Tout passe : 201, l'objet de la vue ; un paramètre de l'action (`day`)
    // est passé à la vue.
    assert_eq!(
        call(port, "POST", path, &owner, &book(d.long, ",\"day\":\"2027-03-02\"")).await,
        (
            201,
            format!("{{\"id\":{},\"service\":{{\"name\":\"Diagnostic\"}}}}", d.second + 4)
        )
    );
    assert_eq!(bookings_of(port, d.staff).await, 6);
}

// ---- Compléments : règle d'une vue à `check` par jeton, `download` ----

#[tokio::test(flavor = "multi_thread")]
async fn a_token_refused_by_the_policy_never_reaches_the_checks() {
    let s = start("view-check-bearer").await;
    let port = s.port;
    let (owner, owner_id) = signup(port, "owner%40example.com").await;
    let (guest, _) = signup(port, "guest%40example.com").await;
    let made = post_op(port, "/_test/owners", &format!("{{\"user_id\":{owner_id}}}")).await;
    let owner = bearer(port, &owner).await;
    let guest = bearer(port, &guest).await;
    let day = |auth: String, day: &'static str| async move {
        let r = send(
            port,
            "GET",
            &format!("/api/owner/day?day={day}"),
            &[("authorization", &auth)],
            "",
        )
        .await;
        (r.status, r.body)
    };
    // 403 de la règle, que la condition tienne ou non.
    assert_eq!(day(guest.clone(), "2020-01-01").await, code(403, "forbidden"));
    assert_eq!(day(guest, "2027-03-02").await, code(403, "forbidden"));
    // Le compte admis atteint la condition, puis la requête.
    assert_eq!(day(owner.clone(), "2020-01-01").await, code(409, "too_early"));
    assert_eq!(
        day(owner, "2027-03-02").await,
        (200, format!("{{\"id\":{made},\"day\":\"2027-03-02\"}}"))
    );
    // Un jeton inconnu : 401.
    assert_eq!(
        day("Bearer lgt_nope".to_string(), "2027-03-02").await,
        code(401, "unauthenticated")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_answers_the_error_page_of_a_view_check() {
    let s = start("view-check-download").await;
    let port = s.port;
    let (session, _) = signup(port, "ana%40example.com").await;
    // Anonyme : la règle d'abord, renvoi à la page de connexion.
    let r = send(port, "GET", "/docs/1?v=2", &[], "").await;
    assert_eq!(r.status, 303);
    assert!(r.head.contains("location: /login"), "{}", r.head);
    // La condition échoue : page d'erreur de son statut, son code en raison
    // et dans l'en-tête.
    let r = send(port, "GET", "/docs/1?v=2", &[("cookie", &session)], "").await;
    assert_eq!(
        (r.status, r.body),
        (
            422,
            error_html(
                "Unprocessable Entity",
                "bad_version",
                "a `check` of view `doc_file` refused these parameters"
            )
        )
    );
    assert!(r.head.contains("x-lingot-error: bad_version"), "{}", r.head);
    // La condition tient, aucun fichier : 404.
    assert_eq!(
        get_as(port, "/docs/1?v=1", &session).await,
        (
            404,
            // Texte changé le 24 décembre 2026 (rapport n° 84, m5).
            error_html("Not Found", "not_found", "`doc_file`: not found")
        )
    );
}

// ---- Codes d'erreur du contrat : `[api.errors]` ----

#[tokio::test(flavor = "multi_thread")]
async fn server_error_codes_are_renamed_in_api_answers() {
    let toml = format!(
        "{TOML}[api.errors]\ninvalid_param = \"invalid\"\ninvalid_cursor = \"invalid\"\nunauthenticated = \"unauthorized\"\nnot_found = \"missing\"\nmethod_not_allowed = \"wrong_method\"\n"
    );
    let s = start_with("api-errors", &toml).await;
    let port = s.port;
    let d = seed(port).await;
    let staff = d.staff;

    // `invalid_param` : le nom du contrat, `param` et `expected` gardés ; le
    // statut ne change pas, l'en-tête garde le code d'origine.
    let r = send(port, "GET", &format!("/api/staff/{staff}/agenda?limit=abc"), &[], "").await;
    assert_eq!(
        (r.status, r.body.as_str()),
        (
            400,
            "{\"error\":{\"code\":\"invalid\",\"param\":\"limit\",\"expected\":\"an integer from 1 to 3\"}}"
        )
    );
    assert!(r.head.contains("x-lingot-error: invalid_param"), "{}", r.head);
    // `limit=` vide : mal formé aussi (agent neuf de Notes, 26 décembre 2026).
    let r = send(port, "GET", &format!("/api/staff/{staff}/agenda?limit="), &[], "").await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("\"param\":\"limit\""), "{}", r.body);
    assert_eq!(
        get(port, &format!("/api/staff/{staff}/day?day=demain")).await,
        (
            400,
            "{\"error\":{\"code\":\"invalid\",\"param\":\"day\",\"expected\":\"date (YYYY-MM-DD), required\"}}"
                .to_string()
        )
    );
    // `invalid_cursor`.
    let r = send(port, "GET", &format!("/api/staff/{staff}/agenda?cursor=AAAA"), &[], "").await;
    assert_eq!((r.status, r.body), code(400, "invalid"));
    assert!(r.head.contains("x-lingot-error: invalid_cursor"), "{}", r.head);
    // `unauthenticated` : règle d'une vue, jeton inconnu.
    assert_eq!(
        get(port, "/api/owner/day?day=2027-03-02").await,
        code(401, "unauthorized")
    );
    assert_eq!(
        call(port, "GET", "/api/owner/day?day=2027-03-02", "Bearer lgt_nope", "").await,
        code(401, "unauthorized")
    );
    // `not_found` du serveur : `returns one` sans ligne, route inconnue.
    assert_eq!(get(port, "/api/bookings/999").await, code(404, "missing"));
    assert_eq!(get(port, "/api/nope").await, code(404, "missing"));
    // `method_not_allowed`, avec son en-tête `Allow`.
    let r = send(port, "DELETE", "/api/bookings/1", &[], "").await;
    assert_eq!((r.status, r.body), code(405, "wrong_method"));
    assert!(r.head.contains("allow: GET"), "{}", r.head);
    // Un code non renommé reste tel quel (avec un jeton : sans lui, la
    // route répond 401 avant de regarder le corps).
    let (session, _) = signup(port, "codes@example.org").await;
    let token = bearer(port, &session).await;
    let r = send(port, "POST", "/api/bookings", &[("authorization", &token)], "{}").await;
    assert_eq!((r.status, r.body), code(415, "unsupported_media_type"));

    // Le code d'un `check` ne se renomme pas, même s'il porte le nom d'un
    // code du serveur.
    assert_eq!(get(port, "/api/staff/999/card").await, code(404, "not_found"));
    assert_eq!(
        get(port, "/api/staff/999/day?day=2027-03-02&n=1").await,
        code(404, "unknown_staff")
    );
    assert_eq!(
        get(port, &format!("/api/staff/{staff}/card")).await,
        (200, format!("{{\"id\":{staff},\"name\":\"Lou\"}}"))
    );

    // Les pages HTML ne sont pas concernées.
    assert_eq!(
        get(port, "/bookings/999").await,
        (
            404,
            // Texte changé le 24 décembre 2026 (rapport n° 84, m5).
            error_html("Not Found", "not_found", "`booking`: not found")
        )
    );
    let r = send(port, "GET", &format!("/agenda/{staff}?limit=abc"), &[], "").await;
    assert_eq!(r.status, 400);
    assert!(r.body.contains("data-lingot-reason=\"invalid_param\""), "{}", r.body);
    assert!(r.head.contains("x-lingot-error: invalid_param"), "{}", r.head);
    let r = send(port, "GET", "/nope", &[], "").await;
    assert_eq!(r.status, 404);
    assert!(r.body.contains("data-lingot-reason=\"no_route\""), "{}", r.body);
}
