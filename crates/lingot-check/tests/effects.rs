//! Effets externes : la déclaration `effect`, l'instruction `perform` et
//! `secret(...)`. Ce que le compilateur accepte, et tout ce qu'il refuse.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n[operator]\ntoken_env = \"OP_TOKEN\"\nheader = \"X-Op-Token\"\n";

const BASE: &str = "
enum channel ('mail', 'sms');
table orders (id id primary key, email text not null, total int not null, note text);
table deliveries (id id primary key, email text not null, status int not null, body text not null);

action mail_sent(to text, status int, body text = '') as begin
  insert into deliveries (email, status, body) values (:to, :status, :body);
end;
policy mail_sent: operator;

action mail_failed(to text, status int) as begin
  insert into deliveries (email, status, body) values (:to, :status, 'failed');
end;
policy mail_failed: operator;

action public_hook(to text) as begin
  insert into deliveries (email, status, body) values (:to, 0, '');
end;
policy public_hook: public;

view order_count() returns one as select count(*) as n from orders o where o.id = 1;
policy order_count: public;
";

const MAIL: &str = "
effect send_mail(to text, subject text, body text) as
  post \"https://api.mail.example/v1/messages\"
  header \"Authorization\" = 'Bearer ' || secret('MAIL_KEY')
  json (to => :to, subject => :subject, text => :body)
  retry 5
  then mail_sent(to => :to, status => response.status)
  else mail_failed(to => :to, status => response.status);
";

fn src(extra: &str, toml: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        ..Default::default()
    }
}

fn program(extra: &str) -> Program {
    let res = check(&src(extra, TOML));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

/// Les erreurs d'une source : (code, message). Chacune a une correction.
fn errors(extra: &str) -> Vec<(&'static str, String)> {
    let res = check(&src(extra, TOML));
    assert!(res.program.is_none() || res.errors.is_empty());
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    }
    res.errors.iter().map(|e| (e.code, e.message.clone())).collect()
}

/// La source est refusée par ce seul code, et le message contient `part`.
#[track_caller]
fn refused(extra: &str, code: &str, part: &str) {
    let got = errors(extra);
    assert!(
        !got.is_empty() && got.iter().all(|e| e.0 == code),
        "expected only {code} for:\n{extra}\n-> {got:#?}"
    );
    assert!(
        got.iter().any(|e| e.1.contains(part)),
        "no message contains `{part}` for:\n{extra}\n-> {got:#?}"
    );
}

#[test]
fn the_design_example_compiles_to_a_fixed_host() {
    let p = program(MAIL);
    assert_eq!(p.effects.len(), 1);
    let e = &p.effects[0];
    assert_eq!(e.name, "send_mail");
    assert_eq!(e.method, Method::Post);
    assert!(e.https);
    assert_eq!((e.host.as_str(), e.port), ("api.mail.example", 443));
    assert_eq!(e.path, [EffectSeg::Lit("/v1/messages".into())]);
    assert_eq!(
        e.headers,
        [(
            "Authorization".to_string(),
            vec![EffectText::Lit("Bearer ".into()), EffectText::Secret(0)]
        )]
    );
    assert_eq!(e.secrets, ["MAIL_KEY"]);
    assert_eq!(p.secret_names(), ["MAIL_KEY"]);
    assert_eq!(
        e.json.as_ref().unwrap(),
        &[
            ("to".to_string(), EffectValue::Param(0)),
            ("subject".to_string(), EffectValue::Param(1)),
            ("text".to_string(), EffectValue::Param(2)),
        ]
    );
    assert_eq!(e.retry, 5);
    let then = e.then.as_ref().unwrap();
    assert_eq!(p.actions[then.action].name, "mail_sent");
    // Un argument par paramètre de l'action ; le défaut pour celui qui manque.
    assert_eq!(
        then.args,
        [
            EffectArg::Param(0),
            EffectArg::Status,
            EffectArg::Const(Value::text(""))
        ]
    );
    let els = e.els.as_ref().unwrap();
    assert_eq!(p.actions[els.action].name, "mail_failed");
}

#[test]
fn every_clause_is_optional_and_typed() {
    let p = program(
        "effect sync(id id, kind channel, day date, note text = null) as
           put \"http://localhost:9000/items/{id}/by/{kind}\"
           query (day => :day, \"api-version\" => '2', note => :note, dry => true)
           header \"X-Kind\" = :kind
           header \"Accept\" = 'application/json'
           json (\"itemId\" => :id, note => :note, n => 3, none => null);
         effect ping() as get \"https://example.com\";
         effect drop_it(id id) as delete \"https://example.com/items/{id}\" retry 1 then mail_sent(to => 'ops', status => response.status, body => response.body);",
    );
    let e = &p.effects[0];
    assert!(!e.https);
    assert_eq!((e.host.as_str(), e.port), ("localhost", 9000));
    assert_eq!(
        e.path,
        [
            EffectSeg::Lit("/items/".into()),
            EffectSeg::Param(0),
            EffectSeg::Lit("/by/".into()),
            EffectSeg::Param(1)
        ]
    );
    assert_eq!(e.query.len(), 4);
    assert_eq!(
        e.query[1],
        ("api-version".to_string(), EffectValue::Const(Value::text("2")))
    );
    assert_eq!(e.headers.len(), 2);
    assert_eq!(e.retry, EFFECT_RETRY_DEFAULT);
    assert!(e.then.is_none() && e.els.is_none() && e.secrets.is_empty());
    assert_eq!(e.json.as_ref().unwrap()[0].0, "itemId");
    let ping = &p.effects[1];
    assert_eq!(ping.path, [EffectSeg::Lit("/".into())]);
    assert!(ping.json.is_none() && ping.query.is_empty());
    let drop_it = &p.effects[2];
    assert_eq!(drop_it.retry, 1);
    assert_eq!(
        drop_it.then.as_ref().unwrap().args,
        [EffectArg::Const(Value::text("ops")), EffectArg::Status, EffectArg::Body]
    );
}

#[test]
fn perform_becomes_a_statement_with_one_argument_per_parameter() {
    let p = program(&format!(
        "{MAIL}
         effect note_it(id id, kind channel, note text = null) as post \"https://example.com/n\" json (id => :id, kind => :kind, note => :note);
         action place_order(email text, total int) as begin
           check :total > 0 else 'empty';
           let id = insert into orders (email, total) values (:email, :total) returning id;
           perform send_mail(to => :email, subject => 'Order ' || :email, body => 'Thanks');
           perform note_it(kind => 'sms', id => :id);
           return :id as id;
         end;
         policy place_order: public;"
    ));
    let a = &p.actions[p.action("place_order").unwrap()];
    assert!(a.error_codes.iter().any(|c| c == "too_many_effects"));
    let performs: Vec<&CStmt> = a.stmts.iter().filter(|s| matches!(s, CStmt::Perform { .. })).collect();
    assert_eq!(performs.len(), 2);
    let CStmt::Perform {
        effect,
        name,
        types,
        args,
        ..
    } = performs[1]
    else {
        panic!()
    };
    assert_eq!((*effect, name.as_str()), (1, "note_it"));
    assert_eq!(types, &[ColType::Id, ColType::Enum(0), ColType::Text]);
    // Arguments remis dans l'ordre des paramètres ; `note` prend son défaut.
    assert!(matches!(args[1], CExpr::Const(Value::Enum(1))));
    assert_eq!(args[2], CExpr::Const(Value::Null));
}

#[test]
fn the_url_is_a_literal_with_a_fixed_host() {
    for (url, part) in [
        ("http://example.com/a", "uses `http://` outside the local machine"),
        ("ftp://example.com/a", "must start with `https://`"),
        ("example.com/a", "must start with `https://`"),
        ("https://{host}/a", "has no fixed host"),
        ("https://user:pw@example.com/a", "has no fixed host"),
        ("https://example.com:0/a", "malformed port"),
        ("https://exa_mple.com/a", "malformed host"),
        ("https://example.com/a?x=1", "carries a query string or a fragment"),
        ("https://example.com/a b", "a character that a path cannot carry"),
        ("https://example.com/{nope}", "names `{nope}`, which is not a parameter"),
        ("https://example.com/{opt}", "may be null"),
        ("https://example.com/{host", "`{` without `}`"),
    ] {
        refused(
            &format!("effect e(host text, opt text = null) as get \"{url}\";"),
            "E0801",
            part,
        );
    }
    // Une URL tirée d'une donnée ne s'écrit même pas.
    let got = errors("effect e(url text) as get :url;");
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, "E0101");
    let got = errors("effect e(url text) as get 'https://example.com';");
    assert_eq!(got[0].0, "E0101", "{got:?}");
}

#[test]
fn headers_are_restricted() {
    for name in [
        "Host",
        "host",
        "Content-Length",
        "Transfer-Encoding",
        "Connection",
        "Content-Type",
        "Idempotency-Key",
        "User-Agent",
        "Upgrade",
    ] {
        refused(
            &format!("effect e() as get \"https://example.com/\" header \"{name}\" = 'x';"),
            "E0801",
            "is written by Lingot",
        );
    }
    for name in ["X Y", "X:Y", "", "X\\nY", "Été"] {
        refused(
            &format!("effect e() as get \"https://example.com/\" header \"{name}\" = 'x';"),
            "E0801",
            "is not a header name",
        );
    }
    refused(
        "effect e() as get \"https://example.com/\" header \"X-A\" = 'x' header \"x-a\" = 'y';",
        "E0801",
        "given twice",
    );
    refused(
        "effect e(n int) as get \"https://example.com/\" header \"X-A\" = :n + 1;",
        "E0801",
        "cannot build a header value",
    );
    refused(
        "effect e(n text = null) as get \"https://example.com/\" header \"X-A\" = :n;",
        "E0801",
        "may be null and cannot build a header",
    );
    refused(
        "effect e() as get \"https://example.com/\" header \"X-A\" = :missing;",
        "E0801",
        "has no parameter `:missing`",
    );
    for bad in [
        "secret('lower')",
        "secret(:k)",
        "secret('A', 'B')",
        "secret()",
        "secret('1A')",
    ] {
        refused(
            &format!("effect e(k text) as get \"https://example.com/\" header \"X-A\" = {bad};"),
            "E0801",
            "`secret` takes one literal name",
        );
    }
}

#[test]
fn body_retry_and_values_are_checked() {
    for method in ["get", "delete"] {
        refused(
            &format!("effect e(a text) as {method} \"https://example.com/\" json (a => :a);"),
            "E0801",
            "effect has no body",
        );
    }
    for n in ["0", "21", "1000"] {
        refused(
            &format!("effect e() as get \"https://example.com/\" retry {n};"),
            "E0801",
            "is out of range",
        );
    }
    refused(
        "effect e(a text) as post \"https://example.com/\" json (a => :a, a => 'x');",
        "E0801",
        "gives the key `a` twice",
    );
    refused(
        "effect e(a text) as post \"https://example.com/\" json (a => :b);",
        "E0801",
        "has no parameter `:b`",
    );
    refused(
        "effect e(a text) as post \"https://example.com/\" query (a => now());",
        "E0801",
        "a `query` value of an effect is a parameter or a literal",
    );
    refused(
        "effect e(doc file) as post \"https://example.com/\";",
        "E0801",
        "cannot be a `file`",
    );
    refused(
        "effect e() as get \"https://example.com/\"; effect e() as get \"https://example.com/\";",
        "E0207",
        "declared twice",
    );
    // Les clauses viennent dans un seul ordre.
    let got = errors("effect e(a text) as post \"https://example.com/\" retry 2 json (a => :a);");
    assert_eq!(got[0].0, "E0101", "{got:?}");
}

#[test]
fn then_and_else_follow_the_rules_of_a_scheduled_action() {
    let call =
        |tail: &str| format!("effect e(to text, n int, opt text = null) as get \"https://example.com/\" {tail};");
    refused(
        &call("then public_hook(to => :to)"),
        "E0801",
        "has the policy `public`: an effect runs without a user",
    );
    refused(
        &call("else order_count()"),
        "E0801",
        "is a view: an effect runs an action",
    );
    refused(&call("then auth_logout()"), "E0801", "cannot be called by an effect");
    refused(&call("then clock_set()"), "E0801", "cannot be called by an effect");
    refused(&call("then nowhere()"), "E0211", "unknown action `nowhere`");
    refused(
        &call("then mail_sent(to => :to)"),
        "E0801",
        "needs the argument `status`",
    );
    refused(
        &call("then mail_sent(to => :to, status => response.status, extra => 1)"),
        "E0801",
        "has no parameter `extra`",
    );
    refused(
        &call("then mail_sent(to => :n, status => response.status)"),
        "E0801",
        "expected `text`, found `int`",
    );
    refused(
        &call("then mail_sent(to => response.status, status => response.status)"),
        "E0801",
        "expected `text`, found `int`",
    );
    refused(
        &call("then mail_sent(to => :to, status => response.body)"),
        "E0801",
        "expected `int`, found `text`",
    );
    refused(
        &call("then mail_sent(to => :opt, status => response.status)"),
        "E0801",
        "may be null",
    );
    refused(
        &call("then mail_sent(to => :to, status => response.headers)"),
        "E0801",
        "`response.headers` does not exist",
    );
    refused(
        &call("then mail_sent(to => :to, to => :to, status => 1)"),
        "E0801",
        "given twice",
    );
    refused(
        &call("then mail_sent(to => secret('K'), status => 1)"),
        "E0803",
        "only read by a `header`",
    );
    // Une action à `auth_*` ou à fichier n'est pas lançable sans utilisateur.
    refused(
        "action reset(uid id, password text) as begin auth_set_password(:uid, :password); end;
         policy reset: operator;
         effect e(uid id) as get \"https://example.com/\" then reset(uid => :uid, password => 'x');",
        "E0801",
        "calls `auth_set_password`: an effect has no password to give",
    );
}

#[test]
fn an_effect_cannot_start_itself_again() {
    refused(
        "action again(to text) as begin perform loop_it(to => :to); end;
         policy again: operator;
         effect loop_it(to text) as get \"https://example.com/\" else again(to => :to);",
        "E0801",
        "starts itself again",
    );
    // Par un détour aussi.
    refused(
        "action a1(to text) as begin perform e2(to => :to); end; policy a1: operator;
         action a2(to text) as begin perform e1(to => :to); end; policy a2: operator;
         effect e1(to text) as get \"https://example.com/1\" then a1(to => :to);
         effect e2(to text) as get \"https://example.com/2\" then a2(to => :to);",
        "E0801",
        "starts itself again",
    );
    // Une chaîne sans retour est admise.
    let p = program(
        "action a1(to text) as begin perform e2(to => :to); end; policy a1: operator;
         effect e1(to text) as get \"https://example.com/1\" then a1(to => :to);
         effect e2(to text) as get \"https://example.com/2\";",
    );
    assert_eq!(p.effects.len(), 2);
}

#[test]
fn perform_is_checked_against_the_declaration() {
    let action = |body: &str| {
        format!(
            "{MAIL}\naction go(email text, n int, opt text = null, password text = '') as begin {body} end; policy go: public;"
        )
    };
    refused(&action("perform nope(to => :email);"), "E0802", "unknown effect `nope`");
    refused(
        &action("perform send_mail(to => :email, subject => 'x');"),
        "E0802",
        "lacks the argument `body`",
    );
    refused(
        &action("perform send_mail(to => :email, subject => 'x', body => 'y', cc => 'z');"),
        "E0802",
        "has no parameter `cc`",
    );
    refused(
        &action("perform send_mail(to => :n, subject => 'x', body => 'y');"),
        "E0802",
        "expected `text`, found `int`",
    );
    refused(
        &action("perform send_mail(to => :opt, subject => 'x', body => 'y');"),
        "E0802",
        "may be null",
    );
    refused(
        &action("perform send_mail(to => :email, to => :email, subject => 'x', body => 'y');"),
        "E0802",
        "given twice",
    );
    // Un mot de passe ne part pas vers l'extérieur.
    refused(
        &action("perform send_mail(to => :email, subject => 'x', body => :password);"),
        "E0218",
        "is a password",
    );
    // Les arguments sont nommés.
    let got = errors(&action("perform send_mail(:email, 'x', 'y');"));
    assert_eq!(got[0].0, "E0101", "{got:?}");
    // Une vue ne lance rien.
    let got = errors(&format!(
        "{MAIL}\nview v() returns one as perform send_mail(to => 'a', subject => 'b', body => 'c'); policy v: public;"
    ));
    assert!(got.iter().all(|e| e.0.starts_with("E01")), "{got:?}");
}

#[test]
fn a_secret_is_only_read_by_an_effect_header() {
    for src in [
        "view v() returns one as select secret('K') as k from orders o where o.id = 1; policy v: public;",
        "action a() as begin insert into orders (email, total) values (secret('K'), 1); end; policy a: public;",
        "action a() as begin let k = secret('K'); return :k as k; end; policy a: public;",
        "action a() as begin check secret('K') = 'x' else 'no'; end; policy a: public;",
        "view v() returns one as select count(*) as n from orders o where o.id = 1; policy v: secret('K') = 'x';",
        "predicate p() as secret('K') = 'x';",
        "effect e() as post \"https://example.com/\" json (k => secret('K'));",
        "effect e() as get \"https://example.com/\" query (k => secret('K'));",
        &format!(
            "{MAIL}\naction a() as begin perform send_mail(to => secret('K'), subject => 'x', body => 'y'); end; policy a: public;"
        ),
    ] {
        refused(src, "E0803", "only read by a `header` of an `effect`");
    }
    // Le nom est réservé : une fonction de l'application ne le prend pas.
    refused("function secret(a text) as :a;", "E0207", "already a function");
}

#[test]
fn effects_settings_are_bounded() {
    let with = |lines: &str| check(&src(MAIL, &format!("{TOML}[effects]\n{lines}\n")));
    let ok = with("concurrency = 3\ntimeout_seconds = 30");
    assert!(ok.errors.is_empty(), "{:#?}", ok.errors);
    let cfg = ok.program.unwrap().config;
    assert_eq!((cfg.effects_concurrency, cfg.effects_timeout_seconds), (3, 30));
    let defaults = program(MAIL).config;
    assert_eq!(
        (defaults.effects_concurrency, defaults.effects_timeout_seconds),
        (EFFECTS_CONCURRENCY_DEFAULT, EFFECTS_TIMEOUT_DEFAULT)
    );
    for bad in [
        "concurrency = 0",
        "concurrency = 65",
        "concurrency = \"8\"",
        "timeout_seconds = 0",
        "timeout_seconds = 121",
        "retries = 3",
    ] {
        let res = with(bad);
        assert!(res.program.is_none(), "{bad}");
        assert!(
            res.errors.iter().all(|e| e.code == "E0130" && !e.fix.is_empty()),
            "{bad}: {:?}",
            res.errors
        );
    }
}

/// Sans section `[operator]`, un effet sans `then` ni `else` suffit.
#[test]
fn an_effect_without_callback_needs_no_operator() {
    let toml = TOML.split("[operator]").next().unwrap();
    let res = check(&SourceSet {
        toml: Some(toml.to_string()),
        files: vec![(
            "app.lingot".into(),
            "table t (id id primary key, a text not null);
             effect ping(a text) as post \"https://example.com/p\" json (a => :a);
             action go(a text) as begin insert into t (a) values (:a); perform ping(a => :a); end;
             policy go: public;"
                .into(),
        )],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}
