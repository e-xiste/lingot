//! Agrégat sur un intervalle d'index non borné (15 décembre 2026) : l'index
//! du parcours prend à sa suite les colonnes de largeur fixe que la vue lit,
//! aucune ligne n'est chargée, et un agrégat écrit deux fois n'est calculé
//! qu'une fois. Les valeurs rendues sont celles d'un calcul fait à la main.
//!
//! Depuis le 20 décembre 2026 (issue #29), ces agrégats lisent un index
//! compté : une entrée par valeur distincte de (state, day, cents, rebate),
//! qui pèse son nombre de lignes. L'index couvrant ne reste demandé que pour
//! un agrégat que l'index compté ne sert pas.

use lingot_check::ir::*;
use lingot_check::{SourceSet, check};
use lingot_store::Store;

const TOML: &str = "name = \"agg\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/f.redb\"\n[operator]\ntoken_env = \"OPERATOR_TOKEN\"\nheader = \"X-Operator-Token\"\n";

const SOURCE: &str = "
enum state ('open', 'paid', 'void');
table sales (
  id id primary key,
  day date not null,
  state state not null default 'open',
  cents int not null,
  rebate int,
  label text not null
);
page \"/login\" () render \"login.html\";

action add(day date, state state, cents int, rebate int = null, label text) as begin
  insert into sales (day, state, cents, rebate, label) values (:day, :state, :cents, :rebate, :label);
end;
policy add: operator;

-- Une moyenne écrite à la main répète `count(*)` et `sum` : six agrégats
-- distincts, pas huit.
view totals(from date, to date) returns one as
  select count(*) as n, coalesce(sum(s.cents), 0) as cents, coalesce(sum(s.rebate), 0) as rebates,
    count(s.rebate) as with_rebate,
    case when count(*) = 0 then 0 else sum(s.cents) / count(*) end as average,
    min(s.cents) as low, max(s.cents) as high
  from sales s
  where s.state = 'paid' and s.day >= :from and s.day < :to;
policy totals: operator;

-- Groupée : la colonne du groupe et celle de la somme viennent de l'index.
view by_day(from date, to date) as
  select s.day, count(*) as n, sum(s.cents) as cents
  from sales s
  where s.state = 'paid' and s.day >= :from and s.day < :to
  group by s.day order by s.day limit 1000;
policy by_day: operator;

-- Une colonne `text` lue : pas d'index couvrant, la ligne est chargée.
view longest(from date, to date) returns one as
  select max(length(s.label)) as n from sales s
  where s.state = 'paid' and s.day >= :from and s.day < :to;
policy longest: operator;
";

const NOW: i64 = 1_800_000_000_000_000;

fn program() -> Program {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

#[test]
fn an_unbounded_aggregate_gets_a_covering_index_and_distinct_aggregates() {
    let p = program();
    let sales = &p.schema.tables[p.schema.table("sales").unwrap()];
    let lead = |name: &str| {
        let v = &p.views[p.view(name).unwrap()];
        let st = &v.query.steps[v.query.lead()];
        let Access::Range { index, .. } = &st.access else {
            panic!("{:?}", st.access)
        };
        let ix = if st.counted {
            &sales.counts[*index]
        } else {
            &sales.indexes[*index]
        };
        (ix.name.clone(), st.index_only, v.query.aggs.len())
    };
    assert_eq!(lead("totals"), ("n(state+day+cents+rebate)".to_string(), true, 6));
    // La vue groupée lit moins de colonnes : son propre index compté, plus
    // étroit (rapport n° 76, M2 : pas l'index plus large de la vue sœur).
    assert_eq!(lead("by_day"), ("n(state+day+cents)".to_string(), true, 2));
    // Une colonne `text` : l'index du parcours, sans plus, et la ligne.
    let (name, index_only, _) = lead("longest");
    assert!(!index_only && !name.contains("label"), "{name}");
    // Un seul index de préfixe (`state`, `day`), celui du parcours : l'index
    // compté remplace l'index couvrant, il ne s'y ajoute pas.
    let same: Vec<&str> = sales
        .indexes
        .iter()
        .map(|i| i.name.as_str())
        .filter(|n| n.starts_with("state+day"))
        .collect();
    assert_eq!(same, ["state+day"]);
    assert_eq!(sales.counts.len(), 2);
    // La première passe seule remplit `tail`.
    for v in &p.views {
        assert!(v.query.steps.iter().all(|s| s.tail.is_empty()), "{}", v.name);
    }
}

#[test]
fn the_values_are_those_of_the_rows() {
    let p = program();
    let dir = std::env::temp_dir().join(format!("lingot-exec-cover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::open(&dir.join("db.redb"), &p.schema.trees, 16 << 20).unwrap();
    let add = &p.actions[p.action("add").unwrap()];
    // Suite fixe : jours 20000..20060, états tournants, remise une fois sur trois.
    let mut rows = Vec::new();
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for i in 0..4000i64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let day = 20000 + (seed % 60) as i32;
        let state = (seed >> 8) % 3;
        let cents = ((seed >> 16) % 100_000) as i64 - 500;
        let rebate = (i % 3 == 0).then_some(((seed >> 40) % 900) as i64);
        rows.push((day, state as u8, cents, rebate));
    }
    store
        .write(true, |w| {
            for (n, (day, state, cents, rebate)) in rows.iter().enumerate() {
                lingot_exec::run_action_operator(
                    &p.schema,
                    w,
                    add,
                    vec![
                        Value::Date(*day),
                        Value::Enum(*state),
                        Value::Int(*cents),
                        rebate.map_or(Value::Null, Value::Int),
                        Value::text(&format!("vente {n}")),
                    ],
                    NOW,
                    NOW,
                )?;
            }
            Ok::<(), lingot_exec::ExecError>(())
        })
        .unwrap();
    let r = store.read().unwrap();
    let run = |name: &str, from: i32, to: i32| {
        let v = &p.views[p.view(name).unwrap()];
        lingot_exec::run_view_operator(&p.schema, &r, v, &[Value::Date(from), Value::Date(to)], None, NOW)
            .unwrap()
            .rows
    };
    for (from, to) in [
        (20000, 20060),
        (20010, 20011),
        (20059, 20100),
        (19000, 19500),
        (20030, 20030),
    ] {
        let kept: Vec<_> = rows.iter().filter(|r| r.1 == 1 && r.0 >= from && r.0 < to).collect();
        let n = kept.len() as i64;
        let cents: i64 = kept.iter().map(|r| r.2).sum();
        let rebates: i64 = kept.iter().filter_map(|r| r.3).sum();
        let with_rebate = kept.iter().filter(|r| r.3.is_some()).count() as i64;
        let opt = |v: Option<i64>| v.map_or(Value::Null, Value::Int);
        let expected = vec![
            Value::Int(n),
            Value::Int(cents),
            Value::Int(rebates),
            Value::Int(with_rebate),
            Value::Int(if n == 0 { 0 } else { cents.div_euclid(n) }),
            opt(kept.iter().map(|r| r.2).min()),
            opt(kept.iter().map(|r| r.2).max()),
        ];
        assert_eq!(run("totals", from, to), [expected], "{from}..{to}");
        let mut days: Vec<i32> = kept.iter().map(|r| r.0).collect();
        days.sort_unstable();
        days.dedup();
        let grouped: Vec<Vec<Value>> = days
            .iter()
            .map(|d| {
                let of: Vec<_> = kept.iter().filter(|r| r.0 == *d).collect();
                vec![
                    Value::Date(*d),
                    Value::Int(of.len() as i64),
                    Value::Int(of.iter().map(|r| r.2).sum()),
                ]
            })
            .collect();
        assert_eq!(run("by_day", from, to), grouped, "{from}..{to}");
    }
    drop(r);
    let _ = std::fs::remove_dir_all(&dir);
}
