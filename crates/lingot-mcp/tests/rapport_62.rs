//! Rapport du testeur n° 62 (11 décembre 2026), côté serveur MCP.

use lingot_mcp::ui::{class_tool, icon_tool};

/// m12 : un nom vide ne juge rien ; `{"ok":true}` le laissait croire.
#[test]
fn m12_an_empty_name_is_not_a_known_icon() {
    for empty in ["", " ", ", ,", "\n"] {
        let e = icon_tool(empty).expect_err("no name, no verdict");
        assert!(
            e.contains("holds no icon name") && e.contains("`heart trash comment`"),
            "{e}"
        );
    }
    assert_eq!(icon_tool("heart").as_deref(), Ok("{\"ok\":true}"));
    let e = class_tool("  ", true).expect_err("no class, no verdict");
    assert!(e.contains("holds no class"), "{e}");
    assert_eq!(class_tool("flex", true).as_deref(), Ok("{\"ok\":true}"));
}

/// m12 : ce que la documentation dit de `let n = insert ... do update`.
#[test]
fn m12_the_upsert_recipe_says_what_let_counts() {
    let text = |uri: &str| lingot_mcp::resources::read(uri).unwrap_or_else(|| panic!("no {uri}"));
    let upsert = text("lingot://recettes/upsert");
    assert!(!upsert.contains("Ni `let x = insert"), "{upsert}");
    assert!(
        upsert.contains("`let n = insert ... do update ...;` compte"),
        "{upsert}"
    );
    assert!(text("lingot://ref/actions").contains("1 après `do update` (0 si son `where` est faux)"));
}
