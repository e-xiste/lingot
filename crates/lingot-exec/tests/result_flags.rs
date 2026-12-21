//! Cache des résultats de vues (#27) : le moteur dit si une lecture a lu
//! l'appelant (`take_caller_read`) ou l'horloge (`take_impure`). Un résultat
//! qui a lu l'appelant ne se garde que pour lui ; un résultat qui a lu
//! l'horloge ne se garde pas.

use lingot_check::{SourceSet, check};
use lingot_exec::{Caller, run_view_sized, take_caller_read, take_impure};
use lingot_store::{Store, Value};

const TOML: &str = "name = \"flags\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[operator]\ntoken_env = \"OPERATOR_TOKEN\"\nheader = \"X-Operator-Token\"\n";

const SOURCE: &str = "
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  body text not null
);
page \"/login\" () render \"login.html\";
action add(owner id, body text) as begin insert into notes (owner, body) values (:owner, :body); end;
policy add: operator;
view all_notes() as select n.body from notes n order by n.id limit 10 scan (notes);
policy all_notes: public;
view mine_public() as select n.body from notes n where n.owner = session.user_id order by n.id limit 10;
policy mine_public: public;
view signed_in() as select n.body from notes n order by n.id limit 10 scan (notes);
policy signed_in: authenticated;
view dated() as select now() as at, today() as d from notes n order by n.id limit 1 scan (notes);
policy dated: public;
";

#[test]
fn the_engine_tells_which_reads_used_the_caller_or_the_clock() {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let dir = std::env::temp_dir().join(format!("lingot-exec-flags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    const NOW: i64 = 1_800_000_000_000_000;
    let a = &p.actions[p.action("add").unwrap()];
    store
        .write(true, |w| {
            let u = lingot_exec::auth::create_user(w, &p.schema, "a@example.test", "h", NOW)?;
            lingot_exec::run_action_operator(&p.schema, w, a, vec![Value::Id(u), Value::text("x")], NOW, NOW)
        })
        .unwrap();
    let r = store.read().unwrap();
    let run = |name: &str, caller: Caller| {
        let v = &p.views[p.view(name).unwrap()];
        take_caller_read();
        take_impure();
        let out = run_view_sized(&p.schema, &r, v, &[], caller, None, None, 1_800_000_000_000_000);
        (out.is_ok(), take_caller_read(), take_impure())
    };
    // (réussite, appelant lu, horloge lue). Une lecture qui n'évalue jamais
    // l'horloge (table vide) ne dépend pas d'elle : le relevé est celui de
    // l'exécution, pas du texte de la vue.
    assert_eq!(run("all_notes", Caller::User(Some(1))), (true, false, false));
    assert_eq!(run("mine_public", Caller::User(Some(1))), (true, true, false));
    assert_eq!(run("signed_in", Caller::User(Some(1))), (true, true, false));
    assert_eq!(run("signed_in", Caller::User(None)), (false, true, false));
    assert_eq!(run("dated", Caller::User(None)), (true, false, true));
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}
