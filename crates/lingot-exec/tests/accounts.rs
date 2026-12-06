//! Exécution de `case`, `let nom = <expr>`, `random_token()`, des appels
//! `auth_*` d'une action et de `redirect`, sans serveur : les hachages sont
//! des chaînes quelconques, comme les aurait préparées le serveur.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{AuthInput, Done, ExecError, auth, run_action, run_action_with, run_view, valid_redirect};
use lingot_store::schema::{TREE_AUTH_SESSIONS, TREE_JOURNAL};
use lingot_store::{Reader, Store};

const TOML: &str = "name = \"comptes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/c.redb\"\n";

const SOURCE: &str = "
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, name text not null, unique (user_id));
table ratios (id id primary key, n int not null, d int not null, label text not null default '');
page \"/login\" () render \"login.html\";

action register(email text, password text, name text) as begin
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id, name) values (:uid, :name);
  check length(:name) > 1 else 'name_length';
  return :uid as id;
end;
policy register: public;

action sign_in(email text, password text) as begin
  let uid = auth_login(:email, :password);
  let name = select p.name from profiles p where p.user_id = :uid;
  return :uid as id, session.user_id as before, '/hello/' || :name as redirect;
end;
policy sign_in: public;

action reset(uid id = null, password text) as begin
  auth_set_password(:uid, :password);
end;
policy reset: public unscoped (auth_user);

action draw() as begin
  let a = random_token();
  let b = random_token();
  return :a as a, :b as b;
end;
policy draw: public;

action ratio(n int, d int) as begin
  let safe = case when :d <> 0 then :n / :d else 0 end;
  let id = insert into ratios (n, d, label) values (:n, :d, case when :n > 9 then 'big' when :n > 4 then 'mid' else 'small' end) returning id;
  update ratios set n = case when :d = 0 then -1 else n end where id = :id;
  return :safe as safe, case when :d = 0 then null else :n % :d end as rest, :n * 2 + :safe as sum;
end;
policy ratio: public;

view shares(id id) as
  select r.id, case when r.d <> 0 then r.n / r.d else 0 end as share, case when r.n > 100 then 'huge' end as size, r.label
  from ratios r where r.id = :id and case when r.d = 0 then true else r.n / r.d >= 0 end limit 1;
policy shares: public;

action go(to text = null) as begin
  insert into ratios (n, d) values (1, 1);
  return :to as redirect;
end;
policy go: public;
";

struct App {
    p: Program,
    store: Store,
}

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-exec-acc-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    App { p, store }
}

const NOW: i64 = 1_800_000_000_000_000;

impl App {
    fn run(&self, name: &str, params: &[Value], user: Option<u64>, input: &AuthInput) -> Result<Done, ExecError> {
        let a = &self.p.actions[self.p.action(name).unwrap()];
        self.store.write(true, |w| {
            run_action_with(&self.p.schema, w, a, params.to_vec(), user, false, NOW, NOW, input)
        })
    }
    fn values(&self, name: &str, params: &[Value]) -> Result<Vec<Value>, ExecError> {
        self.run(name, params, None, &AuthInput::default()).map(|d| d.values)
    }
    fn count(&self, tree_of: &str) -> usize {
        let tree = self.p.schema.tables[self.p.schema.table(tree_of).unwrap()].tree;
        self.keys(tree).len()
    }
    fn keys(&self, tree: usize) -> Vec<Vec<u8>> {
        let r = self.store.read().unwrap();
        let mut out = Vec::new();
        r.scan(
            tree,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            &mut |k, _| {
                out.push(k.to_vec());
                Ok(true)
            },
        )
        .unwrap();
        out
    }
    fn journal(&self) -> Vec<String> {
        let r = self.store.read().unwrap();
        let mut lines = Vec::new();
        r.scan(
            TREE_JOURNAL,
            std::ops::Bound::Unbounded,
            std::ops::Bound::Unbounded,
            &mut |_, v| {
                lines.push(String::from_utf8(v.to_vec()).unwrap());
                Ok(true)
            },
        )
        .unwrap();
        lines
    }
}

fn text(s: &str) -> Value {
    Value::text(s)
}
fn failed(code: &str) -> ExecError {
    ExecError::Failed(code.to_string())
}
fn signup(email: &str) -> AuthInput {
    AuthInput {
        signup: Some((email.to_string(), "hash-1".to_string())),
        ..Default::default()
    }
}

#[test]
fn case_is_lazy_and_typed() {
    let a = app("case");
    // La division n'est jamais évaluée quand `d` vaut zéro.
    assert_eq!(
        a.values("ratio", &[Value::Int(7), Value::Int(0)]).unwrap(),
        [Value::Int(0), Value::Null, Value::Int(14)]
    );
    assert_eq!(
        a.values("ratio", &[Value::Int(17), Value::Int(5)]).unwrap(),
        [Value::Int(3), Value::Int(2), Value::Int(37)]
    );
    a.values("ratio", &[Value::Int(5), Value::Int(1)]).unwrap();
    // Dans une vue : projection, filtre ; sans `else`, `null`.
    let v = &a.p.views[a.p.view("shares").unwrap()];
    let rows = |id: u64| {
        let r = a.store.read().unwrap();
        run_view(&a.p.schema, &r, v, &[Value::Id(id)], None, None, NOW)
            .unwrap()
            .rows
    };
    // `set n = case ...` : -1 pour la ligne au diviseur nul, inchangé sinon.
    assert_eq!(rows(1), [vec![Value::Id(1), Value::Int(0), Value::Null, text("mid")]]);
    assert_eq!(rows(2), [vec![Value::Id(2), Value::Int(3), Value::Null, text("big")]]);
    assert_eq!(rows(3), [vec![Value::Id(3), Value::Int(5), Value::Null, text("mid")]]);
    // Part négative : filtrée par le `case` du `where`.
    let all = a.values("ratio", &[Value::Int(200), Value::Int(-1)]).unwrap();
    assert_eq!(all[0], Value::Int(-200));
    assert!(rows(4).is_empty());
    a.values("ratio", &[Value::Int(200), Value::Int(1)]).unwrap();
    assert_eq!(
        rows(5),
        [vec![Value::Id(5), Value::Int(200), text("huge"), text("big")]]
    );
}

#[test]
fn random_token_is_43_url_safe_characters() {
    let a = app("token");
    let mut seen = std::collections::HashSet::new();
    for _ in 0..20 {
        for v in a.values("draw", &[]).unwrap() {
            let Value::Text(t) = v else { panic!() };
            assert_eq!(t.len(), 43, "{t}");
            assert!(
                t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                "{t}"
            );
            assert!(seen.insert(t.to_string()), "drawn twice");
        }
    }
    assert_eq!(auth::b64_decode(&auth::random_token()).unwrap().len(), 32);
}

#[test]
fn signup_writes_both_rows_or_none() {
    let a = app("signup");
    let params = |name: &str| [text("ana@example.org"), text("un-mot-de-passe"), text(name)];
    // Un `check` qui échoue après `auth_signup` : ni compte ni profil.
    assert_eq!(
        a.run("register", &params("x"), None, &signup("ana@example.org"))
            .unwrap_err(),
        failed("name_length")
    );
    assert_eq!((a.count("auth_user"), a.count("profiles")), (0, 0));
    assert_eq!(
        auth::find_user(&a.store.read().unwrap(), &a.p.schema, "ana@example.org").unwrap(),
        None
    );
    // Réussite : les deux lignes, et le compte dont la session est à ouvrir.
    let done = a
        .run("register", &params("Ana"), None, &signup("ana@example.org"))
        .unwrap();
    let Value::Id(uid) = done.values[0] else { panic!() };
    assert_eq!(done.session_for, Some(uid));
    assert_eq!((a.count("auth_user"), a.count("profiles")), (1, 1));
    assert_eq!(
        auth::password_hash(&a.store.read().unwrap(), uid).unwrap().as_deref(),
        Some("hash-1")
    );
    // Adresse prise entre la préparation et la transaction : rien n'est écrit.
    assert_eq!(
        a.run("register", &params("Bob"), None, &signup("ana@example.org"))
            .unwrap_err(),
        failed("email_taken")
    );
    assert_eq!((a.count("auth_user"), a.count("profiles")), (1, 1));
    // Sans ce que le serveur prépare, l'action ne hache pas elle-même : erreur.
    let err = a
        .run("register", &params("Bob"), None, &AuthInput::default())
        .unwrap_err();
    assert!(matches!(err, ExecError::Store(_)), "{err:?}");
    let plain = &a.p.actions[a.p.action("register").unwrap()];
    let err = a
        .store
        .write(true, |w| {
            run_action(&a.p.schema, w, plain, params("Bob").to_vec(), None, NOW)
        })
        .unwrap_err();
    assert!(matches!(err, ExecError::Store(_)), "{err:?}");
    assert_eq!(a.count("auth_user"), 1);
    // Le journal ne porte que l'action réussie, sans le mot de passe.
    let journal = a.journal();
    assert_eq!(journal.len(), 1, "{journal:?}");
    assert!(
        journal[0].ends_with("\tregister\temail=ana@example.org\tpassword=\\*\tname=Ana"),
        "{journal:?}"
    );
    assert!(!journal[0].contains("un-mot-de-passe"));
}

#[test]
fn login_sees_the_old_session_and_checks_the_hash_again() {
    let a = app("login");
    let done = a
        .run(
            "register",
            &[text("ana@example.org"), text("pw"), text("Ana")],
            None,
            &signup("ana@example.org"),
        )
        .unwrap();
    let Value::Id(uid) = done.values[0] else { panic!() };
    let login = |hash: &str| AuthInput {
        login: Some((uid, hash.to_string())),
        ..Default::default()
    };
    let params = [text("ana@example.org"), text("pw")];
    // `:uid` est le compte ; `session.user_id` reste l'ancienne valeur.
    let done = a.run("sign_in", &params, None, &login("hash-1")).unwrap();
    assert_eq!(done.values, [Value::Id(uid), Value::Null, text("/hello/Ana")]);
    assert_eq!(done.session_for, Some(uid));
    let done = a.run("sign_in", &params, Some(77), &login("hash-1")).unwrap();
    assert_eq!(done.values[1], Value::Id(77));
    // Le mot de passe a changé depuis la vérification : refus.
    assert_eq!(
        a.run("sign_in", &params, None, &login("hash-0")).unwrap_err(),
        failed("invalid_credentials")
    );
    // Le journal masque le mot de passe.
    assert!(
        a.journal().iter().all(|l| !l.contains("password=pw")),
        "{:?}",
        a.journal()
    );
}

#[test]
fn set_password_closes_sessions_and_keeps_api_tokens() {
    let a = app("setpw");
    let mut ids = Vec::new();
    for email in ["ana@example.org", "bob@example.org"] {
        let done = a
            .run(
                "register",
                &[text(email), text("pw"), text("Nom")],
                None,
                &signup(email),
            )
            .unwrap();
        ids.push(done.session_for.unwrap());
    }
    let (ana, bob) = (ids[0], ids[1]);
    let (s1, s2, sb, token) = a
        .store
        .write(true, |w| {
            Ok::<_, ExecError>((
                auth::create_session(w, ana, NOW)?,
                auth::create_session(w, ana, NOW)?,
                auth::create_session(w, bob, NOW)?,
                auth::create_token(w, ana, "api")?,
            ))
        })
        .unwrap();
    let new = AuthInput {
        new_hash: Some("hash-2".to_string()),
        ..Default::default()
    };
    // Compte nul ou inexistant : `not_found`, rien ne change.
    for target in [Value::Null, Value::Id(999)] {
        assert_eq!(
            a.run("reset", &[target, text("nouveau-mot")], None, &new).unwrap_err(),
            failed("not_found")
        );
    }
    assert_eq!(a.keys(TREE_AUTH_SESSIONS).len(), 3);
    a.run("reset", &[Value::Id(ana), text("nouveau-mot")], None, &new)
        .unwrap();
    let r = a.store.read().unwrap();
    assert_eq!(auth::password_hash(&r, ana).unwrap().as_deref(), Some("hash-2"));
    assert_eq!(auth::password_hash(&r, bob).unwrap().as_deref(), Some("hash-1"));
    // Toutes les sessions du compte sont fermées, pas celles des autres.
    assert_eq!(auth::session_user(&r, &s1, NOW).unwrap(), None);
    assert_eq!(auth::session_user(&r, &s2, NOW).unwrap(), None);
    assert_eq!(auth::session_user(&r, &sb, NOW).unwrap(), Some(bob));
    // Le jeton d'API reste valable.
    assert_eq!(auth::token_user(&r, &token).unwrap(), Some(ana));
    drop(r);
    let journal = a.journal();
    assert!(
        journal.last().unwrap().ends_with("\treset\tuid=1\tpassword=\\*"),
        "{journal:?}"
    );
    // Sans hachage préparé : erreur, jamais de hachage dans la transaction.
    let err = a
        .run(
            "reset",
            &[Value::Id(ana), text("nouveau-mot")],
            None,
            &AuthInput::default(),
        )
        .unwrap_err();
    assert!(matches!(err, ExecError::Store(_)), "{err:?}");
}

#[test]
fn redirect_is_checked_before_anything_is_committed() {
    let a = app("redirect");
    for good in ["/", "/a", "/bookings/12?tab=1&x=%20#top", "/a/b.c-d_e~f"] {
        assert!(valid_redirect(good), "{good}");
        assert_eq!(a.values("go", &[text(good)]).unwrap(), [text(good)]);
    }
    let long = format!("/{}", "a".repeat(2000));
    let max = format!("/{}", "a".repeat(1999));
    assert!(valid_redirect(&max));
    let before = a.count("ratios");
    for bad in [
        "",
        "a",
        "//evil.example",
        "/\\evil.example",
        "/a\\b",
        "https://evil.example/",
        "javascript:alert(1)",
        "/a\r\nset-cookie: x=1",
        "/a\nb",
        "/a\tb",
        "/a b",
        "/a\u{0}b",
        "/caf\u{e9}",
        "/\u{7f}",
        " /a",
        long.as_str(),
    ] {
        assert!(!valid_redirect(bad), "{bad:?}");
        assert_eq!(
            a.values("go", &[text(bad)]).unwrap_err(),
            failed("invalid_redirect"),
            "{bad:?}"
        );
    }
    // Rien n'a été écrit par les appels refusés.
    assert_eq!(a.count("ratios"), before);
    // `null` : pas de redirection décidée, l'action réussit.
    assert_eq!(a.values("go", &[Value::Null]).unwrap(), [Value::Null]);
    assert_eq!(a.count("ratios"), before + 1);
}
