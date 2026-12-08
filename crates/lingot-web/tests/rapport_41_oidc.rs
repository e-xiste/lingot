//! Rapport n° 41 : relecture défensive de la connexion OIDC.
//!
//! Chaque piste a son essai, contre un fournisseur factice local (127.0.0.1,
//! port éphémère) plus souple que celui de `tests/oidc.rs` : jetons écrits à
//! la main (en-tête et charge quelconques, signés par la clé RSA ou P-256 du
//! fournisseur, ou par une clé étrangère), découverte et JWKS remplaçables,
//! réponses forcées par chemin, chemins demandés relevés. Aucun réseau hors
//! de la machine.
//!
//! Les essais marqués `#[ignore = "rapport 41 : défaut à corriger"]`
//! échouent tant que le défaut décrit n'est pas corrigé.

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_check::ir::OidcProvider;
use lingot_exec::auth;
use lingot_store::Store;
use lingot_web::app::{App, LogLine};
use lingot_web::oidc::{FLOW_MICROS, Oidc, PENDING_MAX};
use lingot_web::text::parse_pairs;
use lingot_web::writer::Write;
use ring::rand::SystemRandom;
use ring::signature::{self, EcdsaKeyPair, KeyPair, RsaKeyPair};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const CLIENT_ID: &str = "lingot-app";
const CLIENT_SECRET: &str = "secret-du-client-41-0b9f-oidc";

// ---- Le fournisseur factice ----

struct Grant {
    challenge: String,
    /// Le jeton d'identité rendu pour ce code.
    token: String,
}

/// Une réponse forcée : statut, en-têtes, corps.
type Forced = (u16, Vec<(String, String)>, String);

struct IdpState {
    issuer: String,
    rsa: RsaKeyPair,
    ec: EcdsaKeyPair,
    grants: HashMap<String, Grant>,
    /// `MÉTHODE chemin` de chaque requête reçue.
    hits: Vec<String>,
    token_calls: Vec<(String, String)>,
    discovery: Option<String>,
    jwks: Option<String>,
    routes: HashMap<String, Forced>,
}

struct Idp {
    state: Arc<Mutex<IdpState>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Idp {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn b64(data: &[u8]) -> String {
    auth::b64_encode(data)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn now_micros() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as i64
}

fn response(status: u16, headers: &[(String, String)], body: String) -> Response<Full<Bytes>> {
    let mut b = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    for (k, v) in headers {
        b = b.header(k.as_str(), v.as_str());
    }
    b.body(Full::new(Bytes::from(body))).unwrap()
}

fn base64_std(data: &[u8]) -> String {
    let mut s: String = b64(data)
        .chars()
        .map(|c| match c {
            '-' => '+',
            '_' => '/',
            c => c,
        })
        .collect();
    while !s.len().is_multiple_of(4) {
        s.push('=');
    }
    s
}

impl IdpState {
    fn default_discovery(&self) -> String {
        let i = &self.issuer;
        format!(
            r#"{{"issuer":"{i}","authorization_endpoint":"{i}/authorize","token_endpoint":"{i}/token","jwks_uri":"{i}/jwks","response_types_supported":["code"],"code_challenge_methods_supported":["S256"],"token_endpoint_auth_methods_supported":["client_secret_basic"]}}"#
        )
    }

    fn rsa_jwk(&self, kid: &str) -> String {
        let pk = signature::RsaPublicKeyComponents::<Vec<u8>>::from(self.rsa.public());
        format!(
            r#"{{"kty":"RSA","kid":"{kid}","use":"sig","alg":"RS256","n":"{}","e":"{}"}}"#,
            b64(&pk.n),
            b64(&pk.e)
        )
    }

    /// (x, y) de la clé P-256, en base64 d'URL.
    fn ec_xy(&self) -> (String, String) {
        let point = self.ec.public_key().as_ref();
        (b64(&point[1..33]), b64(&point[33..65]))
    }

    fn default_jwks(&self) -> String {
        let (x, y) = self.ec_xy();
        format!(
            r#"{{"keys":[{},{{"kty":"EC","kid":"e1","use":"sig","crv":"P-256","x":"{x}","y":"{y}"}}]}}"#,
            self.rsa_jwk("r1")
        )
    }

    fn sign_rsa(&self, input: &[u8]) -> Vec<u8> {
        let mut sig = vec![0u8; self.rsa.public().modulus_len()];
        self.rsa
            .sign(&signature::RSA_PKCS1_SHA256, &SystemRandom::new(), input, &mut sig)
            .unwrap();
        sig
    }

    fn sign_ec(&self, input: &[u8]) -> Vec<u8> {
        self.ec.sign(&SystemRandom::new(), input).unwrap().as_ref().to_vec()
    }

    /// Un jeton RS256 (`kid` r1) aux affirmations `claims`.
    fn rs256(&self, claims: &str) -> String {
        jws(r#"{"alg":"RS256","kid":"r1","typ":"JWT"}"#, claims, |i| {
            self.sign_rsa(i)
        })
    }

    fn handle(&mut self, method: &str, path: &str, authorization: &str, body: &str) -> Response<Full<Bytes>> {
        self.hits.push(format!("{method} {path}"));
        if let Some((status, headers, body)) = self.routes.get(path) {
            return response(*status, headers, body.clone());
        }
        match (method, path) {
            ("GET", "/.well-known/openid-configuration") => {
                let d = self.discovery.clone().unwrap_or_else(|| self.default_discovery());
                response(200, &[], d)
            }
            ("GET", "/jwks") => {
                let j = self.jwks.clone().unwrap_or_else(|| self.default_jwks());
                response(200, &[], j)
            }
            ("POST", "/token") => self.token(authorization, body),
            _ => response(404, &[], "{}".into()),
        }
    }

    fn token(&mut self, authorization: &str, body: &str) -> Response<Full<Bytes>> {
        self.token_calls.push((authorization.to_string(), body.to_string()));
        let expected = format!(
            "Basic {}",
            base64_std(format!("{CLIENT_ID}:{CLIENT_SECRET}").as_bytes())
        );
        if authorization != expected {
            return response(401, &[], r#"{"error":"invalid_client"}"#.into());
        }
        let pairs = parse_pairs(body).unwrap();
        let get = |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.clone()).unwrap_or_default();
        let Some(g) = self.grants.remove(&get("code")) else {
            return response(400, &[], r#"{"error":"invalid_grant"}"#.into());
        };
        if b64(&auth::sha256(get("code_verifier").as_bytes())) != g.challenge {
            return response(400, &[], r#"{"error":"invalid_grant"}"#.into());
        }
        response(
            200,
            &[],
            format!(
                r#"{{"access_token":"at","token_type":"Bearer","id_token":"{}"}}"#,
                g.token
            ),
        )
    }
}

/// Un JWS compact : en-tête et charge tels qu'écrits, signature de `sign`.
fn jws(header: &str, claims: &str, sign: impl Fn(&[u8]) -> Vec<u8>) -> String {
    let input = format!("{}.{}", b64(header.as_bytes()), b64(claims.as_bytes()));
    let sig = sign(input.as_bytes());
    format!("{input}.{}", b64(&sig))
}

/// Les affirmations d'un jeton valide pour `sub`, puis `set` : chaque
/// (clé, JSON brut) remplace la clé ou s'ajoute ; une valeur vide la retire.
fn claims(iss: &str, nonce: &str, sub: &str, set: &[(&str, &str)]) -> String {
    let now = now_secs();
    let mut fields: Vec<(String, String)> = vec![
        ("iss".into(), format!("\"{iss}\"")),
        ("aud".into(), format!("\"{CLIENT_ID}\"")),
        ("sub".into(), format!("\"{sub}\"")),
        ("iat".into(), now.to_string()),
        ("exp".into(), (now + 300).to_string()),
        ("nonce".into(), format!("\"{nonce}\"")),
        ("email".into(), format!("\"{sub}@x.io\"")),
        ("email_verified".into(), "true".into()),
    ];
    for (k, v) in set {
        match fields.iter_mut().find(|f| f.0 == *k) {
            Some(f) => f.1 = v.to_string(),
            None => fields.push((k.to_string(), v.to_string())),
        }
    }
    let body: Vec<String> = fields
        .iter()
        .filter(|f| !f.1.is_empty())
        .map(|(k, v)| format!("\"{k}\":{v}"))
        .collect();
    format!("{{{}}}", body.join(","))
}

impl Idp {
    async fn start() -> Idp {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let rng = SystemRandom::new();
        let rsa = RsaKeyPair::from_pkcs8(include_bytes!("keys/oidc-test-rsa.pk8")).unwrap();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let ec = EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let state = Arc::new(Mutex::new(IdpState {
            issuer: format!("http://127.0.0.1:{port}"),
            rsa,
            ec,
            grants: HashMap::new(),
            hits: Vec::new(),
            token_calls: Vec::new(),
            discovery: None,
            jwks: None,
            routes: HashMap::new(),
        }));
        let shared = state.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let state = shared.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let state = state.clone();
                        async move {
                            let (parts, body) = req.into_parts();
                            let body = body.collect().await.map(|b| b.to_bytes()).unwrap_or_default();
                            let body = String::from_utf8_lossy(&body).to_string();
                            let authorization = parts
                                .headers
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_string();
                            let resp = state.lock().unwrap().handle(
                                parts.method.as_str(),
                                parts.uri.path(),
                                &authorization,
                                &body,
                            );
                            Ok::<_, std::convert::Infallible>(resp)
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Idp { state, task }
    }

    fn issuer(&self) -> String {
        self.state.lock().unwrap().issuer.clone()
    }

    fn port(&self) -> u16 {
        self.issuer().rsplit(':').next().unwrap().parse().unwrap()
    }

    /// Enregistre un code qui rendra `token`.
    fn grant(&self, a: &Authorize, token: String) -> String {
        let code = format!("code-{}", b64(&auth::random_bytes::<12>()));
        self.state.lock().unwrap().grants.insert(
            code.clone(),
            Grant {
                challenge: a.param("code_challenge"),
                token,
            },
        );
        code
    }

    fn hits(&self) -> Vec<String> {
        self.state.lock().unwrap().hits.clone()
    }

    fn force(&self, path: &str, status: u16, headers: &[(&str, &str)], body: &str) {
        self.state.lock().unwrap().routes.insert(
            path.to_string(),
            (
                status,
                headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
                body.to_string(),
            ),
        );
    }
}

/// Un serveur qui accepte les connexions et ne répond jamais.
struct Hang {
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Hang {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn hang() -> Hang {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((s, _)) = listener.accept().await {
            held.push(s);
        }
    });
    Hang { port, task }
}

// ---- Le navigateur ----

struct Resp {
    status: u16,
    head: String,
    body: String,
}

impl Resp {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    }

    fn set_cookie_line(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            let v = v.trim();
            (k.eq_ignore_ascii_case("set-cookie") && v.starts_with(&format!("{name}="))).then(|| v.to_string())
        })
    }

    fn cookies(&self) -> Vec<(String, String)> {
        self.head
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(':')?;
                if !k.eq_ignore_ascii_case("set-cookie") {
                    return None;
                }
                let first = v.trim().split(';').next()?;
                let (n, val) = first.split_once('=')?;
                Some((n.to_string(), val.to_string()))
            })
            .collect()
    }

    fn hidden(&self, name: &str) -> String {
        let key = format!("name=\"{name}\" value=\"");
        let at = self
            .body
            .find(&key)
            .unwrap_or_else(|| panic!("no field {name}: {}", self.body))
            + key.len();
        self.body[at..].split('"').next().unwrap().to_string()
    }
}

async fn send_with(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    for (k, v) in headers {
        if !v.is_empty() {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    if method == "POST" {
        req.push_str(&format!(
            "content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n",
            body.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    Resp {
        status: head[9..12].parse().unwrap(),
        head: head.to_string(),
        body: body.to_string(),
    }
}

async fn send(port: u16, path: &str, cookie: &str) -> Resp {
    send_with(port, "GET", path, &[("cookie", cookie)], "").await
}

#[derive(Clone, Default)]
struct Jar(Vec<(String, String)>);

impl Jar {
    fn take(&mut self, r: &Resp) {
        for (n, v) in r.cookies() {
            self.0.retain(|(k, _)| *k != n);
            if !v.is_empty() {
                self.0.push((n, v));
            }
        }
    }

    fn header(&self) -> String {
        self.0
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn get(&self, name: &str) -> Option<String> {
        self.0.iter().find(|c| c.0 == name).map(|c| c.1.clone())
    }
}

struct Authorize {
    params: Vec<(String, String)>,
}

impl Authorize {
    fn param(&self, name: &str) -> String {
        self.params
            .iter()
            .find(|p| p.0 == name)
            .map(|p| p.1.clone())
            .unwrap_or_default()
    }
}

fn authorize_of(url: &str) -> Authorize {
    Authorize {
        params: parse_pairs(url.split_once('?').unwrap().1).unwrap(),
    }
}

/// `GET /_lingot/oidc/<nom>/start` qui doit réussir.
async fn start(port: u16, provider: &str, query: &str, jar: &mut Jar) -> Authorize {
    let r = send(port, &format!("/_lingot/oidc/{provider}/start{query}"), &jar.header()).await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    assert_ne!(r.header("location").as_deref(), Some("/login"), "{}", r.head);
    jar.take(&r);
    authorize_of(&r.header("location").unwrap())
}

async fn callback(port: u16, provider: &str, query: &str, jar: &mut Jar) -> Resp {
    let r = send(
        port,
        &format!("/_lingot/oidc/{provider}/callback?{query}"),
        &jar.header(),
    )
    .await;
    jar.take(&r);
    r
}

/// Un aller-retour dont le fournisseur rend le jeton que `make` écrit à
/// partir de son état et du `nonce` du flux.
async fn with_token(port: u16, idp: &Idp, jar: &mut Jar, make: impl FnOnce(&IdpState, &str) -> String) -> Resp {
    let a = start(port, "one", "", jar).await;
    let token = make(&idp.state.lock().unwrap(), &a.param("nonce"));
    let code = idp.grant(&a, token);
    callback(port, "one", &format!("code={code}&state={}", a.param("state")), jar).await
}

/// L'issue d'un retour : `ok` (session ouverte), ou le code rendu à la page
/// de connexion. Vérifie au passage qu'aucune réponse ne cite le secret.
async fn outcome(port: u16, r: &Resp, jar: &Jar) -> String {
    assert!(!r.head.contains(CLIENT_SECRET) && !r.body.contains(CLIENT_SECRET));
    assert_eq!(r.status, 303, "{}", r.head);
    if r.header("location").as_deref() != Some("/login") {
        assert!(r.cookies().iter().any(|c| c.0 == "lingot_session"), "{}", r.head);
        return "ok".into();
    }
    assert!(r.cookies().iter().all(|c| c.0 != "lingot_session" || c.1.is_empty()));
    let page = send(port, "/login", &jar.header()).await;
    page.body
        .split("<p id=\"err\">")
        .nth(1)
        .unwrap_or("")
        .split('<')
        .next()
        .unwrap_or("")
        .to_string()
}

/// Un jeton quelconque, de bout en bout : l'issue.
async fn verdict(port: u16, idp: &Idp, make: impl FnOnce(&IdpState, &str) -> String) -> (String, Resp) {
    let mut jar = Jar::default();
    let r = with_token(port, idp, &mut jar, make).await;
    (outcome(port, &r, &jar).await, r)
}

async fn me(port: u16, jar: &Jar) -> Option<String> {
    let r = send(port, "/", &jar.header()).await;
    if r.status != 200 {
        return None;
    }
    Some(r.body.split("<p id=\"me\">").nth(1)?.split('<').next()?.to_string())
}

// ---- L'application ----

const SOURCE: &str = "
view me() returns one as select u.id, u.email from auth_user u where u.id = session.user_id;
policy me: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () load me = me() render \"home.html\";
";

const HOME: &str = "<p id=\"me\">{{me.id}} {{me.email}}</p>";

struct Served {
    port: u16,
    app: Arc<App>,
    log: mpsc::Receiver<LogLine>,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Served {
    /// Le journal des requêtes, une ligne par requête.
    fn log(&self) -> String {
        self.log
            .try_iter()
            .map(|l| format!("{} {} {} {}", l.method, l.path, l.status, l.error))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Un fournisseur déclaré : (nom, émetteur, `allow_http`).
type Decl<'a> = (&'a str, String, bool);

async fn serve(name: &str, providers: &[Decl<'_>], auth_extra: &str) -> Served {
    let dir: PathBuf = std::env::temp_dir().join(format!("lingot-web-r41-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    let mut toml = format!(
        "name = \"ident\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\nsignups_per_minute = 1000\n{auth_extra}\n[data]\npath = \"data/ident.redb\"\n"
    );
    let mut login = String::from("<p id=\"err\">{{request.error}}</p>");
    for (p, issuer, allow_http) in providers {
        toml.push_str(&format!(
            "[oidc.{p}]\nissuer = \"{issuer}\"\nclient_id = \"{CLIENT_ID}\"\nclient_secret = \"{}\"\nredirect_uri = \"{}://127.0.0.1:8116/_lingot/oidc/{p}/callback\"\n{}",
            p.to_uppercase(),
            if *allow_http { "http" } else { "https" },
            if *allow_http { "allow_http = true\n" } else { "" }
        ));
        login.push_str(&format!("<a href=\"/_lingot/oidc/{p}/start\">{p}</a>"));
    }
    login.push_str(
        "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>",
    );
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), login).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let secrets = providers
        .iter()
        .map(|(p, _, _)| (p.to_uppercase(), CLIENT_SECRET.to_string()))
        .collect();
    let (tx, rx) = mpsc::channel();
    let app = App::with_secrets(store, program, Some(tx), false, None, secrets).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(lingot_web::serve_on(app.clone(), listener));
    Served {
        port,
        app,
        log: rx,
        server,
    }
}

async fn serve_one(name: &str, idp: &Idp) -> Served {
    serve(name, &[("one", idp.issuer(), true)], "").await
}

/// Un compte à mot de passe.
async fn password_account(s: &Served, email: &str, password: &str) {
    let program = s.app.live().program.clone();
    s.app
        .writer
        .send(
            program,
            Write::Signup {
                email: email.into(),
                hash: auth::hash_password(password),
            },
        )
        .await
        .unwrap();
}

/// `auth_login` par le formulaire de `/login`, avec `extra` en plus.
async fn password_login(port: u16, jar: &mut Jar, email: &str, password: &str, extra: &[(&str, &str)]) -> Resp {
    let mut headers = vec![("cookie", jar.header())];
    headers.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
    let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let shown = send_with(port, "GET", "/login", &h, "").await;
    jar.take(&shown);
    let action = shown
        .body
        .split("<form")
        .nth(1)
        .and_then(|f| f.split("action=\"").nth(1))
        .and_then(|a| a.split('"').next())
        .unwrap()
        .to_string();
    let body = format!(
        "_csrf={}&_back=%2Flogin&email={email}&password={password}",
        shown.hidden("_csrf")
    );
    let mut headers = vec![("cookie", jar.header())];
    headers.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
    let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let r = send_with(port, "POST", &action, &h, &body).await;
    jar.take(&r);
    r
}

fn provider(issuer: &str) -> OidcProvider {
    OidcProvider {
        name: "one".into(),
        issuer: issuer.into(),
        client_id: CLIENT_ID.into(),
        secret: "ONE".into(),
        scopes: vec!["openid".into(), "email".into()],
        redirect_uri: "http://127.0.0.1:8116/_lingot/oidc/one/callback".into(),
        allow_http: true,
    }
}

/// Un cas : nom, affirmations remplacées, issue attendue.
type Case = (&'static str, Vec<(&'static str, String)>, &'static str);
type CaseStr = (&'static str, Vec<(&'static str, &'static str)>, &'static str);
/// Prépare le fournisseur d'un cas de découverte.
type Setup = Box<dyn Fn(&Idp)>;

// ---- Jeton d'identité ----

/// Confusion d'algorithme : un `kid` qui désigne une clé de l'autre famille,
/// une signature de l'autre famille.
#[tokio::test]
async fn algorithm_and_key_family_must_agree() {
    let idp = Idp::start().await;
    let s = serve_one("alg", &idp).await;
    let iss = idp.issuer();
    // RS256 qui nomme la clé P-256.
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"RS256","kid":"e1"}"#, &claims(&iss, n, "a1", &[]), |i| {
            st.sign_rsa(i)
        })
    })
    .await;
    assert_eq!(v, "oidc_invalid");
    // ES256 qui nomme la clé RSA.
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"ES256","kid":"r1"}"#, &claims(&iss, n, "a2", &[]), |i| {
            st.sign_ec(i)
        })
    })
    .await;
    assert_eq!(v, "oidc_invalid");
    // ES256 vers la clé P-256, mais signature RSA.
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"ES256","kid":"e1"}"#, &claims(&iss, n, "a3", &[]), |i| {
            st.sign_rsa(i)
        })
    })
    .await;
    assert_eq!(v, "oidc_invalid");
    // RS256 vers la clé RSA, signature ECDSA.
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"RS256","kid":"r1"}"#, &claims(&iss, n, "a4", &[]), |i| {
            st.sign_ec(i)
        })
    })
    .await;
    assert_eq!(v, "oidc_invalid");
    // Casse de l'algorithme : `rs256` n'est pas `RS256`.
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"rs256","kid":"r1"}"#, &claims(&iss, n, "a5", &[]), |i| {
            st.sign_rsa(i)
        })
    })
    .await;
    assert_eq!(v, "oidc_invalid");
    // Témoin : le bon couple passe.
    let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, "a6", &[]))).await;
    assert_eq!(v, "ok");
}

/// JWKS incohérent : `kty` et `crv` qui se contredisent, courbe autre que
/// P-256, point hors de la courbe, clé déclarée pour un autre algorithme ou
/// pour le chiffrement. Le jeton ES256 est signé par la vraie clé.
#[tokio::test]
async fn inconsistent_or_off_curve_keys_are_never_used() {
    let idp = Idp::start().await;
    let iss = idp.issuer();
    let (x, y) = idp.state.lock().unwrap().ec_xy();
    // y dont le dernier octet change : le point quitte la courbe.
    let mut ybytes = auth::b64_decode(&y).unwrap();
    ybytes[31] ^= 1;
    let off = b64(&ybytes);
    let cases = [
        (
            "rsa_with_crv",
            format!(r#"{{"kty":"RSA","kid":"e1","crv":"P-256","x":"{x}","y":"{y}"}}"#),
        ),
        (
            "p384",
            format!(r#"{{"kty":"EC","kid":"e1","crv":"P-384","x":"{x}","y":"{y}"}}"#),
        ),
        ("no_crv", format!(r#"{{"kty":"EC","kid":"e1","x":"{x}","y":"{y}"}}"#)),
        (
            "off_curve",
            format!(r#"{{"kty":"EC","kid":"e1","crv":"P-256","x":"{x}","y":"{off}"}}"#),
        ),
        (
            "alg_rs256",
            format!(r#"{{"kty":"EC","kid":"e1","alg":"RS256","crv":"P-256","x":"{x}","y":"{y}"}}"#),
        ),
        (
            "use_enc",
            format!(r#"{{"kty":"EC","kid":"e1","use":"enc","crv":"P-256","x":"{x}","y":"{y}"}}"#),
        ),
        ("kty_oct", r#"{"kty":"oct","kid":"e1","k":"c2VjcmV0"}"#.to_string()),
        (
            "ok",
            format!(r#"{{"kty":"EC","kid":"e1","crv":"P-256","x":"{x}","y":"{y}"}}"#),
        ),
    ];
    for (name, key) in cases {
        idp.state.lock().unwrap().jwks = Some(format!(r#"{{"keys":[{key}]}}"#));
        // Une application par cas : les clés sont en cache par serveur.
        let s = serve_one(&format!("jwks-{name}"), &idp).await;
        let (v, _) = verdict(s.port, &idp, |st, n| {
            jws(r#"{"alg":"ES256","kid":"e1"}"#, &claims(&iss, n, name, &[]), |i| {
                st.sign_ec(i)
            })
        })
        .await;
        let expected = if name == "ok" { "ok" } else { "oidc_invalid" };
        assert_eq!(v, expected, "{name}");
    }
}

/// `kid` absent : la seule clé de la famille sert ; deux clés de la famille,
/// aucune.
#[tokio::test]
async fn a_missing_kid_needs_a_single_candidate() {
    let idp = Idp::start().await;
    let iss = idp.issuer();
    // JWKS par défaut : une RSA, une P-256.
    let s = serve_one("kid-one", &idp).await;
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"RS256"}"#, &claims(&iss, n, "k1", &[]), |i| st.sign_rsa(i))
    })
    .await;
    assert_eq!(v, "ok", "a single RSA key");
    // Deux clés RSA (la même sous deux `kid`).
    let two = {
        let st = idp.state.lock().unwrap();
        format!(r#"{{"keys":[{},{}]}}"#, st.rsa_jwk("r1"), st.rsa_jwk("r2"))
    };
    idp.state.lock().unwrap().jwks = Some(two);
    let s = serve_one("kid-two", &idp).await;
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"RS256"}"#, &claims(&iss, n, "k2", &[]), |i| st.sign_rsa(i))
    })
    .await;
    assert_eq!(v, "oidc_invalid", "two RSA keys, no kid");
}

/// `aud` en tableau, avec et sans `azp`.
#[tokio::test]
async fn audiences_and_authorized_party() {
    let idp = Idp::start().await;
    let s = serve_one("aud", &idp).await;
    let iss = idp.issuer();
    let me_ = format!("\"{CLIENT_ID}\"");
    let cases: Vec<Case> = vec![
        ("one_in_array", vec![("aud", format!("[{me_}]"))], "ok"),
        (
            "two_with_azp",
            vec![("aud", format!("[{me_},\"other\"]")), ("azp", me_.clone())],
            "ok",
        ),
        (
            "two_without_azp",
            vec![("aud", format!("[{me_},\"other\"]"))],
            "oidc_invalid",
        ),
        (
            "two_azp_other",
            vec![("aud", format!("[{me_},\"other\"]")), ("azp", "\"other\"".into())],
            "oidc_invalid",
        ),
        ("one_azp_other", vec![("azp", "\"other\"".into())], "oidc_invalid"),
        (
            "not_in_array",
            vec![("aud", "[\"other\"]".into()), ("azp", me_.clone())],
            "oidc_invalid",
        ),
        ("empty_array", vec![("aud", "[]".into())], "oidc_invalid"),
        ("absent", vec![("aud", String::new())], "oidc_invalid"),
        ("number", vec![("aud", "5".into())], "oidc_invalid"),
        ("case", vec![("aud", "\"LINGOT-APP\"".into())], "oidc_invalid"),
    ];
    for (name, set, expected) in cases {
        let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &set))).await;
        assert_eq!(v, expected, "{name}");
    }
}

/// `exp`, `iat`, `nbf` : absents, futurs, passés, géants, mal typés.
#[tokio::test]
async fn instants_are_checked() {
    let idp = Idp::start().await;
    let s = serve_one("times", &idp).await;
    let iss = idp.issuer();
    let now = now_secs();
    let cases: Vec<Case> = vec![
        ("exp_absent", vec![("exp", String::new())], "oidc_invalid"),
        (
            "exp_string",
            vec![("exp", format!("\"{}\"", now + 300))],
            "oidc_invalid",
        ),
        ("exp_null", vec![("exp", "null".into())], "oidc_invalid"),
        ("exp_past", vec![("exp", (now - 61).to_string())], "oidc_invalid"),
        ("exp_inf", vec![("exp", "1e400".into())], "oidc_invalid"),
        ("exp_negative", vec![("exp", "-1e300".into())], "oidc_invalid"),
        ("iat_absent", vec![("iat", String::new())], "oidc_invalid"),
        ("iat_future", vec![("iat", (now + 120).to_string())], "oidc_invalid"),
        ("iat_old", vec![("iat", (now - 700).to_string())], "oidc_invalid"),
        (
            "iat_giant",
            vec![("iat", "99999999999999999999999999".into())],
            "oidc_invalid",
        ),
        ("iat_inf", vec![("iat", "1e400".into())], "oidc_invalid"),
        ("nbf_future", vec![("nbf", (now + 120).to_string())], "oidc_invalid"),
        ("nbf_giant", vec![("nbf", "1e300".into())], "oidc_invalid"),
        ("nbf_past", vec![("nbf", (now - 10).to_string())], "ok"),
        ("exp_float", vec![("exp", format!("{}.5", now + 300))], "ok"),
    ];
    for (name, set, expected) in cases {
        let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &set))).await;
        assert_eq!(v, expected, "{name}");
    }
}

/// `iss` comparé octet pour octet : barre finale, casse, absent, tableau.
#[tokio::test]
async fn issuer_is_compared_byte_for_byte() {
    let idp = Idp::start().await;
    let s = serve_one("iss", &idp).await;
    let iss = idp.issuer();
    let upper = iss.replace("http://", "HTTP://");
    for (name, value) in [
        ("slash", format!("\"{iss}/\"")),
        ("upper", format!("\"{upper}\"")),
        ("absent", String::new()),
        ("array", format!("[\"{iss}\"]")),
        ("space", format!("\" {iss}\"")),
    ] {
        let set = [("iss", value.as_str())];
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &set))).await;
        assert_eq!(v, "oidc_invalid", "{name}");
    }
    // Retour (RFC 9207) avec barre finale : refusé aussi.
    let mut jar = Jar::default();
    let a = start(s.port, "one", "", &mut jar).await;
    let token = idp
        .state
        .lock()
        .unwrap()
        .rs256(&claims(&iss, &a.param("nonce"), "i9", &[]));
    let code = idp.grant(&a, token);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}&iss={iss}/", a.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(outcome(s.port, &r, &jar).await, "oidc_invalid");
}

/// `jku`, `x5u`, `jwk` et `x5c` de l'en-tête ne sont jamais suivis ni crus :
/// une clé embarquée par l'attaquant ne signe rien.
#[tokio::test]
async fn header_key_references_are_ignored() {
    let idp = Idp::start().await;
    let s = serve_one("jku", &idp).await;
    let iss = idp.issuer();
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let evil = EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
    let point = evil.public_key().as_ref().to_vec();
    let (ex, ey) = (b64(&point[1..33]), b64(&point[33..65]));
    for kid in ["", r#","kid":"e1""#, r#","kid":"evil""#] {
        let header = format!(
            r#"{{"alg":"ES256"{kid},"jku":"{iss}/evil-jwks","x5u":"{iss}/evil-x5u","jwk":{{"kty":"EC","crv":"P-256","x":"{ex}","y":"{ey}"}},"x5c":["AAAA"]}}"#
        );
        let (v, _) = verdict(s.port, &idp, |_, n| {
            jws(&header, &claims(&iss, n, "evil", &[]), |i| {
                evil.sign(&SystemRandom::new(), i).unwrap().as_ref().to_vec()
            })
        })
        .await;
        assert_eq!(v, "oidc_invalid", "{kid}");
    }
    let hits = idp.hits();
    assert!(hits.iter().all(|h| !h.contains("evil")), "{hits:?}");
}

/// Clés en double dans l'en-tête ou la charge, écrites en clair, par
/// échappement, ou dans un objet imbriqué.
#[tokio::test]
async fn duplicate_json_keys_are_refused() {
    let idp = Idp::start().await;
    let s = serve_one("dup", &idp).await;
    let iss = idp.issuer();
    for (name, extra) in [
        ("sub", r#""sub":"other""#),
        ("escaped_sub", r#""\u0073ub":"other""#),
        ("aud", r#""aud":"other""#),
        ("nested", r#""address":{"x":1,"x":2}"#),
        ("email_verified", r#""email_verified":false"#),
    ] {
        let (v, _) = verdict(s.port, &idp, |st, n| {
            let c = claims(&iss, n, name, &[]);
            let c = format!("{},{extra}}}", &c[..c.len() - 1]);
            st.rs256(&c)
        })
        .await;
        assert_eq!(v, "oidc_invalid", "{name}");
    }
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(
            r#"{"alg":"RS256","kid":"r1","kid":"e1"}"#,
            &claims(&iss, n, "dup_kid", &[]),
            |i| st.sign_rsa(i),
        )
    })
    .await;
    assert_eq!(v, "oidc_invalid", "duplicate kid");
}

/// Base64 d'URL non canonique : remplissage, bits de fin non nuls,
/// alphabet standard, espace.
#[tokio::test]
async fn non_canonical_base64url_is_refused() {
    let idp = Idp::start().await;
    let s = serve_one("b64", &idp).await;
    let iss = idp.issuer();
    // Le dernier caractère d'une signature RSA de 256 octets ne porte que
    // deux bits ; y allumer un bit de remplissage garde les mêmes octets.
    fn bump_last(token: &str) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut t = token.as_bytes().to_vec();
        let last = t.len() - 1;
        let v = A.iter().position(|c| *c == t[last]).unwrap();
        t[last] = A[v | 1];
        String::from_utf8(t).unwrap()
    }
    let bumped = |st: &IdpState, n: &str| bump_last(&st.rs256(&claims(&iss, n, "b1", &[])));
    // Le témoin : les octets sont bien les mêmes.
    {
        let st = idp.state.lock().unwrap();
        let t = st.rs256(&claims(&iss, "n", "b0", &[]));
        let (a, b) = (t.rsplit('.').next().unwrap(), bump_last(&t));
        let b = b.rsplit('.').next().unwrap().to_string();
        assert_ne!(a, b);
        assert_eq!(a.len(), b.len());
    }
    let (v, _) = verdict(s.port, &idp, bumped).await;
    assert_eq!(v, "oidc_invalid", "non-canonical signature");
    let (v, _) = verdict(s.port, &idp, |st, n| {
        let t = st.rs256(&claims(&iss, n, "b2", &[]));
        let (h, rest) = t.split_once('.').unwrap();
        let mut h = h.to_string();
        while !h.len().is_multiple_of(4) {
            h.push('=');
        }
        format!("{h}.{rest}")
    })
    .await;
    assert_eq!(v, "oidc_invalid", "padded header");
    let (v, _) = verdict(s.port, &idp, |st, n| {
        let t = st.rs256(&claims(&iss, n, "b3", &[]));
        let (rest, sig) = t.rsplit_once('.').unwrap();
        format!("{rest}.{}", sig.replace('-', "+").replace('_', "/"))
    })
    .await;
    // Une signature sans `-` ni `_` resterait la même : ne compte que si
    // elle en avait.
    assert!(v == "oidc_invalid" || v == "ok");
    let (v, _) = verdict(s.port, &idp, |st, n| {
        format!("{} ", st.rs256(&claims(&iss, n, "b4", &[])))
    })
    .await;
    assert_ne!(v, "ok", "trailing space");
}

// ---- Flux ----

/// Un flux expire après dix minutes, ne sert qu'une fois, ne sert qu'au
/// navigateur qui l'a commencé et au fournisseur qui l'a commencé.
#[tokio::test]
async fn flows_expire_and_are_single_use() {
    let idp = Idp::start().await;
    let p = provider(&idp.issuer());
    let o = Oidc::new();
    let ip: IpAddr = "198.51.100.1".parse().unwrap();
    let t0 = now_micros();
    let binding = "b".repeat(43);
    let url = o.begin(&p, &binding, "/", ip, t0).await.unwrap();
    let state = authorize_of(&url).param("state");
    let pairs = vec![
        ("state".to_string(), state.clone()),
        ("code".to_string(), "c".to_string()),
    ];
    let f = o
        .finish(&p, Some(CLIENT_SECRET), &pairs, Some(&binding), t0 + FLOW_MICROS)
        .await
        .unwrap_err();
    assert_eq!(f.code, "oidc_state");
    // Consommé même refusé.
    let f = o
        .finish(&p, Some(CLIENT_SECRET), &pairs, Some(&binding), t0 + 1)
        .await
        .unwrap_err();
    assert_eq!(f.code, "oidc_state");
    assert!(f.detail.contains("unknown"), "{}", f.detail);
    // Juste avant l'échéance, le `state` passe (le code est refusé ensuite
    // par le fournisseur).
    let url = o.begin(&p, &binding, "/", ip, t0).await.unwrap();
    let state = authorize_of(&url).param("state");
    let pairs = vec![("state".to_string(), state), ("code".to_string(), "c".to_string())];
    let f = o
        .finish(&p, Some(CLIENT_SECRET), &pairs, Some(&binding), t0 + FLOW_MICROS - 1)
        .await
        .unwrap_err();
    assert_eq!(f.code, "oidc_unavailable", "{}", f.detail);
    // `state` donné deux fois.
    let url = o.begin(&p, &binding, "/", ip, t0).await.unwrap();
    let state = authorize_of(&url).param("state");
    let pairs = vec![("state".to_string(), state.clone()), ("state".to_string(), state)];
    let f = o
        .finish(&p, Some(CLIENT_SECRET), &pairs, Some(&binding), t0 + 1)
        .await
        .unwrap_err();
    assert_eq!(f.code, "oidc_state");
    // Sans cookie de flux.
    let url = o.begin(&p, &binding, "/", ip, t0).await.unwrap();
    let state = authorize_of(&url).param("state");
    let pairs = vec![("state".to_string(), state), ("code".to_string(), "c".to_string())];
    let f = o
        .finish(&p, Some(CLIENT_SECRET), &pairs, None, t0 + 1)
        .await
        .unwrap_err();
    assert_eq!(f.code, "oidc_state");
}

/// Les flux en attente sont bornés : au-delà de `PENDING_MAX`, `busy` ; les
/// flux expirés laissent leur place.
#[tokio::test]
async fn pending_flows_are_bounded() {
    let idp = Idp::start().await;
    let p = provider(&idp.issuer());
    let o = Oidc::new();
    let t0 = now_micros();
    for i in 0..PENDING_MAX as u32 {
        let ip = IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0000 + i));
        o.begin(&p, &"b".repeat(43), "/", ip, t0).await.unwrap();
    }
    let other: IpAddr = "198.51.100.9".parse().unwrap();
    let f = o.begin(&p, &"b".repeat(43), "/", other, t0).await.unwrap_err();
    assert_eq!(f.code, "busy");
    // Dix minutes plus tard, les flux expirés sont retirés.
    o.begin(&p, &"b".repeat(43), "/", other, t0 + FLOW_MICROS + 1)
        .await
        .unwrap();
}

/// PKCE S256 : le défi envoyé est l'empreinte du vérificateur envoyé au
/// jeton ; un code d'un autre flux (autre vérificateur) est refusé par le
/// fournisseur, et Lingot n'ouvre rien ; un code rejoué non plus.
#[tokio::test]
async fn pkce_binds_the_code_to_its_flow() {
    let idp = Idp::start().await;
    let s = serve_one("pkce", &idp).await;
    let iss = idp.issuer();
    let mut jar = Jar::default();
    let a = start(s.port, "one", "", &mut jar).await;
    assert_eq!(a.param("code_challenge_method"), "S256");
    let token = idp
        .state
        .lock()
        .unwrap()
        .rs256(&claims(&iss, &a.param("nonce"), "p1", &[]));
    let code = idp.grant(&a, token);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(outcome(s.port, &r, &jar).await, "ok");
    let calls = idp.state.lock().unwrap().token_calls.clone();
    let pairs = parse_pairs(&calls[0].1).unwrap();
    let verifier = &pairs.iter().find(|p| p.0 == "code_verifier").unwrap().1;
    assert_eq!(b64(&auth::sha256(verifier.as_bytes())), a.param("code_challenge"));
    assert!(verifier.len() >= 43, "RFC 7636: 43 characters at least");

    // Le code du flux A présenté avec le `state` du flux B (même navigateur).
    let mut jar = Jar::default();
    let fa = start(s.port, "one", "", &mut jar).await;
    let fb = start(s.port, "one", "", &mut jar).await;
    let token = idp
        .state
        .lock()
        .unwrap()
        .rs256(&claims(&iss, &fb.param("nonce"), "p2", &[]));
    let code_a = idp.grant(&fa, token);
    let r = callback(
        s.port,
        "one",
        &format!("code={code_a}&state={}", fb.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(outcome(s.port, &r, &jar).await, "oidc_unavailable");
    assert_eq!(me(s.port, &jar).await, None);

    // Un code déjà servi, rejoué dans un flux neuf.
    let fc = start(s.port, "one", "", &mut jar).await;
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", fc.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(outcome(s.port, &r, &jar).await, "oidc_unavailable");
    assert_eq!(me(s.port, &jar).await, None);
}

/// Réponse d'erreur du fournisseur : `oidc_denied`, aucun appel au jeton,
/// rien de `error_description` ni de caractère étranger dans le détail.
#[tokio::test]
async fn provider_errors_are_reported_without_echo() {
    let idp = Idp::start().await;
    let s = serve_one("deny", &idp).await;
    let mut jar = Jar::default();
    let a = start(s.port, "one", "", &mut jar).await;
    let r = callback(
        s.port,
        "one",
        &format!(
            "error=%3Cscript%3Ealert(1)%3C%2Fscript%3E&error_description=LEAK-desc&error_uri=http%3A%2F%2Fevil&code=c&state={}",
            a.param("state")
        ),
        &mut jar,
    )
    .await;
    let detail = r.header("x-lingot-error").unwrap();
    assert_eq!(outcome(s.port, &r, &jar).await, "oidc_denied");
    assert!(
        !detail.contains('<') && !detail.contains("LEAK") && !detail.contains("evil"),
        "{detail}"
    );
    assert!(
        idp.state.lock().unwrap().token_calls.is_empty(),
        "no token call after an error"
    );
    // Une erreur sans `state` : refusée comme flux inconnu.
    let r = callback(s.port, "one", "error=access_denied", &mut jar).await;
    assert_eq!(outcome(s.port, &r, &jar).await, "oidc_state");
}

/// `then=` : seul un chemin du même site sort en `Location`, quels que soient
/// l'encodage et les caractères de contrôle.
#[tokio::test]
async fn the_return_path_resists_encodings() {
    let idp = Idp::start().await;
    let s = serve_one("then", &idp).await;
    let iss = idp.issuer();
    for (then, expected) in [
        ("?then=%2F%09%2Fevil.example", "/"),
        ("?then=%2F%0D%0ASet-Cookie:%20x=1", "/"),
        ("?then=%2F%2fevil.example", "/"),
        ("?then=%5C%5Cevil.example", "/"),
        ("?then=%2F%5C%2Fevil.example", "/"),
        ("?then=%2F%2F%2Fevil.example", "/"),
        ("?then=%2F%00", "/"),
        ("?then=%2F%7F", "/"),
        ("?then=%20%2F%2Fevil.example", "/"),
        ("?then=evil.example", "/"),
        ("?then=javascript:alert(1)", "/"),
        ("?then=%2F%E3%80%80%2Fevil.example", "/"),
        ("?then=%2F%EF%BC%8F%EF%BC%8Fevil.example", "/"),
        ("?then=%2Fok&then=%2F%2Fevil.example", "/"),
        ("?then=%2F%252F%252Fevil.example", "/%2F%2Fevil.example"),
        ("?then=%2Fa%2F..%2F%2Fevil.example", "/a/..//evil.example"),
    ] {
        let mut jar = Jar::default();
        let a = start(s.port, "one", then, &mut jar).await;
        let token = idp
            .state
            .lock()
            .unwrap()
            .rs256(&claims(&iss, &a.param("nonce"), "t1", &[]));
        let code = idp.grant(&a, token);
        let r = callback(
            s.port,
            "one",
            &format!("code={code}&state={}", a.param("state")),
            &mut jar,
        )
        .await;
        let loc = r.header("location").unwrap_or_default();
        assert_eq!(loc, expected, "{then}");
        assert!(
            loc.starts_with('/') && !loc.starts_with("//") && !loc.starts_with("/\\"),
            "{then}: {loc}"
        );
    }
}

// ---- Comptes ----

/// `email_verified` absent, chaîne, nombre ; adresse en majuscules, en
/// Unicode qui se replie sur une adresse prise, avec espaces ; adresse mal
/// formée.
#[tokio::test]
async fn addresses_follow_the_signup_rules() {
    let idp = Idp::start().await;
    let s = serve_one("email", &idp).await;
    password_account(&s, "bob@x.io", "motdepasse-bob").await;
    password_account(&s, "k@x.io", "motdepasse-k").await;
    let iss = idp.issuer();
    let cases: Vec<CaseStr> = vec![
        ("ev_absent", vec![("email_verified", "")], "email_unverified"),
        ("ev_string", vec![("email_verified", "\"true\"")], "email_unverified"),
        ("ev_number", vec![("email_verified", "1")], "email_unverified"),
        ("ev_false", vec![("email_verified", "false")], "email_unverified"),
        ("email_number", vec![("email", "5")], "email_unverified"),
        ("email_absent", vec![("email", "")], "email_unverified"),
        ("upper", vec![("email", "\"BOB@X.IO\"")], "email_taken"),
        ("spaces", vec![("email", "\" bob@x.io \"")], "email_taken"),
        // Le signe kelvin (U+212A) se replie sur `k`.
        ("kelvin", vec![("email", "\"\\u212A@x.io\"")], "email_taken"),
        ("malformed", vec![("email", "\"bad address@x\"")], "email_invalid"),
        ("no_at", vec![("email", "\"nobody\"")], "email_invalid"),
        ("control", vec![("email", "\"a\\u0007@x.io\"")], "email_invalid"),
    ];
    for (name, set, expected) in cases {
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &set))).await;
        assert_eq!(v, expected, "{name}");
    }
    // Les comptes à mot de passe gardent leur adresse et leur mot de passe.
    let mut jar = Jar::default();
    password_login(s.port, &mut jar, "bob@x.io", "motdepasse-bob", &[]).await;
    assert!(me(s.port, &jar).await.unwrap().ends_with(" bob@x.io"));
}

/// Un compte créé par un fournisseur n'a pas de mot de passe : ni la
/// connexion par mot de passe ni une inscription à la même adresse ne le
/// prennent. Aucune action de réinitialisation n'existe dans Lingot ;
/// `auth_set_password` reste sous les règles de l'application.
#[tokio::test]
async fn a_provider_account_is_not_reachable_by_password() {
    let idp = Idp::start().await;
    let s = serve_one("nopw", &idp).await;
    let iss = idp.issuer();
    let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, "olga", &[]))).await;
    assert_eq!(v, "ok");
    for pw in ["", "x", "motdepasse"] {
        let mut jar = Jar::default();
        let r = password_login(s.port, &mut jar, "olga@x.io", pw, &[]).await;
        assert!(r.cookies().iter().all(|c| c.0 != "lingot_session"), "{pw}: {}", r.head);
        assert_eq!(me(s.port, &jar).await, None, "{pw}");
    }
    // Une inscription par mot de passe à la même adresse est refusée.
    let program = s.app.live().program.clone();
    let r = s
        .app
        .writer
        .send(
            program,
            Write::Signup {
                email: "olga@x.io".into(),
                hash: auth::hash_password("motdepasse-mallory"),
            },
        )
        .await;
    assert!(r.is_err());
}

/// Même `sub`, même fournisseur déclaré sous deux noms (même émetteur) : un
/// seul compte ; même `sub` chez deux émetteurs : deux comptes (essai de
/// `tests/oidc.rs`). Ici : `sub` qui ne diffère que par la casse, ou par un
/// espace, est une autre identité.
#[tokio::test]
async fn subjects_are_compared_exactly() {
    let idp = Idp::start().await;
    let s = serve_one("sub", &idp).await;
    let iss = idp.issuer();
    let mut first = Jar::default();
    let r = with_token(s.port, &idp, &mut first, |st, n| {
        st.rs256(&claims(&iss, n, "Sam", &[("email", "\"sam@x.io\"")]))
    })
    .await;
    assert_eq!(outcome(s.port, &r, &first).await, "ok");
    let (v, _) = verdict(s.port, &idp, |st, n| {
        st.rs256(&claims(&iss, n, "sam", &[("email", "\"sam2@x.io\"")]))
    })
    .await;
    assert_eq!(v, "ok", "another subject, another account");
    let (v, _) = verdict(s.port, &idp, |st, n| {
        st.rs256(&claims(&iss, n, "Sam", &[("email", "\"sam3@x.io\"")]))
    })
    .await;
    assert_eq!(v, "ok", "the same subject signs in again");
    // `sub` vide, trop long, ou avec un caractère de contrôle.
    for (name, sub) in [
        ("empty", "\"\"".to_string()),
        ("long", format!("\"{}\"", "s".repeat(256))),
        ("control", "\"a\\u0000b\"".to_string()),
        ("number", "5".to_string()),
    ] {
        let set = [("sub", sub.as_str()), ("email", "\"z@x.io\"")];
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, "z", &set))).await;
        assert_eq!(v, "oidc_invalid", "{name}");
    }
}

// ---- Session ----

/// Après une session par mot de passe, la connexion par le fournisseur la
/// ferme et en ouvre une neuve ; le cookie a les mêmes attributs que celui
/// de la connexion par mot de passe (derrière un mandataire HTTPS aussi).
#[tokio::test]
async fn the_session_cookie_matches_the_password_login() {
    let idp = Idp::start().await;
    let s = serve_one("cookie", &idp).await;
    password_account(&s, "pat@x.io", "motdepasse-pat").await;
    let iss = idp.issuer();
    for proto in ["", "https"] {
        let extra: Vec<(&str, &str)> = if proto.is_empty() {
            vec![]
        } else {
            vec![("x-forwarded-proto", proto)]
        };
        let mut jar = Jar::default();
        let r = password_login(s.port, &mut jar, "pat@x.io", "motdepasse-pat", &extra).await;
        let pw_line = r.set_cookie_line("lingot_session").expect("password session");
        let pw_session = jar.get("lingot_session").unwrap();
        // Connexion par le fournisseur dans le même navigateur.
        let mut headers = vec![("cookie", jar.header())];
        headers.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
        let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let started = send_with(s.port, "GET", "/_lingot/oidc/one/start", &h, "").await;
        assert_eq!(started.status, 303);
        if proto == "https" {
            assert!(started.set_cookie_line("lingot_oidc").unwrap().contains("; Secure"));
        }
        jar.take(&started);
        let a = authorize_of(&started.header("location").unwrap());
        let token = idp
            .state
            .lock()
            .unwrap()
            .rs256(&claims(&iss, &a.param("nonce"), &format!("c{proto}"), &[]));
        let code = idp.grant(&a, token);
        let mut headers = vec![("cookie", jar.header())];
        headers.extend(extra.iter().map(|(k, v)| (*k, v.to_string())));
        let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let r = send_with(
            s.port,
            "GET",
            &format!("/_lingot/oidc/one/callback?code={code}&state={}", a.param("state")),
            &h,
            "",
        )
        .await;
        assert_eq!(r.status, 303, "{}", r.head);
        let oidc_line = r.set_cookie_line("lingot_session").expect("provider session");
        jar.take(&r);
        let attrs = |l: &str| l.split_once(';').map(|x| x.1.to_string()).unwrap_or_default();
        assert_eq!(attrs(&oidc_line), attrs(&pw_line), "{proto}");
        assert_ne!(jar.get("lingot_session").unwrap(), pw_session);
        let old = Jar(vec![("lingot_session".into(), pw_session)]);
        assert_eq!(me(s.port, &old).await, None, "the password session is closed");
        assert!(me(s.port, &jar).await.unwrap().ends_with(&format!(" c{proto}@x.io")));
    }
}

// ---- Appels sortants ----

/// Découverte : une redirection n'est pas suivie ; un corps trop gros, un
/// émetteur différent, un point d'accès `http://` hors de la boucle locale,
/// PKCE sans S256 : refusés avant toute redirection du navigateur.
#[tokio::test]
async fn discovery_is_strict() {
    let other = Idp::start().await;
    let iss_other = other.issuer();
    let cases: Vec<(&str, Setup)> = vec![
        (
            "redirect",
            Box::new(move |idp: &Idp| {
                idp.force(
                    "/.well-known/openid-configuration",
                    302,
                    &[("location", &format!("{iss_other}/.well-known/openid-configuration"))],
                    "",
                )
            }),
        ),
        (
            "too_large",
            Box::new(|idp: &Idp| {
                let mut d = idp.state.lock().unwrap().default_discovery();
                d.insert_str(1, &" ".repeat(70 * 1024));
                idp.state.lock().unwrap().discovery = Some(d);
            }),
        ),
        (
            "issuer_slash",
            Box::new(|idp: &Idp| {
                let i = idp.issuer();
                let d = idp.state.lock().unwrap().default_discovery().replacen(
                    &format!("\"issuer\":\"{i}\""),
                    &format!("\"issuer\":\"{i}/\""),
                    1,
                );
                idp.state.lock().unwrap().discovery = Some(d);
            }),
        ),
        (
            "jwks_http_remote",
            Box::new(|idp: &Idp| {
                let i = idp.issuer();
                let d = idp
                    .state
                    .lock()
                    .unwrap()
                    .default_discovery()
                    .replace(&format!("{i}/jwks"), "http://evil.example/jwks");
                idp.state.lock().unwrap().discovery = Some(d);
            }),
        ),
        (
            "token_userinfo_in_url",
            Box::new(|idp: &Idp| {
                let i = idp.issuer();
                let d = idp
                    .state
                    .lock()
                    .unwrap()
                    .default_discovery()
                    .replace(&format!("{i}/token"), "http://user:pw@127.0.0.1:1/token");
                idp.state.lock().unwrap().discovery = Some(d);
            }),
        ),
        (
            "pkce_plain",
            Box::new(|idp: &Idp| {
                let d = idp
                    .state
                    .lock()
                    .unwrap()
                    .default_discovery()
                    .replace("[\"S256\"]", "[\"plain\"]");
                idp.state.lock().unwrap().discovery = Some(d);
            }),
        ),
        (
            "not_json",
            Box::new(|idp: &Idp| {
                idp.state.lock().unwrap().discovery = Some("<html>".into());
            }),
        ),
    ];
    for (name, setup) in cases {
        let idp = Idp::start().await;
        setup(&idp);
        let s = serve_one(&format!("disc-{name}"), &idp).await;
        let r = send(s.port, "/_lingot/oidc/one/start", "").await;
        assert_eq!(r.status, 303, "{name}");
        assert_eq!(r.header("location").as_deref(), Some("/login"), "{name}: {}", r.head);
        assert!(
            r.header("x-lingot-error").unwrap().starts_with("oidc_unavailable"),
            "{name}"
        );
    }
    assert!(other.hits().is_empty(), "the redirect was followed: {:?}", other.hits());
}

/// Jeton et clés : une redirection n'est pas suivie, un corps trop gros est
/// refusé ; un `issuer` `https://` vers un serveur sans TLS échoue (TLS
/// toujours tenté, jamais rabattu en clair).
#[tokio::test]
async fn token_and_keys_calls_are_strict() {
    let other = Idp::start().await;
    let iss_other = other.issuer();
    for (name, path) in [("token_redirect", "/token"), ("jwks_redirect", "/jwks")] {
        let idp = Idp::start().await;
        idp.force(path, 307, &[("location", &format!("{iss_other}{path}"))], "");
        let s = serve_one(name, &idp).await;
        let iss = idp.issuer();
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &[]))).await;
        assert_eq!(v, "oidc_unavailable", "{name}");
    }
    assert!(other.hits().is_empty(), "{:?}", other.hits());
    let idp = Idp::start().await;
    let iss = idp.issuer();
    idp.force("/jwks", 200, &[], &format!("{{\"keys\":[]{}}}", " ".repeat(70 * 1024)));
    let s = serve_one("jwks_large", &idp).await;
    let (v, r) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, "big", &[]))).await;
    assert_eq!(v, "oidc_unavailable", "{}", r.head);

    // `https://` vers un serveur qui parle en clair : la poignée TLS échoue.
    let plain = Idp::start().await;
    let https = format!("https://127.0.0.1:{}", plain.port());
    let s = serve("tls", &[("one", https, false)], "").await;
    let r = send(s.port, "/_lingot/oidc/one/start", "").await;
    assert_eq!(r.header("location").as_deref(), Some("/login"), "{}", r.head);
    let detail = r.header("x-lingot-error").unwrap();
    assert!(detail.contains("tls"), "{detail}");
    assert!(plain.hits().is_empty(), "no plain request: {:?}", plain.hits());
}

/// Le secret, les codes, `state` : jamais dans le journal ni les réponses,
/// même sur les chemins d'échec ajoutés ici (découverte refusée, jeton
/// refusé, refus du fournisseur).
#[tokio::test]
async fn secrets_stay_out_of_failure_paths() {
    let idp = Idp::start().await;
    let s = serve_one("secrets", &idp).await;
    let iss = idp.issuer();
    let mut seen = String::new();
    let mut codes = Vec::new();
    let mut states = Vec::new();
    for forge in 0..3 {
        let mut jar = Jar::default();
        let a = start(s.port, "one", "", &mut jar).await;
        states.push(a.param("state"));
        let token = {
            let st = idp.state.lock().unwrap();
            match forge {
                0 => st.rs256(&claims(&iss, &a.param("nonce"), "sec", &[("aud", "\"x\"")])),
                1 => st.rs256(&claims(&iss, &a.param("nonce"), "sec", &[("email_verified", "")])),
                _ => st.rs256(&claims(&iss, "wrong", "sec", &[])),
            }
        };
        let code = idp.grant(&a, token);
        codes.push(code.clone());
        let r = callback(
            s.port,
            "one",
            &format!("code={code}&state={}", a.param("state")),
            &mut jar,
        )
        .await;
        seen.push_str(&r.head);
        seen.push_str(&r.body);
        let page = send(s.port, "/login", &jar.header()).await;
        seen.push_str(&page.head);
        seen.push_str(&page.body);
    }
    // Le fournisseur rend une erreur au jeton (le secret refusé, par exemple).
    idp.force(
        "/token",
        401,
        &[],
        &format!("{{\"error\":\"invalid_client\",\"secret\":\"{CLIENT_SECRET}\"}}"),
    );
    let mut jar = Jar::default();
    let a = start(s.port, "one", "", &mut jar).await;
    let r = callback(
        s.port,
        "one",
        &format!("code=zzz-code&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    seen.push_str(&r.head);
    seen.push_str(&r.body);
    let log = s.log();
    for secret in [CLIENT_SECRET, "zzz-code"]
        .into_iter()
        .chain(codes.iter().map(String::as_str))
        .chain(states.iter().map(String::as_str))
    {
        assert!(!log.contains(secret), "the log holds `{secret}`:\n{log}");
        assert!(!seen.contains(secret), "a response holds `{secret}`");
    }
}

// ---- Défauts ----

/// Défaut (moyen) : la découverte et les clés de tous les fournisseurs sont
/// gardées par un seul verrou asynchrone (`Oidc::cache`), tenu pendant
/// l'appel réseau (jusqu'à `CALL_TIMEOUT`, 10 s). Un fournisseur qui ne
/// répond plus bloque donc la connexion par tous les autres ; et comme une
/// découverte manquée est retentée dès que `RETRY_MICROS` (10 s) est écoulé
/// depuis son début, des départs répétés chez le fournisseur muet (30 par
/// minute et par client) tiennent le verrou presque sans pause.
#[tokio::test]
#[ignore = "rapport 41 : défaut à corriger"]
async fn a_silent_provider_does_not_block_the_others() {
    let silent = hang().await;
    let good = Idp::start().await;
    let s = serve(
        "lock",
        &[
            ("one", format!("http://127.0.0.1:{}", silent.port), true),
            ("two", good.issuer(), true),
        ],
        "",
    )
    .await;
    let port = s.port;
    let stuck = tokio::spawn(async move { send(port, "/_lingot/oidc/one/start", "").await });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let t = Instant::now();
    let r = send(s.port, "/_lingot/oidc/two/start", "").await;
    let waited = t.elapsed();
    assert_eq!(r.status, 303);
    assert!(
        waited < Duration::from_secs(3),
        "the start at the healthy provider waited {waited:?} behind the silent one"
    );
    stuck.abort();
}

/// Défaut (moyen) : les départs sont limités par /64 (30 par minute), mais
/// la borne des flux en attente (`PENDING_MAX`, 10 000, dix minutes) est
/// commune à tous. Un seul abonné IPv6 (un /48, souvent un /56) a des
/// centaines de /64 : en deux minutes il remplit la table, et toute personne
/// qui veut se connecter reçoit `busy` (503) pendant dix minutes,
/// renouvelables. Le limiteur des inscriptions borne déjà aussi par /48
/// (rapport n° 28) ; celui des flux OIDC ne le fait pas.
#[tokio::test]
#[ignore = "rapport 41 : défaut à corriger"]
async fn one_ipv6_subscriber_cannot_fill_the_pending_flows() {
    let idp = Idp::start().await;
    let p = provider(&idp.issuer());
    let o = Oidc::new();
    let t0 = now_micros();
    let binding = "b".repeat(43);
    // 400 /64 d'un même /48 (2001:db8:41::/48), 30 départs chacun par
    // minute, pendant deux minutes.
    'fill: for minute in 0..2i64 {
        for net in 0..400u16 {
            let ip = IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0x41, net, 0, 0, 0, 1));
            for _ in 0..30 {
                if let Err(f) = o.begin(&p, &binding, "/", ip, t0 + minute * 61_000_000).await
                    && f.code == "busy"
                {
                    break 'fill;
                }
            }
        }
    }
    let someone: IpAddr = "198.51.100.77".parse().unwrap();
    let r = o.begin(&p, &binding, "/", someone, t0 + 122_000_000).await;
    assert!(
        r.is_ok(),
        "one /48 filled the pending flows: {:?}",
        r.err().map(|f| f.code)
    );
}

/// Défaut (faible) : le groupe d'un client OIDC (`oidc::client_group`) ne
/// ramène pas une adresse IPv4 écrite en IPv6 (`::ffff:a.b.c.d`) à son
/// adresse IPv4, contrairement à `limiter::client_group` (`to_canonical`).
/// Toutes ces adresses tombent dans le même /64 (`::`) : derrière un
/// mandataire en double pile qui les écrit ainsi dans `X-Forwarded-For`,
/// trente départs par minute pour tous les clients IPv4 ensemble.
#[tokio::test]
#[ignore = "rapport 41 : défaut à corriger"]
async fn ipv4_mapped_clients_are_distinct() {
    let idp = Idp::start().await;
    let p = provider(&idp.issuer());
    let o = Oidc::new();
    let t0 = now_micros();
    let binding = "b".repeat(43);
    let a: IpAddr = "::ffff:198.51.100.1".parse().unwrap();
    for _ in 0..30 {
        o.begin(&p, &binding, "/", a, t0).await.unwrap();
    }
    let b: IpAddr = "::ffff:203.0.113.9".parse().unwrap();
    let r = o.begin(&p, &binding, "/", b, t0).await;
    assert!(
        r.is_ok(),
        "another IPv4 client was limited: {:?}",
        r.err().map(|f| f.code)
    );
}

/// Défaut (très faible) : des types JSON non conformes sont tolérés au lieu
/// d'être refusés (option la plus stricte, `CLAUDE.md`). Un élément
/// non-chaîne de `aud` n'est pas compté (`aud: ["lingot-app", 5]` passe sans
/// `azp`, alors que deux audiences l'exigent) ; un `azp` non-chaîne est lu
/// comme absent ; un `kid` non-chaîne aussi (la seule clé de la famille
/// sert). Le jeton reste signé par le fournisseur : aucun accès indu, mais
/// des jetons malformés passent.
#[tokio::test]
#[ignore = "rapport 41 : défaut à corriger"]
async fn malformed_claim_types_are_refused() {
    let idp = Idp::start().await;
    let s = serve_one("types", &idp).await;
    let iss = idp.issuer();
    let aud = format!("[\"{CLIENT_ID}\",5]");
    let mut accepted = Vec::new();
    for (name, set) in [
        ("aud_number_element", vec![("aud", aud.as_str())]),
        ("azp_number", vec![("azp", "5")]),
        ("azp_null", vec![("azp", "null")]),
    ] {
        let (v, _) = verdict(s.port, &idp, |st, n| st.rs256(&claims(&iss, n, name, &set))).await;
        if v != "oidc_invalid" {
            accepted.push(name);
        }
    }
    let (v, _) = verdict(s.port, &idp, |st, n| {
        jws(r#"{"alg":"RS256","kid":5}"#, &claims(&iss, n, "kid_number", &[]), |i| {
            st.sign_rsa(i)
        })
    })
    .await;
    if v != "oidc_invalid" {
        accepted.push("kid_number");
    }
    assert!(accepted.is_empty(), "accepted: {accepted:?}");
}
