//! Recettes `modules-client` et `carte` (10 décembre 2026) : leurs blocs,
//! posés dans une application minimale, passent la vérification.

use lingot_check::{SourceSet, check};
use lingot_mcp::resources;

/// Les blocs d'une recette, par langue.
fn blocks(text: &str, lang: &str) -> Vec<String> {
    let open = format!("```{lang}\n");
    text.split(&open)
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0.to_string()))
        .collect()
}

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body><h1>Shop</h1>{{> content}}</body></html>";

#[test]
fn the_client_module_recipe_compiles() {
    let text = resources::read("lingot://recettes/modules-client").unwrap();
    let (js, html) = (blocks(&text, "js"), blocks(&text, "html"));
    assert_eq!((js.len(), html.len()), (1, 1));
    let source = "table sales (id id primary key, total int not null);
view sales() as select s.id, s.total from sales s order by s.id desc limit 50 scan (sales);
policy sales: public;
action add_sale(total int) as begin insert into sales (total) values (:total); end;
policy add_sale: public;
page \"/\" () load sales = sales() render \"home.html\" layout \"base.html\";";
    let res = check(&SourceSet {
        toml: Some("name = \"shop\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/s.redb\"\n".into()),
        files: vec![("app.lingot".into(), source.into())],
        templates: vec![("base.html".into(), BASE.into()), ("home.html".into(), html[0].clone())],
        client: vec![("chart.js".into(), js[0].clone().into_bytes())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(p.client.unwrap().modules[0].name, "chart");
}

#[test]
fn the_map_recipe_compiles() {
    let text = resources::read("lingot://recettes/carte").unwrap();
    let (toml, sql, html) = (blocks(&text, "toml"), blocks(&text, "sql"), blocks(&text, "html"));
    assert_eq!((toml.len(), sql.len(), html.len()), (1, 1, 1));
    let source = format!(
        "table spots (id id primary key, name text not null, lat decimal(6) not null, lon decimal(6) not null);\n{}",
        sql[0].replace("render \"map.html\"", "render \"map.html\" layout \"base.html\"")
    );
    let res = check(&SourceSet {
        toml: Some(format!(
            "name = \"shop\"\n[auth]\nlogin_page = \"/map\"\n[data]\npath = \"data/s.redb\"\n{}\n",
            toml[0]
        )),
        files: vec![("app.lingot".into(), source)],
        templates: vec![("base.html".into(), BASE.into()), ("map.html".into(), html[0].clone())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(p.page_js[0].libraries, ["leaflet"]);
    // Le budget que donne la recette porte la page.
    let ui = p.config.ui.as_ref().unwrap();
    assert!(p.page_js[0].bytes < ui.max_js_bytes && p.page_js[0].gzip_bytes < ui.max_js_gzip_bytes);
}
