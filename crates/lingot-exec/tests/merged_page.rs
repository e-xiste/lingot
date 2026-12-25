//! Page fusionnée (issue #12) : « les messages de ceux que je suis »,
//! paginés par curseur sans fil écrit à la publication. Chaque page, à
//! l'endroit puis à rebours, est comparée à un calcul naïf en mémoire.

mod common;
use common::*;
use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_exec::{BEFORE, run_view};
use lingot_store::Store;

const TOML: &str = "name = \"fil\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/fil.redb\"\n";

const SOURCE: &str = "
table posts (
  id id primary key,
  author_id id not null references auth_user(id) on delete cascade,
  body text not null,
  created_at timestamp not null
);
table follows (
  id id primary key,
  follower_id id not null references auth_user(id) on delete cascade,
  followee_id id not null references auth_user(id) on delete cascade,
  unique (follower_id, followee_id)
);
action post(body text, at timestamp) as
begin
  let id = insert into posts (author_id, body, created_at) values (session.user_id, :body, :at) returning id;
  return :id as id;
end;
policy post: authenticated;
action follow(user_id id) as
begin
  insert into follows (follower_id, followee_id) values (session.user_id, :user_id);
end;
policy follow: authenticated;

view feed() as
  select p.id, p.body, p.created_at, p.author_id
  from follows f
  join posts p on p.author_id = f.followee_id
  where f.follower_id = session.user_id and p.body <> 'hidden'
  order by p.created_at desc, p.id desc
  page 7;
policy feed: authenticated;

view feed_up(since timestamp) as
  select p.id
  from follows f
  join posts p on p.author_id = f.followee_id
  where f.follower_id = session.user_id and p.created_at >= :since
  order by p.created_at, p.id
  page 5;
policy feed_up: authenticated;
";

fn app(name: &str) -> App {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
    App { p, store }
}

fn ts(sec: i64) -> Value {
    Value::Ts(now() - 1_000_000 * 86_400 + sec * 1_000_000)
}

fn ids(rows: &[Vec<Value>]) -> Vec<u64> {
    rows.iter()
        .map(|r| match r[0] {
            Value::Id(n) => n,
            ref v => panic!("{v:?}"),
        })
        .collect()
}

/// Toutes les pages, à l'endroit ; puis, de la dernière, toutes à rebours.
fn walk(app: &App, view: &str, params: &[Value], user: u64) -> (Vec<u64>, Vec<u64>) {
    let v = &app.p.views[app.p.view(view).unwrap()];
    assert!(v.query.merge, "{view} is not a merged page");
    let r = app.store.read().unwrap();
    let mut forward = Vec::new();
    let mut pages: Vec<Vec<u64>> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let res = run_view(&app.p.schema, &r, v, params, Some(user), cursor.as_deref(), now()).unwrap();
        let page = ids(&res.rows);
        forward.extend(&page);
        pages.push(page);
        match res.next_cursor {
            Some(c) => cursor = Some(c),
            None => break,
        }
        assert!(pages.len() < 1000, "no end");
    }
    // À rebours, depuis la dernière page : chaque page précédente est celle
    // lue à l'endroit.
    let mut backward = Vec::new();
    let mut at = pages.len() - 1;
    let mut cur = run_view(&app.p.schema, &r, v, params, Some(user), cursor.as_deref(), now()).unwrap();
    backward.splice(0..0, ids(&cur.rows));
    while let Some(prev) = cur.prev_cursor.clone() {
        let c = format!("{BEFORE}{prev}");
        cur = run_view(&app.p.schema, &r, v, params, Some(user), Some(&c), now()).unwrap();
        at -= 1;
        assert_eq!(ids(&cur.rows), pages[at], "page {at} read backward");
        backward.splice(0..0, ids(&cur.rows));
    }
    assert_eq!(at, 0);
    (forward, backward)
}

#[test]
fn a_merged_page_lists_the_posts_of_the_followed_accounts_in_order() {
    let app = app("merged");
    let users: Vec<u64> = (0..12).map(|i| app.user(&format!("u{i}@x.io"))).collect();
    // Messages : des instants qui se répètent (départage par `id`), des
    // auteurs inégaux (un compte très bavard, d'autres muets).
    let mut posts: Vec<(u64, u64, i64, String)> = Vec::new();
    for n in 0..400u64 {
        let author = users[match n % 10 {
            0..=4 => 1,
            5 | 6 => 2,
            7 => 3,
            8 => (n as usize / 10) % 12,
            _ => 5,
        }];
        let sec = ((n * 7919) % 97) as i64;
        let body = if n % 13 == 0 {
            "hidden".to_string()
        } else {
            format!("m{n}")
        };
        let id = match app.act("post", &[text(&body), ts(sec)], Some(author)).unwrap()[0] {
            Value::Id(i) => i,
            ref v => panic!("{v:?}"),
        };
        posts.push((id, author, sec, body));
    }
    let me = users[0];
    for &u in &[users[1], users[2], users[3], users[5], users[7], users[11]] {
        app.act("follow", &[id(u)], Some(me)).unwrap();
    }
    let followed = [users[1], users[2], users[3], users[5], users[7], users[11]];
    let mut want: Vec<&(u64, u64, i64, String)> = posts
        .iter()
        .filter(|p| followed.contains(&p.1) && p.3 != "hidden")
        .collect();
    want.sort_by_key(|a| std::cmp::Reverse((a.2, a.0)));
    let want: Vec<u64> = want.iter().map(|p| p.0).collect();
    let (forward, backward) = walk(&app, "feed", &[], me);
    assert_eq!(forward, want);
    assert_eq!(backward, want);

    // Ordre croissant, borné par un paramètre.
    let mut up: Vec<&(u64, u64, i64, String)> = posts.iter().filter(|p| followed.contains(&p.1) && p.2 >= 40).collect();
    up.sort_by_key(|p| (p.2, p.0));
    let up: Vec<u64> = up.iter().map(|p| p.0).collect();
    let (forward, backward) = walk(&app, "feed_up", &[ts(40)], me);
    assert_eq!(forward, up);
    assert_eq!(backward, up);

    // Personne de suivi : une page vide, sans curseur.
    let v = &app.p.views[app.p.view("feed").unwrap()];
    let r = app.store.read().unwrap();
    let res = run_view(&app.p.schema, &r, v, &[], Some(users[4]), None, now()).unwrap();
    assert!(res.rows.is_empty() && res.next_cursor.is_none());
}

#[test]
fn a_merged_page_reads_one_index_entry_per_followed_account_and_the_page() {
    let app = app("merged-cost");
    let users: Vec<u64> = (0..301).map(|i| app.user(&format!("c{i}@x.io"))).collect();
    let me = users[0];
    for (k, &u) in users[1..].iter().enumerate() {
        for j in 0..20 {
            app.act("post", &[text("m"), ts((k * 20 + j) as i64)], Some(u)).unwrap();
        }
        app.act("follow", &[id(u)], Some(me)).unwrap();
    }
    let v = &app.p.views[app.p.view("feed").unwrap()];
    let r = app.store.read().unwrap();
    let res = run_view(&app.p.schema, &r, v, &[], Some(me), None, now()).unwrap();
    assert_eq!(res.rows.len(), 7);
    // 300 comptes suivis, 6 000 messages : la page lit les 300 lignes
    // d'abonnement et ses 7 (+1) messages, pas les 6 000.
    assert!(res.rows_read < 400, "rows read: {}", res.rows_read);
}
