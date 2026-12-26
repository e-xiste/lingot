//! `[server] max_rows_read` vaut par lot d'une instruction `in batches`.
//!
//! Seul test de son fichier : le budget de lecture est un réglage du
//! processus entier, fixé par la source chargée.

use lingot_exec::batches;
use lingot_exec::jobs::State;
use lingot_exec::{AuthInput, ExecError};
use lingot_store::Store;
use lingot_store::value::Value;
use lingot_web::app::App;
use lingot_web::writer::Write;
use std::sync::Arc;

const TOML: &str = "name = \"budget\"\n[server]\nport = 8080\nmax_rows_read = 2500\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/budget.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const SOURCE: &str = "
table follows (id id primary key, follower int not null, followee id not null, unique (followee, follower));
table feed (id id primary key, owner int not null, post_id id not null, unique (owner, post_id));

action seed_follows(who id, base int) as
begin
  insert into follows (follower, followee) select :base + g.value, :who from generate_series(1, 1000) g;
end;
policy seed_follows: operator;

action fan_out(who id, post_id id) as
begin
  insert into feed (owner, post_id) select f.follower, :post_id from follows f where f.followee = :who
    on conflict do nothing in batches;
end;
policy fan_out: authenticated;

action fan_out_now(who id, post_id id) as
begin
  insert into feed (owner, post_id) select f.follower, :post_id from follows f where f.followee = :who
    on conflict do nothing;
end;
policy fan_out_now: authenticated;

page \"/login\" () render \"login.html\";
";

/// `user` : l'appelant ; `None` pour l'opérateur, qui n'a pas de budget.
async fn call(app: &Arc<App>, user: Option<u64>, name: &str, params: Vec<Value>) -> Result<Vec<Value>, ExecError> {
    let program = app.live().program.clone();
    let action = program.action(name).unwrap();
    let write = Write::Action {
        action,
        params,
        user,
        operator: user.is_none(),
        auth: AuthInput::default(),
        then: None,
    };
    app.writer.send(program, write).await.map(|w| w.values)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_read_budget_applies_to_each_batch() {
    let dir = std::env::temp_dir().join(format!("lingot-web-batches-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), TOML).unwrap();
    std::fs::write(dir.join("app.lingot"), SOURCE).unwrap();
    std::fs::write(dir.join("templates/login.html"), "<p>login</p>").unwrap();
    let program = lingot_web::load_program(&dir).unwrap();
    assert_eq!(program.config.max_rows_read, 2500);
    let store = Arc::new(Store::open(&dir.join("db.redb"), &program.schema.trees, 16 << 20).unwrap());
    lingot_web::sync_schema(&store, &program, false).unwrap();
    let app = App::with_operator(store, program, None, true, None).unwrap();
    for k in 0..6 {
        call(&app, None, "seed_follows", vec![Value::Id(7), Value::Int(k * 1000)])
            .await
            .unwrap();
    }
    // Six mille lignes dans une action : au-delà du budget.
    let whole = call(&app, Some(3), "fan_out_now", vec![Value::Id(7), Value::Id(1)]).await;
    assert!(
        matches!(&whole, Err(ExecError::Failed(code)) if code == "too_costly"),
        "{whole:?}"
    );
    // Par lots : chaque lot lit mille lignes au plus, sous le budget.
    call(&app, Some(3), "fan_out", vec![Value::Id(7), Value::Id(1)])
        .await
        .unwrap();
    let id = batches::recent(&app.store.read().unwrap(), 10).unwrap()[0].id;
    loop {
        let program = app.live().program.clone();
        let done = app.writer.send(program, Write::Batch { id }).await.unwrap();
        let p = done.batch.unwrap();
        assert_eq!(p.error, None);
        if p.state != Some(State::Pending) {
            break;
        }
    }
    let job = batches::load(&app.store.read().unwrap(), id).unwrap().unwrap();
    assert_eq!((job.state, job.rows), (State::Done, 6000));
    assert_eq!((job.user, job.operator), (Some(3), false));
    assert!(job.batches >= 6);
}
