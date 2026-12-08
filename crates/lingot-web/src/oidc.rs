//! Connexion par un fournisseur d'identité OpenID Connect (8 décembre 2026).
//!
//! Flux du code d'autorisation, avec PKCE (S256), `state` et `nonce`. Le
//! navigateur part de `GET /_lingot/oidc/<nom>/start`, revient sur
//! `GET /_lingot/oidc/<nom>/callback` ; le serveur échange le code contre un
//! jeton d'identité et le vérifie lui-même : signature RS256 ou ES256 par
//! une clé du JWKS du fournisseur, `iss`, `aud`, `azp`, `exp`, `iat`, `nbf`,
//! `nonce`. Le compte est trouvé par (émetteur, `sub`), jamais par l'adresse.
//!
//! La cryptographie vient de `ring` (déjà présent par rustls) ; rien n'est
//! écrit à la main au-delà du découpage du jeton. Aucun message d'erreur ne
//! cite un code, un jeton, un `state` ni le secret du client : un détail
//! d'échec part dans `X-Lingot-Error` et le journal des requêtes.

use crate::client::{Answer, Client};
use crate::text::pct_encode;
use http_body_util::Full;
use hyper::body::Bytes;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request};
use lingot_check::ir::{EFFECT_BODY_MAX, HttpUrl, OidcProvider, parse_http_url};
use lingot_exec::auth;
use lingot_syntax::json::{self, Json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::Duration;

/// Cookie qui lie un flux au navigateur qui l'a commencé.
pub const FLOW_COOKIE: &str = "lingot_oidc";
/// Durée d'un flux commencé : dix minutes pour s'identifier chez le
/// fournisseur.
pub const FLOW_MICROS: i64 = 10 * 60 * 1_000_000;
/// Flux en attente au plus, tous clients confondus ; au-delà, `busy`.
pub const PENDING_MAX: usize = 10_000;
/// Flux commencés au plus par client (adresse IPv4, /64 en IPv6) et par
/// minute ; au-delà, `rate_limited`.
pub const STARTS_PER_MINUTE: u32 = 30;
/// Délai d'un appel au fournisseur (découverte, clés, jeton), tout compris.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(10);
/// La découverte et les clés sont relues après une heure.
const CACHE_MICROS: i64 = 3600 * 1_000_000;
/// Une clé inconnue (`kid`) fait relire les clés, une fois par minute au
/// plus : un jeton forgé ne fait pas appeler le fournisseur à chaque requête.
pub const JWKS_REFRESH_MICROS: i64 = 60 * 1_000_000;
/// Une découverte manquée n'est retentée qu'après ce délai.
const RETRY_MICROS: i64 = 10 * 1_000_000;
/// Tolérance d'horloge pour `exp`, `iat` et `nbf`, en secondes.
pub const SKEW_SECS: i64 = 60;
/// Âge au plus d'un jeton d'identité (`iat`), en secondes.
pub const IAT_MAX_AGE_SECS: i64 = 600;
/// Taille au plus d'un jeton d'identité.
const JWT_MAX: usize = 16 * 1024;
/// Clés lues au plus dans un JWKS.
const KEYS_MAX: usize = 32;

/// Pourquoi une connexion échoue : un code (rendu à la page de connexion
/// dans `request.error`) et un détail sans valeur secrète.
#[derive(Debug, PartialEq, Eq)]
pub struct Fail {
    pub code: &'static str,
    pub detail: String,
}

fn fail<T>(code: &'static str, detail: impl Into<String>) -> Result<T, Fail> {
    Err(Fail {
        code,
        detail: detail.into(),
    })
}

/// Un flux commencé, en attente du retour du fournisseur.
struct Flow {
    provider: String,
    /// Empreinte du cookie `lingot_oidc` du navigateur qui l'a commencé.
    binding: [u8; 32],
    nonce: String,
    verifier: String,
    then: String,
    expires: i64,
}

/// Ce que dit la découverte du fournisseur.
#[derive(Clone)]
struct Endpoints {
    authorization: HttpUrl,
    token: HttpUrl,
    jwks: HttpUrl,
    /// Le client s'authentifie par `Authorization: Basic` ; sinon par les
    /// champs `client_id` et `client_secret` du corps.
    basic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    /// Module et exposant, gros-boutistes, sans zéro de tête.
    Rsa { n: Vec<u8>, e: Vec<u8> },
    /// Point P-256 non compressé (`04 || x || y`).
    Ec { point: Vec<u8> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Jwk {
    kid: Option<String>,
    alg: Option<String>,
    key: Key,
}

#[derive(Default)]
struct Cached {
    endpoints: Option<(Endpoints, i64)>,
    endpoints_tried: i64,
    keys: Vec<Jwk>,
    keys_at: i64,
    keys_tried: i64,
}

/// Ce que le fournisseur affirme, jeton vérifié.
#[derive(Debug, PartialEq, Eq)]
pub struct Identity {
    pub sub: String,
    /// L'adresse, en minuscules, seulement si `email_verified` vaut `true`.
    pub email: Option<String>,
}

/// L'état de la connexion OIDC d'un serveur : flux en attente, découverte
/// et clés mises en cache.
pub struct Oidc {
    client: Client,
    pending: Mutex<HashMap<[u8; 32], Flow>>,
    starts: Mutex<HashMap<IpAddr, (i64, u32)>>,
    /// Tenu pendant une lecture de découverte ou de clés : deux requêtes ne
    /// font pas deux fois le même appel.
    cache: tokio::sync::Mutex<HashMap<String, Cached>>,
}

impl Default for Oidc {
    fn default() -> Self {
        Oidc::new()
    }
}

/// Un client : son adresse IPv4, ou le /64 de son adresse IPv6.
fn client_group(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => {
            let s = v6.segments();
            IpAddr::V6(std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
    }
}

/// Le schéma admis pour une URL du fournisseur : `https://`, ou `http://`
/// vers la boucle locale si `allow_http`.
fn allowed(url: &HttpUrl, p: &OidcProvider) -> bool {
    url.https || (p.allow_http && url.loopback())
}

fn absolute(url: &HttpUrl) -> String {
    format!(
        "{}://{}{}",
        if url.https { "https" } else { "http" },
        url.host_header(),
        url.target
    )
}

/// Base64 standard avec remplissage (`Authorization: Basic`).
fn b64_std(data: &[u8]) -> String {
    let mut s: String = auth::b64_encode(data)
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

fn enc(s: &str) -> String {
    let mut out = String::new();
    pct_encode(s, &mut out);
    out
}

/// Une valeur aléatoire de 32 octets, en base64 d'URL (43 caractères).
fn random() -> String {
    auth::b64_encode(&auth::random_bytes::<32>())
}

/// Le cookie de flux, s'il a la forme d'une valeur tirée par Lingot.
pub fn flow_cookie(value: Option<&str>) -> Option<&str> {
    value.filter(|v| v.len() == 43 && v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

impl Oidc {
    pub fn new() -> Oidc {
        Oidc {
            client: Client::new(),
            pending: Mutex::new(HashMap::new()),
            starts: Mutex::new(HashMap::new()),
            cache: tokio::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Compte un flux commencé par `client` ; faux au-delà de
    /// `STARTS_PER_MINUTE` dans la minute.
    fn start_allowed(&self, client: IpAddr, now: i64) -> bool {
        let mut starts = self.starts.lock().unwrap_or_else(|p| p.into_inner());
        if starts.len() >= PENDING_MAX {
            starts.retain(|_, (at, _)| now - *at < 60_000_000);
        }
        let slot = starts.entry(client_group(client)).or_insert((now, 0));
        if now - slot.0 >= 60_000_000 {
            *slot = (now, 0);
        }
        if slot.1 >= STARTS_PER_MINUTE {
            return false;
        }
        slot.1 += 1;
        true
    }

    /// Commence un flux : rend l'URL du fournisseur où renvoyer le
    /// navigateur. `binding` : la valeur du cookie `lingot_oidc` que le
    /// navigateur portera au retour.
    pub async fn begin(
        &self,
        p: &OidcProvider,
        binding: &str,
        then: &str,
        client: IpAddr,
        now: i64,
    ) -> Result<String, Fail> {
        if !self.start_allowed(client, now) {
            return fail(
                "rate_limited",
                "too many sign-ins started by this client in the last minute",
            );
        }
        let endpoints = self.endpoints(p, now).await?;
        let state = random();
        let nonce = random();
        let verifier = random();
        let challenge = auth::b64_encode(&auth::sha256(verifier.as_bytes()));
        {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            if pending.len() >= PENDING_MAX {
                pending.retain(|_, f| f.expires > now);
            }
            if pending.len() >= PENDING_MAX {
                return fail("busy", "too many sign-ins in progress");
            }
            pending.insert(
                auth::sha256(state.as_bytes()),
                Flow {
                    provider: p.name.clone(),
                    binding: auth::sha256(binding.as_bytes()),
                    nonce: nonce.clone(),
                    verifier,
                    then: then.to_string(),
                    expires: now + FLOW_MICROS,
                },
            );
        }
        let a = &endpoints.authorization;
        let mut url = absolute(a);
        url.push(if a.target.contains('?') { '&' } else { '?' });
        url.push_str(&format!(
            "response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}&nonce={nonce}&code_challenge={challenge}&code_challenge_method=S256",
            enc(&p.client_id),
            enc(&p.redirect_uri),
            enc(&p.scopes.join(" ")),
        ));
        Ok(url)
    }

    /// Le retour du fournisseur : `pairs` est la chaîne de requête lue,
    /// `cookie` le cookie `lingot_oidc`. Rend l'identité vérifiée et la page
    /// où renvoyer le navigateur. Le flux est consommé dès qu'il est trouvé,
    /// que la suite réussisse ou non : un `state` ne sert qu'une fois.
    pub async fn finish(
        &self,
        p: &OidcProvider,
        secret: Option<&str>,
        pairs: &[(String, String)],
        cookie: Option<&str>,
        now: i64,
    ) -> Result<(Identity, String), Fail> {
        let one = |name: &str| -> Result<Option<&str>, Fail> {
            let mut it = pairs.iter().filter(|(k, _)| k == name);
            match (it.next(), it.next()) {
                (Some((_, v)), None) => Ok(Some(v.as_str())),
                (None, _) => Ok(None),
                (Some(_), Some(_)) => fail("oidc_state", format!("`{name}` given twice")),
            }
        };
        let Some(state) = one("state")? else {
            return fail("oidc_state", "no `state` in the callback");
        };
        let flow = {
            let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
            pending.remove(&auth::sha256(state.as_bytes()))
        };
        let Some(flow) = flow else {
            return fail("oidc_state", "unknown, expired or already used `state`");
        };
        if flow.expires <= now {
            return fail("oidc_state", "the sign-in took more than ten minutes");
        }
        if flow.provider != p.name {
            return fail("oidc_state", "the `state` belongs to another identity provider");
        }
        let same_browser = cookie.is_some_and(|c| auth::ct_eq(&auth::sha256(c.as_bytes()), &flow.binding));
        if !same_browser {
            return fail("oidc_state", "the sign-in was started by another browser");
        }
        // RFC 9207 : un fournisseur qui nomme l'émetteur dans le retour ne
        // peut pas en nommer un autre (confusion entre fournisseurs).
        if let Some(iss) = one("iss")?
            && iss != p.issuer
        {
            return fail("oidc_invalid", "the callback names another issuer");
        }
        if let Some(error) = one("error")? {
            let error: String = error
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(40)
                .collect();
            return fail("oidc_denied", format!("the provider answered `{error}`"));
        }
        let Some(code) = one("code")?.filter(|c| !c.is_empty() && c.len() <= 4096) else {
            return fail("oidc_invalid", "no authorization code in the callback");
        };
        let Some(secret) = secret else {
            return fail(
                "oidc_unavailable",
                format!("the client secret `{}` is not set", p.secret),
            );
        };
        let endpoints = self.endpoints(p, now).await?;
        let id_token = self.exchange(p, &endpoints, secret, code, &flow.verifier).await?;
        let jwt = parse_jwt(&id_token)?;
        let key = match self.key_for(p, &endpoints, &jwt, now, false).await? {
            Some(k) => k,
            None => match self.key_for(p, &endpoints, &jwt, now, true).await? {
                Some(k) => k,
                None => return fail("oidc_invalid", "no key of the provider matches the identity token"),
            },
        };
        verify_signature(&jwt, &key)?;
        let identity = check_claims(&jwt.claims, p, &flow.nonce, now / 1_000_000)?;
        Ok((identity, flow.then))
    }

    /// Découverte du fournisseur, en cache une heure.
    async fn endpoints(&self, p: &OidcProvider, now: i64) -> Result<Endpoints, Fail> {
        let mut cache = self.cache.lock().await;
        let c = cache.entry(p.issuer.clone()).or_default();
        if let Some((e, at)) = &c.endpoints
            && now - at < CACHE_MICROS
        {
            return Ok(e.clone());
        }
        if c.endpoints_tried != 0 && now - c.endpoints_tried < RETRY_MICROS {
            if let Some((e, _)) = &c.endpoints {
                return Ok(e.clone());
            }
            return fail("oidc_unavailable", "the discovery of the provider failed a moment ago");
        }
        c.endpoints_tried = now;
        let url = format!("{}/.well-known/openid-configuration", p.issuer.trim_end_matches('/'));
        let Some(url) = parse_http_url(&url) else {
            return fail("oidc_unavailable", "the discovery URL is malformed");
        };
        let doc = self.get_json(p, &url, "discovery").await?;
        let e = read_discovery(&doc, p)?;
        c.endpoints = Some((e.clone(), now));
        Ok(e)
    }

    /// La clé du jeton. `refresh` : relit les clés du fournisseur, si la
    /// dernière lecture date d'une minute au moins.
    async fn key_for(
        &self,
        p: &OidcProvider,
        endpoints: &Endpoints,
        jwt: &Jwt,
        now: i64,
        refresh: bool,
    ) -> Result<Option<Jwk>, Fail> {
        let mut cache = self.cache.lock().await;
        let c = cache.entry(p.issuer.clone()).or_default();
        let stale = c.keys_at == 0 || now - c.keys_at >= CACHE_MICROS;
        if (refresh || stale) && (c.keys_tried == 0 || now - c.keys_tried >= JWKS_REFRESH_MICROS) {
            c.keys_tried = now;
            let doc = self.get_json(p, &endpoints.jwks, "keys").await?;
            c.keys = read_jwks(&doc);
            c.keys_at = now;
        }
        Ok(pick_key(&c.keys, jwt).cloned())
    }

    /// `GET` d'un document JSON du fournisseur.
    async fn get_json(&self, p: &OidcProvider, url: &HttpUrl, what: &str) -> Result<Json, Fail> {
        if !allowed(url, p) {
            return fail(
                "oidc_unavailable",
                format!("the {what} URL of the provider is not `https://`"),
            );
        }
        let req = Request::builder()
            .method(Method::GET)
            .uri(url.target.as_str())
            .header(header::HOST, url.host_header())
            .header(header::USER_AGENT, "lingot")
            .header(header::ACCEPT, "application/json")
            .header(header::CONNECTION, "close")
            .body(Full::new(Bytes::new()))
            .map_err(|_| Fail {
                code: "oidc_unavailable",
                detail: format!("the {what} URL cannot be requested"),
            })?;
        let answer = self
            .client
            .fetch(url.https, &url.host, url.port, req, CALL_TIMEOUT)
            .await
            .map_err(|why| Fail {
                code: "oidc_unavailable",
                detail: format!("{what}: {why}"),
            })?;
        json_answer(&answer, what)
    }

    /// Échange le code contre le jeton d'identité.
    async fn exchange(
        &self,
        p: &OidcProvider,
        endpoints: &Endpoints,
        secret: &str,
        code: &str,
        verifier: &str,
    ) -> Result<String, Fail> {
        let url = &endpoints.token;
        if !allowed(url, p) {
            return fail("oidc_unavailable", "the token URL of the provider is not `https://`");
        }
        let mut body = format!(
            "grant_type=authorization_code&code={}&redirect_uri={}&code_verifier={}",
            enc(code),
            enc(&p.redirect_uri),
            enc(verifier)
        );
        let mut req = Request::builder()
            .method(Method::POST)
            .uri(url.target.as_str())
            .header(header::HOST, url.host_header())
            .header(header::USER_AGENT, "lingot")
            .header(header::ACCEPT, "application/json")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::CONNECTION, "close");
        if endpoints.basic {
            let creds = format!("{}:{}", enc(&p.client_id), enc(secret));
            let mut value =
                HeaderValue::from_str(&format!("Basic {}", b64_std(creds.as_bytes()))).map_err(|_| Fail {
                    code: "oidc_unavailable",
                    detail: "the client credentials do not fit in a header".into(),
                })?;
            // hyper masque la valeur dans ses propres traces.
            value.set_sensitive(true);
            req = req.header(header::AUTHORIZATION, value);
        } else {
            body.push_str(&format!(
                "&client_id={}&client_secret={}",
                enc(&p.client_id),
                enc(secret)
            ));
        }
        let req = req.body(Full::new(Bytes::from(body))).map_err(|_| Fail {
            code: "oidc_unavailable",
            detail: "the token request cannot be built".into(),
        })?;
        let answer = self
            .client
            .fetch(url.https, &url.host, url.port, req, CALL_TIMEOUT)
            .await
            .map_err(|why| Fail {
                code: "oidc_unavailable",
                detail: format!("token: {why}"),
            })?;
        let doc = json_answer(&answer, "token")?;
        match doc.get("id_token").and_then(Json::as_str) {
            Some(t) if !t.is_empty() && t.len() <= JWT_MAX => Ok(t.to_string()),
            _ => fail("oidc_invalid", "the token answer has no identity token"),
        }
    }
}

/// Le corps JSON d'une réponse 200.
fn json_answer(answer: &Answer, what: &str) -> Result<Json, Fail> {
    if answer.status != 200 {
        return fail(
            "oidc_unavailable",
            format!("{what}: the provider answered {}", answer.status),
        );
    }
    if answer.body.len() > EFFECT_BODY_MAX {
        return fail(
            "oidc_unavailable",
            format!("{what}: the answer is larger than {EFFECT_BODY_MAX} bytes"),
        );
    }
    match json::parse(&answer.body) {
        Some(doc @ Json::Obj(_)) => Ok(doc),
        _ => fail("oidc_unavailable", format!("{what}: the answer is not a JSON object")),
    }
}

/// Lit la découverte : l'émetteur doit être celui de la configuration, et
/// chaque point d'accès une URL admise.
fn read_discovery(doc: &Json, p: &OidcProvider) -> Result<Endpoints, Fail> {
    if doc.get("issuer").and_then(Json::as_str) != Some(p.issuer.as_str()) {
        return fail(
            "oidc_unavailable",
            "discovery: `issuer` differs from the configured issuer",
        );
    }
    let url = |key: &str| -> Result<HttpUrl, Fail> {
        match doc.get(key).and_then(Json::as_str).and_then(parse_http_url) {
            Some(u) if allowed(&u, p) => Ok(u),
            _ => fail(
                "oidc_unavailable",
                format!("discovery: `{key}` is missing or not `https://`"),
            ),
        }
    };
    let strings = |key: &str| -> Option<Vec<&str>> {
        match doc.get(key) {
            Some(Json::Arr(a)) => Some(a.iter().filter_map(Json::as_str).collect()),
            _ => None,
        }
    };
    if let Some(methods) = strings("code_challenge_methods_supported")
        && !methods.contains(&"S256")
    {
        return fail(
            "oidc_unavailable",
            "discovery: the provider does not offer PKCE with S256",
        );
    }
    // Défaut d'OpenID Connect Discovery : `client_secret_basic`.
    let basic = match strings("token_endpoint_auth_methods_supported") {
        None => true,
        Some(m) if m.contains(&"client_secret_basic") => true,
        Some(m) if m.contains(&"client_secret_post") => false,
        Some(_) => {
            return fail(
                "oidc_unavailable",
                "discovery: the provider accepts neither `client_secret_basic` nor `client_secret_post`",
            );
        }
    };
    Ok(Endpoints {
        authorization: url("authorization_endpoint")?,
        token: url("token_endpoint")?,
        jwks: url("jwks_uri")?,
        basic,
    })
}

/// Valeur base64 d'URL d'un champ d'une clé.
fn b64_field(k: &Json, name: &str, max: usize) -> Option<Vec<u8>> {
    auth::b64_decode_max(k.get(name)?.as_str()?, max)
}

/// Les clés de signature lisibles d'un JWKS ; les autres sont ignorées.
fn read_jwks(doc: &Json) -> Vec<Jwk> {
    let Some(Json::Arr(keys)) = doc.get("keys") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for k in keys.iter().take(KEYS_MAX) {
        if k.get("use").is_some_and(|u| u.as_str() != Some("sig")) {
            continue;
        }
        let key = match k.get("kty").and_then(Json::as_str) {
            Some("RSA") => {
                let (Some(n), Some(e)) = (b64_field(k, "n", 2048), b64_field(k, "e", 16)) else {
                    continue;
                };
                let strip = |v: Vec<u8>| -> Vec<u8> {
                    let first = v.iter().position(|b| *b != 0).unwrap_or(v.len());
                    v[first..].to_vec()
                };
                Key::Rsa {
                    n: strip(n),
                    e: strip(e),
                }
            }
            Some("EC") if k.get("crv").and_then(Json::as_str) == Some("P-256") => {
                let (Some(x), Some(y)) = (b64_field(k, "x", 64), b64_field(k, "y", 64)) else {
                    continue;
                };
                if x.len() != 32 || y.len() != 32 {
                    continue;
                }
                let mut point = vec![4u8];
                point.extend_from_slice(&x);
                point.extend_from_slice(&y);
                Key::Ec { point }
            }
            _ => continue,
        };
        out.push(Jwk {
            kid: k.get("kid").and_then(Json::as_str).map(String::from),
            alg: k.get("alg").and_then(Json::as_str).map(String::from),
            key,
        });
    }
    out
}

/// Algorithmes admis : RS256 et ES256. `none`, HS256 (qui ferait de la clé
/// publique un secret partagé) et tout autre sont refusés avant toute clé.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alg {
    Rs256,
    Es256,
}

impl Alg {
    fn name(self) -> &'static str {
        match self {
            Alg::Rs256 => "RS256",
            Alg::Es256 => "ES256",
        }
    }
}

/// Un jeton découpé, pas encore vérifié.
struct Jwt {
    alg: Alg,
    kid: Option<String>,
    claims: Json,
    /// `en-tête.charge`, tel que signé.
    input: String,
    signature: Vec<u8>,
}

/// Découpe un JWS compact et lit son en-tête et sa charge. Refuse tout
/// algorithme autre que RS256 et ES256, un en-tête `crit`, une clé en
/// double dans un objet.
fn parse_jwt(token: &str) -> Result<Jwt, Fail> {
    let bad = |detail: &str| fail("oidc_invalid", detail.to_string());
    let parts: Vec<&str> = token.split('.').collect();
    let [h, c, s] = parts.as_slice() else {
        return bad("the identity token is not a signed JWT");
    };
    let read = |seg: &str| -> Option<Json> {
        let bytes = auth::b64_decode_max(seg, JWT_MAX)?;
        let doc = json::parse(&bytes)?;
        (matches!(doc, Json::Obj(_)) && !doc.has_duplicate_keys()).then_some(doc)
    };
    let (Some(header), Some(claims)) = (read(h), read(c)) else {
        return bad("the identity token is not readable JSON");
    };
    let alg = match header.get("alg").and_then(Json::as_str) {
        Some("RS256") => Alg::Rs256,
        Some("ES256") => Alg::Es256,
        _ => return bad("the identity token is not signed with RS256 or ES256"),
    };
    if header.get("crit").is_some() {
        return bad("the identity token has a `crit` header");
    }
    let Some(signature) = auth::b64_decode_max(s, JWT_MAX) else {
        return bad("the signature of the identity token is not readable");
    };
    Ok(Jwt {
        alg,
        kid: header.get("kid").and_then(Json::as_str).map(String::from),
        claims,
        input: format!("{h}.{c}"),
        signature,
    })
}

/// La clé du jeton : celle de son `kid`, ou la seule clé de son type s'il
/// n'en nomme pas. Une clé qui déclare un autre algorithme ne sert pas.
fn pick_key<'a>(keys: &'a [Jwk], jwt: &Jwt) -> Option<&'a Jwk> {
    let fits = |k: &&Jwk| {
        let kind = matches!(
            (&k.key, jwt.alg),
            (Key::Rsa { .. }, Alg::Rs256) | (Key::Ec { .. }, Alg::Es256)
        );
        kind && k.alg.as_deref().is_none_or(|a| a == jwt.alg.name())
    };
    match &jwt.kid {
        Some(kid) => keys.iter().filter(fits).find(|k| k.kid.as_deref() == Some(kid)),
        None => {
            let mut it = keys.iter().filter(fits);
            match (it.next(), it.next()) {
                (Some(k), None) => Some(k),
                _ => None,
            }
        }
    }
}

fn verify_signature(jwt: &Jwt, key: &Jwk) -> Result<(), Fail> {
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
    };
    let ok = match (&key.key, jwt.alg) {
        (Key::Rsa { n, e }, Alg::Rs256) => RsaPublicKeyComponents { n, e }
            .verify(&RSA_PKCS1_2048_8192_SHA256, jwt.input.as_bytes(), &jwt.signature)
            .is_ok(),
        (Key::Ec { point }, Alg::Es256) => UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
            .verify(jwt.input.as_bytes(), &jwt.signature)
            .is_ok(),
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        fail("oidc_invalid", "the signature of the identity token is wrong")
    }
}

/// Un instant en secondes (`exp`, `iat`, `nbf`) : un nombre JSON.
fn seconds(claims: &Json, name: &str) -> Option<i64> {
    match claims.get(name)? {
        Json::Num(n) => n.parse::<i64>().ok().or_else(|| {
            n.parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(|f| f.floor() as i64)
        }),
        _ => None,
    }
}

/// Les affirmations du jeton : émetteur, audience, partie autorisée,
/// instants, `nonce`. `now` en secondes, à l'heure réelle.
fn check_claims(claims: &Json, p: &OidcProvider, nonce: &str, now: i64) -> Result<Identity, Fail> {
    let bad = |detail: &str| fail("oidc_invalid", detail.to_string());
    if claims.get("iss").and_then(Json::as_str) != Some(p.issuer.as_str()) {
        return bad("`iss` is not the configured issuer");
    }
    let audiences: Vec<&str> = match claims.get("aud") {
        Some(Json::Str(a)) => vec![a.as_str()],
        Some(Json::Arr(a)) => a.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    };
    if !audiences.contains(&p.client_id.as_str()) {
        return bad("`aud` does not name this client");
    }
    let azp = claims.get("azp").and_then(Json::as_str);
    if audiences.len() > 1 && azp.is_none() {
        return bad("`aud` names several clients and `azp` is missing");
    }
    if azp.is_some_and(|a| a != p.client_id) {
        return bad("`azp` names another client");
    }
    let Some(exp) = seconds(claims, "exp") else {
        return bad("`exp` is missing");
    };
    if now >= exp.saturating_add(SKEW_SECS) {
        return bad("the identity token has expired");
    }
    let Some(iat) = seconds(claims, "iat") else {
        return bad("`iat` is missing");
    };
    if iat > now.saturating_add(SKEW_SECS) || iat < now.saturating_sub(IAT_MAX_AGE_SECS + SKEW_SECS) {
        return bad("`iat` is not a recent instant");
    }
    if let Some(nbf) = seconds(claims, "nbf")
        && nbf > now.saturating_add(SKEW_SECS)
    {
        return bad("the identity token is not valid yet (`nbf`)");
    }
    let given = claims.get("nonce").and_then(Json::as_str).unwrap_or("");
    if !auth::ct_eq(given.as_bytes(), nonce.as_bytes()) {
        return bad("`nonce` is not the one of this sign-in");
    }
    let sub = match claims.get("sub").and_then(Json::as_str) {
        Some(s) if !s.is_empty() && s.len() <= auth::OIDC_ID_MAX && !s.chars().any(char::is_control) => s,
        _ => return bad("`sub` is missing or longer than 255 bytes"),
    };
    let email = match (claims.get("email"), claims.get("email_verified")) {
        (Some(Json::Str(e)), Some(Json::Bool(true))) => Some(e.trim().to_lowercase()),
        _ => None,
    };
    Ok(Identity {
        sub: sub.to_string(),
        email,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider() -> OidcProvider {
        OidcProvider {
            name: "idp".into(),
            issuer: "https://idp.example".into(),
            client_id: "app".into(),
            secret: "IDP".into(),
            scopes: vec!["openid".into(), "email".into()],
            redirect_uri: "https://app.example/_lingot/oidc/idp/callback".into(),
            allow_http: false,
        }
    }

    fn claims(extra: &str) -> Json {
        let now = 1_800_000_000i64;
        let base = format!(
            r#"{{"iss":"https://idp.example","aud":"app","sub":"u1","exp":{},"iat":{},"nonce":"n1"{extra}}}"#,
            now + 300,
            now - 5
        );
        json::parse(base.as_bytes()).unwrap()
    }

    const NOW: i64 = 1_800_000_000;

    #[test]
    fn claims_are_checked() {
        let p = provider();
        let ok = check_claims(&claims(""), &p, "n1", NOW).unwrap();
        assert_eq!(ok.sub, "u1");
        assert_eq!(ok.email, None);
        let verified = check_claims(
            &claims(r#","email":" Alice@Example.COM ","email_verified":true"#),
            &p,
            "n1",
            NOW,
        )
        .unwrap();
        assert_eq!(verified.email.as_deref(), Some("alice@example.com"));
        // Une adresse non vérifiée, ou vérifiée par une chaîne, ne compte pas.
        for unverified in [
            r#","email":"a@b.c","email_verified":false"#,
            r#","email":"a@b.c","email_verified":"true""#,
            r#","email":"a@b.c""#,
        ] {
            assert_eq!(check_claims(&claims(unverified), &p, "n1", NOW).unwrap().email, None);
        }
        assert!(check_claims(&claims(""), &p, "n2", NOW).is_err(), "nonce");
        assert!(
            check_claims(&claims(""), &p, "n1", NOW + 300 + SKEW_SECS).is_err(),
            "expired"
        );
        assert!(
            check_claims(&claims(""), &p, "n1", NOW + 300 + SKEW_SECS - 1).is_ok(),
            "within the skew"
        );
        assert!(
            check_claims(&claims(""), &p, "n1", NOW - 200).is_err(),
            "iat in the future"
        );
        assert!(
            check_claims(&claims(""), &p, "n1", NOW + IAT_MAX_AGE_SECS + SKEW_SECS).is_err(),
            "iat too old"
        );
        let mut other = p.clone();
        other.issuer = "https://idp.example/".into();
        assert!(
            check_claims(&claims(""), &other, "n1", NOW).is_err(),
            "iss compared byte for byte"
        );
        other = p.clone();
        other.client_id = "other".into();
        assert!(check_claims(&claims(""), &other, "n1", NOW).is_err(), "aud");
        // Plusieurs audiences : `azp` obligatoire et égal au client.
        let many = |azp: &str| {
            let now = NOW;
            json::parse(
                format!(
                    r#"{{"iss":"https://idp.example","aud":["app","other"],"sub":"u1","exp":{},"iat":{},"nonce":"n1"{azp}}}"#,
                    now + 300,
                    now
                )
                .as_bytes(),
            )
            .unwrap()
        };
        assert!(check_claims(&many(""), &p, "n1", NOW).is_err());
        assert!(check_claims(&many(r#","azp":"other""#), &p, "n1", NOW).is_err());
        assert!(check_claims(&many(r#","azp":"app""#), &p, "n1", NOW).is_ok());
        assert!(check_claims(&claims(r#","nbf":1800000500"#), &p, "n1", NOW).is_err());
    }

    fn seg(s: &str) -> String {
        auth::b64_encode(s.as_bytes())
    }

    #[test]
    fn only_rs256_and_es256_are_read() {
        let c = seg(r#"{"sub":"x"}"#);
        for alg in ["none", "HS256", "RS512", "PS256", "ES384", ""] {
            let t = format!("{}.{c}.{}", seg(&format!(r#"{{"alg":"{alg}"}}"#)), seg("sig"));
            assert!(parse_jwt(&t).is_err(), "{alg}");
        }
        assert!(parse_jwt(&format!("{}.{c}.", seg(r#"{"alg":"none"}"#))).is_err());
        assert!(parse_jwt(&format!("{}.{c}", seg(r#"{"alg":"RS256"}"#))).is_err());
        let dup = format!("{}.{c}.{}", seg(r#"{"alg":"RS256","alg":"none"}"#), seg("s"));
        assert!(parse_jwt(&dup).is_err(), "duplicate keys");
        let crit = format!("{}.{c}.{}", seg(r#"{"alg":"RS256","crit":["x"]}"#), seg("s"));
        assert!(parse_jwt(&crit).is_err());
        let ok = format!("{}.{c}.{}", seg(r#"{"alg":"ES256","kid":"k"}"#), seg("s"));
        let jwt = parse_jwt(&ok).unwrap();
        assert_eq!((jwt.alg, jwt.kid.as_deref()), (Alg::Es256, Some("k")));
    }

    #[test]
    fn keys_are_picked_by_kid_and_type() {
        let rsa = |kid: &str| Jwk {
            kid: Some(kid.into()),
            alg: None,
            key: Key::Rsa { n: vec![1], e: vec![1] },
        };
        let ec = Jwk {
            kid: Some("e".into()),
            alg: Some("ES256".into()),
            key: Key::Ec { point: vec![4] },
        };
        let jwt = |alg, kid: Option<&str>| Jwt {
            alg,
            kid: kid.map(String::from),
            claims: Json::Null,
            input: String::new(),
            signature: Vec::new(),
        };
        let keys = vec![rsa("a"), rsa("b"), ec.clone()];
        assert_eq!(pick_key(&keys, &jwt(Alg::Rs256, Some("b"))), Some(&keys[1]));
        assert_eq!(
            pick_key(&keys, &jwt(Alg::Rs256, Some("e"))),
            None,
            "kid of another type"
        );
        assert_eq!(pick_key(&keys, &jwt(Alg::Rs256, None)), None, "two candidates");
        assert_eq!(pick_key(&keys, &jwt(Alg::Es256, None)), Some(&ec));
        assert_eq!(pick_key(&keys, &jwt(Alg::Rs256, Some("zz"))), None);
    }

    #[test]
    fn jwks_reading_skips_what_it_does_not_know() {
        let doc = json::parse(
            br#"{"keys":[
                {"kty":"RSA","kid":"r","n":"AAEC","e":"AQAB"},
                {"kty":"RSA","kid":"enc","use":"enc","n":"AQID","e":"AQAB"},
                {"kty":"EC","crv":"P-384","x":"AA","y":"AA"},
                {"kty":"oct","k":"c2VjcmV0"}
            ]}"#,
        )
        .unwrap();
        let keys = read_jwks(&doc);
        assert_eq!(keys.len(), 1);
        assert_eq!(
            keys[0].key,
            Key::Rsa {
                n: vec![1, 2],
                e: vec![1, 0, 1]
            },
            "leading zero removed"
        );
    }

    #[test]
    fn basic_credentials_use_standard_base64() {
        assert_eq!(b64_std(b"app:s3cr3t"), "YXBwOnMzY3IzdA==");
        assert_eq!(b64_std(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn starts_are_bounded_per_client() {
        let o = Oidc::new();
        let ip: IpAddr = "2001:db8::1".parse().unwrap();
        let same: IpAddr = "2001:db8::ffff".parse().unwrap();
        for _ in 0..STARTS_PER_MINUTE {
            assert!(o.start_allowed(ip, 0));
        }
        assert!(!o.start_allowed(same, 1), "same /64");
        assert!(o.start_allowed("2001:db9::1".parse().unwrap(), 1));
        assert!(o.start_allowed(ip, 60_000_000), "next minute");
    }
}
