//! Révocation des jetons d'API, de bout en bout par HTTP : par libellé, en
//! entier, par le jeton lui-même, pour un autre compte sous dérogation, et
//! sur une base créée avant l'index des jetons par compte.

use lingot_exec::auth;
use lingot_store::Store;
use lingot_store::schema::{TREE_AUTH_TOKENS, TREE_AUTH_TOKENS_BY_USER};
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
    /// Texte de l'élément `<tag id="id">`.
    fn text_of(&self, id: &str) -> Option<String> {
        let at = self.body.find(&format!(" id=\"{id}\">"))?;
        let rest = &self.body[at..];
        Some(rest[rest.find('>')? + 1..].split('<').next()?.to_string())
    }
}

async fn send(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    // Une requête sans corps n'annonce pas de longueur.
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

const TOML: &str = "name = \"jetons\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/j.redb\"\n";

const SOURCE: &str = "
table members (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  admin bool not null default false,
  unique (user_id)
);
predicate is_admin() as
  exists (select 1 from members m where m.user_id = session.user_id and m.admin);

view me() returns one as select u.id, u.email from auth_user u where u.id = session.user_id;
policy me: authenticated;
expose view me as get \"/api/me\";

-- L'action intégrée, par l'API : le compte est celui du jeton.
expose action auth_revoke_tokens as delete \"/api/tokens\";

action revoke_mine(label text = null) as
begin
  auth_revoke_tokens(session.user_id, :label);
  return 'done' as state;
end;
policy revoke_mine: authenticated;
expose action revoke_mine as post \"/api/revoke\";

action promote() as
begin
  insert into members (user_id, admin) values (session.user_id, true);
end;
policy promote: authenticated unscoped (members);
expose action promote as post \"/api/promote\";

action expel(uid id, label text = null) as
begin
  auth_revoke_tokens(:uid, :label);
end;
policy expel: is_admin() unscoped (auth_user);
expose action expel as post \"/api/expel\";

page \"/login\" () render \"login.html\";
page \"/signup\" () render \"signup.html\";
page \"/settings\" () render \"settings.html\";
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
        "{{#if request.result.token}}<code id=\"t\">{{request.result.token}}</code>{{/if}}<p id=\"r\">{{request.result.revoked}}</p><form lingot-action=\"auth_create_token\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form><form lingot-action=\"auth_revoke_tokens\" lingot-then=\"/settings\"><input name=\"label\"><button>ok</button></form>",
    ),
];

struct Served {
    port: u16,
    dir: PathBuf,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Écrit l'application dans un dossier neuf.
fn write_app(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-web-tok-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    for (file, html) in TEMPLATES {
        std::fs::write(dir.join("templates").join(file), html).unwrap();
    }
    dir
}

/// Sert l'application de `dir`, sur la base qui s'y trouve déjà ou sur une
/// neuve.
async fn serve(dir: PathBuf) -> (Served, Arc<App>) {
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    (Served { port, dir, server }, app)
}

async fn start(name: &str) -> (Served, Arc<App>) {
    serve(write_app(name)).await
}

/// Envoie le formulaire de `page` vers `action`. `cookie` : la session, ou
/// rien pour un visiteur (le cookie anonyme de la page porte alors le jeton).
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

/// Crée un compte et rend son cookie de session.
async fn signup(port: u16, name: &str) -> String {
    let r = form(
        port,
        "/signup",
        None,
        "auth_signup",
        &format!("email={name}%40example.org&password=motdepasse"),
    )
    .await;
    format!(
        "lingot_session={}",
        r.cookie("lingot_session")
            .unwrap_or_else(|| panic!("no session: {}", r.head))
    )
}

/// La page des réglages après un formulaire : elle montre son résultat.
async fn after(port: u16, session: &str, posted: &Resp) -> Resp {
    assert_eq!(
        (posted.status, posted.header("location")),
        (303, Some("/settings")),
        "{}",
        posted.head
    );
    let flash = format!("{session}; lingot_flash={}", posted.cookie("lingot_flash").unwrap());
    send(port, "GET", "/settings", &[("cookie", &flash)], "").await
}

/// Crée un jeton d'API par le formulaire et rend l'en-tête `Authorization`.
async fn token(port: u16, session: &str, label: &str) -> String {
    let made = form(
        port,
        "/settings",
        Some(session),
        "auth_create_token",
        &format!("label={label}"),
    )
    .await;
    let shown = after(port, session, &made).await;
    format!("Bearer {}", shown.text_of("t").expect("a token"))
}

/// Statut de `GET /api/me` avec ce jeton : 200 s'il vaut, 401 sinon.
async fn valid(port: u16, bearer: &str) -> u16 {
    send(port, "GET", "/api/me", &[("authorization", bearer)], "")
        .await
        .status
}

/// Appelle l'action intégrée par l'API et rend (statut, corps).
async fn revoke(port: u16, bearer: &str, query: &str) -> (u16, String) {
    let r = send(
        port,
        "DELETE",
        &format!("/api/tokens{query}"),
        &[("authorization", bearer)],
        "",
    )
    .await;
    (r.status, r.body)
}

fn revoked(n: u32) -> (u16, String) {
    (200, format!("{{\"revoked\":{n}}}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_are_revoked_by_label_then_all() {
    let (s, _app) = start("label").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let ci = token(port, &ana, "ci").await;
    let ci2 = token(port, &ana, "ci").await;
    let laptop = token(port, &ana, "laptop").await;
    let phone = token(port, &ana, "phone").await;
    for t in [&ci, &ci2, &laptop, &phone] {
        assert_eq!(valid(port, t).await, 200);
    }
    // Un libellé que personne ne porte : rien n'est révoqué.
    assert_eq!(revoke(port, &laptop, "?label=nobody").await, revoked(0));
    // Par libellé : les deux jetons `ci`, et eux seuls.
    assert_eq!(revoke(port, &laptop, "?label=ci").await, revoked(2));
    assert_eq!((valid(port, &ci).await, valid(port, &ci2).await), (401, 401));
    assert_eq!((valid(port, &laptop).await, valid(port, &phone).await), (200, 200));
    assert_eq!(revoke(port, &laptop, "?label=ci").await, revoked(0));
    // Un jeton révoqué ne révoque plus rien.
    assert_eq!(revoke(port, &ci, "").await.0, 401);
    // Par le formulaire, avec la session : un libellé, puis le résultat lu
    // par la page.
    let posted = form(port, "/settings", Some(&ana), "auth_revoke_tokens", "label=phone").await;
    let shown = after(port, &ana, &posted).await;
    assert_eq!(shown.text_of("r").as_deref(), Some("1"), "{}", shown.body);
    assert_eq!((valid(port, &laptop).await, valid(port, &phone).await), (200, 401));
    // Champ vide : `null`, donc tous les jetons du compte.
    let more = token(port, &ana, "other").await;
    let posted = form(port, "/settings", Some(&ana), "auth_revoke_tokens", "label=").await;
    let shown = after(port, &ana, &posted).await;
    assert_eq!(shown.text_of("r").as_deref(), Some("2"), "{}", shown.body);
    assert_eq!((valid(port, &laptop).await, valid(port, &more).await), (401, 401));
    // Sans le champ : tous aussi ; il n'en reste aucun.
    let posted = form(port, "/settings", Some(&ana), "auth_revoke_tokens", "").await;
    let shown = after(port, &ana, &posted).await;
    assert_eq!(shown.text_of("r").as_deref(), Some("0"), "{}", shown.body);
    // La session, elle, n'est pas touchée ; un nouveau jeton vaut.
    let fresh = token(port, &ana, "ci").await;
    assert_eq!(valid(port, &fresh).await, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_only_revokes_its_own_tokens() {
    let (s, _app) = start("own").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let bob = signup(port, "bob").await;
    let ana_ci = token(port, &ana, "ci").await;
    let ana_cd = token(port, &ana, "cd").await;
    let bob_ci = token(port, &bob, "ci").await;
    let bob_cd = token(port, &bob, "cd").await;
    // Même libellé chez les deux : seul celui de l'appelant tombe.
    assert_eq!(revoke(port, &bob_cd, "?label=ci").await, revoked(1));
    assert_eq!((valid(port, &bob_ci).await, valid(port, &ana_ci).await), (401, 200));
    // Tous ceux de Bob : ceux d'Ana restent.
    assert_eq!(revoke(port, &bob_cd, "").await, revoked(1));
    assert_eq!(valid(port, &bob_cd).await, 401);
    assert_eq!((valid(port, &ana_ci).await, valid(port, &ana_cd).await), (200, 200));
    // Par le formulaire non plus.
    let posted = form(port, "/settings", Some(&bob), "auth_revoke_tokens", "label=").await;
    assert_eq!(after(port, &bob, &posted).await.text_of("r").as_deref(), Some("0"));
    assert_eq!((valid(port, &ana_ci).await, valid(port, &ana_cd).await), (200, 200));
    // Sans jeton : 401 ; sans session, le formulaire renvoie à la connexion.
    let anon = send(port, "DELETE", "/api/tokens", &[], "").await;
    assert_eq!(
        (anon.status, anon.body.as_str()),
        (401, "{\"error\":{\"code\":\"unauthenticated\"}}")
    );
    let visitor = form(port, "/settings", None, "auth_revoke_tokens", "label=").await;
    assert_eq!((visitor.status, visitor.header("location")), (303, Some("/login")));
    assert_eq!(valid(port, &ana_ci).await, 200);

    // Le compte d'un autre : seulement par l'action qui porte la dérogation,
    // et sous sa règle.
    let bob_api = token(port, &bob, "admin").await;
    let expel = |bearer: String, body: &'static str| async move {
        let r = send(
            port,
            "POST",
            "/api/expel",
            &[("authorization", bearer.as_str()), JSON],
            body,
        )
        .await;
        (r.status, r.body)
    };
    assert_eq!(expel(bob_api.clone(), "{\"uid\":1}").await.0, 403);
    assert_eq!(valid(port, &ana_ci).await, 200);
    let promoted = send(port, "POST", "/api/promote", &[("authorization", &bob_api)], "").await;
    assert_eq!(promoted.status, 200, "{}", promoted.body);
    // Un compte qui n'existe pas : `not_found`, rien n'est écrit.
    assert_eq!(
        expel(bob_api.clone(), "{\"uid\":99}").await,
        (400, "{\"error\":{\"code\":\"not_found\"}}".to_string())
    );
    assert_eq!(expel(bob_api.clone(), "{\"uid\":1,\"label\":\"cd\"}").await.0, 200);
    assert_eq!((valid(port, &ana_ci).await, valid(port, &ana_cd).await), (200, 401));
    assert_eq!(expel(bob_api.clone(), "{\"uid\":1}").await.0, 200);
    assert_eq!(valid(port, &ana_ci).await, 401);
    // Ceux de l'administrateur n'ont pas bougé.
    assert_eq!(valid(port, &bob_api).await, 200);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_revokes_itself() {
    let (s, _app) = start("self").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    // Par l'action intégrée : la requête aboutit, la suivante est refusée.
    let only = token(port, &ana, "only").await;
    let other = token(port, &ana, "other").await;
    assert_eq!(revoke(port, &only, "?label=only").await, revoked(1));
    assert_eq!(valid(port, &only).await, 401);
    assert_eq!(
        revoke(port, &only, "?label=only").await,
        (401, "{\"error\":{\"code\":\"unauthenticated\"}}".to_string())
    );
    assert_eq!(valid(port, &other).await, 200);
    // Par une action de l'application : la valeur rendue arrive encore.
    let r = send(
        port,
        "POST",
        "/api/revoke",
        &[("authorization", &other), JSON],
        "{\"label\":null}",
    )
    .await;
    assert_eq!((r.status, r.body.as_str()), (200, "{\"state\":\"done\"}"));
    assert_eq!(valid(port, &other).await, 401);
    let again = send(port, "POST", "/api/revoke", &[("authorization", &other)], "").await;
    assert_eq!(again.status, 401);
    // Un libellé vide n'est pas « tous » : par l'API, `\"\"` est un texte.
    let empty = token(port, &ana, "").await;
    let named = token(port, &ana, "named").await;
    let r = send(
        port,
        "POST",
        "/api/revoke",
        &[("authorization", &named), JSON],
        "{\"label\":\"\"}",
    )
    .await;
    assert_eq!(r.status, 200);
    assert_eq!((valid(port, &empty).await, valid(port, &named).await), (401, 200));
}

/// Un jeton tel que l'écrivait la version précédente : son empreinte, le
/// compte puis le libellé ; ni index par compte, ni marque de forme.
fn old_token(w: &lingot_store::WriteTx, user: u64, label: &str, seed: char) -> String {
    let token = format!("lgt_{}", seed.to_string().repeat(43));
    let mut val = user.to_be_bytes().to_vec();
    val.extend_from_slice(label.as_bytes());
    w.put(TREE_AUTH_TOKENS, &auth::sha256(token.as_bytes()), &val).unwrap();
    format!("Bearer {token}")
}

/// Écrit dans `dir` une base de la version précédente : le fichier n'a pas
/// l'arbre `auth/tokens/by-user`. Deux comptes, trois jetons.
fn old_data_file(dir: &Path) -> [String; 3] {
    let program = lingot_web::load_program(dir).unwrap();
    let mut trees = program.schema.trees.clone();
    assert_eq!(trees[TREE_AUTH_TOKENS_BY_USER], "auth/tokens/by-user");
    // À sa place, un nom que rien ne lit : les autres arbres gardent leur
    // indice, et celui-ci n'existe pas dans le fichier.
    trees[TREE_AUTH_TOKENS_BY_USER] = "test/absent".into();
    let store = Store::open(&dir.join("db.redb"), &trees, 16 << 20).unwrap();
    lingot_web::sync_schema(&store, &program, false).unwrap();
    store
        .write(true, |w| -> Result<[String; 3], lingot_store::StoreError> {
            let schema = &program.schema;
            let ana = auth::create_user(w, schema, "ana@example.org", "x", 0).unwrap();
            let bob = auth::create_user(w, schema, "bob@example.org", "x", 0).unwrap();
            assert_eq!((ana, bob), (1, 2));
            Ok([
                old_token(w, ana, "ci", 'a'),
                old_token(w, ana, "laptop", 'b'),
                old_token(w, bob, "ci", 'c'),
            ])
        })
        .unwrap()
}

/// Nombre d'entrées de l'index par compte, et présence de la marque.
fn index_state(app: &App) -> (usize, bool) {
    use lingot_store::Reader;
    let r = app.store.read().unwrap();
    let mut n = 0;
    r.scan(
        TREE_AUTH_TOKENS_BY_USER,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |k, _| {
            // La marque vit dans l'index, sous une clé plus courte.
            n += usize::from(k.len() == 40);
            Ok(true)
        },
    )
    .unwrap();
    (n, r.contains(TREE_AUTH_TOKENS_BY_USER, b"format").unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_of_an_older_data_file_stay_valid_and_are_revoked() {
    let dir = write_app("old");
    let [ana_ci, ana_laptop, bob_ci] = old_data_file(&dir);
    // Ouverte par cette version, sans migration demandée : l'arbre manquant
    // est créé, vide ; les jetons valent comme avant.
    let (s, app) = serve(dir).await;
    let port = s.port;
    assert_eq!(index_state(&app), (0, false));
    for t in [&ana_ci, &ana_laptop, &bob_ci] {
        assert_eq!(valid(port, t).await, 200);
    }
    // La première révocation inscrit les jetons existants sous leur compte,
    // puis fait son travail : un seul jeton tombe.
    assert_eq!(revoke(port, &ana_laptop, "?label=ci").await, revoked(1));
    assert_eq!(index_state(&app), (2, true));
    assert_eq!(
        (
            valid(port, &ana_ci).await,
            valid(port, &ana_laptop).await,
            valid(port, &bob_ci).await
        ),
        (401, 200, 200)
    );
    // Anciens et nouveaux jetons se révoquent ensemble.
    let ana = {
        let r = form(
            port,
            "/login",
            None,
            "auth_login",
            "email=ana%40example.org&password=whatever",
        )
        .await;
        // Le mot de passe de cette base n'est pas un vrai hachage : pas de
        // session. Le jeton suffit pour la suite.
        assert_eq!(r.header("x-lingot-error"), Some("invalid_credentials"));
        ana_laptop.clone()
    };
    assert_eq!(revoke(port, &ana, "").await, revoked(1));
    assert_eq!((valid(port, &ana_laptop).await, valid(port, &bob_ci).await), (401, 200));
    assert_eq!(revoke(port, &bob_ci, "").await, revoked(1));
    assert_eq!(valid(port, &bob_ci).await, 401);
    assert_eq!(index_state(&app), (0, true));
}

/// Même base ancienne, mais la première écriture de jeton est une création :
/// l'index est rempli à ce moment, et la création elle-même y figure.
#[tokio::test(flavor = "multi_thread")]
async fn creating_a_token_on_an_older_data_file_fills_the_index() {
    let dir = write_app("old-create");
    let [ana_ci, ana_laptop, bob_ci] = old_data_file(&dir);
    let (s, app) = serve(dir).await;
    let port = s.port;
    let cara = signup(port, "cara").await;
    assert_eq!(index_state(&app), (0, false));
    let cara_ci = token(port, &cara, "ci").await;
    assert_eq!(index_state(&app), (4, true));
    assert_eq!(revoke(port, &ana_laptop, "").await, revoked(2));
    assert_eq!(
        (
            valid(port, &ana_ci).await,
            valid(port, &ana_laptop).await,
            valid(port, &bob_ci).await,
            valid(port, &cara_ci).await
        ),
        (401, 401, 200, 200)
    );
    assert_eq!(index_state(&app), (2, true));
}

/// Rapport n° 25, 1.1 : un binaire d'avant l'index vide, en ouvrant la base,
/// l'arbre qu'il ne connaît pas, puis écrit ses jetons sans index. La marque
/// part avec l'arbre : au retour, l'index est refait et tout se révoque.
#[tokio::test(flavor = "multi_thread")]
async fn an_index_emptied_by_an_older_binary_is_rebuilt() {
    let (s, app) = start("rollback").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let bob = signup(port, "bob").await;
    let n0 = token(port, &ana, "ci").await;
    let b0 = token(port, &bob, "ci").await;
    assert_eq!(index_state(&app), (2, true));
    // Le passage de l'ancien binaire : arbre vidé, un jeton écrit à l'ancienne.
    let o1 = app
        .store
        .write(true, |w| -> Result<String, lingot_store::StoreError> {
            w.clear(TREE_AUTH_TOKENS_BY_USER)?;
            Ok(old_token(w, 1, "old", 'o'))
        })
        .unwrap();
    assert_eq!(index_state(&app), (0, false));
    for t in [&n0, &o1, &b0] {
        assert_eq!(valid(port, t).await, 200);
    }
    assert_eq!(revoke(port, &n0, "").await, revoked(2));
    assert_eq!(
        (valid(port, &n0).await, valid(port, &o1).await, valid(port, &b0).await),
        (401, 401, 200)
    );
    assert_eq!(index_state(&app), (1, true));
}

/// Rapport n° 25, 1.2 : une route `delete` ne lit que la chaîne de requête.
/// Un corps y est refusé au lieu d'être ignoré : sans cela `{"label": "x"}`
/// révoquait tout.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_route_refuses_a_body() {
    let (s, _app) = start("delete-body").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let ci = token(port, &ana, "ci").await;
    let laptop = token(port, &ana, "laptop").await;
    for body in ["{\"label\": \"ci\"}", "{}", "x"] {
        let r = send(
            port,
            "DELETE",
            "/api/tokens",
            &[("authorization", &ci), ("content-type", "application/json")],
            body,
        )
        .await;
        assert_eq!(
            (r.status, r.header("x-lingot-error")),
            (415, Some("unsupported_media_type")),
            "{body}"
        );
    }
    assert_eq!((valid(port, &ci).await, valid(port, &laptop).await), (200, 200));
    assert_eq!(revoke(port, &laptop, "?label=ci").await, revoked(1));
    assert_eq!((valid(port, &ci).await, valid(port, &laptop).await), (401, 200));
}

/// Rapport n° 27 : un binaire plus ancien crée des jetons sans entrée
/// d'index, et selon le chemin (migration, binaire qui n'écrit pas de modèle,
/// arrêt brutal) rien ne le signale. L'index se juge à ses comptes : un jeton
/// de plus que d'entrées le fait refaire, et tout se révoque.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_written_by_an_older_binary_beside_a_kept_index_is_revoked() {
    let (s, app) = start("older-writer").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let bob = signup(port, "bob").await;
    let n0 = token(port, &ana, "ci").await;
    let b0 = token(port, &bob, "ci").await;
    assert_eq!(index_state(&app), (2, true));
    // Ce que laisse l'ancien binaire : l'index intact avec sa marque, et des
    // jetons sans entrée ; aucune autre trace.
    let (o1, o2) = app
        .store
        .write(true, |w| -> Result<(String, String), lingot_store::StoreError> {
            Ok((old_token(w, 1, "old", 'o'), old_token(w, 1, "ci", 'p')))
        })
        .unwrap();
    assert_eq!(index_state(&app), (2, true));
    // Par libellé d'abord : le jeton de l'ancien binaire de ce libellé tombe
    // avec celui du nouveau.
    assert_eq!(revoke(port, &n0, "?label=ci").await, revoked(2));
    assert_eq!(
        (
            valid(port, &n0).await,
            valid(port, &o2).await,
            valid(port, &o1).await,
            valid(port, &b0).await
        ),
        (401, 401, 200, 200)
    );
    assert_eq!(index_state(&app), (2, true));
    assert_eq!(revoke(port, &o1, "").await, revoked(1));
    assert_eq!((valid(port, &o1).await, valid(port, &b0).await), (401, 200));
}

/// Contre-essai n° 27, N1 : une valeur de jeton trop courte (base abîmée)
/// ne doit pas faire refaire l'index à chaque écriture de jeton.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_token_value_does_not_rebuild_the_index_each_time() {
    let (s, app) = start("damaged").await;
    let port = s.port;
    let ana = signup(port, "ana").await;
    let _ = token(port, &ana, "ci").await;
    app.store
        .write(true, |w| -> Result<(), lingot_store::StoreError> {
            w.put(TREE_AUTH_TOKENS, &[7u8; 32], b"abc")?;
            Ok(())
        })
        .unwrap();
    // Première écriture : l'index est refait et compte la valeur abîmée.
    let _ = token(port, &ana, "laptop").await;
    let marked = |app: &App| {
        let r = app.store.read().unwrap();
        lingot_store::Reader::contains(
            &r,
            TREE_AUTH_TOKENS_BY_USER,
            &[[0u8; 8].as_slice(), &[7u8; 32]].concat(),
        )
        .unwrap()
    };
    assert!(marked(&app));
    // Les comptes sont égaux : l'index n'est plus refait à chaque écriture.
    let r = app.store.read().unwrap();
    let mut tokens = 0;
    lingot_store::Reader::scan(
        &r,
        TREE_AUTH_TOKENS,
        std::ops::Bound::Unbounded,
        std::ops::Bound::Unbounded,
        &mut |_, _| {
            tokens += 1;
            Ok(true)
        },
    )
    .unwrap();
    assert_eq!(index_state(&app), (tokens, true));
}
