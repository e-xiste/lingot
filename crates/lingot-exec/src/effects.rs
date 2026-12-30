//! Appels sortants : ce qui se calcule sans réseau. Construction de la
//! requête (URL, en-têtes, corps JSON), classement de la réponse, calendrier
//! des reprises, arguments de l'action `then` ou `else`.

use lingot_check::ir::{
    Action, ColType, EFFECT_BODY_MAX, Effect, EffectArg, EffectCall, EffectSeg, EffectText, EffectValue, Method, Value,
};
use lingot_store::value::write_text;
use lingot_syntax::diag::json_str;

/// Une requête prête à partir. L'hôte et le port viennent de la source.
#[derive(Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub method: Method,
    pub https: bool,
    pub host: String,
    pub port: u16,
    /// Chemin et chaîne de requête, encodés.
    pub target: String,
    /// En-têtes de la source, dans l'ordre. Peuvent porter un secret : ce
    /// type n'a pas de `Debug`, pour qu'aucun journal ne l'écrive par mégarde.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl Outgoing {
    /// Valeur de l'en-tête `Host` : le port n'y figure que s'il n'est pas
    /// celui du schéma.
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == if self.https { 443 } else { 80 } {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

/// Encode en pourcent tout ce qui n'est pas un caractère non réservé : une
/// valeur ne peut ni ajouter un segment, ni ouvrir une chaîne de requête, ni
/// séparer deux paires.
pub fn pct_encode(s: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
}

/// Une valeur en texte, comme dans une URL d'effet ou du sitemap.
pub fn text_of(v: &Value, ty: ColType, enums: &[Vec<String>]) -> String {
    let mut s = String::new();
    write_text(v, ty, enums, &mut s);
    s
}

/// Le chemin et la chaîne de requête. Refuse un segment vide, `.` ou `..` :
/// le serveur d'en face les lirait comme un autre chemin.
pub fn target(effect: &Effect, params: &[Value], enums: &[Vec<String>]) -> Result<String, String> {
    let mut out = String::new();
    for seg in &effect.path {
        match seg {
            EffectSeg::Lit(l) => out.push_str(l),
            EffectSeg::Param(i) => {
                let def = &effect.params[*i];
                let text = text_of(&params[*i], def.ty, enums);
                if matches!(text.as_str(), "" | "." | "..") {
                    return Err(format!("path parameter `{}` is empty, `.` or `..`", def.name));
                }
                pct_encode(&text, &mut out);
            }
        }
    }
    if out.is_empty() {
        // `"{origin:NOM}"` sans origine posée : jamais une cible vide.
        out.push('/');
    }
    let mut first = true;
    for (key, value) in &effect.query {
        let text = match value {
            EffectValue::Const(Value::Null) => continue,
            EffectValue::Const(v) => text_of(v, ColType::Text, enums),
            // Une valeur nulle n'est pas envoyée.
            EffectValue::Param(i) if params[*i].is_null() => continue,
            EffectValue::Param(i) => text_of(&params[*i], effect.params[*i].ty, enums),
        };
        out.push(if std::mem::take(&mut first) { '?' } else { '&' });
        pct_encode(key, &mut out);
        out.push('=');
        pct_encode(&text, &mut out);
    }
    Ok(out)
}

fn json_scalar(v: &Value, ty: ColType, enums: &[Vec<String>], out: &mut String) {
    match v {
        Value::Null | Value::List(_) | Value::File(_) => out.push_str("null"),
        // Un décimal part en nombre JSON écrit à la lettre : `12.50` (#37).
        Value::Bool(_) | Value::Int(_) | Value::Id(_) => write_text(v, ty, enums, out),
        // Un `json` part comme JSON, dans sa forme compacte.
        Value::Text(doc) if ty == ColType::Json => out.push_str(doc),
        Value::Text(_) | Value::Date(_) | Value::Ts(_) | Value::Enum(_) => {
            out.push_str(&json_str(&text_of(v, ty, enums)));
        }
    }
}

/// Le corps `json (...)` : un objet plat, dans l'ordre de la source.
pub fn json_body(pairs: &[(String, EffectValue)], effect: &Effect, params: &[Value], enums: &[Vec<String>]) -> String {
    let mut out = String::from("{");
    for (i, (key, value)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_str(key));
        out.push(':');
        match value {
            EffectValue::Const(v) => json_scalar(v, ColType::Text, enums, &mut out),
            EffectValue::Param(p) => json_scalar(&params[*p], effect.params[*p].ty, enums, &mut out),
        }
    }
    out.push('}');
    out
}

/// Une valeur d'en-tête tient sur une ligne : ni retour à la ligne, ni
/// caractère de contrôle, ni octet hors de l'ASCII imprimable et de l'UTF-8.
pub fn header_value_ok(v: &str) -> bool {
    v.chars().all(|c| c == '\t' || !c.is_control())
}

/// Construit la requête d'un travail. `secret` rend la valeur d'un secret par
/// son nom. L'erreur, définitive, ne cite jamais une valeur.
pub fn build(
    effect: &Effect,
    params: &[Value],
    enums: &[Vec<String>],
    secret: &dyn Fn(&str) -> Option<String>,
) -> Result<Outgoing, String> {
    if params.len() != effect.params.len() {
        return Err("parameters do not match the effect".into());
    }
    if effect.host.is_empty() {
        let name = effect.origin.as_deref().unwrap_or("");
        return Err(format!("origin `{name}` is not set (LINGOT_ORIGIN_{name})"));
    }
    let target = target(effect, params, enums)?;
    let mut headers = Vec::with_capacity(effect.headers.len());
    for (name, parts) in &effect.headers {
        let mut value = String::new();
        for part in parts {
            match part {
                EffectText::Lit(l) => value.push_str(l),
                EffectText::Param(i) => write_text(&params[*i], effect.params[*i].ty, enums, &mut value),
                EffectText::Secret(i) => {
                    let wanted = &effect.secrets[*i];
                    match secret(wanted) {
                        Some(s) => value.push_str(&s),
                        None => return Err(format!("secret `{wanted}` is not set")),
                    }
                }
            }
        }
        if !header_value_ok(&value) {
            return Err(format!("header `{name}` has a line break or a control character"));
        }
        headers.push((name.clone(), value));
    }
    let body = effect
        .json
        .as_ref()
        .map(|pairs| json_body(pairs, effect, params, enums).into_bytes());
    Ok(Outgoing {
        method: effect.method,
        https: effect.https,
        host: effect.host.clone(),
        port: effect.port,
        target,
        headers,
        body,
    })
}

/// Ce que vaut une tentative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// 2xx : l'action `then` s'exécute.
    Success,
    /// Pas de réponse, 5xx, 408, 429 : nouvelle tentative s'il en reste.
    Retry,
    /// 3xx (aucune redirection n'est suivie) et les autres 4xx : `else`.
    Permanent,
}

/// Classe un statut ; 0 : aucune réponse (connexion, TLS, délai).
pub fn classify(status: u16) -> Verdict {
    match status {
        200..=299 => Verdict::Success,
        408 | 429 => Verdict::Retry,
        300..=499 => Verdict::Permanent,
        _ => Verdict::Retry,
    }
}

/// Plafond d'une attente entre deux tentatives : deux heures.
pub const DELAY_MAX_SECONDS: u64 = 7200;
const DELAYS: [u64; 4] = [10, 60, 300, 1800];

/// Secondes à attendre après la `attempts`-ième tentative manquée (à partir
/// de 1) : 10 s, 1 min, 5 min, 30 min, puis 2 h. `Retry-After`, en secondes,
/// l'emporte s'il est plus long, sans dépasser 2 h.
pub fn retry_delay(attempts: u32, retry_after: Option<u64>) -> u64 {
    retry_delay_every(attempts, retry_after, None)
}

/// Issue #12 : `every`, l'attente constante déclarée, remplace la suite.
pub fn retry_delay_every(attempts: u32, retry_after: Option<u64>, every: Option<u64>) -> u64 {
    let base = every.unwrap_or_else(|| {
        DELAYS
            .get(attempts.saturating_sub(1) as usize)
            .copied()
            .unwrap_or(DELAY_MAX_SECONDS)
    });
    base.max(retry_after.unwrap_or(0)).min(DELAY_MAX_SECONDS)
}

/// `Retry-After` en secondes entières ; la forme date n'est pas lue.
pub fn parse_retry_after(v: &str) -> Option<u64> {
    let v = v.trim();
    (!v.is_empty() && v.len() <= 9 && v.bytes().all(|b| b.is_ascii_digit()))
        .then(|| v.parse().ok())
        .flatten()
}

/// `response.body` : les `EFFECT_BODY_MAX` premiers octets, coupés sur un
/// caractère entier ; vide si ce n'est pas de l'UTF-8.
pub fn body_text(bytes: &[u8]) -> String {
    let cut = &bytes[..bytes.len().min(EFFECT_BODY_MAX)];
    match std::str::from_utf8(cut) {
        Ok(s) => s.to_string(),
        // Un caractère coupé par la troncature : on s'arrête avant lui.
        Err(e) if e.error_len().is_none() && bytes.len() > cut.len() => {
            String::from_utf8_lossy(&cut[..e.valid_up_to()]).into_owned()
        }
        Err(_) => String::new(),
    }
}

/// `response.json` : le corps entier, s'il tient dans `EFFECT_BODY_MAX`
/// octets, est de l'UTF-8 et un document `json` valide (sans clé en
/// double) ; sa forme compacte. `None` sinon : jamais un document tronqué.
/// Le document `null` est la valeur nulle, comme par tout autre canal
/// (rapport n° 29, M3).
pub fn body_json(bytes: &[u8]) -> Option<String> {
    if bytes.len() > EFFECT_BODY_MAX {
        return None;
    }
    lingot_syntax::json::canonical(std::str::from_utf8(bytes).ok()?).filter(|doc| doc != "null")
}

/// Vrai si l'action `then` ou `else` de l'effet reçoit `response.json` :
/// le corps n'est analysé que dans ce cas.
pub fn wants_json(effect: &Effect) -> bool {
    [&effect.then, &effect.els]
        .into_iter()
        .flatten()
        .any(|c| c.args.contains(&EffectArg::Json))
}

/// Les paramètres de l'action d'un `then` ou d'un `else`, un par paramètre
/// déclaré. `json` : `response.json`, déjà analysé (`body_json`).
pub fn call_params(
    call: &EffectCall,
    action: &Action,
    params: &[Value],
    status: u16,
    body: &str,
    json: Option<&str>,
) -> Vec<Value> {
    // Les paramètres déclarés, puis les drapeaux `= absent` (rapport n° 84,
    // m14).
    call.args
        .iter()
        .take(action.params.len() + action.absent.len())
        .map(|arg| match arg {
            EffectArg::Const(v) => v.clone(),
            EffectArg::Param(i) => params.get(*i).cloned().unwrap_or(Value::Null),
            EffectArg::Status => Value::Int(i64::from(status)),
            EffectArg::Body => Value::text(body),
            EffectArg::Json => json.map_or(Value::Null, Value::text),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lingot_check::ir::ParamDef;

    fn def(name: &str, ty: ColType) -> ParamDef {
        ParamDef {
            name: name.into(),
            ty,
            required: true,
            nullable: false,
            default: Value::Null,
        }
    }

    fn effect() -> Effect {
        Effect {
            name: "push".into(),
            params: vec![
                def("who", ColType::Text),
                def("n", ColType::Int),
                def("ok", ColType::Bool),
                def("day", ColType::Date),
                def("at", ColType::Timestamp),
                def("id", ColType::Id),
                def("tint", ColType::Enum(0)),
                ParamDef {
                    nullable: true,
                    required: false,
                    ..def("note", ColType::Text)
                },
            ],
            method: Method::Post,
            https: true,
            host: "api.example.com".into(),
            port: 443,
            path: vec![
                EffectSeg::Lit("/v1/users/".into()),
                EffectSeg::Param(0),
                EffectSeg::Lit("/items/".into()),
                EffectSeg::Param(5),
            ],
            query: vec![
                ("q".into(), EffectValue::Param(0)),
                ("api-version".into(), EffectValue::Const(Value::text("2 & 3"))),
                ("note".into(), EffectValue::Param(7)),
                ("n".into(), EffectValue::Param(1)),
            ],
            headers: vec![
                (
                    "Authorization".into(),
                    vec![EffectText::Lit("Bearer ".into()), EffectText::Secret(0)],
                ),
                ("X-Who".into(), vec![EffectText::Param(0)]),
            ],
            json: Some(vec![
                ("who".into(), EffectValue::Param(0)),
                ("n".into(), EffectValue::Param(1)),
                ("ok".into(), EffectValue::Param(2)),
                ("day".into(), EffectValue::Param(3)),
                ("at".into(), EffectValue::Param(4)),
                ("id".into(), EffectValue::Param(5)),
                ("tint".into(), EffectValue::Param(6)),
                ("note".into(), EffectValue::Param(7)),
                ("fixed \"key\"".into(), EffectValue::Const(Value::Int(-3))),
                ("none".into(), EffectValue::Const(Value::Null)),
                ("yes".into(), EffectValue::Const(Value::Bool(true))),
            ]),
            retry: 5,
            then: None,
            els: None,
            secrets: vec!["KEY".into()],
            origin: None,
            retry_every: None,
        }
    }

    fn values(who: &str) -> Vec<Value> {
        vec![
            Value::text(who),
            Value::Int(-42),
            Value::Bool(false),
            Value::Date(0),
            Value::Ts(0),
            Value::Id(7),
            Value::Enum(1),
            Value::Null,
        ]
    }

    fn enums() -> Vec<Vec<String>> {
        vec![vec!["red".into(), "blue".into()]]
    }

    #[test]
    fn a_value_cannot_leave_its_place_in_the_url() {
        let e = effect();
        let t = target(&e, &values("a/b?c=d&e#f é%"), &enums()).unwrap();
        assert_eq!(
            t,
            "/v1/users/a%2Fb%3Fc%3Dd%26e%23f%20%C3%A9%25/items/7?q=a%2Fb%3Fc%3Dd%26e%23f%20%C3%A9%25&api-version=2%20%26%203&n=-42"
        );
        // Un segment qui changerait de chemin est refusé, sans citer la valeur.
        for bad in ["", ".", ".."] {
            let err = target(&e, &values(bad), &enums()).unwrap_err();
            assert_eq!(err, "path parameter `who` is empty, `.` or `..`");
        }
        // `...` et `.x` sont des noms comme les autres.
        assert!(
            target(&e, &values("..."), &enums())
                .unwrap()
                .starts_with("/v1/users/.../items/7")
        );
    }

    #[test]
    fn json_body_escapes_every_text() {
        let e = effect();
        let body = json_body(e.json.as_ref().unwrap(), &e, &values("a\"b\\c\n\u{1}é"), &enums());
        assert_eq!(
            body,
            "{\"who\":\"a\\\"b\\\\c\\n\\u0001é\",\"n\":-42,\"ok\":false,\"day\":\"1970-01-01\",\"at\":\"1970-01-01T00:00:00Z\",\"id\":7,\"tint\":\"blue\",\"note\":null,\"fixed \\\"key\\\"\":-3,\"none\":null,\"yes\":true}"
        );
        // Le résultat se relit comme du JSON, avec la valeur d'origine.
        let parsed = lingot_syntax::json::parse(body.as_bytes()).unwrap();
        assert_eq!(parsed.get("who").and_then(|j| j.as_str()), Some("a\"b\\c\n\u{1}é"));
    }

    #[test]
    fn headers_take_the_secret_and_refuse_line_breaks() {
        let e = effect();
        let secret = |name: &str| (name == "KEY").then(|| "s3cr3t".to_string());
        let out = build(&e, &values("ann"), &enums(), &secret).unwrap();
        assert_eq!(
            out.headers,
            [
                ("Authorization".to_string(), "Bearer s3cr3t".to_string()),
                ("X-Who".to_string(), "ann".to_string())
            ]
        );
        assert_eq!(out.host_header(), "api.example.com");
        assert!(out.body.is_some());
        // Une valeur qui ouvrirait un second en-tête : échec, sans la citer.
        for bad in ["ann\r\nX-Evil: 1", "ann\nx", "a\u{0}b", "a\u{7f}b"] {
            let err = build(&e, &values(bad), &enums(), &secret).err().unwrap();
            assert_eq!(err, "header `X-Who` has a line break or a control character");
        }
        // Secret absent : échec qui nomme le secret, pas sa valeur.
        let err = build(&e, &values("ann"), &enums(), &|_| None).err().unwrap();
        assert_eq!(err, "secret `KEY` is not set");
        // Un secret mal formé ne passe pas non plus.
        let broken = |_: &str| Some("a\nb".to_string());
        assert!(build(&e, &values("ann"), &enums(), &broken).is_err());
    }

    #[test]
    fn host_header_names_a_port_only_when_it_is_unusual() {
        let mut out = build(&effect(), &values("a"), &enums(), &|_| Some("k".into())).unwrap();
        out.port = 8443;
        assert_eq!(out.host_header(), "api.example.com:8443");
        out.https = false;
        out.host = "::1".into();
        out.port = 80;
        assert_eq!(out.host_header(), "[::1]");
        out.port = 8080;
        assert_eq!(out.host_header(), "[::1]:8080");
    }

    #[test]
    fn statuses_are_classified() {
        for s in [200, 201, 204, 299] {
            assert_eq!(classify(s), Verdict::Success, "{s}");
        }
        for s in [0, 100, 199, 408, 429, 500, 502, 503, 504, 599, 600] {
            assert_eq!(classify(s), Verdict::Retry, "{s}");
        }
        for s in [
            300, 301, 302, 304, 307, 308, 400, 401, 403, 404, 409, 410, 422, 451, 499,
        ] {
            assert_eq!(classify(s), Verdict::Permanent, "{s}");
        }
    }

    #[test]
    fn retry_calendar() {
        let plain: Vec<u64> = (1..=7).map(|n| retry_delay(n, None)).collect();
        assert_eq!(plain, [10, 60, 300, 1800, 7200, 7200, 7200]);
        // `Retry-After` ne raccourcit jamais, allonge, et reste sous 2 h.
        assert_eq!(retry_delay(1, Some(3)), 10);
        assert_eq!(retry_delay(1, Some(45)), 45);
        assert_eq!(retry_delay(3, Some(100)), 300);
        assert_eq!(retry_delay(1, Some(86_400)), 7200);
        assert_eq!(retry_delay(0, None), 10);
        // Issue #12 : une attente constante ; `Retry-After` plus long l'emporte.
        assert_eq!(retry_delay_every(5, None, Some(30)), 30);
        assert_eq!(retry_delay_every(1, Some(120), Some(30)), 120);
        assert_eq!(retry_delay_every(1, Some(86_400), Some(30)), 7200);
        assert_eq!(parse_retry_after(" 120 "), Some(120));
        for bad in ["", "-1", "1.5", "Wed, 21 Oct 2026 07:28:00 GMT", "99999999999999999999"] {
            assert_eq!(parse_retry_after(bad), None, "{bad}");
        }
    }

    #[test]
    fn response_body_is_cut_on_a_whole_character() {
        assert_eq!(body_text(b"ok"), "ok");
        assert_eq!(body_text(&[0xff, 0xfe]), "");
        let long = "a".repeat(EFFECT_BODY_MAX + 10);
        assert_eq!(body_text(long.as_bytes()).len(), EFFECT_BODY_MAX);
        // `é` à cheval sur la limite : coupé avant, pas rendu vide.
        let mut edge = "a".repeat(EFFECT_BODY_MAX - 1);
        edge.push_str("éé");
        let got = body_text(edge.as_bytes());
        assert_eq!(got.len(), EFFECT_BODY_MAX - 1);
        assert!(got.bytes().all(|b| b == b'a'));
        // Un texte court et mal formé reste vide.
        assert_eq!(body_text(&[b'a', 0xc3]), "");
    }

    /// `response.json` : le corps entier analysé, ou rien. Un corps trop
    /// long n'est jamais lu tronqué, même quand sa coupe serait valide.
    #[test]
    fn response_json_is_the_whole_body_or_null() {
        assert_eq!(
            body_json(br#" {"id": 7, "tags": ["a"]} "#).as_deref(),
            Some(r#"{"id":7,"tags":["a"]}"#)
        );
        assert_eq!(body_json(b"\"ok\""), Some("\"ok\"".to_string()));
        for bad in [&b"ok"[..], b"", b"{\"a\":1,\"a\":2}", b"[1,", &[0xff, 0xfe]] {
            assert_eq!(body_json(bad), None, "{bad:?}");
        }
        // Des espaces après un document court : valide entier, mais plus
        // long que la borne une fois reçu. Refusé, comme tout corps trop long.
        let padded = format!("{{\"a\":1}}{}", " ".repeat(EFFECT_BODY_MAX));
        assert_eq!(body_json(padded.as_bytes()), None);
        let fits = format!("{{\"a\":1}}{}", " ".repeat(EFFECT_BODY_MAX - 7));
        assert_eq!(fits.len(), EFFECT_BODY_MAX);
        assert_eq!(body_json(fits.as_bytes()).as_deref(), Some("{\"a\":1}"));
        // Le document `null` est la valeur nulle (rapport n° 29, M3).
        assert_eq!(body_json(b" null "), None);
        assert_eq!(body_json(b"[null]").as_deref(), Some("[null]"));
    }

    /// Un paramètre décimal part avec toutes ses décimales : en chaîne dans
    /// le corps JSON, tel quel dans l'URL et dans un en-tête.
    #[test]
    fn a_decimal_parameter_leaves_exact() {
        let e = Effect {
            params: vec![def("amount", ColType::Decimal(2)), def("rate", ColType::Decimal(4))],
            path: vec![EffectSeg::Lit("/pay/".into()), EffectSeg::Param(0)],
            query: vec![("rate".into(), EffectValue::Param(1))],
            headers: vec![("X-Amount".into(), vec![EffectText::Param(0)])],
            json: Some(vec![
                ("amount".into(), EffectValue::Param(0)),
                ("rate".into(), EffectValue::Param(1)),
            ]),
            secrets: Vec::new(),
            origin: None,
            retry_every: None,
            ..effect()
        };
        let params = [Value::Int(-1250), Value::Int(550)];
        let out = build(&e, &params, &[], &|_| None).unwrap();
        assert_eq!(out.target, "/pay/-12.50?rate=0.0550");
        assert_eq!(out.headers, [("X-Amount".to_string(), "-12.50".to_string())]);
        assert_eq!(
            String::from_utf8(out.body.unwrap()).unwrap(),
            // Nombre JSON écrit à la lettre depuis le 29 décembre 2026 (#37),
            // une chaîne avant.
            "{\"amount\":-12.50,\"rate\":0.0550}"
        );
    }
}
