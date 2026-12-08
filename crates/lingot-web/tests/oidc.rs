//! Connexion par un fournisseur d'identité (OIDC), de bout en bout, contre
//! un fournisseur factice écrit ici : découverte, clés (JWKS) et jeton,
//! servis sur 127.0.0.1 à un port éphémère. Le test joue le navigateur : il
//! suit la redirection vers le fournisseur, y « s'identifie » en
//! enregistrant un code, puis revient sur la route de retour de Lingot.
//!
//! La clé RSA de `tests/keys/oidc-test-rsa.pk8` ne sert qu'à ces essais.

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use lingot_exec::auth;
use lingot_store::Store;
use lingot_web::app::{App, LogLine};
use lingot_web::text::{parse_pairs, pct_decode};
use lingot_web::writer::Write;
use ring::rand::SystemRandom;
use ring::signature::{self, EcdsaKeyPair, KeyPair, RsaKeyPair};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---- Le fournisseur factice ----

const CLIENT_ID: &str = "lingot-app";
/// Le secret du client : une suite d'octets qu'on cherchera partout.
const CLIENT_SECRET: &str = "secret-du-client-7c1e93d0-oidc";

/// Ce que le fournisseur met dans le jeton d'identité.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Forge {
    Rs256,
    Es256,
    BadSignature,
    AlgNone,
    /// HS256, avec la clé publique RSA comme secret partagé.
    Hs256PublicKey,
    UnknownKid,
    WrongIssuer,
    WrongAudience,
    Expired,
    WrongNonce,
    /// Deux audiences, sans `azp`.
    ManyAudiences,
}

#[derive(Clone)]
struct Grant {
    challenge: String,
    nonce: String,
    sub: String,
    email: Option<(String, bool)>,
    forge: Forge,
    /// Le jeton rendu tel quel à la place de celui du fournisseur.
    replace: Option<String>,
}

struct IdpState {
    issuer: String,
    rsa: RsaKeyPair,
    ec: EcdsaKeyPair,
    grants: HashMap<String, Grant>,
    jwks_fetches: usize,
    /// (en-tête `Authorization`, corps) de chaque appel au jeton.
    token_calls: Vec<(String, String)>,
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

fn json_response(status: u16, body: String) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

impl IdpState {
    fn discovery(&self) -> String {
        let i = &self.issuer;
        format!(
            r#"{{"issuer":"{i}","authorization_endpoint":"{i}/authorize","token_endpoint":"{i}/token","jwks_uri":"{i}/jwks","response_types_supported":["code"],"code_challenge_methods_supported":["S256"],"token_endpoint_auth_methods_supported":["client_secret_basic"]}}"#
        )
    }

    fn jwks(&self) -> String {
        let pk = signature::RsaPublicKeyComponents::<Vec<u8>>::from(self.rsa.public());
        let point = self.ec.public_key().as_ref();
        format!(
            r#"{{"keys":[{{"kty":"RSA","kid":"r1","use":"sig","alg":"RS256","n":"{}","e":"{}"}},{{"kty":"EC","kid":"e1","use":"sig","crv":"P-256","x":"{}","y":"{}"}}]}}"#,
            b64(&pk.n),
            b64(&pk.e),
            b64(&point[1..33]),
            b64(&point[33..65])
        )
    }

    /// Le jeton d'identité d'un code.
    fn id_token(&self, g: &Grant) -> String {
        let now = now_secs();
        let (alg, kid) = match g.forge {
            Forge::Es256 => ("ES256", "e1"),
            Forge::AlgNone => ("none", "r1"),
            Forge::Hs256PublicKey => ("HS256", "r1"),
            Forge::UnknownKid => ("RS256", "zz"),
            _ => ("RS256", "r1"),
        };
        let header = format!(r#"{{"alg":"{alg}","kid":"{kid}","typ":"JWT"}}"#);
        let iss = match g.forge {
            Forge::WrongIssuer => "http://127.0.0.1:1".to_string(),
            _ => self.issuer.clone(),
        };
        let aud = match g.forge {
            Forge::WrongAudience => r#""someone-else""#.to_string(),
            Forge::ManyAudiences => format!(r#"["{CLIENT_ID}","someone-else"]"#),
            _ => format!(r#""{CLIENT_ID}""#),
        };
        let (iat, exp) = match g.forge {
            Forge::Expired => (now - 500, now - 120),
            _ => (now, now + 300),
        };
        let nonce = match g.forge {
            Forge::WrongNonce => "not-the-nonce".to_string(),
            _ => g.nonce.clone(),
        };
        let email = match &g.email {
            Some((e, v)) => format!(r#","email":"{e}","email_verified":{v}"#),
            None => String::new(),
        };
        let claims = format!(
            r#"{{"iss":"{iss}","aud":{aud},"sub":"{}","iat":{iat},"exp":{exp},"nonce":"{nonce}"{email}}}"#,
            g.sub
        );
        let input = format!("{}.{}", b64(header.as_bytes()), b64(claims.as_bytes()));
        let rng = SystemRandom::new();
        let sig = match g.forge {
            Forge::AlgNone => Vec::new(),
            Forge::Es256 => self.ec.sign(&rng, input.as_bytes()).unwrap().as_ref().to_vec(),
            Forge::Hs256PublicKey => auth::hmac_sha256(self.rsa.public().as_ref(), input.as_bytes()).to_vec(),
            _ => {
                let mut sig = vec![0u8; self.rsa.public().modulus_len()];
                self.rsa
                    .sign(&signature::RSA_PKCS1_SHA256, &rng, input.as_bytes(), &mut sig)
                    .unwrap();
                if g.forge == Forge::BadSignature {
                    sig[10] ^= 1;
                }
                sig
            }
        };
        format!("{input}.{}", b64(&sig))
    }

    fn token(&mut self, authorization: &str, body: &str) -> Response<Full<Bytes>> {
        self.token_calls.push((authorization.to_string(), body.to_string()));
        let expected = format!(
            "Basic {}",
            base64_std(format!("{CLIENT_ID}:{CLIENT_SECRET}").as_bytes())
        );
        if authorization != expected {
            return json_response(401, r#"{"error":"invalid_client"}"#.into());
        }
        let pairs = parse_pairs(body).unwrap();
        let get = |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.clone()).unwrap_or_default();
        if get("grant_type") != "authorization_code" {
            return json_response(400, r#"{"error":"unsupported_grant_type"}"#.into());
        }
        // Un code ne sert qu'une fois.
        let Some(g) = self.grants.remove(&get("code")) else {
            return json_response(400, r#"{"error":"invalid_grant"}"#.into());
        };
        // PKCE : l'empreinte du vérificateur est le défi de la redirection.
        if b64(&auth::sha256(get("code_verifier").as_bytes())) != g.challenge {
            return json_response(400, r#"{"error":"invalid_grant","error_description":"pkce"}"#.into());
        }
        let token = g.replace.clone().unwrap_or_else(|| self.id_token(&g));
        json_response(
            200,
            format!(
                r#"{{"access_token":"at-{}","token_type":"Bearer","expires_in":300,"id_token":"{token}"}}"#,
                g.sub
            ),
        )
    }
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
            jwks_fetches: 0,
            token_calls: Vec::new(),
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
                            let mut s = state.lock().unwrap();
                            let resp = match (parts.method.as_str(), parts.uri.path()) {
                                ("GET", "/.well-known/openid-configuration") => json_response(200, s.discovery()),
                                ("GET", "/jwks") => {
                                    s.jwks_fetches += 1;
                                    json_response(200, s.jwks())
                                }
                                ("POST", "/token") => s.token(&authorization, &body),
                                _ => json_response(404, "{}".into()),
                            };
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

    /// L'utilisateur s'identifie chez le fournisseur : le code rendu au
    /// navigateur.
    fn grant(&self, auth: &Authorize, sub: &str, email: Option<(&str, bool)>, forge: Forge) -> String {
        let code = format!("code-{}", b64(&auth::random_bytes::<12>()));
        self.state.lock().unwrap().grants.insert(
            code.clone(),
            Grant {
                challenge: auth.param("code_challenge"),
                nonce: auth.param("nonce"),
                sub: sub.to_string(),
                email: email.map(|(e, v)| (e.to_string(), v)),
                forge,
                replace: None,
            },
        );
        code
    }

    fn jwks_fetches(&self) -> usize {
        self.state.lock().unwrap().jwks_fetches
    }

    fn token_calls(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().token_calls.clone()
    }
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
}

async fn send(port: u16, path: &str, cookie: &str) -> Resp {
    let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut req = format!("GET {path} HTTP/1.1\r\nhost: localhost:{port}\r\nconnection: close\r\n");
    if !cookie.is_empty() {
        req.push_str(&format!("cookie: {cookie}\r\n"));
    }
    req.push_str("\r\n");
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

/// Les cookies d'un navigateur.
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

/// La redirection vers le fournisseur.
struct Authorize {
    url: String,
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

/// `GET /_lingot/oidc/<nom>/start` : la redirection vers le fournisseur.
async fn start(port: u16, provider: &str, query: &str, jar: &mut Jar) -> Authorize {
    let r = send(port, &format!("/_lingot/oidc/{provider}/start{query}"), &jar.header()).await;
    assert_eq!(r.status, 303, "{}\n{}", r.head, r.body);
    jar.take(&r);
    let url = r.header("location").unwrap();
    let q = url.split_once('?').unwrap().1;
    Authorize {
        params: parse_pairs(q).unwrap(),
        url,
    }
}

/// Le retour du fournisseur sur la route de Lingot.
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

/// Un aller-retour complet ; rend la réponse du retour.
async fn sign_in(
    port: u16,
    idp: &Idp,
    provider: &str,
    jar: &mut Jar,
    sub: &str,
    email: Option<(&str, bool)>,
    forge: Forge,
) -> Resp {
    let a = start(port, provider, "", jar).await;
    let code = idp.grant(&a, sub, email, forge);
    callback(port, provider, &format!("code={code}&state={}", a.param("state")), jar).await
}

/// Le code d'échec rendu à la page de connexion : 303 vers `/login`, puis la
/// page le lit dans `request.error`.
async fn refused(port: u16, r: &Resp, jar: &Jar) -> String {
    assert_eq!(r.status, 303, "{}", r.head);
    assert_eq!(r.header("location").as_deref(), Some("/login"), "{}", r.head);
    assert!(jar.get("lingot_session").is_none() || r.cookies().iter().all(|c| c.0 != "lingot_session"));
    let page = send(port, "/login", &jar.header()).await;
    let err = page
        .body
        .split("<p id=\"err\">")
        .nth(1)
        .unwrap_or("")
        .split('<')
        .next()
        .unwrap_or("");
    err.to_string()
}

/// Le compte de la session : `id email`, ou `None` si la page renvoie à la
/// connexion.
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

const LOGIN: &str = "<p id=\"err\">{{request.error}}</p><a href=\"/_lingot/oidc/one/start?then=/\">One</a><a href=\"/_lingot/oidc/two/start\">Two</a><form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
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

fn provider_toml(name: &str, issuer: &str) -> String {
    format!(
        "[oidc.{name}]\nissuer = \"{issuer}\"\nclient_id = \"{CLIENT_ID}\"\nclient_secret = \"{}\"\nredirect_uri = \"http://127.0.0.1:8116/_lingot/oidc/{name}/callback\"\nallow_http = true\n",
        name.to_uppercase()
    )
}

/// Sert l'application avec un fournisseur `one` (et `two` s'il est donné).
async fn serve(name: &str, one: &Idp, two: Option<&Idp>, auth_extra: &str) -> Served {
    let dir: PathBuf = std::env::temp_dir().join(format!("lingot-web-oidc-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    let mut toml = format!(
        "name = \"ident\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n{auth_extra}\n[data]\npath = \"data/ident.redb\"\n{}",
        provider_toml("one", &one.issuer())
    );
    // Sans second fournisseur, le lien `two` du gabarit nomme encore un
    // fournisseur déclaré : le même, sous un autre nom.
    toml.push_str(&provider_toml("two", &two.unwrap_or(one).issuer()));
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), LOGIN).unwrap();
    std::fs::write(dir.join("templates/home.html"), HOME).unwrap();
    let program = lingot_web::load_program(&dir).unwrap();
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let secrets = vec![
        ("ONE".to_string(), CLIENT_SECRET.to_string()),
        ("TWO".to_string(), CLIENT_SECRET.to_string()),
    ];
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

// ---- Essais ----

#[tokio::test]
async fn a_sign_in_opens_a_fresh_session_for_the_subject() {
    let idp = Idp::start().await;
    let s = serve("happy", &idp, None, "").await;
    let mut jar = Jar::default();

    let a = start(s.port, "one", "?then=/", &mut jar).await;
    // La redirection : flux du code, PKCE S256, `state` et `nonce` neufs.
    assert!(a.url.starts_with(&format!("{}/authorize?", idp.issuer())), "{}", a.url);
    assert_eq!(a.param("response_type"), "code");
    assert_eq!(a.param("client_id"), CLIENT_ID);
    assert_eq!(a.param("scope"), "openid email");
    assert_eq!(a.param("code_challenge_method"), "S256");
    assert_eq!(
        a.param("redirect_uri"),
        "http://127.0.0.1:8116/_lingot/oidc/one/callback"
    );
    for p in ["state", "nonce", "code_challenge"] {
        assert_eq!(a.param(p).len(), 43, "{p}");
    }
    assert_ne!(a.param("state"), a.param("nonce"));
    assert!(!a.url.contains(CLIENT_SECRET));
    let flow = jar.get("lingot_oidc").expect("the flow cookie");

    let code = idp.grant(&a, "sub-alice", Some(("Alice@Example.org", true)), Forge::Rs256);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    assert_eq!(r.header("location").as_deref(), Some("/"));
    assert!(jar.get("lingot_oidc").is_none(), "the flow cookie is cleared");
    let first = jar.get("lingot_session").expect("a session");
    assert_ne!(first, flow);
    let who = me(s.port, &jar).await.expect("signed in");
    assert!(who.ends_with(" alice@example.org"), "{who}");

    // Le serveur a appelé le jeton avec le secret en `Basic` et le
    // vérificateur PKCE (le fournisseur factice refuse sinon).
    let calls = idp.token_calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("code_verifier="), "{}", calls[0].1);
    assert!(!calls[0].1.contains(CLIENT_SECRET));

    // Une seconde connexion, par ES256 cette fois : le même compte, une
    // session neuve ; l'ancienne est fermée (pas de fixation possible).
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "sub-alice",
        Some(("alice@example.org", true)),
        Forge::Es256,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    let second = jar.get("lingot_session").unwrap();
    assert_ne!(second, first);
    assert_eq!(me(s.port, &jar).await.as_deref(), Some(who.as_str()));
    let old = Jar(vec![("lingot_session".into(), first)]);
    assert_eq!(me(s.port, &old).await, None, "the previous session is closed");

    // Un cookie de session posé par un tiers avant la connexion ne devient
    // jamais la session : Lingot en tire une neuve.
    let mut planted = Jar(vec![("lingot_session".into(), "A".repeat(43))]);
    let r = sign_in(s.port, &idp, "one", &mut planted, "sub-alice", None, Forge::Rs256).await;
    assert_eq!(r.status, 303);
    assert_ne!(planted.get("lingot_session").unwrap(), "A".repeat(43));
    assert_eq!(me(s.port, &planted).await.as_deref(), Some(who.as_str()));

    // Un compte venu d'un fournisseur n'a pas de mot de passe.
    let id: u64 = who.split(' ').next().unwrap().parse().unwrap();
    let r = s.app.store.read().unwrap();
    assert_eq!(auth::password_hash(&r, id).unwrap(), None);
}

#[tokio::test]
async fn state_must_be_present_fresh_and_from_this_browser() {
    let idp = Idp::start().await;
    let s = serve("state", &idp, None, "").await;
    let mut jar = Jar::default();

    // Sans `state`.
    let a = start(s.port, "one", "", &mut jar).await;
    let code = idp.grant(&a, "u1", Some(("u1@x.io", true)), Forge::Rs256);
    let r = callback(s.port, "one", &format!("code={code}"), &mut jar).await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_state");
    assert!(r.header("x-lingot-error").unwrap().contains("no `state`"));

    // Un `state` inconnu.
    let a = start(s.port, "one", "", &mut jar).await;
    let code = idp.grant(&a, "u1", Some(("u1@x.io", true)), Forge::Rs256);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", "B".repeat(43)),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_state");

    // Un `state` rejoué : la première fois passe, la seconde non.
    let a = start(s.port, "one", "", &mut jar).await;
    let code = idp.grant(&a, "u1", Some(("u1@x.io", true)), Forge::Rs256);
    let query = format!("code={code}&state={}", a.param("state"));
    let mut copy = jar.clone();
    let r = callback(s.port, "one", &query, &mut jar).await;
    assert_eq!(r.header("location").as_deref(), Some("/"), "{}", r.head);
    let r = callback(s.port, "one", &query, &mut copy).await;
    assert_eq!(refused(s.port, &r, &copy).await, "oidc_state");

    // Un `state` commencé par un autre navigateur (connexion forcée : le
    // retour d'un attaquant rejoué chez sa victime).
    let mut attacker = Jar::default();
    let a = start(s.port, "one", "", &mut attacker).await;
    let code = idp.grant(&a, "mallory", Some(("mallory@x.io", true)), Forge::Rs256);
    let mut victim = Jar::default();
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut victim,
    )
    .await;
    assert_eq!(refused(s.port, &r, &victim).await, "oidc_state");
    assert!(r.header("x-lingot-error").unwrap().contains("another browser"));
    assert_eq!(me(s.port, &victim).await, None);
    // Le flux est consommé : l'attaquant lui-même ne peut plus s'en servir.
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut attacker,
    )
    .await;
    assert_eq!(refused(s.port, &r, &attacker).await, "oidc_state");

    // Le fournisseur refuse (l'utilisateur annule).
    let a = start(s.port, "one", "", &mut jar).await;
    let r = callback(
        s.port,
        "one",
        &format!("error=access_denied&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_denied");
}

#[tokio::test]
async fn nonce_and_pkce_must_match() {
    let idp = Idp::start().await;
    let s = serve("nonce", &idp, None, "").await;
    let mut jar = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "u1",
        Some(("u1@x.io", true)),
        Forge::WrongNonce,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_invalid");
    assert!(r.header("x-lingot-error").unwrap().contains("nonce"));

    // Le fournisseur a gardé un autre défi PKCE que celui du flux : il
    // refuse le vérificateur, la connexion échoue.
    let a = start(s.port, "one", "", &mut jar).await;
    let code = idp.grant(&a, "u1", Some(("u1@x.io", true)), Forge::Rs256);
    idp.state.lock().unwrap().grants.get_mut(&code).unwrap().challenge = b64(&auth::sha256(b"another verifier"));
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_unavailable");
    assert!(r.header("x-lingot-error").unwrap().contains("answered 400"));
    assert_eq!(me(s.port, &jar).await, None);
}

#[tokio::test]
async fn forged_identity_tokens_are_refused() {
    let idp = Idp::start().await;
    let s = serve("forged", &idp, None, "").await;
    for (forge, why) in [
        (Forge::BadSignature, "signature"),
        (Forge::AlgNone, "RS256 or ES256"),
        (Forge::Hs256PublicKey, "RS256 or ES256"),
        (Forge::WrongIssuer, "`iss`"),
        (Forge::WrongAudience, "`aud`"),
        (Forge::Expired, "expired"),
        (Forge::ManyAudiences, "`azp`"),
    ] {
        let mut jar = Jar::default();
        let r = sign_in(s.port, &idp, "one", &mut jar, "u1", Some(("u1@x.io", true)), forge).await;
        assert_eq!(refused(s.port, &r, &jar).await, "oidc_invalid", "{forge:?}");
        let detail = r.header("x-lingot-error").unwrap();
        assert!(detail.contains(why), "{forge:?}: {detail}");
        assert_eq!(me(s.port, &jar).await, None, "{forge:?}");
    }
    // Une clé inconnue fait relire les clés, une fois par minute au plus.
    let before = idp.jwks_fetches();
    for _ in 0..3 {
        let mut jar = Jar::default();
        let r = sign_in(
            s.port,
            &idp,
            "one",
            &mut jar,
            "u1",
            Some(("u1@x.io", true)),
            Forge::UnknownKid,
        )
        .await;
        assert_eq!(refused(s.port, &r, &jar).await, "oidc_invalid");
        assert!(r.header("x-lingot-error").unwrap().contains("no key"));
    }
    assert!(
        idp.jwks_fetches() - before <= 1,
        "{} fetches",
        idp.jwks_fetches() - before
    );
    // Aucun compte n'a été créé.
    let mut jar = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "u1",
        Some(("u1@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.status, 303);
    assert!(
        me(s.port, &jar).await.unwrap().ends_with(" u1@x.io"),
        "the first account created"
    );
}

#[tokio::test]
async fn the_return_path_stays_on_the_site() {
    let idp = Idp::start().await;
    let s = serve("then", &idp, None, "").await;
    for (then, expected) in [
        ("?then=%2Fdashboard%3Fx%3D1", "/dashboard?x=1"),
        ("?then=%2F%2Fevil.example%2F", "/"),
        ("?then=https%3A%2F%2Fevil.example%2F", "/"),
        ("?then=%2F%5Cevil.example", "/"),
        ("", "/"),
    ] {
        let mut jar = Jar::default();
        let a = start(s.port, "one", then, &mut jar).await;
        let code = idp.grant(&a, "u1", Some(("u1@x.io", true)), Forge::Rs256);
        let r = callback(
            s.port,
            "one",
            &format!("code={code}&state={}", a.param("state")),
            &mut jar,
        )
        .await;
        assert_eq!(r.header("location").as_deref(), Some(expected), "{then}");
    }
    let r = send(s.port, "/_lingot/oidc/one/start?next=/x", "").await;
    assert_eq!(r.status, 400);
}

#[tokio::test]
async fn accounts_are_linked_by_subject_never_by_address() {
    let idp = Idp::start().await;
    let s = serve("link", &idp, None, "").await;
    let program = s.app.live().program.clone();
    // Un compte par mot de passe : bob@x.io.
    s.app
        .writer
        .send(
            program,
            Write::Signup {
                email: "bob@x.io".into(),
                hash: auth::hash_password("motdepasse-bob"),
            },
        )
        .await
        .unwrap();

    // Une identité dont l'adresse vérifiée est celle de Bob ne prend pas son
    // compte : refus, et aucune liaison.
    let mut jar = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "sub-x",
        Some(("Bob@X.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "email_taken");
    assert_eq!(me(s.port, &jar).await, None);

    // Sans adresse vérifiée, pas de compte neuf.
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "sub-y",
        Some(("y@x.io", false)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "email_unverified");
    let r = sign_in(s.port, &idp, "one", &mut jar, "sub-y", None, Forge::Rs256).await;
    assert_eq!(refused(s.port, &r, &jar).await, "email_unverified");

    // Carol : un compte neuf ; l'adresse change chez le fournisseur, le
    // compte reste le sien (lié par `sub`).
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "sub-carol",
        Some(("carol@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.status, 303);
    let carol = me(s.port, &jar).await.unwrap();
    assert!(carol.ends_with(" carol@x.io"));
    let mut jar2 = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar2,
        "sub-carol",
        Some(("bob@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    assert_eq!(me(s.port, &jar2).await.unwrap(), carol);
    // Un autre `sub` avec l'adresse de Carol : pas son compte.
    let mut jar3 = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar3,
        "sub-z",
        Some(("carol@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar3).await, "email_taken");
}

#[tokio::test]
async fn two_providers_never_mix() {
    let one = Idp::start().await;
    let two = Idp::start().await;
    let s = serve("two", &one, Some(&two), "").await;

    // Le même `sub` chez deux fournisseurs : deux comptes.
    let mut a = Jar::default();
    let r = sign_in(
        s.port,
        &one,
        "one",
        &mut a,
        "same",
        Some(("a@one.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.status, 303);
    let mut b = Jar::default();
    let r = sign_in(
        s.port,
        &two,
        "two",
        &mut b,
        "same",
        Some(("b@two.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.status, 303, "{}", r.head);
    let (ma, mb) = (me(s.port, &a).await.unwrap(), me(s.port, &b).await.unwrap());
    assert!(ma.ends_with("a@one.io") && mb.ends_with("b@two.io"));
    assert_ne!(ma.split(' ').next(), mb.split(' ').next());

    // Un flux commencé chez `one` ne revient pas par `two`.
    let mut jar = Jar::default();
    let auth = start(s.port, "one", "", &mut jar).await;
    let code = two.grant(&auth, "same", Some(("b@two.io", true)), Forge::Rs256);
    let r = callback(
        s.port,
        "two",
        &format!("code={code}&state={}", auth.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_state");
    assert!(
        r.header("x-lingot-error")
            .unwrap()
            .contains("another identity provider")
    );

    // Le retour nomme l'autre émetteur (RFC 9207) : refusé.
    let auth = start(s.port, "one", "", &mut jar).await;
    let code = one.grant(&auth, "same", Some(("a@one.io", true)), Forge::Rs256);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}&iss={}", auth.param("state"), two.issuer()),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_invalid");
    assert!(r.header("x-lingot-error").unwrap().contains("another issuer"));

    // Un jeton signé par le second fournisseur, au bon `nonce`, rendu par
    // le premier : ni sa clé ni son émetteur ne sont ceux du premier.
    let auth = start(s.port, "one", "", &mut jar).await;
    let code = one.grant(&auth, "same", Some(("a@one.io", true)), Forge::Rs256);
    let by_two = two.state.lock().unwrap().id_token(&Grant {
        challenge: String::new(),
        nonce: auth.param("nonce"),
        sub: "same".into(),
        email: Some(("b@two.io".into(), true)),
        forge: Forge::Rs256,
        replace: None,
    });
    one.state.lock().unwrap().grants.get_mut(&code).unwrap().replace = Some(by_two);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", auth.param("state")),
        &mut jar,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "oidc_invalid");
    assert_eq!(me(s.port, &jar).await, None);
}

#[tokio::test]
async fn first_sign_ins_count_as_sign_ups() {
    let idp = Idp::start().await;
    let s = serve("limit", &idp, None, "signups_per_minute = 2").await;
    for i in 0..2 {
        let mut jar = Jar::default();
        let r = sign_in(
            s.port,
            &idp,
            "one",
            &mut jar,
            &format!("new-{i}"),
            Some((&format!("n{i}@x.io"), true)),
            Forge::Rs256,
        )
        .await;
        assert_eq!(r.status, 303);
        assert_eq!(r.header("location").as_deref(), Some("/"), "{}", r.head);
    }
    let mut jar = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "new-2",
        Some(("n2@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(refused(s.port, &r, &jar).await, "rate_limited");
    // Un compte déjà lié se connecte toujours : ce n'est pas une inscription.
    let mut jar = Jar::default();
    let r = sign_in(
        s.port,
        &idp,
        "one",
        &mut jar,
        "new-0",
        Some(("n0@x.io", true)),
        Forge::Rs256,
    )
    .await;
    assert_eq!(r.header("location").as_deref(), Some("/"), "{}", r.head);
}

#[tokio::test]
async fn secrets_never_reach_the_log_or_the_browser() {
    let idp = Idp::start().await;
    let s = serve("log", &idp, None, "").await;
    let mut jar = Jar::default();
    let mut seen = String::new();
    let a = start(s.port, "one", "", &mut jar).await;
    let code = idp.grant(&a, "u-log", Some(("log@x.io", true)), Forge::Rs256);
    let r = callback(
        s.port,
        "one",
        &format!("code={code}&state={}", a.param("state")),
        &mut jar,
    )
    .await;
    seen.push_str(&r.head);
    seen.push_str(&r.body);
    // Un échec aussi.
    let a2 = start(s.port, "one", "", &mut jar).await;
    let code2 = idp.grant(&a2, "u-log", None, Forge::BadSignature);
    let r = callback(
        s.port,
        "one",
        &format!("code={code2}&state={}", a2.param("state")),
        &mut jar,
    )
    .await;
    seen.push_str(&r.head);
    seen.push_str(&r.body);
    let lines: Vec<String> = s
        .log
        .try_iter()
        .map(|l| format!("{} {} {} {}", l.method, l.path, l.status, l.error))
        .collect();
    let log = lines.join("\n");
    assert!(log.contains("/_lingot/oidc/one/callback"), "{log}");
    let token = idp.token_calls()[0].1.clone();
    let verifier = pct_decode(
        token.split('&').find_map(|p| p.strip_prefix("code_verifier=")).unwrap(),
        true,
    )
    .unwrap();
    for secret in [
        CLIENT_SECRET,
        &code,
        &code2,
        &a.param("state"),
        &a.param("nonce"),
        &verifier,
    ] {
        assert!(!log.contains(secret), "the log holds `{secret}`:\n{log}");
        assert!(!seen.contains(secret), "a response holds `{secret}`");
    }
}
