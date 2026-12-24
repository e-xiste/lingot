//! Corps `multipart/form-data` d'un formulaire qui envoie un fichier
//! (RFC 7578). Analyse stricte, écrite à la main : tout ce qui n'est pas la
//! forme qu'envoient les navigateurs et `curl` est refusé, sans rien deviner.
//!
//! ```text
//! --frontière CRLF
//! Content-Disposition: form-data; name="doc"; filename="a.pdf" CRLF
//! Content-Type: application/pdf CRLF          (facultatif, jamais cru)
//! CRLF
//! <octets> CRLF
//! --frontière-- [CRLF]
//! ```
//!
//! Le type déclaré par une partie est ignoré : le type d'un fichier se
//! reconnaît à son contenu.

/// Longueur maximale d'une frontière (RFC 2046).
pub const MAX_BOUNDARY: usize = 70;
/// Taille maximale des en-têtes d'une partie. Rapport n° 84, m9 : 8 Kio,
/// pour qu'un nom de fichier de 1 024 caractères de 4 octets passe.
pub const MAX_PART_HEAD: usize = 8 << 10;

/// Une partie du corps.
#[derive(Debug, PartialEq, Eq)]
pub struct Part<'a> {
    pub name: String,
    /// Nom d'origine, tel qu'envoyé : présent pour un champ fichier.
    pub filename: Option<String>,
    pub data: &'a [u8],
}

/// La frontière annoncée par `Content-Type`. `Ok(None)` : ce n'est pas du
/// `multipart/form-data`. `Err` : c'en est, mais la frontière manque ou n'est
/// pas admise.
pub fn boundary(content_type: &str) -> Result<Option<&str>, &'static str> {
    let mut parts = content_type.split(';');
    let media = parts.next().unwrap_or("").trim();
    if !media.eq_ignore_ascii_case("multipart/form-data") {
        return Ok(None);
    }
    let mut found = None;
    for p in parts {
        let Some((key, value)) = p.split_once('=') else {
            return Err("malformed `Content-Type` parameter");
        };
        if !key.trim().eq_ignore_ascii_case("boundary") {
            return Err("unexpected `Content-Type` parameter: only `boundary` is accepted");
        }
        if found.is_some() {
            return Err("`boundary` is given twice");
        }
        let value = value.trim();
        let value = match value.strip_prefix('"') {
            Some(q) => q.strip_suffix('"').ok_or("unterminated quoted `boundary`")?,
            None => value,
        };
        found = Some(value);
    }
    let b = found.ok_or("`Content-Type: multipart/form-data` has no `boundary`")?;
    // Les caractères de la RFC 2046, sans l'espace.
    let allowed = |c: u8| c.is_ascii_alphanumeric() || b"'()+_,-./:=?".contains(&c);
    if b.is_empty() || b.len() > MAX_BOUNDARY || !b.bytes().all(allowed) {
        return Err("`boundary` must be 1 to 70 characters among letters, digits and '()+_,-./:=?");
    }
    Ok(Some(b))
}

/// Position de `needle` dans `hay` à partir de `from`.
fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let first = *needle.first()?;
    let mut i = from;
    while i + needle.len() <= hay.len() {
        // Saut au prochain premier octet, puis comparaison entière.
        i += hay[i..=hay.len() - needle.len()].iter().position(|&b| b == first)?;
        if hay[i..].starts_with(needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

const BAD_DISPOSITION: &str = "malformed `Content-Disposition`: write `form-data; name=\"field\"` or `form-data; name=\"field\"; filename=\"name\"`";

/// Lit `form-data; name="..."[; filename="..."]`. Dans une valeur, `\"` vaut
/// un guillemet (forme de `curl`) ; toute autre barre oblique inverse est
/// gardée telle quelle (`C:\dossier\a.pdf`). Rend le nom du champ et le nom
/// du fichier.
fn disposition(value: &str) -> Result<(String, Option<String>), &'static str> {
    let value = value.trim();
    let (kind, mut rest) = value.split_at(value.find(';').unwrap_or(value.len()));
    if !kind.trim().eq_ignore_ascii_case("form-data") {
        return Err("a part must be `Content-Disposition: form-data`");
    }
    let (mut name, mut filename) = (None, None);
    while let Some(after) = rest.strip_prefix(';') {
        let (key, tail) = after.split_once('=').ok_or(BAD_DISPOSITION)?;
        let tail = tail.strip_prefix('"').ok_or(BAD_DISPOSITION)?;
        let mut val = String::new();
        let mut end = None;
        let mut chars = tail.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    end = Some(i + 1);
                    break;
                }
                '\\' if chars.peek().is_some_and(|n| n.1 == '"') => {
                    chars.next();
                    val.push('"');
                }
                c => val.push(c),
            }
        }
        let slot = match key.trim() {
            "name" => &mut name,
            "filename" => &mut filename,
            _ => return Err("unexpected `Content-Disposition` parameter: only `name` and `filename` are accepted"),
        };
        if slot.is_some() {
            return Err("a `Content-Disposition` parameter is given twice");
        }
        *slot = Some(val);
        rest = tail[end.ok_or(BAD_DISPOSITION)?..].trim_start();
    }
    if !rest.is_empty() {
        return Err(BAD_DISPOSITION);
    }
    Ok((name.ok_or("a part has no `name`")?, filename))
}

/// En-têtes d'une partie : `Content-Disposition`, une fois, et au plus un
/// `Content-Type`, qui n'est pas lu.
fn part_head(head: &[u8]) -> Result<(String, Option<String>), &'static str> {
    let head = std::str::from_utf8(head).map_err(|_| "a part header is not valid UTF-8")?;
    let mut found = None;
    let mut typed = false;
    for line in head.split("\r\n") {
        let (key, value) = line.split_once(':').ok_or("malformed part header")?;
        if key.eq_ignore_ascii_case("content-disposition") {
            if found.is_some() {
                return Err("a part has two `Content-Disposition` headers");
            }
            found = Some(disposition(value)?);
        } else if key.eq_ignore_ascii_case("content-type") && !typed {
            typed = true;
        } else {
            return Err("unexpected part header: only `Content-Disposition` and one `Content-Type` are accepted");
        }
    }
    found.ok_or("a part has no `Content-Disposition` header")
}

/// Découpe un corps en parties. `max_parts` : au-delà, le corps est refusé.
/// Deux parties ne portent jamais le même nom.
pub fn parse<'a>(body: &'a [u8], boundary: &str, max_parts: usize) -> Result<Vec<Part<'a>>, &'static str> {
    walk(body, boundary, max_parts, false).map(|(parts, _)| parts)
}

/// La partie que la fin d'un début de corps coupe : son nom, si elle porte
/// un nom de fichier, et les octets de contenu déjà reçus.
#[derive(Debug, PartialEq, Eq)]
pub struct Cut {
    pub name: String,
    pub file: bool,
    pub seen: usize,
}

/// Découpe le **début** d'un corps, coupé à la borne de lecture : les
/// parties complètes, analysées aussi strictement que par `parse`, et la
/// partie coupée si ses en-têtes sont complets (`None` si la coupure tombe
/// dans une ligne de frontière ou dans des en-têtes). Sert à répondre
/// `file_too_large` à un corps trop long sans le garder en mémoire.
pub fn parse_prefix<'a>(
    body: &'a [u8],
    boundary: &str,
    max_parts: usize,
) -> Result<(Vec<Part<'a>>, Option<Cut>), &'static str> {
    walk(body, boundary, max_parts, true)
}

/// Parties entières d'un corps ; `prefix` : le corps peut s'arrêter
/// n'importe où, et la partie coupée est rendue à part.
type Walked<'a> = (Vec<Part<'a>>, Option<Cut>);

fn walk<'a>(body: &'a [u8], boundary: &str, max_parts: usize, prefix: bool) -> Result<Walked<'a>, &'static str> {
    let truncated = "the body ends before the closing boundary `--<boundary>--`";
    let mut delim = Vec::with_capacity(boundary.len() + 4);
    delim.extend_from_slice(b"\r\n--");
    delim.extend_from_slice(boundary.as_bytes());
    // Le premier délimiteur n'est pas précédé d'un saut de ligne.
    if !body.starts_with(&delim[2..]) {
        return Err("the body must start with `--<boundary>`");
    }
    let mut at = delim.len() - 2;
    let mut parts: Vec<Part<'a>> = Vec::new();
    loop {
        match body.get(at..at + 2) {
            Some(b"--") => {
                // Fin : rien après, sinon un saut de ligne.
                return match &body[at + 2..] {
                    b"" | b"\r\n" => Ok((parts, None)),
                    _ => Err("unexpected bytes after the closing boundary"),
                };
            }
            Some(b"\r\n") => at += 2,
            Some(_) => return Err("a boundary line must end with CRLF, or with `--` for the last one"),
            None if prefix => return Ok((parts, None)),
            None => return Err(truncated),
        }
        if parts.len() == max_parts {
            return Err(TOO_MANY_PARTS);
        }
        let window = &body[at..body.len().min(at + MAX_PART_HEAD + 4)];
        let Some(head_len) = find(window, b"\r\n\r\n", 0) else {
            if window.len() < MAX_PART_HEAD + 4 {
                return if prefix { Ok((parts, None)) } else { Err(truncated) };
            }
            return Err("the headers of a part are longer than 8192 bytes");
        };
        let (name, filename) = part_head(&body[at..at + head_len])?;
        if parts.iter().any(|p| p.name == name) {
            return Err(SAME_NAME);
        }
        let start = at + head_len + 4;
        let Some(end) = find(body, &delim, start) else {
            if prefix {
                let seen = body.len() - start;
                let file = filename.is_some();
                return Ok((parts, Some(Cut { name, file, seen })));
            }
            return Err(truncated);
        };
        parts.push(Part {
            name,
            filename,
            data: &body[start..end],
        });
        at = end + delim.len();
    }
}

/// Un champ fichier reçu en flux par `Splitter` : écrit sur le disque, jamais
/// gardé en mémoire.
#[derive(Debug)]
pub struct SpoolPart {
    pub name: String,
    /// Octets reçus, au-delà de la borne compris.
    pub size: u64,
    /// Plus grand que sa borne : rien n'est gardé.
    pub over: bool,
    /// Le contenu entier, s'il tient dans sa borne et que la partie est
    /// complète.
    pub done: Option<lingot_store::objects::Spooled>,
}

/// Un champ fichier en cours de réception. Son fichier d'attente n'est créé
/// qu'au premier octet : une partie vide n'écrit rien (rapport n° 59, G1).
struct Receiving {
    name: String,
    limit: u64,
    spool: Option<lingot_store::objects::Spool>,
}

enum State {
    /// Avant la première ligne de frontière.
    Start,
    /// Hors du contenu d'un fichier : tout va au squelette.
    Outside,
    /// Dans le contenu d'un fichier : tout va à son fichier d'attente, sauf
    /// ce qui peut être le début du délimiteur suivant (`tail`).
    File(Box<Receiving>),
    /// La forme n'est plus suivie (fin du corps, partie mal formée) : tout va
    /// au squelette, que `parse` jugera.
    Opaque,
}

/// Pourquoi `Splitter::feed` s'arrête : le corps n'est pas lu plus loin.
#[derive(Debug)]
pub enum Refusal {
    /// Le disque refuse le fichier d'attente.
    Io(std::io::Error),
    /// Corps mal formé, vu dès le découpage : la raison, pour `bad_body`.
    Malformed(&'static str),
    /// Le contrôle posé par `gate` refuse le corps avant un fichier (jeton
    /// CSRF faux).
    Denied,
}

impl From<std::io::Error> for Refusal {
    fn from(e: std::io::Error) -> Self {
        Refusal::Io(e)
    }
}

/// Parties admises par défaut dans un corps découpé au fil de l'eau.
pub const MAX_PARTS: usize = 64;
/// Octets passés au squelette d'un coup, hors d'un fichier : le coût d'une
/// partie ne dépend pas de la taille du paquet reçu.
const STEP: usize = 2048;

pub const TOO_MANY_PARTS: &str = "the body has more parts than the form has fields";
pub const SAME_NAME: &str = "two parts have the same `name`";

/// Contrôle avant un fichier : le début du squelette (les parties déjà
/// reçues). `Some(true)` : admis, plus rien à contrôler ; `Some(false)` :
/// refusé ; `None` : on ne sait pas encore.
pub type Gate<'a> = Box<dyn Fn(&[u8]) -> Option<bool> + Send + Sync + 'a>;

/// Découpe un corps `multipart/form-data` au fil des octets reçus. Le
/// contenu des champs fichier (ceux pour lesquels `limit_of` rend une
/// borne) va sur le disque, dans un fichier d'attente du magasin d'objets ;
/// tout le reste (frontières, en-têtes, champs texte) forme le **squelette**,
/// gardé en mémoire : le même corps, chaque contenu de fichier retiré. Le
/// squelette s'analyse avec `parse` et `parse_prefix`, aussi strictement
/// qu'un corps entier ; un fichier y a un contenu vide, et sa partie reçue
/// est dans `files`, dans l'ordre.
///
/// Une seule boucle, sans récursion ni copie du reste du paquet (rapport
/// n° 59, G1) : le nombre de parties est borné dès le découpage, un second
/// fichier du même champ est refusé avant d'ouvrir son fichier d'attente,
/// et une partie vide n'écrit rien.
pub struct Splitter<'a, F: Fn(&str) -> Option<u64>> {
    delim: Vec<u8>,
    spool_dir: std::path::PathBuf,
    limit_of: F,
    max_parts: usize,
    gate: Option<Gate<'a>>,
    /// Parties dont les en-têtes ont été lus.
    parts: usize,
    pub skeleton: Vec<u8>,
    /// Position du squelette juste après le dernier délimiteur lu.
    cursor: usize,
    /// Partie texte en cours : position de son contenu, et d'où reprendre la
    /// recherche du délimiteur.
    text: Option<(usize, usize)>,
    state: State,
    tail: Vec<u8>,
    pub files: Vec<SpoolPart>,
}

impl<'a, F: Fn(&str) -> Option<u64>> Splitter<'a, F> {
    pub fn new(boundary: &str, spool_dir: &std::path::Path, limit_of: F) -> Self {
        let mut delim = Vec::with_capacity(boundary.len() + 4);
        delim.extend_from_slice(b"\r\n--");
        delim.extend_from_slice(boundary.as_bytes());
        Splitter {
            delim,
            spool_dir: spool_dir.to_path_buf(),
            limit_of,
            max_parts: MAX_PARTS,
            gate: None,
            parts: 0,
            skeleton: Vec::new(),
            cursor: 0,
            text: None,
            state: State::Start,
            tail: Vec::new(),
            files: Vec::new(),
        }
    }

    /// Borne du nombre de parties : au-delà, `feed` refuse le corps.
    pub fn max_parts(mut self, n: usize) -> Self {
        self.max_parts = n;
        self
    }

    /// Contrôle appelé avant d'ouvrir chaque fichier, tant qu'il n'a pas
    /// répondu.
    pub fn gate(mut self, gate: Gate<'a>) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Le contenu d'un fichier est en cours de réception.
    pub fn in_file(&self) -> bool {
        matches!(self.state, State::File(_))
    }

    /// Octets de fichier reçus jusqu'ici, toutes parties confondues (au-delà
    /// d'une borne compris).
    pub fn file_bytes(&self) -> u64 {
        let open = match &self.state {
            State::File(cur) => cur.spool.as_ref().map_or(0, |s| s.size()),
            _ => 0,
        };
        self.files.iter().map(|f| f.size).sum::<u64>() + open
    }

    /// Ajoute des octets reçus. Après un refus, le corps n'est plus à lire.
    pub fn feed(&mut self, data: &[u8]) -> Result<(), Refusal> {
        let mut rest = data;
        while !rest.is_empty() {
            match self.state {
                State::File(_) => {
                    let used = self.file_data(rest)?;
                    rest = &rest[used..];
                }
                State::Opaque => {
                    self.skeleton.extend_from_slice(rest);
                    return Ok(());
                }
                State::Start | State::Outside => {
                    let take = rest.len().min(STEP);
                    self.skeleton.extend_from_slice(&rest[..take]);
                    match self.walk()? {
                        // Entré dans un fichier : ce qui suit ses en-têtes
                        // n'est pas du squelette.
                        Some(data_at) => {
                            let unread = self.skeleton.len().saturating_sub(data_at).min(take);
                            self.skeleton.truncate(data_at);
                            rest = &rest[take - unread..];
                        }
                        None => rest = &rest[take..],
                    }
                }
            }
        }
        Ok(())
    }

    /// Écrit des octets du fichier en cours.
    fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        let State::File(cur) = &mut self.state else {
            return Ok(());
        };
        if data.is_empty() {
            return Ok(());
        }
        if cur.spool.is_none() {
            cur.spool = Some(lingot_store::objects::Spool::create(&self.spool_dir, cur.limit)?);
        }
        match cur.spool.as_mut() {
            Some(s) => s.write(data),
            None => Ok(()),
        }
    }

    /// Le délimiteur suit : la partie fichier est finie.
    fn close(&mut self) -> std::io::Result<()> {
        let State::File(cur) = std::mem::replace(&mut self.state, State::Outside) else {
            return Ok(());
        };
        let Receiving { name, spool, .. } = *cur;
        let part = match spool {
            None => SpoolPart {
                name,
                size: 0,
                over: false,
                done: None,
            },
            Some(spool) => {
                let (size, over) = (spool.size(), spool.over());
                let done = if over { None } else { Some(spool.finish()?) };
                SpoolPart { name, size, over, done }
            }
        };
        self.files.push(part);
        self.skeleton.extend_from_slice(&self.delim);
        self.cursor = self.skeleton.len();
        Ok(())
    }

    /// Contenu d'un fichier : jusqu'au délimiteur, sur le disque. Rend le
    /// nombre d'octets de `data` consommés (tous, sauf si le délimiteur est
    /// trouvé : ce qui le suit retourne au squelette).
    fn file_data(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let dl = self.delim.len();
        let tail = std::mem::take(&mut self.tail);
        if data.len() < dl {
            // Petit paquet : recollé à ce qui était retenu.
            let mut buf = tail;
            buf.extend_from_slice(data);
            return match find(&buf, &self.delim, 0) {
                Some(p) => {
                    self.write(&buf[..p])?;
                    self.close()?;
                    Ok(p + dl - (buf.len() - data.len()))
                }
                None => {
                    let keep = buf.len().min(dl - 1);
                    self.write(&buf[..buf.len() - keep])?;
                    self.tail = buf[buf.len() - keep..].to_vec();
                    Ok(data.len())
                }
            };
        }
        // Un délimiteur à cheval sur ce qui était retenu et ce paquet.
        if !tail.is_empty() {
            let mut joint = tail.clone();
            joint.extend_from_slice(&data[..dl - 1]);
            if let Some(p) = find(&joint, &self.delim, 0) {
                self.write(&tail[..p])?;
                self.close()?;
                return Ok(p + dl - tail.len());
            }
            self.write(&tail)?;
        }
        match find(data, &self.delim, 0) {
            Some(p) => {
                self.write(&data[..p])?;
                self.close()?;
                Ok(p + dl)
            }
            None => {
                let keep = dl - 1;
                self.write(&data[..data.len() - keep])?;
                self.tail = data[data.len() - keep..].to_vec();
                Ok(data.len())
            }
        }
    }

    /// Suit les parties du squelette. Rend la position du contenu d'un
    /// fichier dès que ses en-têtes sont lus (l'état passe à `File`), sinon
    /// `None` : il faut d'autres octets.
    fn walk(&mut self) -> Result<Option<usize>, Refusal> {
        loop {
            match self.state {
                State::Opaque | State::File(_) => return Ok(None),
                State::Start => {
                    let first = &self.delim[2..];
                    if self.skeleton.len() < first.len() {
                        if !first.starts_with(&self.skeleton) {
                            self.state = State::Opaque;
                        }
                        return Ok(None);
                    }
                    if !self.skeleton.starts_with(first) {
                        self.state = State::Opaque;
                        return Ok(None);
                    }
                    self.cursor = first.len();
                    self.state = State::Outside;
                }
                State::Outside => {
                    if let Some((_, from)) = self.text {
                        match find(&self.skeleton, &self.delim, from) {
                            Some(e) => {
                                self.text = None;
                                self.cursor = e + self.delim.len();
                            }
                            None => {
                                let from = self.skeleton.len().saturating_sub(self.delim.len() - 1).max(from);
                                if let Some(t) = self.text.as_mut() {
                                    t.1 = from;
                                }
                                return Ok(None);
                            }
                        }
                    }
                    let at = self.cursor;
                    match self.skeleton.get(at..at + 2) {
                        None => return Ok(None),
                        Some(b"\r\n") => {}
                        Some(_) => {
                            // `--` (la fin) ou une forme fautive : le reste
                            // n'est plus qu'au squelette.
                            self.state = State::Opaque;
                            return Ok(None);
                        }
                    }
                    let start = at + 2;
                    let end = self.skeleton.len().min(start + MAX_PART_HEAD + 4);
                    let Some(head_len) = find(&self.skeleton[start..end], b"\r\n\r\n", 0) else {
                        if end - start >= MAX_PART_HEAD + 4 {
                            self.state = State::Opaque;
                        }
                        return Ok(None);
                    };
                    let data = start + head_len + 4;
                    let file = match part_head(&self.skeleton[start..start + head_len]) {
                        Ok((name, Some(_))) => (self.limit_of)(&name).map(|l| (name, l)),
                        Ok(_) => None,
                        Err(_) => {
                            self.state = State::Opaque;
                            return Ok(None);
                        }
                    };
                    // Borné ici, pas à la fin du corps.
                    self.parts += 1;
                    if self.parts > self.max_parts {
                        self.state = State::Opaque;
                        return Err(Refusal::Malformed(TOO_MANY_PARTS));
                    }
                    match file {
                        Some((name, limit)) => {
                            if self.files.iter().any(|f| f.name == name) {
                                self.state = State::Opaque;
                                return Err(Refusal::Malformed(SAME_NAME));
                            }
                            if let Some(gate) = &self.gate {
                                match gate(&self.skeleton[..start]) {
                                    Some(true) => self.gate = None,
                                    Some(false) => {
                                        self.state = State::Opaque;
                                        return Err(Refusal::Denied);
                                    }
                                    None => {}
                                }
                            }
                            self.state = State::File(Box::new(Receiving {
                                name,
                                limit,
                                spool: None,
                            }));
                            return Ok(Some(data));
                        }
                        None => {
                            self.text = Some((data, data));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part<'a>(name: &str, filename: Option<&str>, data: &'a [u8]) -> Part<'a> {
        Part {
            name: name.into(),
            filename: filename.map(String::from),
            data,
        }
    }

    #[test]
    fn boundary_of_the_content_type() {
        assert_eq!(boundary("application/x-www-form-urlencoded"), Ok(None));
        assert_eq!(boundary("multipart/mixed; boundary=x"), Ok(None));
        assert_eq!(
            boundary("multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxkTrZu0gW"),
            Ok(Some("----WebKitFormBoundary7MA4YWxkTrZu0gW"))
        );
        assert_eq!(
            boundary("Multipart/Form-Data;boundary=\"----geckoformboundary1f2e\""),
            Ok(Some("----geckoformboundary1f2e"))
        );
        assert_eq!(
            boundary("multipart/form-data; boundary=------------------------d74496d66958873e"),
            Ok(Some("------------------------d74496d66958873e"))
        );
        let seventy = "b".repeat(70);
        assert_eq!(
            boundary(&format!("multipart/form-data; boundary={seventy}")),
            Ok(Some(seventy.as_str()))
        );
        for bad in [
            "multipart/form-data",
            "multipart/form-data; boundary=",
            "multipart/form-data; boundary=\"\"",
            "multipart/form-data; boundary=\"abc",
            "multipart/form-data; boundary=a b",
            "multipart/form-data; boundary=a\"b",
            "multipart/form-data; boundary=a; boundary=b",
            "multipart/form-data; charset=utf-8; boundary=a",
            "multipart/form-data; boundary",
            &format!("multipart/form-data; boundary={seventy}b"),
        ] {
            assert!(boundary(bad).is_err(), "{bad}");
        }
    }

    /// Ce qu'envoient Chrome, Firefox et curl.
    #[test]
    fn bodies_of_the_usual_clients() {
        let chrome = b"------WebKitFormBoundaryAbC\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\ntok\r\n------WebKitFormBoundaryAbC\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"r\xC3\xA9sum\xC3\xA9.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.7\r\n------WebKitFormBoundaryAbC--\r\n";
        assert_eq!(
            parse(chrome, "----WebKitFormBoundaryAbC", 8).unwrap(),
            vec![
                part("_csrf", None, b"tok"),
                part("doc", Some("résumé.pdf"), b"%PDF-1.7")
            ]
        );
        let firefox = b"-----------------------------1234567890\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"\"\r\nContent-Type: application/octet-stream\r\n\r\n\r\n-----------------------------1234567890--\r\n";
        assert_eq!(
            parse(firefox, "---------------------------1234567890", 8).unwrap(),
            vec![part("doc", Some(""), b"")]
        );
        // curl échappe le guillemet par une barre oblique inverse, et ne finit
        // pas toujours par un saut de ligne.
        let curl = b"--------------------------d74496d6\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"a\\\"b.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\r\n--------------------------d74496d6--";
        assert_eq!(
            parse(curl, "------------------------d74496d6", 8).unwrap(),
            vec![part("doc", Some("a\"b.png"), b"\x89PNG")]
        );
        assert_eq!(parse(b"--b--\r\n", "b", 8).unwrap(), vec![]);
    }

    #[test]
    fn content_is_kept_byte_for_byte() {
        // Sauts de ligne, frontière partielle, faux délimiteur sans le saut
        // de ligne qui le précède, zéros.
        let content: &[u8] = b"a\r\nb\r\n\r\n--X\r\n--XY\0\r\n-\r\n--XYZ0\r--XYZ\n--XYZ";
        let mut body = b"--XYZ\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"x\"\r\n\r\n".to_vec();
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n--XYZ--\r\n");
        // Le contenu contient `\r\n--XYZ0` : un délimiteur suivi d'autre chose
        // que CRLF ou `--` est un corps mal formé, pas un contenu deviné.
        assert!(parse(&body, "XYZ", 8).is_err());
        let content: &[u8] = b"a\r\nb\r\n\r\n--X\r\n--XY\0\r\n-\r\n-\r--XYZ\n--XYZ";
        let mut body = b"--XYZ\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"x\"\r\n\r\n".to_vec();
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n--XYZ--\r\n");
        assert_eq!(parse(&body, "XYZ", 8).unwrap(), vec![part("doc", Some("x"), content)]);
        // Tous les octets.
        let all: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        let mut body = b"--q\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"x\"\r\n\r\n".to_vec();
        body.extend_from_slice(&all);
        body.extend_from_slice(b"\r\n--q--");
        assert_eq!(parse(&body, "q", 8).unwrap()[0].data, all.as_slice());
    }

    #[test]
    fn hostile_names_are_read_as_sent() {
        let body = |disp: &str| format!("--b\r\nContent-Disposition: {disp}\r\n\r\nx\r\n--b--\r\n").into_bytes();
        let name_of = |disp: &str| parse(&body(disp), "b", 8).map(|p| p[0].filename.clone());
        assert_eq!(
            name_of("form-data; name=\"doc\"; filename=\"C:\\x\\y.pdf\""),
            Ok(Some("C:\\x\\y.pdf".into()))
        );
        assert_eq!(
            name_of("form-data; name=\"doc\"; filename=\"../../etc/passwd\""),
            Ok(Some("../../etc/passwd".into()))
        );
        assert_eq!(
            name_of("form-data; name=\"doc\"; filename=\"a%22b;c=d\""),
            Ok(Some("a%22b;c=d".into()))
        );
        assert_eq!(name_of("FORM-DATA;name=\"doc\";filename=\"a\""), Ok(Some("a".into())));
        for bad in [
            "attachment; name=\"doc\"",
            "form-data",
            "form-data; filename=\"a\"",
            "form-data; name=doc",
            "form-data; name=\"doc",
            "form-data; name=\"doc\" junk",
            "form-data; name=\"doc\"; name=\"x\"",
            "form-data; name=\"doc\"; filename*=UTF-8''a",
            "form-data; name=\"doc\"; size=\"3\"",
        ] {
            assert!(name_of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn malformed_bodies_are_refused() {
        let ok = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b--\r\n";
        assert!(parse(ok, "b", 8).is_ok());
        // Tronqué à chaque longueur : jamais accepté, jamais de panique.
        for n in 0..ok.len() - 2 {
            assert!(parse(&ok[..n], "b", 8).is_err(), "{n}");
        }
        let long = format!(
            "--b\r\nContent-Disposition: form-data; name=\"a\"; filename=\"{}\"\r\n\r\n1\r\n--b--\r\n",
            // Borne relevée à 8 Kio le 24 décembre 2026 (rapport n° 84, m9).
            "n".repeat(9000)
        );
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"preamble\r\n--b--\r\n".to_vec(),
            b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b--\r\njunk".to_vec(),
            // Deux parties du même nom.
            b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n2\r\n--b--\r\n".to_vec(),
            // En-têtes inconnus, en double, absents.
            b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\nX-Other: 1\r\n\r\n1\r\n--b--\r\n".to_vec(),
            b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\nContent-Type: a/b\r\nContent-Type: c/d\r\n\r\n1\r\n--b--\r\n".to_vec(),
            b"--b\r\nContent-Type: text/plain\r\n\r\n1\r\n--b--\r\n".to_vec(),
            b"--b\r\n\r\n1\r\n--b--\r\n".to_vec(),
            // Sauts de ligne nus.
            b"--b\nContent-Disposition: form-data; name=\"a\"\n\n1\n--b--\n".to_vec(),
            // Mauvaise frontière.
            b"--c\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--c--\r\n".to_vec(),
            // Nom qui n'est pas de l'UTF-8.
            b"--b\r\nContent-Disposition: form-data; name=\"\xff\"\r\n\r\n1\r\n--b--\r\n".to_vec(),
            long.into_bytes(),
        ];
        for c in &cases {
            assert!(
                parse(c, "b", 8).is_err(),
                "{}",
                String::from_utf8_lossy(&c[..c.len().min(80)])
            );
        }
        // Plus de parties que de champs.
        let three = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"c\"\r\n\r\n2\r\n--b\r\nContent-Disposition: form-data; name=\"d\"\r\n\r\n3\r\n--b--\r\n";
        assert_eq!(parse(three, "b", 3).map(|p| p.len()), Ok(3));
        assert!(parse(three, "b", 2).is_err());
    }

    #[test]
    fn the_start_of_a_body_gives_its_whole_parts_and_the_cut_one() {
        let body = b"--b\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\ntok\r\n--b\r\nContent-Disposition: form-data; name=\"_back\"\r\n\r\n/p/1\r\n--b\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"a.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n\xff\xd8\xff0123456789";
        let (parts, cut) = parse_prefix(body, "b", 8).unwrap();
        assert_eq!(parts, vec![part("_csrf", None, b"tok"), part("_back", None, b"/p/1")]);
        assert_eq!(
            cut,
            Some(Cut {
                name: "photo".into(),
                file: true,
                seen: 13
            })
        );
        // Coupé à chaque longueur : jamais de panique, jamais d'autre partie
        // que celles qui sont entières, et une partie coupée seulement quand
        // ses en-têtes sont complets.
        for n in 0..body.len() {
            match parse_prefix(&body[..n], "b", 8) {
                Ok((parts, cut)) => {
                    assert!(parts.len() <= 2, "{n}");
                    for (p, want) in parts.iter().zip([&b"tok"[..], &b"/p/1"[..]]) {
                        assert_eq!(p.data, want, "{n}");
                    }
                    if let Some(c) = cut {
                        assert!(["_csrf", "_back", "photo"].contains(&c.name.as_str()), "{n}");
                    }
                }
                Err(_) => assert!(n < 3, "only a body that does not start with the boundary: {n}"),
            }
        }
        // Une partie complète mal formée reste refusée, comme par `parse`.
        let bad = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\nX-Other: 1\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"f\"; filename=\"x\"\r\n\r\nabc";
        assert!(parse_prefix(bad, "b", 8).is_err());
        let twice = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b\r\nContent-Disposition: form-data; name=\"a\"; filename=\"x\"\r\n\r\nabc";
        assert!(parse_prefix(twice, "b", 8).is_err());
        // Un corps entier se lit pareil par les deux.
        let whole = b"--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--b--\r\n";
        assert_eq!(
            parse_prefix(whole, "b", 8).unwrap(),
            (parse(whole, "b", 8).unwrap(), None)
        );
    }
    /// Le squelette d'un corps reçu en morceaux de toute taille : les mêmes
    /// parties que `parse`, chaque contenu de fichier sur le disque, octet
    /// pour octet, et vide dans le squelette.
    #[test]
    fn a_body_split_on_the_fly_keeps_the_files_out_of_memory() {
        let dir = std::env::temp_dir().join(format!("lingot-splitter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let content: &[u8] = b"a\r\nb\r\n\r\n--X\r\n--XY\0\r\n-\r\n-\r--XYZ\n--XYZ";
        let mut body = b"--XYZ\r\nContent-Disposition: form-data; name=\"_csrf\"\r\n\r\ntok\r\n--XYZ\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"x.bin\"\r\n\r\n".to_vec();
        body.extend_from_slice(content);
        body.extend_from_slice(
            b"\r\n--XYZ\r\nContent-Disposition: form-data; name=\"empty\"; filename=\"\"\r\n\r\n\r\n--XYZ--\r\n",
        );
        for step in [1, 2, 3, 7, 64, body.len()] {
            let mut s = Splitter::new("XYZ", &dir, |n: &str| (n != "_csrf").then_some(1000));
            for chunk in body.chunks(step) {
                s.feed(chunk).unwrap();
            }
            let parts = parse(&s.skeleton, "XYZ", 8).unwrap();
            assert_eq!(
                parts,
                vec![
                    part("_csrf", None, b"tok"),
                    part("doc", Some("x.bin"), b""),
                    part("empty", Some(""), b"")
                ],
                "{step}"
            );
            assert_eq!(s.files.len(), 2, "{step}");
            let doc = s.files[0].done.as_ref().unwrap();
            assert_eq!(std::fs::read(doc.path()).unwrap(), content, "{step}");
            assert_eq!(doc.sha, lingot_store::objects::sha256(content));
            assert_eq!((s.files[1].size, s.files[1].over), (0, false));
        }
        // Au-delà de sa borne : la taille est comptée, rien n'est gardé.
        let mut s = Splitter::new("XYZ", &dir, |_: &str| Some(4));
        s.feed(&body).unwrap();
        assert!(s.files[0].over && s.files[0].done.is_none());
        assert_eq!(s.files[0].size, content.len() as u64);
        drop(s);
        // Coupé dans le fichier : le début se juge comme un corps coupé.
        let mut s = Splitter::new("XYZ", &dir, |n: &str| (n == "doc").then_some(1000));
        s.feed(&body[..body.len() - 80]).unwrap();
        assert!(s.in_file());
        let (parts, cut) = parse_prefix(&s.skeleton, "XYZ", 8).unwrap();
        assert_eq!(parts, vec![part("_csrf", None, b"tok")]);
        assert_eq!(cut.map(|c| (c.name, c.file)), Some(("doc".to_string(), true)));
        drop(s);
        // Rien ne reste dans le dossier d'attente.
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
