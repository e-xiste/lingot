//! Encodage des lignes et des clés.
//!
//! Ligne : `[bitmap des nuls][colonnes de taille fixe][fins des colonnes
//! variables, u32][données variables]`. Toute colonne se lit en temps constant,
//! sans décoder les autres. La colonne `id` n'est pas dans la ligne : c'est la
//! clé.
//!
//! Clé d'index : colonnes encodées de façon comparable octet par octet, pour
//! que l'ordre de redb soit l'ordre voulu.

use crate::value::{ColType, FileKind, FileValue, Value};

fn fixed_size(ty: ColType) -> Option<usize> {
    match ty {
        // Une durée n'est jamais une colonne ; l'arme existe pour que le
        // `match` reste exhaustif, et la range comme un `int`.
        // Un décimal est un entier mis à l'échelle : la place d'un `int`.
        ColType::Id | ColType::Int | ColType::Timestamp | ColType::Interval | ColType::Decimal(_) => Some(8),
        ColType::Date => Some(4),
        ColType::Bool | ColType::Enum(_) => Some(1),
        ColType::Text | ColType::File | ColType::Json => None,
    }
}

/// Octets fixes d'un fichier dans une ligne : référence, taille, type.
const FILE_HEAD: usize = 17;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// La colonne `id` : hors de la ligne.
    Key,
    Fixed(usize),
    Var(usize),
}

/// Disposition physique des lignes d'une table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowLayout {
    types: Vec<ColType>,
    slots: Vec<Slot>,
    bitmap_len: usize,
    fixed_end: usize,
    nvar: usize,
    /// Colonnes de type `file`.
    files: Vec<usize>,
}

impl RowLayout {
    /// `types[0]` est la colonne `id`.
    pub fn new(types: &[ColType]) -> RowLayout {
        let bitmap_len = types.len().saturating_sub(1).div_ceil(8);
        let mut off = bitmap_len;
        let mut nvar = 0;
        let mut slots = Vec::with_capacity(types.len());
        for (i, ty) in types.iter().enumerate() {
            if i == 0 {
                slots.push(Slot::Key);
            } else if let Some(sz) = fixed_size(*ty) {
                slots.push(Slot::Fixed(off));
                off += sz;
            } else {
                slots.push(Slot::Var(nvar));
                nvar += 1;
            }
        }
        RowLayout {
            types: types.to_vec(),
            slots,
            bitmap_len,
            fixed_end: off,
            nvar,
            files: (0..types.len()).filter(|i| types[*i] == ColType::File).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.types.len()
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    pub fn col_type(&self, col: usize) -> ColType {
        self.types[col]
    }

    /// Colonnes de type `file` ; vide pour presque toutes les tables.
    pub fn file_cols(&self) -> &[usize] {
        &self.files
    }

    /// Encode une ligne. `vals[0]` (l'identifiant) est ignoré.
    pub fn encode(&self, vals: &[Value], out: &mut Vec<u8>) {
        out.clear();
        out.resize(self.fixed_end + 4 * self.nvar, 0);
        let var_start = out.len();
        for (i, v) in vals.iter().enumerate().skip(1) {
            if v.is_null() {
                out[(i - 1) / 8] |= 1 << ((i - 1) % 8);
            }
            match self.slots[i] {
                Slot::Key => {}
                Slot::Fixed(off) => match v {
                    Value::Id(n) => out[off..off + 8].copy_from_slice(&n.to_le_bytes()),
                    Value::Int(n) | Value::Ts(n) => out[off..off + 8].copy_from_slice(&n.to_le_bytes()),
                    Value::Date(d) => out[off..off + 4].copy_from_slice(&d.to_le_bytes()),
                    Value::Bool(b) => out[off] = *b as u8,
                    Value::Enum(r) => out[off] = *r,
                    _ => {}
                },
                Slot::Var(k) => {
                    match v {
                        Value::Text(s) => out.extend_from_slice(s.as_bytes()),
                        // Référence, taille, type reconnu, puis le nom : jamais
                        // le contenu.
                        Value::File(f) => {
                            out.extend_from_slice(&f.blob.to_le_bytes());
                            out.extend_from_slice(&f.size.to_le_bytes());
                            out.push(f.kind.code());
                            out.extend_from_slice(f.name.as_bytes());
                        }
                        _ => {}
                    }
                    let end = (out.len() - var_start) as u32;
                    let p = self.fixed_end + 4 * k;
                    out[p..p + 4].copy_from_slice(&end.to_le_bytes());
                }
            }
        }
    }

    pub fn is_null(&self, row: &[u8], col: usize) -> bool {
        col > 0 && row[(col - 1) / 8] & (1 << ((col - 1) % 8)) != 0
    }

    /// Octets d'une colonne de taille variable. `None` si nulle.
    fn var<'a>(&self, row: &'a [u8], col: usize) -> Option<&'a [u8]> {
        if self.is_null(row, col) {
            return None;
        }
        let Slot::Var(k) = self.slots[col] else {
            return None;
        };
        let var_start = self.fixed_end + 4 * self.nvar;
        let end_at = |k: usize| {
            let p = self.fixed_end + 4 * k;
            u32::from_le_bytes([row[p], row[p + 1], row[p + 2], row[p + 3]]) as usize
        };
        let start = if k == 0 { 0 } else { end_at(k - 1) };
        Some(&row[var_start + start..var_start + end_at(k)])
    }

    /// Texte d'une colonne `text`, sans copie. `None` si nul.
    pub fn text<'a>(&self, row: &'a [u8], col: usize) -> Option<&'a str> {
        if !matches!(self.types[col], ColType::Text | ColType::Json) {
            return None;
        }
        std::str::from_utf8(self.var(row, col)?).ok()
    }

    /// Fichier d'une colonne `file` : la référence, sans le contenu.
    fn file(&self, row: &[u8], col: usize) -> Option<FileValue> {
        let b = self.var(row, col)?;
        if b.len() < FILE_HEAD {
            return None;
        }
        let u = |o: usize| {
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[o..o + 8]);
            u64::from_le_bytes(a)
        };
        Some(FileValue {
            blob: u(0),
            size: u(8),
            kind: FileKind::from_code(b[16]),
            name: std::str::from_utf8(&b[FILE_HEAD..]).ok()?.into(),
            content: None,
            object: None,
        })
    }

    /// Lit une colonne. `id` est la clé de la ligne.
    pub fn get(&self, row: &[u8], id: u64, col: usize) -> Value {
        if col == 0 {
            return Value::Id(id);
        }
        if self.is_null(row, col) {
            return Value::Null;
        }
        match self.slots[col] {
            Slot::Key => Value::Id(id),
            Slot::Fixed(off) => {
                let b8 = |o: usize| {
                    let mut a = [0u8; 8];
                    a.copy_from_slice(&row[o..o + 8]);
                    a
                };
                match self.types[col] {
                    ColType::Id => Value::Id(u64::from_le_bytes(b8(off))),
                    ColType::Int | ColType::Interval | ColType::Decimal(_) => Value::Int(i64::from_le_bytes(b8(off))),
                    ColType::Timestamp => Value::Ts(i64::from_le_bytes(b8(off))),
                    ColType::Date => {
                        Value::Date(i32::from_le_bytes([row[off], row[off + 1], row[off + 2], row[off + 3]]))
                    }
                    ColType::Bool => Value::Bool(row[off] != 0),
                    ColType::Enum(_) => Value::Enum(row[off]),
                    ColType::Text | ColType::File | ColType::Json => Value::Null,
                }
            }
            Slot::Var(_) if self.types[col] == ColType::File => match self.file(row, col) {
                Some(f) => Value::File(Box::new(f)),
                None => Value::Null,
            },
            Slot::Var(_) => match self.text(row, col) {
                Some(s) => Value::Text(s.into()),
                None => Value::Null,
            },
        }
    }

    /// Décode toute la ligne.
    pub fn decode(&self, row: &[u8], id: u64) -> Vec<Value> {
        (0..self.types.len()).map(|c| self.get(row, id, c)).collect()
    }

    /// La ligne a-t-elle exactement la forme qu'écrit `encode` : taille,
    /// fins des colonnes variables croissantes et dans la ligne, texte
    /// UTF-8, fichier complet, booléen 0 ou 1 ? `lingot restore` contrôle
    /// ainsi chaque ligne d'une sauvegarde avant de l'accepter : une ligne
    /// qui ne l'a pas ferait lire hors de ses octets.
    pub fn is_well_formed(&self, row: &[u8]) -> bool {
        let var_start = self.fixed_end + 4 * self.nvar;
        if row.len() < var_start {
            return false;
        }
        let mut prev = 0usize;
        for k in 0..self.nvar {
            let p = self.fixed_end + 4 * k;
            let end = u32::from_le_bytes([row[p], row[p + 1], row[p + 2], row[p + 3]]) as usize;
            if end < prev || end > row.len() - var_start {
                return false;
            }
            prev = end;
        }
        if var_start + prev != row.len() {
            return false;
        }
        (1..self.types.len()).all(|col| {
            if self.is_null(row, col) {
                return true;
            }
            match (self.types[col], self.slots[col]) {
                (ColType::Text | ColType::Json, _) => self.text(row, col).is_some(),
                (ColType::File, _) => self.file(row, col).is_some(),
                (ColType::Bool, Slot::Fixed(off)) => row[off] <= 1,
                _ => true,
            }
        })
    }
}

/// Une colonne dans une clé d'index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCol {
    pub col: usize,
    pub ty: ColType,
    pub nullable: bool,
    pub desc: bool,
    pub nulls_first: bool,
}

/// Ajoute une valeur à une clé, selon la spécification de la colonne.
pub fn encode_key_part(out: &mut Vec<u8>, spec: &KeyCol, v: &Value) {
    if spec.nullable {
        // Octet de présence : place les nuls avant ou après les valeurs.
        let null_byte = if spec.nulls_first { 0x00 } else { 0x01 };
        if v.is_null() {
            out.push(null_byte);
            return;
        }
        out.push(1 - null_byte);
    }
    let start = out.len();
    match v {
        Value::Id(n) => out.extend_from_slice(&n.to_be_bytes()),
        Value::Int(n) | Value::Ts(n) => out.extend_from_slice(&((*n as u64) ^ (1 << 63)).to_be_bytes()),
        Value::Date(d) => out.extend_from_slice(&((*d as u32) ^ (1 << 31)).to_be_bytes()),
        Value::Bool(b) => out.push(*b as u8),
        Value::Enum(r) => out.push(*r),
        Value::Text(s) => {
            for &b in s.as_bytes() {
                out.push(b);
                if b == 0 {
                    out.push(0xFF);
                }
            }
            out.extend_from_slice(&[0, 0]);
        }
        // Un fichier n'est jamais une clé : le compilateur le refuse.
        Value::Null | Value::List(_) | Value::File(_) => {}
    }
    if spec.desc {
        for b in &mut out[start..] {
            *b = !*b;
        }
    }
}

/// Début commun aux clés de tous les textes non nuls qui commencent par
/// `prefix`, pour la colonne `spec` : ce que [`encode_key_part`] écrit pour
/// ce texte, sans sa fin `00 00`. Toute clé d'un texte qui commence par
/// `prefix` commence par ces octets, et aucune autre : l'octet qui suit est
/// soit la suite du texte, soit sa fin. [`prefix_end`] en donne la borne
/// haute exacte, que la colonne soit croissante ou décroissante. Un préfixe
/// vide couvre tous les textes non nuls.
pub fn encode_text_prefix(out: &mut Vec<u8>, spec: &KeyCol, prefix: &str) {
    if spec.nullable {
        out.push(if spec.nulls_first { 0x01 } else { 0x00 });
    }
    let start = out.len();
    for &b in prefix.as_bytes() {
        out.push(b);
        if b == 0 {
            out.push(0xFF);
        }
    }
    if spec.desc {
        for b in &mut out[start..] {
            *b = !*b;
        }
    }
}

/// Vrai si les colonnes d'une clé se relisent par [`decode_key`].
pub fn key_decodable(cols: &[KeyCol]) -> bool {
    cols.iter()
        .all(|c| !matches!(c.ty, ColType::Text | ColType::File | ColType::Json))
}

/// Relit les colonnes d'une clé d'index dans `vals` (indexé par colonne de la
/// table). Inverse de [`encode_key_part`] pour les types de largeur fixe.
/// `false` si la clé est trop courte ou contient une colonne `text`.
pub fn decode_key(cols: &[KeyCol], key: &[u8], vals: &mut [Value]) -> bool {
    let mut at = 0;
    for spec in cols {
        if spec.nullable {
            let Some(&b) = key.get(at) else { return false };
            at += 1;
            if b == u8::from(!spec.nulls_first) {
                vals[spec.col] = Value::Null;
                continue;
            }
        }
        let width = match spec.ty {
            ColType::Id | ColType::Int | ColType::Timestamp | ColType::Interval | ColType::Decimal(_) => 8,
            ColType::Date => 4,
            ColType::Bool | ColType::Enum(_) => 1,
            ColType::Text | ColType::File | ColType::Json => return false,
        };
        let Some(part) = key.get(at..at + width) else {
            return false;
        };
        at += width;
        let mut raw = [0u8; 8];
        raw[8 - width..].copy_from_slice(part);
        let mut n = u64::from_be_bytes(raw);
        if spec.desc {
            n = !n & (u64::MAX >> (64 - 8 * width));
        }
        vals[spec.col] = match spec.ty {
            ColType::Id => Value::Id(n),
            ColType::Int | ColType::Interval | ColType::Decimal(_) => Value::Int((n ^ (1 << 63)) as i64),
            ColType::Timestamp => Value::Ts((n ^ (1 << 63)) as i64),
            ColType::Date => Value::Date(((n as u32) ^ (1 << 31)) as i32),
            ColType::Bool => Value::Bool(n != 0),
            ColType::Enum(_) => Value::Enum(n as u8),
            ColType::Text | ColType::File | ColType::Json => return false,
        };
    }
    true
}

/// Plus petite clé strictement supérieure à toutes les clés de préfixe `p`.
/// `None` si elle n'existe pas (préfixe vide ou tout en `0xFF`).
pub fn prefix_end(p: &[u8]) -> Option<Vec<u8>> {
    let mut end = p.to_vec();
    while let Some(last) = end.last_mut() {
        if *last < 0xFF {
            *last += 1;
            return Some(end);
        }
        end.pop();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Générateur pseudo-aléatoire déterministe (xorshift), pour les tests de
    /// propriété sans dépendance.
    pub struct Rng(pub u64);
    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    fn random_value(rng: &mut Rng, ty: ColType, nullable: bool) -> Value {
        if nullable && rng.next().is_multiple_of(5) {
            return Value::Null;
        }
        match ty {
            ColType::Id => Value::Id(match rng.next() % 4 {
                0 => rng.next() % 3,
                1 => u64::MAX - rng.next() % 3,
                _ => rng.next(),
            }),
            ColType::Int | ColType::Interval | ColType::Decimal(_) => Value::Int(match rng.next() % 4 {
                0 => (rng.next() % 5) as i64 - 2,
                1 => i64::MIN + (rng.next() % 3) as i64,
                2 => i64::MAX - (rng.next() % 3) as i64,
                _ => rng.next() as i64,
            }),
            ColType::Timestamp => Value::Ts(rng.next() as i64 >> (rng.next() % 40)),
            ColType::Date => Value::Date((rng.next() as i32) >> (rng.next() % 20)),
            ColType::Bool => Value::Bool(rng.next().is_multiple_of(2)),
            ColType::Enum(_) => Value::Enum((rng.next() % 4) as u8),
            ColType::File => Value::File(Box::new(FileValue {
                blob: rng.next(),
                name: ["", "a.pdf", "é.png", "x\0y"][(rng.next() % 4) as usize].into(),
                size: rng.next(),
                kind: FileKind::from_code((rng.next() % 6) as u8),
                content: None,
                object: None,
            })),
            // Le codec ne lit pas le document : un `json` se range comme un texte.
            ColType::Text | ColType::Json => {
                let len = rng.next() % 5;
                let alphabet = ["", "a", "b", "\0", "\u{1}", "é", "ab", "\0\0", "z", "\u{ff}"];
                let mut s = String::new();
                for _ in 0..len {
                    s.push_str(alphabet[(rng.next() % alphabet.len() as u64) as usize]);
                }
                Value::Text(s.into())
            }
        }
    }

    /// Ordre attendu d'une colonne : nuls selon `nulls_first`, valeurs selon
    /// `desc`.
    fn expected(spec: &KeyCol, a: &Value, b: &Value) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match (a.is_null(), b.is_null()) {
            (true, true) => Equal,
            (true, false) => {
                if spec.nulls_first {
                    Less
                } else {
                    Greater
                }
            }
            (false, true) => {
                if spec.nulls_first {
                    Greater
                } else {
                    Less
                }
            }
            (false, false) => {
                let o = a.compare(b).unwrap();
                if spec.desc { o.reverse() } else { o }
            }
        }
    }

    #[test]
    fn key_order_matches_value_order() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let types = [
            ColType::Id,
            ColType::Int,
            ColType::Timestamp,
            ColType::Date,
            ColType::Bool,
            ColType::Enum(0),
            ColType::Text,
        ];
        for round in 0..20_000 {
            // Clé composée de une à trois colonnes tirées au hasard.
            let ncols = 1 + (rng.next() % 3) as usize;
            let specs: Vec<KeyCol> = (0..ncols)
                .map(|i| KeyCol {
                    col: i,
                    ty: types[(rng.next() % types.len() as u64) as usize],
                    nullable: rng.next().is_multiple_of(2),
                    desc: rng.next().is_multiple_of(2),
                    nulls_first: rng.next().is_multiple_of(2),
                })
                .collect();
            let gen_row =
                |rng: &mut Rng| -> Vec<Value> { specs.iter().map(|s| random_value(rng, s.ty, s.nullable)).collect() };
            let (a, mut b) = (gen_row(&mut rng), gen_row(&mut rng));
            // Une fois sur trois, partage un préfixe pour éprouver les colonnes suivantes.
            if round % 3 == 0 {
                b[0] = a[0].clone();
            }
            let enc = |row: &[Value]| {
                let mut k = Vec::new();
                for (s, v) in specs.iter().zip(row) {
                    encode_key_part(&mut k, s, v);
                }
                k
            };
            let mut want = std::cmp::Ordering::Equal;
            for (s, (x, y)) in specs.iter().zip(a.iter().zip(&b)) {
                want = expected(s, x, y);
                if want != std::cmp::Ordering::Equal {
                    break;
                }
            }
            assert_eq!(enc(&a).cmp(&enc(&b)), want, "specs {specs:?}\na {a:?}\nb {b:?}");
        }
    }

    #[test]
    fn rows_round_trip() {
        let mut rng = Rng(42);
        let types = [
            ColType::Id,
            ColType::Text,
            ColType::Bool,
            ColType::Date,
            ColType::Text,
            ColType::Enum(0),
            ColType::Timestamp,
            ColType::Int,
            ColType::Id,
            ColType::Text,
            ColType::Bool,
        ];
        let layout = RowLayout::new(&types);
        let mut buf = Vec::new();
        for _ in 0..5_000 {
            let mut vals: Vec<Value> = types.iter().map(|t| random_value(&mut rng, *t, true)).collect();
            vals[0] = Value::Id(rng.next());
            let Value::Id(id) = vals[0] else { unreachable!() };
            layout.encode(&vals, &mut buf);
            assert_eq!(layout.decode(&buf, id), vals);
            for (c, v) in vals.iter().enumerate().skip(1) {
                assert_eq!(layout.is_null(&buf, c), v.is_null());
                if let Value::Text(s) = v {
                    assert_eq!(layout.text(&buf, c), Some(&**s));
                }
            }
        }
    }

    /// Une colonne `file` porte la référence, le nom, la taille et le type,
    /// jamais le contenu ; elle ne se lit pas comme un texte.
    #[test]
    fn file_columns_round_trip_without_content() {
        let mut rng = Rng(99);
        let types = [ColType::Id, ColType::Text, ColType::File, ColType::Int, ColType::File];
        let layout = RowLayout::new(&types);
        assert_eq!(layout.file_cols(), &[2, 4]);
        let mut buf = Vec::new();
        for _ in 0..2_000 {
            let mut vals: Vec<Value> = types.iter().map(|t| random_value(&mut rng, *t, true)).collect();
            vals[0] = Value::Id(7);
            layout.encode(&vals, &mut buf);
            assert_eq!(layout.decode(&buf, 7), vals);
            assert_eq!(layout.text(&buf, 2), None);
        }
        // Le contenu d'un fichier reçu n'entre pas dans la ligne.
        let mut content = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        content.resize(1000, 7);
        let received = FileValue::received("a.png", &content);
        let vals = vec![
            Value::Id(1),
            Value::Null,
            Value::File(Box::new(received.clone())),
            Value::Null,
            Value::Null,
        ];
        layout.encode(&vals, &mut buf);
        assert!(buf.len() < 60, "{}", buf.len());
        let Value::File(back) = layout.get(&buf, 1, 2) else {
            panic!()
        };
        assert_eq!((back.kind, back.size, &*back.name), (FileKind::Png, 1000, "a.png"));
        assert_eq!(back.content, None);
    }

    /// `[encode_text_prefix, prefix_end)` contient la clé d'un texte si et
    /// seulement s'il commence par le préfixe : pour tout UTF-8, octet nul et
    /// plus grand caractère compris, dans les deux sens, nuls devant ou
    /// derrière, et jamais la clé d'un `null`.
    #[test]
    fn text_prefix_range_is_exact() {
        let alphabet = ["a", "b", "z", "é", "日", "\0", "\u{7f}", "\u{10FFFF}"];
        let mut texts = vec![String::new()];
        let mut from = 0;
        for _ in 0..3 {
            let until = texts.len();
            for i in from..until {
                for c in alphabet {
                    texts.push(format!("{}{c}", texts[i]));
                }
            }
            from = until;
        }
        assert_eq!(texts.len(), 1 + 8 + 64 + 512);
        let prefixes: Vec<&String> = texts.iter().filter(|t| t.chars().count() <= 2).collect();
        for (nullable, desc, nulls_first) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, false, true),
            (true, true, false),
            (true, true, true),
        ] {
            let spec = KeyCol {
                col: 1,
                ty: ColType::Text,
                nullable,
                desc,
                nulls_first,
            };
            // Après une colonne d'égalité, et suivie de l'identifiant.
            let head = [7u8, 0xFF];
            let key = |v: &Value| {
                let mut k = head.to_vec();
                encode_key_part(&mut k, &spec, v);
                k.extend_from_slice(&42u64.to_be_bytes());
                k
            };
            let null_key = key(&Value::Null);
            for p in &prefixes {
                let mut start = head.to_vec();
                encode_text_prefix(&mut start, &spec, p);
                let end = prefix_end(&start);
                let inside = |k: &[u8]| k >= start.as_slice() && end.as_deref().is_none_or(|e| k < e);
                assert!(start.starts_with(&head));
                // La borne haute existe : le début porte toujours un octet
                // sous `0xFF` (ici celui de l'égalité).
                assert!(end.is_some());
                for t in &texts {
                    assert_eq!(
                        inside(&key(&Value::text(t))),
                        t.starts_with(p.as_str()),
                        "{t:?} / {p:?} / {spec:?}"
                    );
                }
                if nullable {
                    assert!(!inside(&null_key), "null / {p:?} / {spec:?}");
                }
            }
        }
        // Sans rien devant, en ordre décroissant : l'octet nul du préfixe
        // devient `0xFF`, et la borne haute passe par l'octet suivant. Un
        // préfixe vide n'a pas de début, donc pas de borne haute : tout.
        let spec = KeyCol {
            col: 1,
            ty: ColType::Text,
            nullable: false,
            desc: true,
            nulls_first: false,
        };
        let mut start = Vec::new();
        encode_text_prefix(&mut start, &spec, "\0");
        assert_eq!(start, [0xFF, 0x00]);
        assert_eq!(prefix_end(&start), Some(vec![0xFF, 0x01]));
        let mut start = Vec::new();
        encode_text_prefix(&mut start, &spec, "");
        assert_eq!(prefix_end(&start), None);
    }

    #[test]
    fn prefix_end_bounds() {
        assert_eq!(prefix_end(&[1, 2]), Some(vec![1, 3]));
        assert_eq!(prefix_end(&[1, 0xFF]), Some(vec![2]));
        assert_eq!(prefix_end(&[0xFF, 0xFF]), None);
        assert_eq!(prefix_end(&[]), None);
    }

    /// Une clé de colonnes de largeur fixe se relit à l'identique, quels que
    /// soient l'ordre, le sens et la place des nuls.
    #[test]
    fn decode_key_round_trip() {
        let mut rng = Rng(7);
        let types = [
            ColType::Id,
            ColType::Int,
            ColType::Date,
            ColType::Bool,
            ColType::Timestamp,
            ColType::Enum(0),
        ];
        for _ in 0..5000 {
            let n = 1 + (rng.next() % 4) as usize;
            let cols: Vec<KeyCol> = (0..n)
                .map(|c| KeyCol {
                    col: c + 1,
                    ty: types[(rng.next() % 6) as usize],
                    nullable: rng.next().is_multiple_of(2),
                    desc: rng.next().is_multiple_of(2),
                    nulls_first: rng.next().is_multiple_of(2),
                })
                .collect();
            let vals: Vec<Value> = cols.iter().map(|c| random_value(&mut rng, c.ty, c.nullable)).collect();
            let mut key = Vec::new();
            for (c, v) in cols.iter().zip(&vals) {
                encode_key_part(&mut key, c, v);
            }
            key.extend_from_slice(&42u64.to_be_bytes());
            let mut back = vec![Value::Null; n + 1];
            assert!(key_decodable(&cols));
            assert!(decode_key(&cols, &key, &mut back));
            assert_eq!(&back[1..], vals.as_slice(), "{cols:?}");
            assert!(!decode_key(&cols, &key[..key.len() - 9], &mut back) || vals.last().unwrap().is_null());
        }
        let text = [KeyCol {
            col: 1,
            ty: ColType::Text,
            nullable: false,
            desc: false,
            nulls_first: false,
        }];
        assert!(!key_decodable(&text));
    }

    /// Un `decimal(s)` se range et s'ordonne comme l'entier mis à l'échelle :
    /// l'ordre des octets de la clé est l'ordre numérique, négatifs compris,
    /// et la ligne comme la clé se relisent à l'identique.
    #[test]
    fn decimal_keys_sort_numerically() {
        use crate::value::parse_decimal;
        let texts = [
            "-92233720368547758.08",
            "-1000.00",
            "-3.00",
            "-0.50",
            "-0.01",
            "0.00",
            "0.01",
            "0.05",
            "0.50",
            "9.99",
            "10.00",
            "12.50",
            "100.00",
            "92233720368547758.07",
        ];
        let vals: Vec<Value> = texts.iter().map(|t| Value::Int(parse_decimal(t, 2).unwrap())).collect();
        for desc in [false, true] {
            let spec = KeyCol {
                col: 1,
                ty: ColType::Decimal(2),
                nullable: false,
                desc,
                nulls_first: false,
            };
            let keys: Vec<Vec<u8>> = vals
                .iter()
                .map(|v| {
                    let mut k = Vec::new();
                    encode_key_part(&mut k, &spec, v);
                    k
                })
                .collect();
            for w in keys.windows(2) {
                assert!(if desc { w[0] > w[1] } else { w[0] < w[1] }, "{desc}");
            }
            for (k, v) in keys.iter().zip(&vals) {
                let mut back = vec![Value::Null; 2];
                assert!(decode_key(&[spec], k, &mut back));
                assert_eq!(&back[1], v);
            }
        }
        // Dans une ligne : huit octets, comme un `int`, et la même ligne.
        let dec = RowLayout::new(&[ColType::Id, ColType::Decimal(2), ColType::Text, ColType::Decimal(9)]);
        let int = RowLayout::new(&[ColType::Id, ColType::Int, ColType::Text, ColType::Int]);
        let mut rng = Rng(5);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for _ in 0..2_000 {
            let row = vec![
                Value::Id(3),
                random_value(&mut rng, ColType::Decimal(2), true),
                random_value(&mut rng, ColType::Text, true),
                random_value(&mut rng, ColType::Decimal(9), true),
            ];
            dec.encode(&row, &mut a);
            int.encode(&row, &mut b);
            assert_eq!(a, b);
            assert_eq!(dec.decode(&a, 3), row);
        }
    }

    #[test]
    fn an_encoded_row_is_well_formed_and_a_damaged_one_is_not() {
        let mut rng = Rng(0x5EED_1234_ABCD_0001);
        let types = [
            ColType::Id,
            ColType::Text,
            ColType::Int,
            ColType::File,
            ColType::Bool,
            ColType::Json,
            ColType::Date,
        ];
        let layout = RowLayout::new(&types);
        let mut row = Vec::new();
        for _ in 0..2_000 {
            let vals: Vec<Value> = types.iter().map(|t| random_value(&mut rng, *t, true)).collect();
            layout.encode(&vals, &mut row);
            assert!(layout.is_well_formed(&row), "{vals:?}");
            // Tronquée, allongée : refusée, sans lecture hors de la ligne.
            assert!(!layout.is_well_formed(&row[..row.len() - 1]));
            let mut longer = row.clone();
            longer.push(0);
            assert!(!layout.is_well_formed(&longer));
        }
        // Un booléen qui n'est ni 0 ni 1, un texte qui n'est pas UTF-8.
        let flat = RowLayout::new(&[ColType::Id, ColType::Bool, ColType::Text]);
        flat.encode(&[Value::Id(1), Value::Bool(true), Value::Text("é".into())], &mut row);
        assert!(flat.is_well_formed(&row));
        let mut bad = row.clone();
        bad[1] = 2;
        assert!(!flat.is_well_formed(&bad));
        let mut bad = row.clone();
        let n = bad.len();
        bad[n - 1] = 0xff;
        assert!(!flat.is_well_formed(&bad));
        // N'importe quels octets : jamais de panique.
        for len in 0..64 {
            let junk: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
            let _ = layout.is_well_formed(&junk);
            let _ = flat.is_well_formed(&junk);
        }
        assert!(!flat.is_well_formed(&[0xff]));
    }
}
