//! Page fusionnée sous une recherche par sous-chaîne (retours de Notes
//! v0.2, 28 décembre 2026) : `lingot explain` annonçait la présélection par
//! trigrammes de la table menée, l'exécution parcourait chaque intervalle en
//! entier. Les pages, à l'endroit puis à rebours, sont comparées à un calcul
//! naïf ; un mot absent ou rare ne lit que ses candidats.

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

-- La vue globale fait exister l'index de trigrammes de `posts.body`.
view everywhere(q text) as
  select p.id from posts p where contains(p.body, :q) order by p.id limit 10 scan (posts);
policy everywhere: authenticated;

view feed_search(q text) as
  select p.id
  from follows f
  join posts p on p.author_id = f.followee_id
  where f.follower_id = session.user_id and contains(p.body, :q)
  order by p.created_at desc, p.id desc
  page 7;
policy feed_search: authenticated;

view feed_all(q text) as
  select p.id
  from follows f
  join posts p on p.author_id = f.followee_id
  where f.follower_id = session.user_id and contains_all(p.body, :q)
  order by p.created_at, p.id
  page 7;
policy feed_all: authenticated;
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
fn a_merged_page_under_a_rare_word_reads_only_its_candidates() {
    let app = app("merged-search");
    let users: Vec<u64> = (0..12).map(|i| app.user(&format!("u{i}@x.io"))).collect();
    let mut posts: Vec<(u64, u64, i64, String)> = Vec::new();
    for n in 0..600u64 {
        let author = users[(n as usize * 7) % 12];
        let sec = ((n * 7919) % 97) as i64;
        let body = if n % 23 == 0 {
            format!("a needle n{n} here")
        } else {
            format!("plain m{n}")
        };
        let id = match app.act("post", &[text(&body), ts(sec)], Some(author)).unwrap()[0] {
            Value::Id(i) => i,
            ref v => panic!("{v:?}"),
        };
        posts.push((id, author, sec, body));
    }
    let me = users[0];
    let followed = [users[1], users[2], users[3], users[5], users[7], users[11]];
    for &u in &followed {
        app.act("follow", &[id(u)], Some(me)).unwrap();
    }
    let v = &app.p.views[app.p.view("feed_search").unwrap()];
    assert!(
        v.query.steps[1].prefilter.is_some(),
        "the joined posts must be preselected"
    );

    // Un mot rare : les pages, dans les deux sens, sont celles du calcul naïf.
    let mut want: Vec<&(u64, u64, i64, String)> = posts
        .iter()
        .filter(|p| followed.contains(&p.1) && p.3.contains("needle"))
        .collect();
    want.sort_by_key(|a| std::cmp::Reverse((a.2, a.0)));
    let want: Vec<u64> = want.iter().map(|p| p.0).collect();
    assert!(want.len() > 7, "several pages: {}", want.len());
    let (forward, backward) = walk(&app, "feed_search", &[text("needle")], me);
    assert_eq!(forward, want);
    assert_eq!(backward, want);

    // `contains_all`, ordre croissant : deux mots, l'intersection.
    let mut all: Vec<&(u64, u64, i64, String)> = posts
        .iter()
        .filter(|p| followed.contains(&p.1) && p.3.contains("needle") && p.3.contains("here"))
        .collect();
    all.sort_by_key(|p| (p.2, p.0));
    let all: Vec<u64> = all.iter().map(|p| p.0).collect();
    let (forward, backward) = walk(&app, "feed_all", &[text("needle here")], me);
    assert_eq!(forward, all);
    assert_eq!(backward, all);

    // Un mot fréquent ne borne rien : le parcours d'avant, même résultat.
    let mut plain: Vec<&(u64, u64, i64, String)> = posts
        .iter()
        .filter(|p| followed.contains(&p.1) && p.3.contains("plain"))
        .collect();
    plain.sort_by_key(|a| std::cmp::Reverse((a.2, a.0)));
    let plain: Vec<u64> = plain.iter().map(|p| p.0).collect();
    let (forward, _) = walk(&app, "feed_search", &[text("plain")], me);
    assert_eq!(forward, plain);

    // Un mot absent : aucune ligne de `posts` lue, seulement les six
    // abonnements (avant : les 300 messages des comptes suivis).
    let r = app.store.read().unwrap();
    let res = run_view(&app.p.schema, &r, v, &[text("absent")], Some(me), None, now()).unwrap();
    assert!(res.rows.is_empty() && res.next_cursor.is_none());
    assert!(res.rows_read < 20, "rows read: {}", res.rows_read);
    // Un mot rare : ses candidats (26 messages, tous comptes confondus), pas
    // les 300 messages des comptes suivis.
    let res = run_view(&app.p.schema, &r, v, &[text("needle")], Some(me), None, now()).unwrap();
    assert_eq!(res.rows.len(), 7);
    assert!(res.rows_read < 60, "rows read: {}", res.rows_read);
}
