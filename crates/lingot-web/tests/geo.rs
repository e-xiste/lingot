//! Recherche géographique (8 décembre 2026), de bout en bout avec de vrais
//! comptes, sur un port éphémère.
//!
//! Bob et Mallory tiennent chacun une carte. Bob trouve ses lieux les plus
//! proches d'abord, avec leur distance, page après page ; jamais ceux de
//! Mallory, qui ne peut pas chercher dans la carte de Bob. Une zone invalide
//! rend 400 `invalid_param`. Un déplacement et une suppression se voient dans
//! la recherche suivante. Un rectangle public passe l'antiméridien. Une table
//! déjà remplie reçoit son index par `lingot migrate`, jamais par `serve`.

use lingot_store::Store;
use lingot_web::app::App;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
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

const JSON: (&str, &str) = ("content-type", "application/json");
const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");

const TOML: &str = "name = \"geo\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

/// La source sans recherche : celle d'une base déjà remplie.
const BASE: &str = "
table maps (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table places (
  id id primary key,
  map_id id not null references maps(id) on delete cascade,
  name text not null,
  lat decimal(6) not null,
  lon decimal(6) not null
);
table spots (
  id id primary key,
  name text not null,
  lat decimal(6),
  lon decimal(6)
);
predicate owns(m id) as exists (select 1 from maps x where x.id = :m and x.owner = session.user_id);
predicate owns_place(p id) as
  exists (select 1 from places x join maps m on m.id = x.map_id where x.id = :p and m.owner = session.user_id);

action new_map(name text) as
begin
  let m = insert into maps (name) values (:name) returning id;
  return :m as id;
end;
policy new_map: authenticated;
expose action new_map as post \"/api/maps\";

action add_place(map_id id, name text, lat decimal(6), lon decimal(6)) as
begin
  let p = insert into places (map_id, name, lat, lon) values (:map_id, :name, :lat, :lon) returning id;
  return :p as id;
end;
policy add_place: owns(:map_id);
expose action add_place as post \"/api/places\";

action move_place(id id, lat decimal(6), lon decimal(6)) as
begin
  update places set lat = :lat, lon = :lon where id = :id;
end;
policy move_place: owns_place(:id);
expose action move_place as put \"/api/places/{id}\";

action remove_place(id id) as
begin
  delete from places where id = :id;
end;
policy remove_place: owns_place(:id);
expose action remove_place as delete \"/api/places/{id}\";

action add_spot(name text, lat decimal(6), lon decimal(6)) as
begin
  let s = insert into spots (name, lat, lon) values (:name, :lat, :lon) returning id;
  return :s as id;
end;
policy add_spot: authenticated;
expose action add_spot as post \"/api/spots\";

view me() returns one as
  select u.id from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
";

/// Ce que la recherche ajoute à la source.
const GEO: &str = "
view near(map_id id, lat decimal(6), lon decimal(6), km decimal(3) = null) as
  select p.id, p.name, distance from places p
  where p.map_id = :map_id and within(p.lat, p.lon, :lat, :lon, :km)
  order by distance, p.id
  page 2;
policy near: owns(:map_id);
expose view near as get \"/api/maps/{map_id}/near\";

view spots_in(south decimal(6), west decimal(6), north decimal(6), east decimal(6)) as
  select s.id, s.name from spots s
  where inside(s.lat, s.lon, :south, :west, :north, :east)
  order by s.id desc
  limit 50;
policy spots_in: public;
expose view spots_in as get \"/api/spots\";
";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "login.html",
        "<form lingot-action=\"auth_login\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "signup.html",
        "<form lingot-action=\"auth_signup\" lingot-then=\"/settings\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    ),
    (
        "settings.html",
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    store: Arc<Store>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Served {
    async fn stop(mut self) {
        self.server.abort();
        let _ = (&mut self.server).await;
        self.store.close().unwrap();
        self.dir = PathBuf::new();
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn write_app(dir: &Path, source: &str) {
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), source).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-geo-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

async fn serve(dir: PathBuf) -> Served {
    let program = lingot_web::load_program(&dir).unwrap_or_else(|e| panic!("{e}"));
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store.clone(), program, None, false, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app, listener));
    Served {
        port,
        dir,
        store,
        server,
    }
}

async fn form(port: u16, page: &str, cookie: Option<&str>, action: &str, fields: &str) -> Resp {
    let headers: Vec<(&str, &str)> = cookie.iter().map(|c| ("cookie", *c)).collect();
    let shown = send(port, "GET", page, &headers, "").await;
    assert_eq!(shown.status, 200, "{page}: {}", shown.head);
    let anon;
    let cookie = match cookie {
        Some(c) => c,
        None => {
            anon = format!("lingot_anon={}", shown.cookie("lingot_anon").expect("anonymous cookie"));
            &anon
        }
    };
    let back = page.replace('/', "%2F");
    let body = format!("_csrf={}&_back={back}&{fields}", shown.hidden("_csrf"));
    send(
        port,
        "POST",
        &format!("/_action/{action}"),
        &[FORM, ("cookie", cookie)],
        &body,
    )
    .await
}

/// Un vrai compte, inscrit par le formulaire : l'en-tête `Authorization`
/// d'un jeton d'API.
async fn account(port: u16, name: &str) -> String {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    let session = format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    );
    let made = form(port, "/settings", Some(&session), "auth_create_token", "label=api").await;
    assert_eq!(made.status, 303, "{}", made.head);
    let flash = format!("{session}; lingot_flash={}", made.cookie("lingot_flash").unwrap());
    let shown = send(port, "GET", "/settings", &[("cookie", &flash)], "").await;
    let bearer = format!("Bearer {}", shown.text_of("t").expect("a token"));
    let me = send(port, "GET", "/api/me", &[("authorization", &bearer)], "").await;
    assert_eq!(me.status, 200, "{}", me.body);
    bearer
}

fn id_of(body: &str) -> u64 {
    body.split("\"id\":")
        .nth(1)
        .unwrap_or_else(|| panic!("{body}"))
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .unwrap()
}

async fn call(port: u16, method: &str, bearer: &str, path: &str, body: &str) -> Resp {
    send(port, method, path, &[JSON, ("authorization", bearer)], body).await
}

async fn place(port: u16, bearer: &str, map: u64, name: &str, lat: &str, lon: &str) -> u64 {
    let r = call(
        port,
        "POST",
        bearer,
        "/api/places",
        &format!("{{\"map_id\":{map},\"name\":\"{name}\",\"lat\":\"{lat}\",\"lon\":\"{lon}\"}}"),
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    id_of(&r.body)
}

/// Les lieux trouvés (`nom@distance`), toutes pages lues, et le statut de la
/// première réponse qui n'est pas 200 (ou 200).
async fn near(port: u16, bearer: &str, map: u64, query: &str) -> (u16, Vec<String>) {
    let mut found = Vec::new();
    let mut cursor = String::new();
    loop {
        let path = format!("/api/maps/{map}/near?{query}{cursor}");
        let r = send(port, "GET", &path, &[("authorization", bearer)], "").await;
        if r.status != 200 {
            return (r.status, vec![r.body]);
        }
        for row in r.body.split("\"name\":\"").skip(1) {
            let name = row.split('"').next().unwrap();
            // Un décimal : nombre JSON depuis le 29 décembre 2026 (#37).
            let dist = row
                .split("\"distance\":")
                .nth(1)
                .unwrap()
                .split([',', '}'])
                .next()
                .unwrap();
            found.push(format!("{name}@{dist}"));
        }
        match r.body.split("\"next_cursor\":\"").nth(1) {
            Some(c) => cursor = format!("&cursor={}", c.split('"').next().unwrap()),
            None => return (200, found),
        }
    }
}

fn v(xs: &[&str]) -> Vec<String> {
    xs.iter().map(|x| x.to_string()).collect()
}

const PARIS: &str = "lat=48.856600&lon=2.352200";

#[tokio::test(flavor = "multi_thread")]
async fn bob_finds_his_nearest_places_and_never_mallorys() {
    let dir = fresh_dir("main");
    write_app(&dir, &format!("{BASE}{GEO}"));
    let s = serve(dir).await;
    let port = s.port;
    let bob = account(port, "bob").await;
    let mallory = account(port, "mallory").await;
    let bm = id_of(&call(port, "POST", &bob, "/api/maps", "{\"name\":\"B\"}").await.body);
    let mm = id_of(&call(port, "POST", &mallory, "/api/maps", "{\"name\":\"M\"}").await.body);
    // Notre-Dame, Louvre, Tour Eiffel, Versailles, Lyon ; deux au même point.
    place(port, &bob, bm, "eiffel", "48.858370", "2.294481").await;
    let notre_dame = place(port, &bob, bm, "notre-dame", "48.852968", "2.349902").await;
    place(port, &bob, bm, "louvre", "48.860611", "2.337644").await;
    place(port, &bob, bm, "versailles", "48.804865", "2.120355").await;
    place(port, &bob, bm, "lyon", "45.764043", "4.835659").await;
    place(port, &bob, bm, "centre", "48.856600", "2.352200").await;
    place(port, &bob, bm, "centre-bis", "48.856600", "2.352200").await;
    place(port, &mallory, mm, "secret", "48.856700", "2.352300").await;

    // Les plus proches d'abord, à distance égale le plus ancien ; la distance
    // en kilomètres, au mètre près ; deux par page.
    assert_eq!(
        near(port, &bob, bm, &format!("{PARIS}&km=5")).await,
        (
            200,
            v(&[
                "centre@0.000",
                "centre-bis@0.000",
                "notre-dame@0.437",
                "louvre@1.155",
                "eiffel@4.227"
            ])
        )
    );
    assert_eq!(
        near(port, &bob, bm, &format!("{PARIS}&km=0.5")).await,
        (200, v(&["centre@0.000", "centre-bis@0.000", "notre-dame@0.437"]))
    );
    let (_, all) = near(port, &bob, bm, &format!("{PARIS}&km=1000")).await;
    assert_eq!(all.len(), 7);
    assert!(all[5] == "versailles@17.919" && all[6] == "lyon@391.493", "{all:?}");
    // Sans rayon : aucune ligne.
    assert_eq!(near(port, &bob, bm, PARIS).await, (200, v(&[])));
    // Mallory ne cherche pas dans la carte de Bob ; chez elle, que le sien.
    assert_eq!(near(port, &mallory, bm, &format!("{PARIS}&km=5")).await.0, 403);
    assert_eq!(
        near(port, &mallory, mm, &format!("{PARIS}&km=5")).await,
        (200, v(&["secret@0.013"]))
    );
    let anon = send(port, "GET", &format!("/api/maps/{bm}/near?{PARIS}&km=5"), &[], "").await;
    assert_eq!(anon.status, 401, "{}", anon.body);

    // Zone invalide : 400 `invalid_param`.
    for bad in [
        "lat=90.000001&lon=0&km=5",
        "lat=-91&lon=0&km=5",
        "lat=0&lon=180.5&km=5",
        "lat=0&lon=0&km=0",
        "lat=0&lon=0&km=-1",
        "lat=0&lon=0&km=1000.001",
        "lat=0&lon=0&km=5.0001",
        "lat=abc&lon=0&km=5",
    ] {
        let (status, body) = near(port, &bob, bm, bad).await;
        assert_eq!(status, 400, "{bad}: {body:?}");
        assert!(body[0].contains("invalid_param"), "{bad}: {body:?}");
    }

    // Déplacement, puis suppression : la recherche suivante les voit.
    let r = call(
        port,
        "PUT",
        &bob,
        &format!("/api/places/{notre_dame}"),
        "{\"lat\":\"45.764043\",\"lon\":\"4.835659\"}",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        near(port, &bob, bm, &format!("{PARIS}&km=1")).await,
        (200, v(&["centre@0.000", "centre-bis@0.000"]))
    );
    // Mallory ne déplace pas le lieu de Bob.
    let r = call(
        port,
        "PUT",
        &mallory,
        &format!("/api/places/{notre_dame}"),
        "{\"lat\":\"48.856600\",\"lon\":\"2.352200\"}",
    )
    .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = call(port, "DELETE", &bob, &format!("/api/places/{notre_dame}"), "").await;
    assert_eq!(r.status, 200, "{}", r.body);
    let (_, all) = near(port, &bob, bm, &format!("{PARIS}&km=1000")).await;
    assert_eq!(all.len(), 6);

    // Un rectangle public qui passe l'antiméridien (ouest > est).
    for (name, lat, lon) in [
        ("fidji", "-17.713400", "178.065000"),
        ("samoa", "-13.759000", "-172.104600"),
        ("paris", "48.856600", "2.352200"),
    ] {
        let r = call(
            port,
            "POST",
            &bob,
            "/api/spots",
            &format!("{{\"name\":\"{name}\",\"lat\":\"{lat}\",\"lon\":\"{lon}\"}}"),
        )
        .await;
        assert_eq!(r.status, 200, "{}", r.body);
    }
    let r = send(
        port,
        "GET",
        "/api/spots?south=-20&west=170&north=-10&east=-170",
        &[],
        "",
    )
    .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        r.body.contains("samoa") && r.body.contains("fidji") && !r.body.contains("paris"),
        "{}",
        r.body
    );
    let r = send(
        port,
        "GET",
        "/api/spots?south=-10&west=170&north=-20&east=-170",
        &[],
        "",
    )
    .await;
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(r.body.contains("invalid_param"), "{}", r.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_filled_table_gets_its_geographic_index_from_migrate() {
    let dir = fresh_dir("migrate");
    write_app(&dir, BASE);
    let (bob, map) = {
        let s = serve(dir.clone()).await;
        let bob = account(s.port, "bob").await;
        let map = id_of(&call(s.port, "POST", &bob, "/api/maps", "{\"name\":\"B\"}").await.body);
        place(s.port, &bob, map, "ancien", "48.856600", "2.352200").await;
        place(s.port, &bob, map, "loin", "45.764043", "4.835659").await;
        s.stop().await;
        (bob, map)
    };
    write_app(&dir, &format!("{BASE}{GEO}"));
    let program = lingot_web::load_program(&dir).unwrap();
    {
        let store = Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap();
        let refused = lingot_web::sync_schema(&store, &program, false).unwrap_err();
        assert!(refused.contains("rebuild indexes of places"), "{refused}");
        lingot_web::sync_schema(&store, &program, true).unwrap();
    }
    let s = serve(dir).await;
    assert_eq!(
        near(s.port, &bob, map, &format!("{PARIS}&km=10")).await,
        (200, v(&["ancien@0.000"]))
    );
}
