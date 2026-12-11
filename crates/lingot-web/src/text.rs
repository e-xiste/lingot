//! Texte du web : échappement HTML, encodage en pourcent, chaînes de requête,
//! cookies. Écrit à la main ; chaque fonction tient en quelques lignes.

/// Échappe du texte pour un contenu d'élément.
pub fn esc_text(s: &str, out: &mut String) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

/// Échappe du texte pour une valeur d'attribut, quel que soit son délimiteur.
pub fn esc_attr(s: &str, out: &mut String) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            b'`' => "&#96;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(rep);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

/// Liens que `{{links}}` fait au plus dans une valeur (rapport n° 61, m7 :
/// 60 000 octets de `#a ` donnaient 480 Ko de liens, et cinquante messages
/// une page de 24 Mo).
pub const LINKS_MAX: usize = 200;

/// Encode en pourcent tout ce qui n'est pas un caractère non réservé. `/` est
/// encodé : une valeur ne peut pas ajouter de segment ni changer d'hôte. Le
/// résultat est sûr dans un attribut.
/// `{{links x tag='/tag/' mention='/u/'}}` (banc n° 1) : le texte, chaque
/// caractère échappé, les sauts de ligne en `<br>`, et `#mot`, `@nom`
/// devenus des liens vers `<préfixe><mot en minuscules, encodé en pourcent>`. Un mot :
/// lettres, chiffres et `_`, 64 caractères au plus, après un début de texte
/// ou un caractère qui n'est ni lettre ni chiffre (`a#b`, `x@y.z` ne lient
/// rien). Rien d'autre n'est interprété.
///
/// Au plus `LINKS_MAX` liens par valeur ; les `#mot` et `@nom` suivants
/// restent du texte.
pub fn links(text: &str, tag: Option<&str>, mention: Option<&str>, out: &mut String) {
    const WORD_MAX: usize = 64;
    // Rapport n° 61, m7 : un diacritique combinant suit sa lettre
    // (`@É̃cole` s'arrêtait à `É`).
    let word = |c: char| c.is_alphanumeric() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c);
    let mut linked = 0usize;
    let mut prev: Option<char> = None;
    let mut rest = text;
    let mut plain = String::new();
    while let Some(c) = rest.chars().next() {
        let prefix = match c {
            '#' => tag,
            '@' => mention,
            _ => None,
        };
        let after = &rest[c.len_utf8()..];
        let len: usize = after.chars().take_while(|x| word(*x)).map(char::len_utf8).sum();
        let name = &after[..len];
        match prefix {
            Some(p)
                if linked < LINKS_MAX
                    && !prev.is_some_and(word)
                    && !name.is_empty()
                    && name.chars().count() <= WORD_MAX =>
            {
                linked += 1;
                esc_text(&plain, out);
                plain.clear();
                out.push_str("<a href=\"");
                esc_attr(p, out);
                pct_encode(&name.to_lowercase(), out);
                out.push_str("\">");
                out.push(c);
                esc_text(name, out);
                out.push_str("</a>");
                prev = name.chars().last();
                rest = &after[len..];
            }
            _ => {
                if c == '\n' {
                    esc_text(&plain, out);
                    plain.clear();
                    out.push_str("<br>");
                } else {
                    plain.push(c);
                }
                prev = Some(c);
                rest = after;
            }
        }
    }
    esc_text(&plain, out);
}

pub fn pct_encode(s: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
}

/// Décode une valeur encodée en pourcent. `plus` : `+` vaut une espace
/// (formulaires). `None` si l'encodage ou l'UTF-8 est invalide.
pub fn pct_decode(s: &str, plus: bool) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(h, 16).ok()?);
                i += 3;
            }
            b'+' if plus => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Paires d'une chaîne de requête ou d'un corps de formulaire. `None` si une
/// paire est mal encodée.
pub fn parse_pairs(s: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    for part in s.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        out.push((pct_decode(k, true)?, pct_decode(v, true)?));
    }
    Some(out)
}

/// Valeur d'un cookie dans l'en-tête `Cookie`.
/// L'en-tête est lu en octets : un autre cookie mal encodé (posé par une
/// autre application du même hôte) ne fait pas perdre ceux de Lingot.
pub fn cookie<'a>(header: &'a [u8], name: &str) -> Option<&'a str> {
    header.split(|b| *b == b';').find_map(|p| {
        let p = p.trim_ascii();
        let eq = p.iter().position(|b| *b == b'=')?;
        if &p[..eq] != name.as_bytes() {
            return None;
        }
        std::str::from_utf8(&p[eq + 1..]).ok()
    })
}

/// Un chemin local sûr pour une redirection : commence par `/`, jamais par
/// `//` ni `/\`, sans caractère de contrôle.
pub fn safe_local(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.starts_with("/\\")
        && path.len() <= 2048
        && path.bytes().all(|b| b > 0x20 && b != 0x7f && b != b'\\')
}

/// Rapport n° 51, M1 : le seul validateur d'une adresse `Location` produite
/// par Lingot, appliqué après toute réécriture (préfixe de langue retiré ou
/// ajouté, `then`, `_back`, `redirect` d'une action, page de connexion).
/// Un chemin local : un `/` unique en tête, aucun `//` dans le chemin (un
/// navigateur lit `//hôte` comme une autre origine), aucune barre oblique
/// inverse (lue comme `/`), aucun caractère de contrôle, d'espace ou non
/// ASCII, 8 Kio au plus. Une adresse absolue (`https:`, `javascript:`) ne
/// commence pas par `/` : refusée.
pub fn location_ok(to: &str) -> bool {
    let path = to.split(['?', '#']).next().unwrap_or("");
    path.starts_with('/')
        && !path.contains("//")
        && to.len() <= 8192
        && to.bytes().all(|b| b > 0x20 && b < 0x7f && b != b'\\')
}

/// Rapport n° 52, m3 : un segment de chemin que le navigateur lit comme
/// `.` ou `..`, écrit tel quel ou en pourcent (`%2e`, `.%2E`...), selon la
/// norme URL de WHATWG.
pub fn dot_segment(seg: &str) -> bool {
    let s = seg.to_ascii_lowercase().replace("%2e", ".");
    s == "." || s == ".."
}

/// Un chemin local décodé (`then` du lien de langue), prêt pour
/// `Location` : mêmes refus que [`safe_local`] (`//`, `/\`, contrôles,
/// barre oblique inverse), mais une espace ou un caractère non ASCII est
/// réencodé en pourcent au lieu de faire revenir à `/` (après le rapport
/// n° 43). Un caractère réencodé ne peut plus être lu comme `/` par le
/// navigateur (U+FF0F devient `%EF%BC%8F`).
pub fn local_location(path: &str) -> Option<String> {
    let ok = path.starts_with('/')
        && !path.starts_with("//")
        && !path.starts_with("/\\")
        && path.len() <= 2048
        && !path.chars().any(|c| c.is_control() || c == '\\');
    if !ok {
        return None;
    }
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?#%".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escaping() {
        let mut s = String::new();
        esc_text("a <b> & \"c\"", &mut s);
        assert_eq!(s, "a &lt;b&gt; &amp; \"c\"");
        s.clear();
        esc_attr("\"><img onerror='x'>`", &mut s);
        assert_eq!(s, "&quot;&gt;&lt;img onerror=&#39;x&#39;&gt;&#96;");
        s.clear();
        pct_encode("/evil.example/é a?b=c&d", &mut s);
        assert_eq!(s, "%2Fevil.example%2F%C3%A9%20a%3Fb%3Dc%26d");
        assert_eq!(pct_decode(&s, false).unwrap(), "/evil.example/é a?b=c&d");
    }

    #[test]
    fn decoding() {
        assert_eq!(pct_decode("a+b%20c", true).unwrap(), "a b c");
        assert_eq!(pct_decode("a+b", false).unwrap(), "a+b");
        assert_eq!(pct_decode("%", false), None);
        assert_eq!(pct_decode("%zz", false), None);
        assert_eq!(pct_decode("%ff", false), None, "invalid UTF-8");
        assert_eq!(
            parse_pairs("a=1&b=&c&d=%27+OR+1%3D1").unwrap(),
            [("a", "1"), ("b", ""), ("c", ""), ("d", "' OR 1=1")].map(|(k, v)| (k.to_string(), v.to_string()))
        );
        assert_eq!(parse_pairs("a=%"), None);
    }

    #[test]
    fn local_locations_are_reencoded_never_opened() {
        for (then, want) in [
            ("/", "/"),
            ("/u/élodie", "/u/%C3%A9lodie"),
            ("/a b", "/a%20b"),
            ("/search?q=a b&x=%2F", "/search?q=a%20b&x=%2F"),
            ("/\u{ff0f}evil.example", "/%EF%BC%8Fevil.example"),
            ("/\u{a0}/evil", "/%C2%A0/evil"),
            ("/a\"<b>`", "/a%22%3Cb%3E%60"),
        ] {
            assert_eq!(local_location(then).as_deref(), Some(want), "{then}");
        }
        for bad in [
            "",
            "//evil.example",
            "/\\evil.example",
            "https://evil.example",
            "javascript:alert(1)",
            "\u{ff0f}/evil.example",
            "/\t/evil.example",
            "/a\r\nSet-Cookie: x=1",
            "/a\u{85}b",
            "/a\\b",
            " /a",
        ] {
            assert_eq!(local_location(bad), None, "{bad:?}");
        }
        assert_eq!(local_location(&format!("/{}", "a".repeat(2048))), None);
    }

    /// Rapport n° 52, m3 : segments `.` et `..`, encodés ou non.
    #[test]
    fn dot_segments_are_read_as_the_browser_reads_them() {
        for dot in [".", "..", "%2e", "%2E%2E", ".%2e", "%2e."] {
            assert!(dot_segment(dot), "{dot}");
        }
        for seg in ["", "...", "a.", ".a", "%2e%2e%2e", "%252e", "docs"] {
            assert!(!dot_segment(seg), "{seg}");
        }
    }

    /// Rapport n° 51, M1 : chaque vecteur, après réécriture.
    #[test]
    fn locations_stay_on_the_site() {
        for ok in [
            "/",
            "/en/",
            "/docs?q=1",
            "/a?then=//x",
            "/a#//x",
            "/p/%2F%2Fevil.com",
            "/login",
        ] {
            assert!(location_ok(ok), "{ok}");
        }
        for bad in [
            "",
            "//evil.com",
            "///evil.com",
            "/\\evil.com",
            "//evil.com/%2E%2E",
            "/en//evil.com",
            "/a//b?x",
            "https://evil.com",
            "javascript:alert(1)",
            "evil.com",
            "/a\r\nSet-Cookie: x=1",
            "/a b",
            "/\u{e9}",
            "/a\\b",
        ] {
            assert!(!location_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn cookies_and_redirects() {
        assert_eq!(cookie(b"a=1; lingot_session=xyz; b=2", "lingot_session"), Some("xyz"));
        assert_eq!(cookie(b"a=1", "lingot_session"), None);
        assert_eq!(cookie(b"lingot_session=xyz; other=\xe9", "lingot_session"), Some("xyz"));
        for ok in ["/", "/lists/3?done=true&x=%2F", "/a#b"] {
            assert!(safe_local(ok), "{ok}");
        }
        for bad in [
            "",
            "//evil.example",
            "/\\evil.example",
            "https://evil.example",
            "/a\nb",
            "/a b",
            "javascript:1",
            "/a\\b",
        ] {
            assert!(!safe_local(bad), "{bad}");
        }
    }

    /// Rapport n° 61, m7.
    #[test]
    fn r61_links_are_capped_per_value_and_follow_combining_marks() {
        let text = "#a ".repeat(20_000);
        let mut out = String::new();
        links(&text, Some("/tag/"), Some("/u/"), &mut out);
        assert_eq!(out.matches("<a href=").count(), LINKS_MAX);
        // 60 000 octets de texte : 200 liens de 25 octets, le reste tel quel.
        assert!(out.len() < text.len() + LINKS_MAX * 30, "{}", out.len());
        assert!(out.ends_with("#a #a "), "the rest stays plain text");
        let mut out = String::new();
        links("@E\u{301}\u{303}cole ici", None, Some("/u/"), &mut out);
        assert_eq!(out, "<a href=\"/u/e%CC%81%CC%83cole\">@E\u{301}\u{303}cole</a> ici");
    }
}
