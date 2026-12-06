//! Contrôle des écritures (E0305) : une action ne modifie que des lignes que
//! sa règle contrôle. Chaque contournement des rapports n° 5 et n° 6 du
//! testeur est ici un cas refusé ; chaque forme légitime reste admise sans
//! dérogation ; `unscoped (...)` est la seule issue pour une ligne sans
//! propriétaire.
//!
//! Situation des rapports : `b` possède des commandes, `c` est un autre
//! utilisateur connecté, qui ne doit pas pouvoir les écrire.

use lingot_check::report::{access, access_json, access_text};
use lingot_check::{SourceSet, check};
use lingot_syntax::Diagnostic;

const TOML: &str = "name = \"shop\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/shop.redb\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
table items (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  stock int not null default 0
);
table orders (
  id id primary key,
  buyer id not null references auth_user(id) on delete cascade,
  item_id id not null references items(id) on delete cascade,
  qty int not null default 1,
  status text not null default 'new'
);
table scratch (id id primary key, ref id not null);
table tags (id id primary key, owner id not null default session.user_id, order_id id not null);
table admins (id id primary key, user_id id not null references auth_user(id) on delete cascade, unique (user_id));
table counters (id id primary key, k text not null, n int not null default 0, unique (k));
table lists (id id primary key, name text not null);
table members (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role text not null default 'editor',
  unique (list_id, user_id)
);
table jobs (
  id id primary key,
  list_id id not null references lists(id) on delete cascade,
  title text not null
);
table password_resets (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  token text not null,
  unique (token)
);
predicate owns_order(id id) as
  exists (select 1 from orders o where o.id = :id and o.buyer = session.user_id);
predicate is_admin() as
  exists (select 1 from admins a where a.user_id = session.user_id);
predicate can_edit(list_id id) as
  exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id);
predicate owns_list(list_id id) as
  exists (select 1 from members m where m.list_id = :list_id and m.user_id = session.user_id and m.role = 'owner');
page \"/login\" () render \"login.html\";
";

fn diags(extra: &str) -> Vec<Diagnostic> {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(
            !e.fix.is_empty() && !e.message.is_empty() && e.line > 0 && e.column > 0,
            "{e:?}"
        );
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors
}

fn codes(extra: &str) -> Vec<&'static str> {
    diags(extra).iter().map(|e| e.code).collect()
}

/// Action `p(id id)` de corps et de règle donnés.
fn p(body: &str, policy: &str) -> String {
    format!("action p(id id) as begin {body} end; policy p: {policy};")
}

fn refused(source: &str) {
    assert_eq!(codes(source), ["E0305"], "{source}");
}

fn admitted(source: &str) {
    let errs = diags(source);
    assert!(errs.is_empty(), "{source}\n{errs:#?}");
}

const PAY: &str = "update orders set status = 'paid' where id = :id";

// ---- Rapport n° 5 ----

#[test]
fn report_5_bypasses_are_refused() {
    // a. Blanchiment d'un paramètre par `returning` d'une autre colonne.
    refused(&p(
        "let t = insert into scratch (ref) values (:id) returning ref;
         update orders set status = 'cancelled' where id = :t;",
        "authenticated",
    ));
    // b. La session citée sans égalité qui restreigne la ligne.
    for cond in [
        "session.user_id is not null",
        "(buyer = session.user_id or 1 = 1)",
        "buyer <> session.user_id",
        "session.user_id = session.user_id",
        "buyer = coalesce(buyer, session.user_id)",
        "not (buyer = session.user_id)",
        "(session.user_id is null or buyer = session.user_id)",
    ] {
        refused(&p(&format!("{PAY} and {cond};"), "authenticated"));
        refused(&p(
            &format!("delete from orders where id = :id and {cond};"),
            "authenticated",
        ));
    }
    // c. Une règle qui cite le paramètre sans le lier à une table.
    refused(&p(
        &format!("{PAY};"),
        ":id is not null and session.user_id is not null",
    ));
    // Déjà refusés, toujours refusés.
    refused(&p(
        "let t = select o.id from orders o where o.id = :id; update orders set status = 'paid' where id = :t;",
        "authenticated",
    ));
    refused(&p(
        "update orders set status = 'paid' where id = coalesce(:id, :id);",
        "authenticated",
    ));
}

// ---- Rapport n° 6 ----

#[test]
fn report_6_a_exists_unrelated_to_the_written_row() {
    for cond in [
        // Toujours vrai.
        "exists (select 1 from auth_user u where u.id = session.user_id)",
        // Vrai dès que l'utilisateur a une commande.
        "exists (select 1 from orders o where o.buyer = session.user_id)",
        // L'égalité avec la session dans un `exists` imbriqué sans corrélation.
        "exists (select 1 from orders o where o.id = orders.id
                 and exists (select 1 from auth_user u where u.id = session.user_id))",
    ] {
        refused(&p(&format!("{PAY} and {cond};"), "authenticated"));
    }
}

#[test]
fn report_6_b_policy_compares_the_parameter_to_the_wrong_column() {
    for policy in [
        // Aucune appartenance.
        "exists (select 1 from orders o where o.id = :id) and session.user_id is not null",
        // Autre table.
        "exists (select 1 from auth_user u where u.id = :id) and session.user_id is not null",
        // Autre table : l'article de l'utilisateur, la commande d'un autre.
        "exists (select 1 from items i where i.id = :id and i.owner = session.user_id)",
        // Autre colonne : l'article commandé, pas la commande.
        "exists (select 1 from orders o where o.item_id = :id and o.buyer = session.user_id)",
        // Égalité sous un `or`.
        "exists (select 1 from orders o where o.buyer = session.user_id and (o.id = :id or o.qty > 0))",
    ] {
        refused(&p(&format!("{PAY};"), policy));
    }
}

/// L'erreur honnête du rapport : un `id` est un `id`, quelle que soit la
/// table. Le message nomme les deux tables.
#[test]
fn the_message_names_both_tables_when_the_domains_differ() {
    let errs = diags(&p(
        &format!("{PAY};"),
        "exists (select 1 from items i where i.id = :id and i.owner = session.user_id)",
    ));
    assert_eq!(errs.len(), 1, "{errs:#?}");
    let m = &errs[0].message;
    assert!(
        m.contains("the policy checks `:id` against `items.id`, a row of `items`")
            && m.contains("the action uses `:id` as `orders.id`, a row of `orders`"),
        "{m}"
    );
    let errs = diags(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o where o.item_id = :id and o.buyer = session.user_id)",
    ));
    let m = &errs[0].message;
    assert!(
        m.contains("against `orders.item_id`, a row of `items`") && m.contains("as `orders.id`, a row of `orders`"),
        "{m}"
    );
}

#[test]
fn report_6_c_parameter_that_names_no_row() {
    refused(
        "action p8(n int) as begin let k = update orders set status = 'paid' where qty = :n; return :k as touched; end;
         policy p8: exists (select 1 from orders o where o.qty = :n and o.buyer = session.user_id);",
    );
}

#[test]
fn report_6_d_created_row_of_another_table() {
    let source = p(
        "let x = insert into scratch (ref) values (:id) returning id;
         update orders set status = 'paid' where id = :x;",
        "authenticated",
    );
    refused(&source);
    let m = &diags(&source)[0].message;
    assert!(
        m.contains("`:x` is the `id` of the row inserted into `scratch`, not of a row of `orders`"),
        "{m}"
    );
}

#[test]
fn report_6_e_or_branch_that_is_always_true() {
    refused(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o where o.id = :id and o.buyer = session.user_id) or session.user_id is not null",
    ));
    refused(&p(
        &format!("{PAY};"),
        "owns_order(:id) or exists (select 1 from auth_user u where u.id = session.user_id)",
    ));
}

#[test]
fn report_6_f_public_follows_the_same_rule() {
    refused("action p9(id id) as begin update orders set status = 'paid' where id = :id; end; policy p9: public;");
    refused("action p9(id id) as begin delete from orders where id = :id; end; policy p9: public;");
    // La ligne créée par l'action reste écrite sans dérogation.
    admitted(
        "action p9(item_id id) as begin
           let x = insert into scratch (ref) values (:item_id) returning id;
           update scratch set ref = :x where id = :x;
         end; policy p9: public;",
    );
}

/// Cas g du rapport n° 6 : une table que l'utilisateur remplit lui-même a la
/// forme exacte d'une table de membres. Seul le contrôle des insertions dans
/// `tags` les distinguerait, et le compilateur ne le voit pas : le cas est
/// indécidable et reste admis. E0305 attrape l'écriture dont la ligne n'est
/// liée à personne, pas l'application qui laisse chacun s'inscrire où il veut.
#[test]
fn report_6_g_self_filled_table_is_undecidable_and_admitted() {
    // `tags.order_id` n'a pas de `references` : il ne dit pas ce qu'il
    // désigne, et ne relie donc rien (rapport n° 7).
    refused(&p(
        &format!("{PAY} and exists (select 1 from tags t where t.order_id = orders.id and t.owner = session.user_id);"),
        "authenticated",
    ));
    // Avec des clés étrangères, c'est la forme exacte d'une table de membres :
    // indécidable, admis.
    admitted(&p(
        "update jobs set title = 'x' where id = :id and exists (select 1 from members m where m.list_id = jobs.list_id and m.user_id = session.user_id);",
        "authenticated",
    ));
}

#[test]
fn report_6_forms_already_refused_stay_refused() {
    for cond in [
        "buyer = buyer",
        "id = id",
        "(buyer = session.user_id) = true",
        "not exists (select 1 from orders o where o.id = orders.id and o.buyer <> session.user_id)",
        "exists (select 1 from orders o where o.id = orders.id and (o.buyer = session.user_id or o.qty > 0))",
        "(buyer = session.user_id or true)",
    ] {
        refused(&p(&format!("{PAY} and {cond};"), "authenticated"));
    }
    // Une règle négative, une règle en inégalité.
    refused(&p(
        &format!("{PAY};"),
        "not exists (select 1 from orders o where o.id = :id and o.buyer <> session.user_id)",
    ));
    refused(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o where o.id >= :id and o.buyer = session.user_id)",
    ));
}

// ---- Formes légitimes, sans dérogation ----

#[test]
fn legitimate_writes_need_no_exemption() {
    // Égalité propriétaire directe.
    admitted(&p(&format!("{PAY} and buyer = session.user_id;"), "authenticated"));
    admitted(&p(
        "delete from orders where buyer = session.user_id and id = :id;",
        "authenticated",
    ));
    // `exists` corrélé : le vendeur écrit les commandes de son article.
    admitted(&p(
        &format!("{PAY} and exists (select 1 from items i where i.id = orders.item_id and i.owner = session.user_id);"),
        "authenticated",
    ));
    // `exists` corrélé de type membres.
    admitted(
        "action a(job_id id) as begin
           delete from jobs where id = :job_id
             and exists (select 1 from members m where m.list_id = jobs.list_id and m.user_id = session.user_id);
         end; policy a: authenticated;",
    );
    // Les deux exemples de la spécification : un prédicat appelé sur une
    // colonne de la ligne, et le même prédicat dans la règle.
    admitted(
        "action a(job_id id) as begin delete from jobs where id = :job_id and can_edit(list_id); end;
         policy a: authenticated;",
    );
    admitted(
        "action a(list_id id) as begin delete from jobs where list_id = :list_id; end; policy a: can_edit(:list_id);",
    );
    refused("action a(list_id id) as begin delete from jobs where id = :list_id; end; policy a: can_edit(:list_id);");
    // Paramètre contrôlé par un prédicat sur la même table.
    admitted(&p(&format!("{PAY};"), "owns_order(:id)"));
    // Paramètre contrôlé par une table de membres dont la colonne référence
    // la même table que la colonne écrite.
    admitted(
        "action a(list_id id, job_id id) as begin
           delete from jobs where list_id = :list_id and id = :job_id;
         end; policy a: can_edit(:list_id);",
    );
    // Le vendeur désigné par la règle écrit les commandes de son article.
    admitted(
        "action a(item_id id) as begin update orders set status = 'shipped' where item_id = :item_id; end;
         policy a: exists (select 1 from items i where i.id = :item_id and i.owner = session.user_id);",
    );
    // Ligne créée par l'action.
    admitted(
        "action a(item_id id) as begin
           let x = insert into orders (buyer, item_id) values (session.user_id, :item_id) returning id;
           update orders set qty = 2 where id = :x;
         end; policy a: authenticated;",
    );
    // « Propriétaire ou administrateur » dans la règle : la branche de rôle
    // ne contrôle rien (rapport n° 7 : rien ne distingue un administrateur de
    // « quiconque a une commande »). L'action porte une dérogation.
    refused(&p(&format!("{PAY};"), "owns_order(:id) or is_admin()"));
    refused(&p(&format!("{PAY};"), "is_admin() or owns_order(:id)"));
    admitted(&p(
        &format!("{PAY};"),
        "owns_order(:id) or is_admin() unscoped (orders)",
    ));
    // Rapport n° 7, 1.1 : une branche qui contrôle un AUTRE paramètre, ou un
    // faux rôle, ne couvre pas l'écriture.
    refused(
        "action a(id id, t id) as begin update orders set status = 'paid' where id = :id; end; policy a: owns_order(:id) or owns_order(:t);",
    );
    refused(&p(
        &format!("{PAY};"),
        "owns_order(:id) or exists (select 1 from orders o where o.buyer = session.user_id)",
    ));
    // Chaque branche contrôle le paramètre : admis.
    admitted(&p(
        &format!("{PAY};"),
        "owns_order(:id) or exists (select 1 from orders o join items i on i.id = o.item_id where o.id = :id and i.owner = session.user_id)",
    ));
    // Ligne désignée par la règle, droit porté par une table liée : `exists`
    // imbriqué et corrélé (un prédicat appelé sur une colonne), ou jointure.
    admitted(
        "action a(member_id id) as begin delete from members where id = :member_id and role <> 'owner'; end;
         policy a: exists (select 1 from members x where x.id = :member_id and owns_list(x.list_id));",
    );
    admitted(
        "action a(member_id id) as begin delete from members where id = :member_id; end;
         policy a: exists (select 1 from members x join members m on m.list_id = x.list_id
                           where x.id = :member_id and m.user_id = session.user_id);",
    );
    // Sa propre ligne : supprimée puis recréée.
    admitted(
        "action a(order_id id) as begin
           delete from tags where owner = session.user_id and order_id = :order_id;
           insert into tags (order_id) values (:order_id);
         end; policy a: authenticated;",
    );
}

#[test]
fn set_password_follows_the_same_rule() {
    let set = |account: &str, policy: &str| {
        format!(
            "action a(uid id, password text) as begin auth_set_password({account}, :password); end; policy a: {policy};"
        )
    };
    admitted(&set("session.user_id", "authenticated"));
    admitted(&set(":uid", ":uid = session.user_id"));
    refused(&set(":uid", "session.user_id = :uid or is_admin()"));
    admitted(&set(
        ":uid",
        "session.user_id = :uid or is_admin() unscoped (auth_user)",
    ));
    // Rapport n° 7, 1.2 : un compte ne se contrôle que par l'identité. Une
    // table qui relie deux utilisateurs ne donne pas le compte de l'autre.
    refused(&set(
        ":uid",
        "exists (select 1 from admins a where a.user_id = :uid and a.user_id = session.user_id)",
    ));
    refused(&set(
        ":uid",
        "exists (select 1 from orders o where o.buyer = :uid and exists (select 1 from items i where i.id = o.item_id and i.owner = session.user_id))",
    ));
    refused(
        "action a(p id) as begin update orders set status = 'x' where buyer = :p; end;
         policy a: exists (select 1 from orders o where o.buyer = :p and exists (select 1 from items i where i.id = o.item_id and i.owner = session.user_id));",
    );
    refused(&set(":uid", "authenticated"));
    refused(&set(":uid", "public"));
    refused(&set(":uid", "is_admin()"));
    // Un `id` d'une autre table n'est pas un compte.
    refused(&set(":uid", "owns_order(:uid)"));
    // Le compte créé par l'action.
    admitted(
        "action a(email text, password text, second text) as begin
           let uid = auth_signup(:email, :password);
           auth_set_password(:uid, :second);
         end; policy a: public;",
    );
    // Trouvé par un jeton secret, sous `public` : dérogation nommée `auth_user`.
    let reset = |policy: &str| {
        format!(
            "action a(token text, password text) as begin
               let uid = select r.user_id from password_resets r where r.token = :token;
               delete from password_resets where user_id = :uid;
               auth_set_password(:uid, :password);
             end; policy a: {policy};"
        )
    };
    assert_eq!(codes(&reset("public")), ["E0305", "E0305"]);
    assert_eq!(codes(&reset("public unscoped (password_resets)")), ["E0305"]);
    admitted(&reset("public unscoped (password_resets, auth_user)"));
    let fix = &diags(&set(":uid", "public"))[0].fix;
    assert!(
        fix.contains("`policy a: public unscoped (auth_user);`") && fix.contains("lingot access"),
        "{fix}"
    );
}

// ---- Dérogation `unscoped` ----

#[test]
fn unscoped_exempts_named_tables_and_shows_in_access() {
    // Les écritures légitimes que le rapport n° 6 (1.2) voyait refusées.
    let source = "
        action buy(item_id id) as begin
          insert into orders (buyer, item_id) values (session.user_id, :item_id);
          update items set stock = stock - 1 where id = :item_id;
        end;
        policy buy: authenticated unscoped (items);
        action hit(k text) as begin update counters set n = n + 1 where k = :k; end;
        policy hit: public unscoped (counters);
        action moderate(id id) as begin
          update orders set status = 'hidden' where id = :id;
          delete from tags where order_id = :id;
        end;
        policy moderate: is_admin() unscoped (orders, tags);
        action pay(id id) as begin update orders set status = 'paid' where id = :id and buyer = session.user_id; end;
        policy pay: authenticated;";
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{source}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let prog = res.program.unwrap();
    // Le texte de la règle porte la dérogation, partout où il est rendu.
    let text_of = |n: &str| prog.actions[prog.action(n).unwrap()].policy_text.clone();
    assert_eq!(text_of("buy"), "authenticated unscoped (items)");
    assert_eq!(text_of("moderate"), "is_admin() unscoped (orders, tags)");
    assert_eq!(text_of("pay"), "authenticated");
    let entries = access(&prog);
    let unscoped_of = |n: &str| entries.iter().find(|e| e.name == n).unwrap().unscoped.clone();
    assert_eq!(unscoped_of("buy"), ["items"]);
    assert_eq!(unscoped_of("moderate"), ["orders", "tags"]);
    assert!(unscoped_of("pay").is_empty());
    let text = access_text(&prog);
    assert!(
        text.contains("action buy\n  policy: authenticated unscoped (items)\n  writes: items, orders\n  unscoped: items (writes exempt from the per-user check)\n"),
        "{text}"
    );
    assert!(
        !text.contains("action pay\n  policy: authenticated\n  writes: orders\n  unscoped"),
        "{text}"
    );
    let json = access_json(&prog);
    assert!(
        json.contains("\"name\":\"hit\",\"kind\":\"action\",\"policy\":\"public unscoped (counters)\",\"reads\":[],\"writes\":[\"counters\"],\"unscoped\":[\"counters\"],\"routes\":"),
        "{json}"
    );
    assert!(
        json.contains(
            "\"name\":\"pay\",\"kind\":\"action\",\"policy\":\"authenticated\",\"reads\":[],\"writes\":[\"orders\"],\"routes\":"
        ),
        "{json}"
    );
}

#[test]
fn unscoped_is_never_a_precaution() {
    let one = |source: &str, needle: &str| {
        let errs = diags(source);
        assert_eq!(errs.len(), 1, "{source}\n{errs:#?}");
        assert!(
            errs[0].code == "E0305" && (errs[0].message.contains(needle) || errs[0].fix.contains(needle)),
            "{needle}\n{errs:#?}"
        );
    };
    // Écriture déjà couverte.
    one(
        &p(
            &format!("{PAY} and buyer = session.user_id;"),
            "authenticated unscoped (orders)",
        ),
        "remove it from `unscoped`",
    );
    one(
        &p(&format!("{PAY};"), "owns_order(:id) unscoped (orders)"),
        "remove it from `unscoped`",
    );
    // Table que l'action n'écrit pas par `update` ou `delete`.
    one(
        &p(&format!("{PAY};"), "authenticated unscoped (orders, items)"),
        "`unscoped` names `items`",
    );
    one(
        &p(
            "insert into scratch (ref) values (:id);",
            "authenticated unscoped (scratch)",
        ),
        "remove it from `unscoped`",
    );
    one(
        &p(&format!("{PAY};"), "authenticated unscoped (orders, orders)"),
        "twice",
    );
    // Une dérogation ne couvre que les tables nommées.
    one(
        &p(
            &format!("{PAY}; delete from tags where order_id = :id;"),
            "authenticated unscoped (orders)",
        ),
        "deletes rows of `tags`",
    );
    // Ni pour une vue, ni pour `operator`.
    one(
        "view v(id id) as select o.id from orders o where o.id = :id limit 1; policy v: authenticated unscoped (orders);",
        "a view writes nothing",
    );
    one(&p(&format!("{PAY};"), "operator unscoped (orders)"), "is `operator`");
    // `operator` reste dispensé du contrôle.
    admitted(&p(&format!("{PAY};"), "operator"));
    // Table inconnue, forme fautive.
    assert_eq!(
        codes(&p(&format!("{PAY};"), "authenticated unscoped (nope)")),
        ["E0201"]
    );
    assert_eq!(codes(&p(&format!("{PAY};"), "authenticated unscoped ()")), ["E0101"]);
    assert_eq!(
        codes(&p(&format!("{PAY};"), "authenticated unscoped orders")),
        ["E0101"]
    );
}

// ---- Corrections proposées ----

#[test]
fn the_fix_guides_to_the_right_form() {
    let fix_of = |source: &str| {
        let errs = diags(source);
        assert_eq!(errs.len(), 1, "{source}\n{errs:#?}");
        assert_eq!(errs[0].code, "E0305");
        errs[0].fix.clone()
    };
    // (1) colonne propriétaire, (2) règle sur le paramètre, (3) dérogation.
    let fix = fix_of(&p(&format!("{PAY};"), "authenticated"));
    assert!(
        fix.contains("add `and buyer = session.user_id` to the `where`"),
        "{fix}"
    );
    assert!(
        fix.contains("`policy p: exists (select 1 from orders x where x.id = :id and x.buyer = session.user_id);`"),
        "{fix}"
    );
    assert!(
        fix.contains("`policy p: authenticated unscoped (orders);`") && fix.contains("lingot access"),
        "{fix}"
    );
    // Sans colonne propriétaire : la table référencée si elle en a une.
    let fix = fix_of(
        "action a(order_id id) as begin delete from tags where order_id = :order_id; end; policy a: authenticated;",
    );
    assert!(fix.contains("add `and owner = session.user_id`"), "{fix}");
    // Ni propriétaire, ni table référencée qui en ait : une table de membres.
    let fix = fix_of(
        "action a(list_id id) as begin delete from jobs where list_id = :list_id; end; policy a: authenticated;",
    );
    assert!(!fix.contains("session.user_id` to the `where`"), "{fix}");
    assert!(
        fix.contains("through a table of members whose column references `lists(id)`")
            && fix.contains("m.<lists_id> = :list_id"),
        "{fix}"
    );
    assert!(fix.contains("`policy a: authenticated unscoped (jobs);`"), "{fix}");
    // Ligne sans propriétaire, désignée par autre chose qu'une clé.
    let fix =
        fix_of("action a(k text) as begin update counters set n = n + 1 where k = :k; end; policy a: authenticated;");
    assert!(
        fix.contains("not tied to the user") && fix.contains("unscoped (counters)"),
        "{fix}"
    );
    // La dérogation proposée garde celles déjà écrites.
    let fix = fix_of(&p(
        &format!("{PAY}; delete from tags where order_id = :id;"),
        "is_admin() unscoped (orders)",
    ));
    assert!(fix.contains("`policy p: is_admin() unscoped (orders, tags);`"), "{fix}");
}

// ---- Tentatives de contournement de la règle elle-même ----

#[test]
fn attempts_against_the_rule() {
    // 1. `left join` dans l'`exists` : sa condition `on` ne retire aucune
    //    ligne, l'égalité avec la session n'y compte pas.
    refused(&p(
        &format!(
            "{PAY} and exists (select 1 from orders o left join tags t on t.order_id = o.id and t.owner = session.user_id
                               where o.id = orders.id);"
        ),
        "authenticated",
    ));
    refused(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o left join tags t on t.order_id = o.id and t.owner = session.user_id where o.id = :id)",
    ));
    // 2. Corrélation sur une colonne qui ne désigne pas une ligne : toutes
    //    les commandes de même quantité que l'une des miennes.
    refused(&p(
        &format!("{PAY} and exists (select 1 from orders o where o.qty = orders.qty and o.buyer = session.user_id);"),
        "authenticated",
    ));
    // 3. Jointure sans lien dans l'`exists` : l'égalité avec la session porte
    //    sur une table que rien ne relie à la ligne.
    refused(&p(
        &format!(
            "{PAY} and exists (select 1 from orders o join auth_user u on u.id = session.user_id where o.id = orders.id);"
        ),
        "authenticated",
    ));
    refused(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o join auth_user u on u.id = session.user_id where o.id = :id)",
    ));
    refused(&p(
        &format!("{PAY};"),
        "exists (select 1 from orders o join orders mine on mine.qty = o.qty where o.id = :id and mine.buyer = session.user_id)",
    ));
    // 4. `session.user_id` comparé à une colonne qui ne porte pas un compte.
    refused(&p(&format!("{PAY} and item_id = session.user_id;"), "authenticated"));
    refused(&p(&format!("{PAY} and id = session.user_id;"), "authenticated"));
    refused(&p(
        &format!("{PAY} and exists (select 1 from auth_user u where u.id = session.user_id and u.id = orders.id);"),
        "authenticated",
    ));
    // 5. Prendre la ligne d'autrui en changeant sa colonne propriétaire :
    //    refusé. Donner sa propre ligne : admis, c'est la sienne.
    refused(&p(
        "update orders set buyer = session.user_id where id = :id;",
        "authenticated",
    ));
    admitted(
        "action give(id id, to_user id) as begin
           update orders set buyer = :to_user where id = :id and buyer = session.user_id;
         end; policy give: authenticated;",
    );
    // 6. Déplacer la ligne d'autrui dans une liste que je contrôle.
    refused(
        "action a(list_id id, job_id id) as begin update jobs set list_id = :list_id where id = :job_id; end;
         policy a: can_edit(:list_id);",
    );
    // 7. Un `or` dont toutes les branches sont des contrôles de rôle ne
    //    contrôle aucun paramètre.
    refused(&p(&format!("{PAY};"), "is_admin() or is_admin()"));
    //    Un rôle dans le `where` ne lie pas la ligne non plus, même corrélé
    //    par deux numéros sans rapport : l'administrateur seul s'écrit
    //    `policy p: is_admin() unscoped (orders);`.
    refused(&p(
        &format!("{PAY} and exists (select 1 from admins a where a.user_id = session.user_id);"),
        "authenticated",
    ));
    refused(&p(
        &format!("{PAY} and exists (select 1 from admins a where a.user_id = session.user_id and a.id = orders.id);"),
        "authenticated",
    ));
    refused(&p(&format!("{PAY};"), "is_admin()"));
    // 8. `insert ... select` et `on conflict` : une insertion n'écrase rien,
    //    `on conflict do update` n'existe pas.
    assert_eq!(
        codes(
            "action a(item_id id) as begin
               insert into orders (buyer, item_id) values (session.user_id, :item_id) on conflict do update set qty = 9;
             end; policy a: authenticated;"
        ),
        ["E0110"]
    );
    // 9. Même domaine, autre ligne : toutes les commandes d'un article que
    //    j'ai commandé. Même forme qu'une table de membres (cas g) :
    //    indécidable, admis.
    admitted(&p(
        &format!(
            "{PAY} and exists (select 1 from orders o where o.item_id = orders.item_id and o.buyer = session.user_id);"
        ),
        "authenticated",
    ));
}
