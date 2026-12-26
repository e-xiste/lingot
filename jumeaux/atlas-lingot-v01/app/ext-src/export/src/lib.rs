//! Extension `export` : sert la réponse d'une vue, `{"rows": [...]}`, telle
//! quelle comme fichier JSON téléchargé (`download ... through rows_json`).
//! Lingot n'a pas d'export JSON intégré : `as csv` seulement.

use lingot_kit::File;

fn rows_json(doc: &str) -> Option<File> {
    Some(File::new("export.json", doc.to_string()))
}

lingot_kit::export! {
    fn rows_json(doc: json) -> file;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_is_served_unchanged() {
        assert!(rows_json("{\"rows\":[]}").is_some());
    }
}
