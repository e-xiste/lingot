//! Lecture JSON minimale (corps des requêtes d'API, messages MCP, valeurs du
//! type `json` et pointeurs RFC 6901). Écrite à la main : le besoin tient en
//! quelques centaines de lignes.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// Le texte du nombre, tel qu'écrit.
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    /// Paires dans l'ordre d'écriture.
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Le sous-document que désigne un pointeur déjà découpé (`pointer`).
    /// Un indice de tableau s'écrit `0` ou sans zéro en tête (`12`) ; `-` et
    /// tout autre jeton ne désignent rien dans un tableau.
    pub fn at(&self, tokens: &[String]) -> Option<&Json> {
        let mut cur = self;
        for t in tokens {
            cur = match cur {
                Json::Obj(items) => items.iter().find(|(k, _)| k == t).map(|(_, v)| v)?,
                Json::Arr(items) => {
                    let index =
                        !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()) && (t == "0" || !t.starts_with('0'));
                    if !index {
                        return None;
                    }
                    items.get(t.parse::<usize>().ok()?)?
                }
                _ => return None,
            };
        }
        Some(cur)
    }

    /// Vrai si un objet, à n'importe quelle profondeur, porte deux fois la
    /// même clé.
    pub fn has_duplicate_keys(&self) -> bool {
        match self {
            Json::Arr(items) => items.iter().any(Json::has_duplicate_keys),
            Json::Obj(items) => {
                let dup = if items.len() <= 8 {
                    items
                        .iter()
                        .enumerate()
                        .any(|(i, (k, _))| items[..i].iter().any(|(x, _)| x == k))
                } else {
                    let mut seen = std::collections::HashSet::with_capacity(items.len());
                    items.iter().any(|(k, _)| !seen.insert(k.as_str()))
                };
                dup || items.iter().any(|(_, v)| v.has_duplicate_keys())
            }
            _ => false,
        }
    }

    /// Forme compacte : aucun espace hors des chaînes, clés dans l'ordre
    /// d'écriture, nombres tels qu'écrits, chaînes échappées au minimum
    /// (guillemet, barre oblique inverse, caractères de contrôle).
    pub fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => out.push_str(n),
            Json::Str(s) => out.push_str(&crate::diag::json_str(s)),
            Json::Arr(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
            Json::Obj(items) => {
                out.push('{');
                for (i, (k, v)) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&crate::diag::json_str(k));
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

/// Taille maximale, en octets, d'une valeur `json` rangée (forme compacte).
pub const DOC_MAX_BYTES: usize = 65_536;

/// La valeur d'un `json` : le document sous forme compacte. `None` s'il porte
/// deux fois une clé dans un même objet, ou dépasse `DOC_MAX_BYTES` octets
/// une fois compact.
pub fn canonical_of(j: &Json) -> Option<String> {
    if j.has_duplicate_keys() {
        return None;
    }
    let mut out = String::new();
    j.write(&mut out);
    (out.len() <= DOC_MAX_BYTES).then_some(out)
}

/// Analyse un texte comme valeur `json` : un document JSON valide (RFC 8259,
/// toute valeur racine, `MAX_DEPTH` niveaux d'imbrication au plus), sans clé
/// en double, d'au plus `DOC_MAX_BYTES` octets une fois compact. Rend sa
/// forme compacte.
pub fn canonical(text: &str) -> Option<String> {
    canonical_within(text, DOC_MAX_BYTES)
}

/// Comme `canonical`, pour un document d'au plus `max` octets une fois
/// compact : le résultat `json` d'une fonction d'extension dont
/// l'application a relevé la borne (`[extensions] json_bytes`). Un tel
/// document ne se range pas dans une colonne au-delà de `DOC_MAX_BYTES`.
pub fn canonical_within(text: &str, max: usize) -> Option<String> {
    canonical_sized(text, max).ok()
}

/// Comme `canonical_within`, en disant pourquoi le document est refusé
/// (rapport n° 63, m4) : `Err(Some(n))`, il est valide mais pèse `n` octets
/// (compact, ou tel quel s'il passe quatre fois la borne) ; `Err(None)`, il
/// n'est pas un document valide.
pub fn canonical_sized(text: &str, max: usize) -> Result<String, Option<usize>> {
    // Plus de quatre fois la borne : ne tiendrait pas, même sans ses
    // espaces, sauf pour un texte fait presque tout d'espaces. Refusé sans
    // analyse : une entrée ne coûte jamais plus que cette lecture.
    if text.len() > max.saturating_mul(4) {
        return Err(Some(text.len()));
    }
    let j = parse(text.as_bytes()).ok_or(None)?;
    if j.has_duplicate_keys() {
        return Err(None);
    }
    let mut out = String::new();
    j.write(&mut out);
    if out.len() <= max {
        Ok(out)
    } else {
        Err(Some(out.len()))
    }
}

/// Découpe un pointeur JSON (RFC 6901) : vide pour le document entier, sinon
/// `/` puis des jetons séparés par `/`, où `~0` vaut `~` et `~1` vaut `/`.
/// `None` si la syntaxe est fausse : premier caractère autre que `/`, ou `~`
/// suivi d'autre chose que `0` ou `1`.
pub fn pointer(p: &str) -> Option<Vec<String>> {
    if p.is_empty() {
        return Some(Vec::new());
    }
    p.strip_prefix('/')?
        .split('/')
        .map(|t| {
            let mut out = String::with_capacity(t.len());
            let mut it = t.chars();
            while let Some(c) = it.next() {
                if c == '~' {
                    match it.next()? {
                        '0' => out.push('~'),
                        '1' => out.push('/'),
                        _ => return None,
                    }
                } else {
                    out.push(c);
                }
            }
            Some(out)
        })
        .collect()
}

/// Le texte du sous-document que désigne un pointeur déjà découpé, lu dans
/// un document valide (une valeur `json` rangée) sans l'analyser : les
/// valeurs qui précèdent sont sautées octet par octet, sans allocation, et
/// rien n'est lu après la cible (rapport n° 29, M2 : chaque lecture `json_*`
/// analysait tout le document). Même résultat que `parse` puis `Json::at` :
/// première clé égale, indice sans zéro en tête. `None` si le pointeur ne
/// désigne rien, ou si le texte n'a pas la forme attendue.
pub fn at_text<'a>(doc: &'a str, tokens: &[String]) -> Option<&'a str> {
    let b = doc.as_bytes();
    let mut i = skip_ws(b, 0);
    for t in tokens {
        match *b.get(i)? {
            b'{' => {
                i = skip_ws(b, i + 1);
                if b.get(i) == Some(&b'}') {
                    return None;
                }
                loop {
                    if b.get(i) != Some(&b'"') {
                        return None;
                    }
                    let end = skip_string(b, i)?;
                    let raw = &b[i + 1..end - 1];
                    let same = if raw.contains(&b'\\') {
                        key_eq(raw, t.as_bytes())
                    } else {
                        raw == t.as_bytes()
                    };
                    i = skip_ws(b, end);
                    if b.get(i) != Some(&b':') {
                        return None;
                    }
                    i = skip_ws(b, i + 1);
                    if same {
                        break;
                    }
                    i = skip_ws(b, skip_value(b, i)?);
                    match *b.get(i)? {
                        b',' => i = skip_ws(b, i + 1),
                        _ => return None,
                    }
                }
            }
            b'[' => {
                let index = !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()) && (t == "0" || !t.starts_with('0'));
                if !index {
                    return None;
                }
                let n = t.parse::<usize>().ok()?;
                i = skip_ws(b, i + 1);
                if b.get(i) == Some(&b']') {
                    return None;
                }
                // Les virgules du niveau du tableau comptent les éléments ;
                // une passe, sans découper chaque valeur.
                let (mut left, mut depth) = (n, 0usize);
                while left > 0 {
                    i += b
                        .get(i..)?
                        .iter()
                        .position(|c| matches!(c, b'"' | b'{' | b'[' | b'}' | b']' | b','))?;
                    match b[i] {
                        b'"' => {
                            i = skip_string(b, i)?;
                            continue;
                        }
                        b'{' | b'[' => depth += 1,
                        b'}' | b']' if depth == 0 => return None,
                        b'}' | b']' => depth -= 1,
                        _ if depth == 0 => left -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                i = skip_ws(b, i);
            }
            _ => return None,
        }
    }
    let end = skip_value(b, i)?;
    doc.get(i..end)
}

/// Vrai si la clé échappée `raw` (le texte entre ses guillemets), une fois
/// décodée, vaut `t`. Décodage à la volée, sans allocation : chaque octet ou
/// échappement est comparé à la suite de `t`, et la comparaison s'arrête au
/// premier écart (rapport n° 31, M1 : chaque clé échappée était décodée dans
/// une `String`). Même résultat que `P::string` puis `==`, y compris pour un
/// échappement invalide (faux).
fn key_eq(raw: &[u8], t: &[u8]) -> bool {
    let hex4 = |i: usize| -> Option<u32> {
        let s = std::str::from_utf8(raw.get(i..i + 4)?).ok()?;
        u32::from_str_radix(s, 16).ok()
    };
    let (mut i, mut j) = (0, 0);
    while let Some(&c) = raw.get(i) {
        if c != b'\\' {
            if c < 0x20 || t.get(j) != Some(&c) {
                return false;
            }
            i += 1;
            j += 1;
            continue;
        }
        let ch = match raw.get(i + 1) {
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'/') => '/',
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => {
                let Some(mut cp) = hex4(i + 2) else {
                    return false;
                };
                if (0xD800..0xDC00).contains(&cp) {
                    if raw.get(i + 6..i + 8) != Some(&b"\\u"[..]) {
                        return false;
                    }
                    match hex4(i + 8) {
                        Some(lo) if (0xDC00..0xE000).contains(&lo) => {
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            i += 6;
                        }
                        _ => return false,
                    }
                }
                i += 4;
                match char::from_u32(cp) {
                    Some(ch) => ch,
                    None => return false,
                }
            }
            _ => return false,
        };
        i += 2;
        let mut buf = [0u8; 4];
        let enc = ch.encode_utf8(&mut buf).as_bytes();
        if t.get(j..j + enc.len()) != Some(enc) {
            return false;
        }
        j += enc.len();
    }
    j == t.len()
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while matches!(b.get(i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        i += 1;
    }
    i
}

/// Fin (exclue) de la chaîne qui commence par le guillemet en `i`.
fn skip_string(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    loop {
        match *b.get(i)? {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
}

/// Fin (exclue) de la valeur qui commence en `i`.
fn skip_value(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => skip_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            loop {
                // Saute d'un coup ce qui n'ouvre ni ne ferme rien.
                j += b
                    .get(j..)?
                    .iter()
                    .position(|c| matches!(c, b'"' | b'{' | b'[' | b'}' | b']'))?;
                match b[j] {
                    b'"' => {
                        j = skip_string(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
        }
        _ => {
            let mut j = i;
            while !matches!(b.get(j), None | Some(b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r')) {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// Imbrication maximale d'un document : tableaux et objets emboîtés.
pub const MAX_DEPTH: usize = 32;

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn lit(&mut self, s: &str) -> Option<()> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Some(())
        } else {
            None
        }
    }

    /// Chiffres décimaux consécutifs ; rend leur nombre.
    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    /// Un nombre selon la RFC 8259 : `-? (0 | [1-9][0-9]*) (. [0-9]+)?
    /// ([eE] [+-]? [0-9]+)?`. Un zéro en tête suivi d'un chiffre (`007`,
    /// `00012.50`) n'est pas du JSON.
    fn number(&mut self) -> Option<()> {
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i)? {
            b'0' => {
                self.i += 1;
                if matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                    return None;
                }
            }
            b'1'..=b'9' => {
                self.digits();
            }
            _ => return None,
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return None;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return None;
            }
        }
        Some(())
    }

    fn hex4(&mut self) -> Option<u32> {
        let s = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(s, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) {
                                self.lit("\\u")?;
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return None;
                                }
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            char::from_u32(cp)?
                        }
                        _ => return None,
                    };
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
                c if c < 0x20 => return None,
                c => out.push(c),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.ws();
        match *self.b.get(self.i)? {
            b'n' => self.lit("null").map(|_| Json::Null),
            b't' => self.lit("true").map(|_| Json::Bool(true)),
            b'f' => self.lit("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match *self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Some(Json::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Some(Json::Obj(items));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return None;
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return None;
                    }
                    self.i += 1;
                    let v = self.value(depth + 1)?;
                    items.push((k, v));
                    self.ws();
                    match *self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Some(Json::Obj(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = self.i;
                self.number()?;
                Some(Json::Num(std::str::from_utf8(&self.b[start..self.i]).ok()?.to_string()))
            }
            _ => None,
        }
    }
}

/// Analyse un document JSON entier. `None` s'il est mal formé.
pub fn parse(text: &[u8]) -> Option<Json> {
    let mut p = P { b: text, i: 0 };
    let v = p.value(0)?;
    p.ws();
    (p.i == text.len()).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values() {
        let j = parse(br#" {"a": [1, -2.5e3, "x\n\u00e9\ud83d\ude00"], "b": {"c": null, "d": true}} "#).unwrap();
        assert_eq!(
            j.get("a"),
            Some(&Json::Arr(vec![
                Json::Num("1".into()),
                Json::Num("-2.5e3".into()),
                Json::Str("x\né😀".into())
            ]))
        );
        assert_eq!(j.get("b").and_then(|b| b.get("d")), Some(&Json::Bool(true)));
        assert_eq!(j.get("b").and_then(|b| b.get("c")), Some(&Json::Null));
        assert_eq!(parse(b"[]"), Some(Json::Arr(vec![])));
    }

    #[test]
    fn rejects_malformed() {
        for bad in [
            "",
            "{",
            "{\"a\":}",
            "[1,]",
            "nul",
            "\"a",
            "{\"a\":1} x",
            "\"\\ud800\"",
            "{a:1}",
            "\"\t\"",
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
        }
        let deep = "[".repeat(100) + &"]".repeat(100);
        assert_eq!(parse(deep.as_bytes()), None);
    }

    /// RFC 8259 : ni zéro en tête, ni point sans chiffre, ni signe doublé
    /// (rapport n° 26, B7 : `00012.50` et `007` étaient lus 12.50 et 7).
    #[test]
    fn numbers_follow_the_rfc() {
        for bad in [
            "00012.50", "007", "-007", "01", "-01.5", "12.", ".5", "-.5", "--1", "1..2", "1-2", "+1", "1e", "1e+",
            "0x10", "-",
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad}");
            assert_eq!(parse(format!("{{\"a\":{bad}}}").as_bytes()), None, "{bad}");
        }
        for good in [
            "0",
            "-0",
            "0.5",
            "-0.05",
            "10",
            "12.50",
            "1e2",
            "1E-2",
            "2.5e+3",
            "92233720368547758.07",
        ] {
            assert_eq!(parse(good.as_bytes()), Some(Json::Num(good.into())), "{good}");
        }
        // Le texte d'une chaîne n'est pas un nombre : ses zéros restent.
        assert_eq!(parse(b"\"00012.50\""), Some(Json::Str("00012.50".into())));
    }

    /// Forme compacte : sans espace, clés dans l'ordre, nombres tels
    /// qu'écrits, échappements au minimum ; elle se relit à l'identique.
    #[test]
    fn canonical_form_is_compact_and_stable() {
        for (text, want) in [
            (
                " { \"b\" : 1 , \"a\" : [ true , null , 1.50e3 ] } ",
                r#"{"b":1,"a":[true,null,1.50e3]}"#,
            ),
            ("\"\\u00e9\\/\\n\\u0001\"", "\"é/\\n\\u0001\""),
            ("12345678901234567890123", "12345678901234567890123"),
            ("-0", "-0"),
            ("[]", "[]"),
            ("{}", "{}"),
            ("null", "null"),
            ("\"\"", "\"\""),
        ] {
            let c = canonical(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(c, want);
            assert_eq!(canonical(&c).as_deref(), Some(want));
        }
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\":1,\"a\":2}",
            "[{\"x\":{\"k\":1,\"k\":1}}]",
            "1 2",
            "'a'",
        ] {
            assert_eq!(canonical(bad), None, "{bad}");
        }
        // Mêmes clés dans deux objets différents : permis.
        assert!(canonical(r#"[{"a":1},{"a":2}]"#).is_some());
        // Doublon dans un grand objet (table de hachage).
        let big: Vec<String> = (0..20).map(|i| format!("\"k{i}\":{i}")).collect();
        assert!(canonical(&format!("{{{}}}", big.join(","))).is_some());
        assert_eq!(canonical(&format!("{{{},\"k3\":0}}", big.join(","))), None);
    }

    /// La borne porte sur la forme compacte : les espaces ne comptent pas.
    #[test]
    fn size_limit_counts_the_compact_form() {
        let fits = format!("\"{}\"", "a".repeat(DOC_MAX_BYTES - 2));
        assert_eq!(canonical(&fits).map(|c| c.len()), Some(DOC_MAX_BYTES));
        let over = format!("\"{}\"", "a".repeat(DOC_MAX_BYTES - 1));
        assert_eq!(canonical(&over), None);
        let spaced = format!("   {fits}   ");
        assert!(canonical(&spaced).is_some());
        // Un échappement compte dans la forme compacte.
        let escaped = format!("\"{}\\n\"", "a".repeat(DOC_MAX_BYTES - 3));
        assert_eq!(canonical(&escaped), None);
    }

    #[test]
    fn nesting_is_bounded() {
        let ok = "[".repeat(MAX_DEPTH + 1) + &"]".repeat(MAX_DEPTH + 1);
        assert!(canonical(&ok).is_some());
        let deep = "[".repeat(MAX_DEPTH + 2) + &"]".repeat(MAX_DEPTH + 2);
        assert_eq!(canonical(&deep), None);
    }

    #[test]
    fn pointers_follow_rfc_6901() {
        assert_eq!(pointer(""), Some(vec![]));
        assert_eq!(pointer("/"), Some(vec!["".to_string()]));
        assert_eq!(pointer("/a/0/b"), Some(vec!["a".into(), "0".into(), "b".into()]));
        assert_eq!(
            pointer("/a~1b/m~0n/~01"),
            Some(vec!["a/b".into(), "m~n".into(), "~1".into()])
        );
        for bad in ["a", "a/b", "/~", "/~2", "/a~", "#/a"] {
            assert_eq!(pointer(bad), None, "{bad}");
        }
        let doc = parse(br#"{"a":[{"b":"x"},2],"c/d":{"e~f":true},"":0,"n":null}"#).unwrap();
        let at = |p: &str| doc.at(&pointer(p).unwrap()).cloned();
        assert_eq!(at("/a/0/b"), Some(Json::Str("x".into())));
        assert_eq!(at("/a/1"), Some(Json::Num("2".into())));
        assert_eq!(at("/c~1d/e~0f"), Some(Json::Bool(true)));
        assert_eq!(at("/"), Some(Json::Num("0".into())));
        assert_eq!(at("/n"), Some(Json::Null));
        assert_eq!(at(""), Some(doc.clone()));
        // La lecture sans analyse rend le même sous-document, compact.
        let text = canonical(r#"{"a":[{"b":"x"},2],"c/d":{"e~f":true},"":0,"n":null}"#).unwrap();
        for p in ["", "/", "/a", "/a/0", "/a/0/b", "/a/1", "/c~1d", "/c~1d/e~0f", "/n"] {
            let want = at(p).map(|j| {
                let mut out = String::new();
                j.write(&mut out);
                out
            });
            assert_eq!(at_text(&text, &pointer(p).unwrap()).map(str::to_string), want, "{p}");
        }
        for absent in [
            "/a/2",
            "/a/-",
            "/a/01",
            "/a/+1",
            "/a/x",
            "/zz",
            "/a/0/b/c",
            "/a/99999999999999999999999",
        ] {
            assert_eq!(at(absent), None, "{absent}");
            assert_eq!(at_text(&text, &pointer(absent).unwrap()), None, "{absent}");
        }
    }

    /// `at_text` saute chaînes échappées, crochets dans les chaînes et
    /// sous-documents imbriqués ; une clé échappée se compare décodée.
    #[test]
    fn at_text_skips_without_parsing() {
        let doc = canonical(
            r#"{"s":"a\"]}{[,b\\","ké":[[1,[2,{"x":"]"}]],-1.5e3,"z"],"t":{"u":[true,false,null]},"last":" "}"#,
        )
        .unwrap();
        let tree = parse(doc.as_bytes()).unwrap();
        for p in [
            "/s",
            "/ké",
            "/ké/0",
            "/ké/0/1/1/x",
            "/ké/1",
            "/ké/2",
            "/ké/3",
            "/t/u/2",
            "/t/u/1",
            "/last",
            "/t/x",
            "/s/0",
            "/ké/0/0/0",
        ] {
            let tokens = pointer(p).unwrap();
            let want = tree.at(&tokens).map(|j| {
                let mut out = String::new();
                j.write(&mut out);
                out
            });
            assert_eq!(at_text(&doc, &tokens).map(str::to_string), want, "{p}");
        }
        // Un grand tableau : la cible en tête se lit sans parcourir la suite.
        let big = format!("[7,{}]", vec!["1"; 30_000].join(","));
        assert_eq!(at_text(&big, &pointer("/0").unwrap()), Some("7"));
        assert_eq!(at_text(&big, &pointer("/30000").unwrap()), Some("1"));
        assert_eq!(at_text(&big, &pointer("/30001").unwrap()), None);
        // Racines scalaires.
        assert_eq!(at_text("12", &[]), Some("12"));
        assert_eq!(at_text("\"x\"", &pointer("/0").unwrap()), None);
    }

    /// La comparaison à la volée d'une clé échappée donne le même résultat
    /// que son décodage complet (rapport n° 31, M1), sur des clés piégées :
    /// échappements de contrôle, guillemet, barre oblique inverse, `\/`,
    /// `\u` en majuscules et minuscules, accent, paire de substitution,
    /// `~0`/`~1` venus d'un pointeur, préfixes et suffixes.
    #[test]
    fn escaped_keys_compare_like_their_decoding() {
        let keys = [
            r#"\n"#,
            r#"\n00001"#,
            r#"a\"b"#,
            r#"\\"#,
            r#"a\\b"#,
            r#"\/"#,
            r#"a\/b"#,
            r#"\u00e9"#,
            r#"\u00E9t\u00e9"#,
            r#"é"#,
            r#"\ud83d\ude00"#,
            r#"x\uD83D\uDE00y"#,
            r#"\t\r\b\f"#,
            r#"\u0000k"#,
            r#"~0"#,
            r#"~1"#,
            r#"a~1b\n"#,
            r#"\u007e"#,
            r#"\""#,
            r#"\"\""#,
            r#"\ud800"#,
            r#"\udc00"#,
            r#"\ud800\u0041"#,
            r#"\x"#,
            r#"\u00g1"#,
            r#"\u00e"#,
            r#"\"#,
        ];
        let tokens = [
            "\n",
            "\n00001",
            "\n0000",
            "\n000011",
            "a\"b",
            "\\",
            "a\\b",
            "/",
            "a/b",
            "é",
            "été",
            "😀",
            "x😀y",
            "\t\r\u{8}\u{c}",
            "\u{0}k",
            "~",
            "~0",
            "~1",
            "a/b\n",
            "a~1b\n",
            "\"",
            "\"\"",
            "",
            "x",
            "e\u{301}",
        ];
        for raw in keys {
            let quoted = format!("\"{raw}\"");
            let decoded = P {
                b: quoted.as_bytes(),
                i: 0,
            }
            .string();
            for t in tokens {
                assert_eq!(
                    key_eq(raw.as_bytes(), t.as_bytes()),
                    decoded.as_deref() == Some(t),
                    "{raw:?} against {t:?}"
                );
            }
            if let Some(d) = &decoded {
                assert!(key_eq(raw.as_bytes(), d.as_bytes()), "{raw:?}");
            }
        }
        // Par `at_text` : un pointeur `~0`/`~1` vers une clé échappée.
        let doc = canonical(r#"{"\n1":0,"a/b\n":1,"~\"":2,"\\é😀":3,"k\u0001":4}"#).unwrap();
        for (p, want) in [
            ("/a~1b\n", "1"),
            ("/~0\"", "2"),
            ("/\\é😀", "3"),
            ("/k\u{1}", "4"),
            ("/\n1", "0"),
        ] {
            assert_eq!(at_text(&doc, &pointer(p).unwrap()), Some(want), "{p:?}");
        }
        assert_eq!(at_text(&doc, &pointer("/a~1b").unwrap()), None);
    }
}
