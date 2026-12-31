//! Programme vérifié : ce que le runtime exécute. Tout ce qui est
//! connaissable avant l'exécution est résolu ici (noms en indices, types,
//! index, ordre des jointures, contextes d'échappement).

pub use lingot_store::{ColType, FileKind, FileValue, Schema, Value};
pub use lingot_syntax::ast::{ArithOp, CmpOp, Method};
pub use lingot_syntax::template::{EscCtx, InputKind};

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Version du langage déclarée par `lingot = "x.y"` (issue #14) ;
    /// `language::UNDECLARED` sans la clé.
    pub language: crate::language::Version,
    pub name: String,
    pub port: u16,
    pub login_page: String,
    /// `[auth] login_page` est écrit dans `lingot.toml` (26 décembre 2026,
    /// #39) : sa page est alors exigée, comptes ou non.
    pub login_page_set: bool,
    pub password_min_length: usize,
    /// `[auth] import_password_cost = "reduced"` (15 décembre 2026) :
    /// `lingot import` hache les mots de passe à coût réduit, et la première
    /// connexion réussie de chaque compte refait son hachage au coût nominal.
    pub import_reduced_cost: bool,
    pub data_path: String,
    /// `[data] backup_dir` : dossier où le serveur écrit les sauvegardes que
    /// l'opérateur demande (`POST /_lingot/backup`). Relatif au répertoire
    /// du processus, comme `data_path` ; défaut : `backups` à côté du
    /// fichier de données.
    pub backup_dir: String,
    /// Fuseau de `today()`, nom IANA ; `UTC` par défaut.
    pub timezone: String,
    /// Nombre de mandataires de confiance devant Lingot ; 0 : l'adresse du
    /// client est celle de la connexion.
    pub proxies: usize,
    /// Échecs de connexion admis par minute, par adresse e-mail et par client.
    pub login_attempts_per_minute: u32,
    /// Inscriptions tentées admises par minute et par client (IPv4, ou /64
    /// en IPv6).
    pub signups_per_minute: u32,
    /// `[auth] session_days` (issue #6) : durée de vie d'une session et de
    /// son cookie, en jours ; 30 par défaut, de 1 à 400 (le plus qu'un
    /// navigateur garde un cookie).
    pub session_days: u32,
    /// `[extensions] budgets_per_minute` : budgets de carburant entiers
    /// qu'un appelant (compte, sinon adresse) peut dépenser par minute en
    /// appels d'extension (rapport n° 61, M1). Au-delà, `429
    /// extension_rate_limited`.
    pub ext_budgets_per_minute: u32,
    /// Les autres bornes de `[extensions]` (11 décembre 2026).
    pub ext: ExtBounds,
    /// Section `[operator]` : `None` si l'application n'en a pas.
    pub operator: Option<Operator>,
    /// `[uploads] max_file_bytes` : taille maximale d'un fichier téléversé.
    pub max_file_bytes: usize,
    /// `[uploads] max_request_bytes` : borne dure du corps d'un formulaire à
    /// fichier. Entre la borne de l'action et elle, le surplus est lu et
    /// jeté, et l'utilisateur revient au formulaire avec `file_too_large`.
    pub max_request_bytes: usize,
    /// `[uploads] max_image_input_bytes` : taille maximale d'une image reçue
    /// par un paramètre `file as image(n)`, avant sa réduction. L'image
    /// réduite respecte `max_file_bytes`.
    pub max_image_input_bytes: usize,
    /// `[server] max_rows_read` : lignes qu'une vue ou une action peut lire.
    pub max_rows_read: u64,
    /// `[server] max_view_rows` (28 décembre 2026) : borne de `limit n` et
    /// de `page n max m` ; 1 000 par défaut, relevable jusqu'à 100 000.
    pub max_view_rows: u64,
    /// `[server] max_exec_ms` (issue #1) : temps qu'une requête HTTP peut
    /// passer à lire, depuis son arrivée ; au-delà, `too_costly`.
    pub max_exec_ms: u64,
    /// `[server] max_action_ms` (rapport n° 72, N4) : processeur qu'une
    /// action peut prendre dans le fil d'écriture, que toutes les écritures
    /// attendent ; au-delà, `too_costly`, rien n'est écrit.
    pub max_action_ms: u64,
    /// `[server] max_export_rows` : lignes qu'un export `download ... as csv`
    /// envoie au plus ; au-delà, la réponse est interrompue.
    pub max_export_rows: u64,
    /// `[server] max_exports` et `max_exports_per_client` (31 décembre 2026,
    /// #46) : exports en cours dans le serveur, et par appelant ; au-delà,
    /// 503 `busy`.
    pub max_exports: usize,
    pub max_exports_per_client: usize,
    /// `[api.errors]` : (code du serveur, nom rendu dans les réponses JSON
    /// des routes `expose`). Vide sans la section.
    pub api_errors: Vec<(String, String)>,
    /// `[effects] concurrency` : appels sortants en cours au plus.
    pub effects_concurrency: usize,
    /// `[effects] timeout_seconds` : délai d'un appel sortant, tout compris.
    pub effects_timeout_seconds: u64,
    /// `[monitor.alerts]` : alertes de la supervision ; `None` sans la section.
    pub monitor_alerts: Option<MonitorAlerts>,
    /// Sections `[oidc.<nom>]` : fournisseurs d'identité, dans l'ordre du
    /// fichier. Vide sans section.
    pub oidc: Vec<OidcProvider>,
    /// `[i18n] languages` : codes des langues servies, la première par
    /// défaut. Vide sans la section : l'application n'a pas de catalogues.
    pub languages: Vec<String>,
    /// `[i18n] path = true` (9 décembre 2026) : la langue est dans le
    /// chemin, `/<code>/...` pour une autre langue que la première, la
    /// racine pour la première.
    pub lang_path: bool,
    /// `[ui]` : composants d'interface et feuille de style produite par
    /// Lingot. `None` sans la section.
    pub ui: Option<UiConfig>,
    /// `[client]` (10 décembre 2026) : hôtes tiers que les modules client
    /// peuvent joindre, et budget de JavaScript d'une application sans
    /// `[ui]`. `None` sans la section.
    pub client: Option<ClientConfig>,
    /// `[map]` (10 décembre 2026) : source de tuiles des cartes `ui="map"`.
    pub map: Option<MapConfig>,
    /// `[seo]` (9 décembre 2026) : origine publique du site et sitemap.
    /// `None` sans la section.
    pub seo: Option<SeoConfig>,
    /// `[server] tls_cert` et `tls_key` (9 décembre 2026) : TLS servi par
    /// Lingot lui-même. `None` sans elles : HTTP en clair, derrière un
    /// mandataire TLS (le cas recommandé).
    pub tls: Option<TlsConfig>,
    /// `[storage]` (10 décembre 2026) : magasin d'objets des fichiers
    /// téléversés et quotas. Par défaut : magasin local, sans quota.
    pub storage: StorageConfig,
}

/// Durée de validité d'une adresse signée du seau (`[storage]
/// signed_url_seconds`), en secondes : défaut et bornes. Sept jours est le
/// plafond de la signature AWS SigV4.
pub const SIGNED_URL_DEFAULT: u64 = 60;
pub const SIGNED_URL_MIN: u64 = 10;
pub const SIGNED_URL_MAX: u64 = 604_800;

/// `[storage]` : où vont les contenus des fichiers, et combien.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageConfig {
    /// `backend = "s3"` ; `None` : magasin local, à côté de la base.
    pub s3: Option<S3Config>,
    /// `max_bytes` : octets rangés par l'application (objets distincts).
    pub max_bytes: Option<u64>,
    /// `max_account_bytes` : octets des fichiers d'un compte.
    pub max_account_bytes: Option<u64>,
    /// `signed_url_seconds` (refonte du stockage, 10 décembre 2026) : avec
    /// un seau, un téléchargement est une redirection vers une adresse
    /// signée valable ce temps au plus.
    pub signed_url_seconds: u64,
}

impl Default for StorageConfig {
    fn default() -> Self {
        StorageConfig {
            s3: None,
            max_bytes: None,
            max_account_bytes: None,
            signed_url_seconds: SIGNED_URL_DEFAULT,
        }
    }
}

impl S3Config {
    /// L'origine du seau (`https://hôte[:port]`) : ce qu'une page doit
    /// admettre dans sa politique de contenu pour afficher une image du
    /// seau (`img-src`) ou y envoyer un fichier (`connect-src`).
    pub fn origin(&self) -> String {
        let scheme = if self.https { "https" } else { "http" };
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == if self.https { 443 } else { 80 } {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        }
    }
}

/// Un seau compatible S3 (Scaleway Object Storage, R2, MinIO). Ne porte
/// jamais les clés : seulement les noms de leurs secrets
/// (`LINGOT_SECRET_<NOM>`), lus au démarrage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct S3Config {
    /// L'URL telle qu'écrite (`https://s3.fr-par.scw.cloud`).
    pub endpoint: String,
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub region: String,
    pub bucket: String,
    /// Préfixe des clés d'objets (`app/`), vide par défaut.
    pub prefix: String,
    /// Noms des secrets de la clé d'accès et de la clé secrète.
    pub access_key: String,
    pub secret_key: String,
}

/// TLS natif (9 décembre 2026) : `[server] tls_cert`, `tls_key`,
/// `http_redirect_port`, `hsts_max_age`, `acme_webroot`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TlsConfig {
    /// Chaîne de certificats PEM, le certificat du site d'abord. Relatif au
    /// dossier du processus, comme `[data] path`.
    pub cert: String,
    /// Clé privée PEM (PKCS#8, PKCS#1 ou SEC1).
    pub key: String,
    /// Port HTTP en clair qui renvoie chaque requête vers HTTPS (308).
    pub redirect_port: Option<u16>,
    /// `Strict-Transport-Security: max-age=<n>` ; 0 : pas d'en-tête.
    pub hsts_max_age: u64,
    /// Dossier servi sous `/.well-known/acme-challenge/` par le port de
    /// redirection (le `--webroot` de certbot).
    pub acme_webroot: Option<String>,
}

/// `[server] hsts_max_age` par défaut : un an.
pub const DEFAULT_HSTS_MAX_AGE: u64 = 31_536_000;

/// `sitemap <vue>` d'une page (30 décembre 2026) : chaque ligne de la vue
/// (publique, sans paramètre) donne une adresse.
#[derive(Clone, Debug, PartialEq)]
pub struct SitemapSource {
    pub view: usize,
    /// (paramètre du chemin de la page, colonne de la vue qui le porte).
    pub cols: Vec<(usize, usize)>,
    /// Colonne `lastmod` (`date` ou `timestamp`), si la vue la rend.
    pub lastmod: Option<usize>,
}

/// Le sitemap fait à la demande : l'en-tête et les pages sans paramètre,
/// écrits à la vérification ; les pages à `sitemap <vue>` sont ajoutées à
/// chaque lecture.
#[derive(Clone, Debug, PartialEq)]
pub struct SitemapPlan {
    /// `<?xml ...><urlset ...>` puis une `<url>` par page fixe.
    pub head: String,
    pub origin: String,
    /// Langues dans le chemin (vide sinon) ; la première est sans préfixe.
    pub langs: Vec<String>,
}

/// `[seo]` de `lingot.toml` (9 décembre 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeoConfig {
    /// `origin` : `https://hôte[:port]`, sans barre finale. Préfixe des
    /// liens `canonical`, `alternate` et du sitemap ; jamais l'en-tête
    /// `Host`, qu'un client choisit.
    pub origin: String,
    /// `sitemap = true` : Lingot sert `/sitemap.xml`.
    pub sitemap: bool,
}

/// `[client]` de `lingot.toml` (10 décembre 2026).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientConfig {
    /// Origines tierces (`https://hôte[:port]`) ajoutées à `connect-src` et
    /// `img-src` de la politique des pages qui chargent un module client.
    pub hosts: Vec<String>,
    /// Budget du JavaScript d'une page, sans `[ui]` (qui le porte sinon).
    pub max_js_bytes: Option<usize>,
    pub max_js_gzip_bytes: Option<usize>,
    pub line: u32,
}

/// `[map]` de `lingot.toml` (10 décembre 2026) : rien par défaut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapConfig {
    /// `https://hôte/{z}/{x}/{y}.png`.
    pub tiles: String,
    /// L'origine de `tiles`, ajoutée à `img-src` des pages qui ont une carte.
    pub origin: String,
    /// Crédit montré sur la carte, en texte.
    pub attribution: String,
    pub line: u32,
}

/// `[ui]` de `lingot.toml` (8 décembre 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiConfig {
    /// Préréglage d'ExhaustiveUI : `aura`.
    pub theme: String,
    /// Autres thèmes qu'un visiteur peut choisir (`[ui] themes`, tranche
    /// 4) : une feuille de plus chacun, choisie par le cookie `lingot_theme`.
    pub themes: Vec<String>,
    /// Palette de la couleur primaire.
    pub primary: String,
    /// `auto`, `light` ou `dark`.
    pub dark: String,
    /// Plafond de la feuille, brute et compressée (E0521).
    pub max_css_bytes: usize,
    pub max_css_gzip_bytes: usize,
    /// Plafond du JavaScript d'une page, brut et compressé : modules des
    /// composants et `lingot-live` (E0521, tranche 2).
    pub max_js_bytes: usize,
    pub max_js_gzip_bytes: usize,
    /// Ligne de la section, pour situer les erreurs de budget.
    pub line: u32,
}

/// Plafonds par défaut de la feuille d'une application. Après le rapport
/// n° 46 (M7) : la feuille de tous les composants avec toutes leurs options
/// pèse environ 66 000 octets (8 500 compressés) ; le défaut lui laisse la
/// moitié en plus pour les utilitaires (ceux de Fil en ajoutent 2 600).
pub const UI_MAX_CSS_BYTES: usize = 140_000;
pub const UI_MAX_CSS_GZIP_BYTES: usize = 20_000;
/// Plafonds par défaut du JavaScript d'une page (9 décembre 2026) : la
/// liste filtrée et `lingot-live` ensemble pèsent moins de la moitié.
pub const UI_MAX_JS_BYTES: usize = 24_000;
pub const UI_MAX_JS_GZIP_BYTES: usize = 8_000;

impl UiConfig {
    /// La variante `dark:` a un sens : une feuille suit le système, ou un
    /// thème sombre est offert à côté d'un clair (#46).
    pub fn dark_variant(&self) -> bool {
        use lingot_ui::theme::{Mode, offered};
        let own = Mode::parse(&self.dark).unwrap_or(Mode::Auto);
        let modes = || {
            self.themes
                .iter()
                .filter_map(|t| offered(t))
                .map(|(_, m)| m.unwrap_or(own))
        };
        own == Mode::Auto || modes().any(|m| m != own)
    }
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            theme: "aura".into(),
            themes: Vec::new(),
            primary: "emerald".into(),
            dark: "auto".into(),
            max_css_bytes: UI_MAX_CSS_BYTES,
            max_css_gzip_bytes: UI_MAX_CSS_GZIP_BYTES,
            max_js_bytes: UI_MAX_JS_BYTES,
            max_js_gzip_bytes: UI_MAX_JS_GZIP_BYTES,
            line: 1,
        }
    }
}

/// La feuille d'une application `[ui]`, servie sous `path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stylesheet {
    /// `/_lingot/ui/<empreinte>.css`.
    pub path: String,
    pub css: Vec<u8>,
    pub gzip: Vec<u8>,
    /// Valeur de l'en-tête `ETag`.
    pub etag: String,
    /// Modules JavaScript des composants employés (tranche 2), servis sous
    /// `/_lingot/ui/<nom>.<empreinte>.js`.
    pub scripts: Vec<Script>,
    /// Le JavaScript de la page qui en charge le plus : (chemin de la page,
    /// octets, octets compressés), modules et `lingot-live` compris.
    pub heaviest_page_js: Option<(String, usize, usize)>,
    /// Le thème de cette feuille (`[ui] theme`).
    pub theme: String,
    /// Les feuilles des autres thèmes offerts (`[ui] themes`, tranche 4),
    /// mêmes composants et mêmes classes.
    pub themes: Vec<ThemeSheet>,
}

/// La feuille d'un thème offert en plus du thème par défaut (tranche 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSheet {
    pub name: String,
    /// `/_lingot/ui/<empreinte>.css`.
    pub path: String,
    pub css: Vec<u8>,
    pub gzip: Vec<u8>,
    pub etag: String,
}

impl Stylesheet {
    /// Les thèmes qu'un visiteur peut choisir, le thème par défaut en
    /// premier : l'indice est celui de `/_lingot/theme/<nom>`.
    pub fn offered(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.theme.as_str()).chain(self.themes.iter().map(|t| t.name.as_str()))
    }
}

/// Ce que le serveur sert pour les modules client d'une application
/// (10 décembre 2026).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientAssets {
    /// Le chargeur de Lingot : `/_lingot/client.<empreinte>.js`.
    pub loader: Script,
    /// Les fichiers de `client/` : `/_lingot/client/<nom>.<empreinte>.js`.
    pub modules: Vec<Script>,
    /// Rapport n° 60, M4 : ce que la politique des pages bloquera dans un
    /// module si le code y passe (`eval`, `Function(...)`, `import()`).
    /// Jamais un refus : `lingot check` et `lingot access` les affichent.
    pub notes: Vec<ClientNote>,
    /// Rapport n° 60, m2 : origines des cibles littérales de formulaires
    /// hors de l'application (`form-action`), et présence d'un `<base>`
    /// dans un gabarit (alors pas de `base-uri 'none'`).
    pub form_targets: Vec<String>,
    pub base_tag: bool,
}

/// Une remarque sur le code d'un module client, sans refus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientNote {
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Les feuilles de l'application (`static/*.css`), rapport n° 62 : leur
/// poids, la page qui en lie le plus, et les notes (classe de Lingot
/// redéfinie).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AppCss {
    /// (nom du fichier, octets, octets compressés).
    pub sheets: Vec<(String, usize, usize)>,
    /// La page qui lie le plus d'octets de feuilles de l'application :
    /// (chemin, octets, octets compressés).
    pub heaviest_page: Option<(String, usize, usize)>,
    pub notes: Vec<String>,
}

/// Le JavaScript qu'une page charge : son poids et ce qui le compose
/// (`lingot-live`, modules des composants, bibliothèques embarquées,
/// chargeur et modules de l'application).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageJs {
    pub page: String,
    pub bytes: usize,
    pub gzip_bytes: usize,
    pub names: Vec<String>,
    /// Modules de l'application parmi `names`.
    pub modules: Vec<String>,
    /// Bibliothèques embarquées parmi `names` (`leaflet`).
    pub libraries: Vec<String>,
}

/// Module d'un composant ou bibliothèque embarquée, servis par Lingot, ou
/// module client de l'application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Script {
    /// `combobox`.
    pub name: String,
    /// Classe qui l'appelle dans une page rendue (`ui-select-filter`).
    pub class: String,
    /// `/_lingot/ui/combobox.<empreinte>.js`.
    pub path: String,
    pub js: Vec<u8>,
    pub gzip: Vec<u8>,
    pub etag: String,
}

/// `[monitor.alerts]` : seuils de la supervision et webhook prévenu quand
/// l'un d'eux est franchi (8 décembre 2026). Au moins un seuil.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorAlerts {
    /// L'URL telle qu'écrite.
    pub webhook: String,
    pub https: bool,
    pub host: String,
    pub port: u16,
    /// Chemin, encodé, sans chaîne de requête.
    pub path: String,
    /// Nom du secret (`LINGOT_SECRET_<NOM>`) envoyé en
    /// `Authorization: Bearer` ; `None` : pas d'en-tête.
    pub secret: Option<String>,
    /// Part de réponses 5xx sur 5 minutes, en pour cent.
    pub error_rate_percent: Option<u32>,
    /// p95 d'une route sur une minute, en millisecondes.
    pub p95_ms: Option<u64>,
    /// Travaux en attente (appels sortants et travaux par lots).
    pub jobs_pending: Option<u64>,
}

/// Un fournisseur d'identité OpenID Connect (`[oidc.<nom>]`, 8 décembre
/// 2026). Ne porte jamais le secret lui-même : seulement son nom, lu dans
/// `LINGOT_SECRET_<secret>` au démarrage.
#[derive(Clone, Debug, PartialEq)]
pub struct OidcProvider {
    /// Nom de la section : `/_lingot/oidc/<name>/start`.
    pub name: String,
    /// `issuer`, tel qu'écrit : comparé octet pour octet à `iss`.
    pub issuer: String,
    pub client_id: String,
    /// Nom du secret du client (`client_secret = "NOM"`).
    pub secret: String,
    /// Portées demandées, `openid` et `email` comprises.
    pub scopes: Vec<String>,
    /// URL de retour enregistrée chez le fournisseur ; son chemin est
    /// `/_lingot/oidc/<name>/callback`.
    pub redirect_uri: String,
    /// `allow_http = true` : `http://` admis pour un fournisseur de la boucle
    /// locale (essais). Faux partout ailleurs.
    pub allow_http: bool,
}

/// Fournisseurs d'identité déclarés au plus.
pub const OIDC_PROVIDERS_MAX: usize = 8;

/// Une URL `http(s)://hôte[:port]/chemin[?requête]` lue par
/// [`parse_http_url`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpUrl {
    pub https: bool,
    /// En minuscules ; `::1` pour `[::1]`.
    pub host: String,
    pub port: u16,
    /// Chemin et chaîne de requête, `/` au moins.
    pub target: String,
}

impl HttpUrl {
    /// L'hôte est la machine elle-même.
    pub fn loopback(&self) -> bool {
        matches!(self.host.as_str(), "localhost" | "127.0.0.1" | "::1")
    }

    /// Valeur de l'en-tête `Host`.
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == if self.https { 443 } else { 80 } {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// Le chemin, sans la chaîne de requête.
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("/")
    }
}

/// Lit une URL absolue `https://` ou `http://` : hôte nommé (ou `[::1]`),
/// port facultatif, chemin et requête en ASCII visible, sans fragment ni
/// `user@`. 2 048 octets au plus. `None` pour toute autre forme.
pub fn parse_http_url(url: &str) -> Option<HttpUrl> {
    if url.len() > 2048 || !url.bytes().all(|b| b.is_ascii_graphic()) || url.contains('#') {
        return None;
    }
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, target) = rest.split_at(end);
    if authority.is_empty() || authority.contains(['@', '\\']) {
        return None;
    }
    let (host, port_text) = if let Some(r) = authority.strip_prefix("[::1]") {
        if !r.is_empty() && !r.starts_with(':') {
            return None;
        }
        ("::1".to_string(), r.strip_prefix(':'))
    } else if authority.starts_with('[') {
        return None;
    } else {
        match authority.split_once(':') {
            Some((h, p)) => (h.to_ascii_lowercase(), Some(p)),
            None => (authority.to_ascii_lowercase(), None),
        }
    };
    let host_ok = host == "::1"
        || (host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }));
    if !host_ok {
        return None;
    }
    let port = match port_text {
        None => {
            if https {
                443
            } else {
                80
            }
        }
        Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => match p.parse::<u16>() {
            Ok(n) if n > 0 => n,
            _ => return None,
        },
        Some(_) => return None,
    };
    let target = if target.is_empty() {
        "/".to_string()
    } else if target.starts_with('?') {
        format!("/{target}")
    } else {
        target.to_string()
    };
    Some(HttpUrl {
        https,
        host,
        port,
        target,
    })
}

/// Défauts et bornes de la section `[effects]`.
pub const EFFECTS_CONCURRENCY_DEFAULT: usize = 8;
pub const EFFECTS_CONCURRENCY_MAX: usize = 64;
pub const EFFECTS_TIMEOUT_DEFAULT: u64 = 10;
pub const EFFECTS_TIMEOUT_MAX: u64 = 120;
/// `perform` exécutés au plus par une action ; au-delà, `too_many_effects`.
pub const EFFECTS_PER_ACTION: usize = 100;
/// Tentatives d'un effet : défaut et plafond de `retry n`.
pub const EFFECT_RETRY_DEFAULT: u32 = 5;
pub const EFFECT_RETRY_MAX: u32 = 20;
/// Octets du corps de réponse lus et rendus par `response.body`.
pub const EFFECT_BODY_MAX: usize = 65_536;
/// Écritures par lots (`in batches`) : lignes de la table menante qu'un lot
/// parcourt au plus. Borne la taille d'une transaction et de son journal
/// d'annulation, et fixe le grain de la reprise après un arrêt.
pub const BATCH_ROWS: u64 = 1000;
/// Durée après laquelle un lot s'arrête, en microsecondes. Une écriture
/// ordinaire attend au plus la fin du lot en cours : 20 ms laissent de la
/// marge sous 50 ms, les dernières lignes lues étant encore écrites.
pub const BATCH_MICROS: u64 = 20_000;
/// Lignes lues entre deux regards sur l'horloge d'un lot : ce qui peut
/// dépasser `BATCH_MICROS`.
pub const BATCH_CHUNK_ROWS: u64 = 32;
/// Travaux par lots en attente au-delà desquels l'action qui en inscrit un
/// échoue (`batches_backlog`), sauf pour un compte qui n'en a aucun en
/// attente (voir `BATCHES_RESERVED_PER_RUN`).
pub const BATCHES_PENDING_MAX: u64 = 10_000;
/// Travaux par lots en attente au plus pour un même compte : un compte ne
/// prend pas la file à lui seul. Le compte est `session.user_id` de
/// l'exécution ; pour la suite d'un effet (`then`, `else`), celui de l'action
/// qui a fait `perform`. Les exécutions sans compte (planifiées, opérateur,
/// suite d'un effet lancé par l'une d'elles) ne sont bornées que par
/// `BATCHES_PENDING_MAX`.
pub const BATCHES_PENDING_PER_USER: u64 = 100;
/// Travaux qu'une exécution inscrit encore quand `BATCHES_PENDING_MAX` est
/// atteint, si son compte n'avait aucun travail en attente avant elle : des
/// comptes qui remplissent la file n'en ferment pas l'entrée aux autres.
pub const BATCHES_RESERVED_PER_RUN: u64 = 4;
/// Travaux par lots en attente au plus, quoi qu'il arrive : la part réservée
/// aux comptes sans travail en attente s'arrête là.
pub const BATCHES_PENDING_HARD_MAX: u64 = 20_000;
/// Préfixe de la variable d'environnement d'un `secret('NOM')`.
pub const SECRET_ENV_PREFIX: &str = "LINGOT_SECRET_";
/// Issue #12 : l'origine d'un effet `"{origin:NOM}/chemin"`.
pub const ORIGIN_ENV_PREFIX: &str = "LINGOT_ORIGIN_";

/// Codes d'erreur que le serveur produit lui-même dans les réponses JSON des
/// routes `expose` : les seuls que `[api.errors]` renomme. Les codes des
/// `check` de la source n'en font pas partie.
pub const API_ERROR_CODES: [&str; 21] = [
    "bad_path",
    "bad_query",
    "body_too_large",
    "division_by_zero",
    "forbidden",
    "foreign_key_violation",
    "internal",
    "invalid_cursor",
    "invalid_json",
    "invalid_param",
    "invalid_redirect",
    "method_not_allowed",
    "no_browser",
    "not_found",
    "overflow",
    "password_too_short",
    "timeout",
    "too_costly",
    "unauthenticated",
    "unique_violation",
    "unsupported_media_type",
];

/// Défauts des réglages de `lingot.toml` qui touchent la sécurité :
/// `lingot access` signale ceux dont l'application s'écarte.
pub const DEFAULT_PASSWORD_MIN_LENGTH: usize = 8;
pub const DEFAULT_LOGIN_ATTEMPTS_PER_MINUTE: u32 = 10;
/// Une personne s'inscrit une fois ; dix par minute laissent passer un
/// réseau entier derrière une adresse (NAT) et ramènent une inscription en
/// masse depuis un client à 600 comptes par heure au plus.
pub const DEFAULT_SIGNUPS_PER_MINUTE: u32 = 300;
/// Durée de vie d'une session, en jours, sans `[auth] session_days`.
pub const DEFAULT_SESSION_DAYS: u32 = 30;
/// Budgets de carburant par minute et par appelant, par défaut : 2,4 s
/// d'un cœur à 80 ms le budget ; un appel court en dépense un dix-millième.
pub const DEFAULT_EXT_BUDGETS_PER_MINUTE: u32 = 30;
/// Carburant qu'un appelant peut dépenser par minute **dans la
/// transaction**, fil d'écriture retenu (rapport n° 63, M1) :
/// `budgets_per_minute` budgets de 100 millions d'unités, la borne par
/// défaut d'un appel. Ne dépend ni de `[extensions] fuel` ni de
/// `transaction_fuel` : relever ces bornes allonge un appel, pas le temps
/// du fil d'écriture qu'un appelant obtient par minute.
pub fn ext_tx_fuel_per_minute(budgets_per_minute: u32) -> u64 {
    u64::from(budgets_per_minute) * EXT_TX_BUDGET
}
/// Le budget dans lequel se compte le débit du fil d'écriture.
pub const EXT_TX_BUDGET: u64 = 100_000_000;
/// Bornes des fonctions d'extension qu'une application déclare dans
/// `[extensions]` (11 décembre 2026). Les défauts sont ceux d'avant ; les
/// plafonds durs sont dans `lingot_ext::caps`. `lingot access` liste toute
/// valeur qui s'écarte du défaut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtBounds {
    /// `fuel` : carburant d'une action pour ses appels faits avant la
    /// transaction (et pour l'appel d'une route `download ... through`).
    pub fuel: u64,
    /// `transaction_fuel` : carburant d'une action pour ses appels faits
    /// dans la transaction, fil d'écriture retenu.
    pub transaction_fuel: u64,
    /// `memory_bytes` : mémoire linéaire d'un appel.
    pub memory_bytes: usize,
    /// `text_bytes` : taille d'un résultat `text`.
    pub text_bytes: usize,
    /// `json_bytes` : taille d'un résultat `json`, forme compacte.
    pub json_bytes: usize,
    /// `file_bytes` : taille d'un fichier passé à une fonction ou rendu par
    /// elle, et du document passé par une route `download ... through`.
    pub file_bytes: usize,
    /// `view_fuel` : carburant d'une lecture de vue pour ses appels par
    /// ligne (13 décembre 2026). Une lecture se fait sur un fil du serveur,
    /// pas sur un fil de calcul : la borne est plus étroite que `fuel`.
    pub view_fuel: u64,
    /// `caller_share_percent` : part des fils de calcul qu'un appelant
    /// tient à la fois, en pour cent (au moins un fil).
    pub caller_share_percent: u32,
    /// `caller_waiting` : requêtes à appel d'un appelant admises à la fois,
    /// en cours et en attente.
    pub caller_waiting: u32,
    /// `view_share_percent` : part des fils du serveur que les lectures de
    /// vues qui appellent un module tiennent à la fois, en pour cent (au
    /// moins un fil ; rapport n° 68, M2). Les autres attendent une seconde
    /// au plus, puis `429 extension_busy`.
    pub view_share_percent: u32,
    /// `address_budgets_per_minute` : budgets de carburant que les lectures
    /// de tous les comptes d'une même adresse dépensent par minute (rapport
    /// n° 68, M2). Jamais moins que `budgets_per_minute`.
    pub address_budgets_per_minute: u32,
}

/// Part des fils du serveur pour les lectures à appels, par défaut. Mesuré
/// sur quatre cœurs (`docs/08`, 14 décembre 2026) : à 50 %, huit clients à
/// comptes neufs laissent la page ordinaire à 0,3 ms (25 à 37 ms sans la
/// borne).
pub const DEFAULT_VIEW_SHARE_PERCENT: u32 = 50;
/// Budgets par minute pour une adresse, par défaut : quatre comptes pleins.
pub const DEFAULT_ADDRESS_BUDGETS_PER_MINUTE: u32 = 4 * DEFAULT_EXT_BUDGETS_PER_MINUTE;

impl Default for ExtBounds {
    fn default() -> Self {
        let l = lingot_ext::Limits::default();
        ExtBounds {
            fuel: l.fuel,
            transaction_fuel: l.fuel,
            memory_bytes: l.memory_bytes,
            text_bytes: l.result_bytes,
            json_bytes: lingot_syntax::json::DOC_MAX_BYTES,
            file_bytes: lingot_ext::FILE_BYTES,
            view_fuel: lingot_ext::VIEW_FUEL,
            caller_share_percent: 25,
            caller_waiting: 16,
            view_share_percent: DEFAULT_VIEW_SHARE_PERCENT,
            address_budgets_per_minute: DEFAULT_ADDRESS_BUDGETS_PER_MINUTE,
        }
    }
}

pub const DEFAULT_MAX_ROWS_READ: u64 = 200_000;
/// Lignes qu'une vue rend au plus (`limit`, `page ... max`) quand la
/// configuration n'en dit rien ; `[server] max_view_rows` la relève.
pub const DEFAULT_MAX_VIEW_ROWS: u64 = 1_000;
/// Plafond de `[server] max_view_rows`.
pub const MAX_VIEW_ROWS_CEILING: u64 = 100_000;
/// Temps de lecture d'une requête quand la configuration n'en dit rien.
pub const DEFAULT_MAX_EXEC_MS: u64 = 10_000;
/// Processeur d'une action quand la configuration n'en dit rien.
pub const DEFAULT_MAX_ACTION_MS: u64 = 1_000;
/// Lignes d'un export CSV au plus, par défaut (`[server] max_export_rows`).
pub const DEFAULT_MAX_EXPORT_ROWS: u64 = 1_000_000;
/// Exports en cours au plus, par défaut (`[server] max_exports`), et plafond.
pub const DEFAULT_MAX_EXPORTS: usize = 8;
pub const MAX_EXPORTS_CEILING: usize = 64;
/// Exports en cours d'un même appelant, par défaut
/// (`[server] max_exports_per_client`).
pub const DEFAULT_MAX_EXPORTS_PER_CLIENT: usize = 2;

/// Taille maximale d'un fichier téléversé : défaut et plafond de
/// `[uploads] max_file_bytes`. Le plafond passe de 32 Mio à 4 Gio le 10
/// décembre 2026 : un fichier est reçu en flux sur le disque, jamais en
/// mémoire (magasin d'objets).
pub const UPLOAD_DEFAULT_BYTES: usize = 2 << 20;
pub const UPLOAD_LIMIT_BYTES: usize = 4 << 30;
/// Borne dure du corps d'un formulaire à fichier : défaut, plancher et
/// plafond de `[uploads] max_request_bytes`. Le défaut laisse passer une
/// photo de téléphone (3 à 12 Mo) jusqu'au message `file_too_large`.
pub const REQUEST_DEFAULT_BYTES: usize = 32 << 20;
pub const REQUEST_MIN_BYTES: usize = 1 << 20;
pub const REQUEST_LIMIT_BYTES: usize = (4 << 30) + (1 << 20);
/// Taille maximale d'une image reçue avant réduction : défaut et plafond de
/// `[uploads] max_image_input_bytes`. Le défaut tient une photo de
/// téléphone (3 à 12 Mo) avec de la marge.
pub const IMAGE_INPUT_DEFAULT_BYTES: usize = 16 << 20;
pub const IMAGE_INPUT_LIMIT_BYTES: usize = 64 << 20;
/// Nombre maximal de paramètres `file` d'une action.
pub const ACTION_MAX_FILES: usize = 4;
/// Part du corps d'un formulaire `multipart/form-data` laissée aux champs
/// qui ne sont pas des fichiers et aux en-têtes des parties.
pub const MULTIPART_SLACK_BYTES: usize = 65_536;

/// Accès de l'opérateur : qui présente, dans l'en-tête `header`, la valeur de
/// la variable d'environnement `token_env` atteint les unités `operator`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operator {
    pub token_env: String,
    /// Nom de l'en-tête, en minuscules.
    pub header: String,
}

/// Type d'une valeur visible dans un gabarit ou une réponse.
#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Scalar(ColType),
    List(Vec<Field>),
    /// Liste de valeurs nues : `array(select <une expression sans alias>
    /// ...)`. Les lignes restent des listes à un élément ; seuls le rendu
    /// JSON (`["a", "b"]`) et les gabarits (`{{s}}`) suivent cette forme.
    Values(ColType),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Nom de la colonne, ou clé dans son objet imbriqué.
    pub name: String,
    pub ty: Ty,
    /// Alias pointé `as objet.clé` : la colonne est une clé d'un objet
    /// imbriqué. Les lignes restent plates (une valeur par `Field`) ; seuls
    /// le rendu JSON et les chemins de gabarit suivent cette forme.
    pub object: Option<Nested>,
}

/// Place d'une colonne dans un objet imbriqué, fixée à la compilation.
#[derive(Clone, Debug, PartialEq)]
pub struct Nested {
    /// Nom de l'objet.
    pub name: String,
    /// Sur la première clé de l'objet, là où il est rendu : les rangs de
    /// toutes ses clés dans la ligne, dans l'ordre du `select` (le sien en
    /// tête). Vide sur les clés suivantes, rendues avec la première.
    pub keys: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParamDef {
    pub name: String,
    pub ty: ColType,
    /// Sans défaut : l'appelant doit le fournir.
    pub required: bool,
    /// Défaut `null` : la valeur peut être nulle.
    pub nullable: bool,
    pub default: Value,
}

/// Expression compilée. Les colonnes sont des couples (emplacement, colonne).
#[derive(Clone, Debug, PartialEq)]
pub enum CExpr {
    Const(Value),
    Param(usize),
    SessionUser,
    /// `session.visitor` (issue #5) : texte, `null` sans cookie de
    /// navigateur.
    SessionVisitor,
    Col {
        slot: usize,
        col: usize,
    },
    Now,
    Today,
    /// `g.value` : la valeur courante de la suite `generate_series` liée à
    /// cet emplacement.
    SeriesValue(usize),
    /// `e.value` : l'élément courant de la source `json_each` liée à cet
    /// emplacement, un `json` jamais nul (un élément `null` est le document
    /// `null`).
    EachValue(usize),
    /// `e.index` : le rang de cet élément dans le tableau, à partir de 0.
    EachIndex(usize),
    /// `distance` dans une vue qui cherche par `within(...)` : la distance de
    /// la ligne liée à cet emplacement au centre, un `decimal(3)` en
    /// kilomètres (au mètre près), jamais nul.
    Distance(usize),
    Lower(Box<CExpr>),
    Length(Box<CExpr>),
    /// `contains(texte, motif)` : `motif` est une sous-chaîne de `texte`,
    /// octet pour octet. Un opérande nul donne nul.
    Contains(Box<CExpr>, Box<CExpr>),
    /// `contains_all(texte, motifs)` (issue #11) : chaque mot de `motifs`,
    /// découpé aux blancs, est une sous-chaîne de `texte`.
    ContainsAll(Box<CExpr>, Box<CExpr>),
    /// `starts_with(texte, préfixe)` : `texte` commence par `préfixe`, octet
    /// pour octet. Un opérande nul donne nul ; un préfixe vide donne vrai.
    StartsWith(Box<CExpr>, Box<CExpr>),
    /// `only(t, caractères)` : vrai si chaque caractère de `t` figure dans
    /// la liste.
    Only(Box<CExpr>, Box<CExpr>),
    Coalesce(Box<CExpr>, Box<CExpr>),
    /// `case when ... then ... else ... end` : les branches dans l'ordre,
    /// puis la valeur du `else` (`null` sans lui). Évaluation paresseuse :
    /// seule la branche retenue est calculée.
    Case(Vec<(CExpr, CExpr)>, Box<CExpr>),
    /// Calcul. Entiers : `+ - * / %`. Dates : `date ± int`, `int + date`,
    /// `date - date`. Durées (des `Value::Int` en microsecondes) :
    /// `int * durée`, `durée ± durée`, `instant ± durée`, `instant - instant`.
    /// Un opérande nul donne nul ; un débordement ou une division par zéro
    /// arrête l'exécution (`overflow`, `division_by_zero`).
    Arith(ArithOp, Box<CExpr>, Box<CExpr>),
    /// `round(a * b, s)` et `round(a / b, s)` sur des décimaux (ou des
    /// `int`) : le produit ou le quotient exact, calculé sur 128 bits, puis
    /// arrondi au plus proche, la moitié loin de zéro. Un opérande nul donne
    /// nul ; un résultat hors des 64 bits ou une division par zéro arrête
    /// l'exécution (`overflow`, `division_by_zero`).
    Round(RoundOp, Box<CExpr>, Box<CExpr>),
    /// Littéral `interval '...'`, en microsecondes. Vaut un `Value::Int` ;
    /// distinct de `Const` pour que le plan l'affiche comme une durée.
    Interval(i64),
    /// Constante décimale : la valeur mise à l'échelle et son échelle. Vaut
    /// un `Value::Int` ; distincte de `Const` pour que le plan l'affiche avec
    /// sa virgule.
    Decimal(i64, u8),
    /// Fonction du temps ou du texte à un argument ; un argument nul donne nul.
    Unary(UnOp, Box<CExpr>),
    /// `a || b || ...`, aplati : chaque partie est un texte, au besoin par
    /// `UnOp::ToText`. Une partie nulle donne nul ; un résultat de plus de
    /// `TEXT_MAX_BYTES` octets arrête l'exécution (`overflow`).
    Concat(Vec<CExpr>),
    /// Fonction de texte à plusieurs arguments (27 décembre 2026) :
    /// `replace`, `substring`, `split_part`, `strpos`. `null` se propage.
    Text(TextFn, Vec<CExpr>),
    Not(Box<CExpr>),
    And(Vec<CExpr>),
    Or(Vec<CExpr>),
    Cmp(CmpOp, Box<CExpr>, Box<CExpr>),
    IsNull(Box<CExpr>, bool),
    InList(Box<CExpr>, Vec<Value>),
    Exists {
        query: Box<Query>,
        negated: bool,
    },
    /// Lignes imbriquées, en projection seulement.
    Array(Box<Query>),
    /// Sous-requête à un agrégat : une valeur.
    Scalar(Box<Query>),
    /// Résultat d'un agrégat, dans une requête groupée.
    Agg(usize),
    /// Clé de groupe, dans une requête groupée.
    GroupKey(usize),
    /// Lecture typée d'un document `json` (`json_text`, `json_int`,
    /// `json_decimal`, `json_bool`, `json_get`) au chemin littéral de
    /// `JsonRead`. Nul si le document est nul, si le chemin ne désigne rien,
    /// désigne un `null` JSON ou une valeur d'un autre type.
    Json(Box<JsonRead>, Box<CExpr>),
    /// Appel d'une fonction d'extension, une fois par ligne **rendue** (13
    /// décembre 2026). N'existe qu'à une place : toute une colonne de la
    /// projection d'une vue. L'exécution évalue les arguments en lisant la
    /// ligne et ne fait l'appel qu'après le tri, `limit` et la page
    /// (`Exec::query`). Un argument `null` donne `null` sans appel.
    Ext(std::sync::Arc<ExtFn>, Vec<CExpr>),
}

/// Ce que lit `CExpr::Json`, et où.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonRead {
    pub kind: JsonKind,
    /// Le pointeur JSON tel qu'écrit dans la source (`'/a/0/b'`).
    pub pointer: String,
    /// Ses jetons, `~0` et `~1` décodés.
    pub tokens: Vec<String>,
}

/// Type rendu par une lecture `json_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonKind {
    /// `json_text` : une chaîne JSON.
    Text,
    /// `json_int` : un nombre entier (sans point ni exposant) dans les bornes
    /// d'un `int`.
    Int,
    /// `json_decimal(j, p, s)` : un nombre sans exposant, d'au plus `s`
    /// décimales, dans les bornes d'un `decimal(s)`. Jamais arrondi.
    Decimal(u8),
    /// `json_bool` : `true` ou `false`.
    Bool,
    /// `json_get` : le sous-document, sous forme compacte.
    Get,
    /// `json_id` : un entier strictement positif dans la plage des
    /// identifiants. Admis seulement dans `x.id = json_id(e.value, '/p')`,
    /// condition d'une jointure sous `json_each`.
    Id,
}

impl JsonKind {
    pub fn name(self) -> &'static str {
        match self {
            JsonKind::Text => "json_text",
            JsonKind::Int => "json_int",
            JsonKind::Decimal(_) => "json_decimal",
            JsonKind::Bool => "json_bool",
            JsonKind::Get => "json_get",
            JsonKind::Id => "json_id",
        }
    }

    /// Type de la valeur rendue.
    pub fn ty(self) -> ColType {
        match self {
            JsonKind::Text => ColType::Text,
            JsonKind::Int => ColType::Int,
            JsonKind::Decimal(s) => ColType::Decimal(s),
            JsonKind::Bool => ColType::Bool,
            JsonKind::Get => ColType::Json,
            JsonKind::Id => ColType::Id,
        }
    }
}

/// Calcul arrondi de `CExpr::Round`. `to` est l'échelle du résultat, telle
/// qu'écrite dans `round(..., to)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundOp {
    /// `a * b / 10^drop`.
    Mul { drop: u8, to: u8 },
    /// `a * 10^shift / b` ; `shift` négatif : `a / (b * 10^-shift)`.
    Div { shift: i8, to: u8 },
}

/// Unité de `date_trunc`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trunc {
    /// Le lundi de la semaine.
    Week,
    Month,
    Year,
}

impl Trunc {
    pub fn name(self) -> &'static str {
        match self {
            Trunc::Week => "week",
            Trunc::Month => "month",
            Trunc::Year => "year",
        }
    }
}

/// Champ lu par `extract`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    /// Jour de la semaine, 0 = dimanche.
    Dow,
    /// Secondes entières : depuis 1970 UTC pour un instant, d'une durée sinon.
    Epoch,
}

impl Part {
    pub const ALL: [Part; 8] = [
        Part::Year,
        Part::Month,
        Part::Day,
        Part::Hour,
        Part::Minute,
        Part::Second,
        Part::Dow,
        Part::Epoch,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Part::Year => "year",
            Part::Month => "month",
            Part::Day => "day",
            Part::Hour => "hour",
            Part::Minute => "minute",
            Part::Second => "second",
            Part::Dow => "dow",
            Part::Epoch => "epoch",
        }
    }
}

/// Les fonctions de `CExpr::Text`, comptées en caractères comme dans
/// PostgreSQL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFn {
    /// `replace(t, from, to)` : toutes les occurrences ; `from` vide ne
    /// change rien.
    Replace,
    /// `substring(t, start[, n])` : depuis le caractère `start` (le premier
    /// est 1), `n` caractères au plus ; la fenêtre est coupée aux bornes du
    /// texte, et un `n` négatif rend `''`.
    Substring,
    /// `split_part(t, sep, n)` : le `n`-ième morceau entre les `sep` (le
    /// premier est 1 ; négatif : depuis la fin) ; hors bornes ou `n = 0` :
    /// `''`.
    SplitPart,
    /// `strpos(t, sub)` : la position du premier `sub` (1 pour le début),
    /// 0 s'il n'y est pas.
    Strpos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// Opérande gauche de `date ± interval` : minuit de ce jour, en heure
    /// locale *naïve* (comptée comme si le fuseau était UTC). N'existe que
    /// sous `FromLocal`.
    DayLocal,
    /// Résultat de `date ± interval` : l'instant dont l'heure locale, dans le
    /// fuseau de l'application, est cette heure naïve. `:day + interval
    /// '9 hours'` est 9 h locales ce jour-là, changement d'heure ou non.
    FromLocal,
    /// `word_count(text)` : le nombre de mots, découpés aux blancs comme
    /// ceux de `contains_all` (26 décembre 2026, suite cachée de Notes :
    /// « au plus 5 mots » ne s'écrivait pas).
    WordCount,
    /// `unaccent(text)` : minuscules, sans accent (la forme que cherche
    /// `matches`), pour trier « Éléonore » avec les « e » (banc n° 4).
    Unaccent,
    /// `date(timestamp)` : le jour de l'instant dans le fuseau de l'application.
    DateOf,
    /// `extract(<champ> from x)`, x étant un instant, une date ou une durée.
    Extract(Part),
    /// `date_trunc('week' | 'month' | 'year', date)` : le premier jour de la
    /// semaine (lundi), du mois ou de l'année de cette date (12 décembre
    /// 2026, banc n° 3).
    Trunc(Trunc),
    /// `upper(text)`.
    Upper,
    /// `trim(text)` : sans les espaces blancs de début et de fin.
    Trim,
    /// `trim_ascii(text)` (30 décembre 2026, cinq agents de Notes sur cinq
    /// avaient écrit un module pour cela) : sans les blancs ASCII de début
    /// et de fin (espace, tabulation, saut de ligne, retour chariot, saut de
    /// page) ; une espace insécable reste.
    TrimAscii,
    /// Opérande gauche de `only_alnum(t, autres)`, jamais écrit : `t` sans
    /// ses lettres ni ses chiffres Unicode. `only_alnum(t, '-_')` se compile
    /// en `only(<t sans lettres ni chiffres>, '-_')`.
    StripAlnum,
    /// Forme texte d'un `int`, d'une `date`, d'un `timestamp` ou d'une
    /// énumération : celle de l'API JSON. Jamais écrite dans la source : c'est
    /// l'opérande non textuel de `||` ou de `lpad`.
    ToText(ColType),
    /// `lpad(text, n, 'c')` : complète à gauche jusqu'à `n` caractères, sans
    /// jamais tronquer.
    Lpad(u8, char),
    /// Multiplie par `10^k`, exactement : un `int` promu là où un
    /// `decimal(k)` est attendu, ou `round(x, s)` vers plus de décimales. Un
    /// résultat hors des 64 bits arrête l'exécution (`overflow`).
    Scale(u8),
    /// `round(x, to)` vers moins de décimales : divise par `10^drop`, arrondi
    /// au plus proche, la moitié loin de zéro.
    Round { drop: u8, to: u8 },
    /// `file_name(file)` : le nom d'affichage, jamais un chemin.
    FileName,
    /// `file_size(file)` : la taille en octets.
    FileSize,
    /// `file_type(file)` : le type reconnu au contenu, `null` sinon.
    FileType,
}

/// Taille maximale, en octets, d'un texte calculé (`||`, `upper`, `trim`,
/// `lpad`). Au-delà, l'exécution s'arrête avec le code `overflow`.
pub const TEXT_MAX_BYTES: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AggFunc {
    CountStar,
    Count,
    Sum,
    Min,
    Max,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AggSpec {
    pub func: AggFunc,
    pub arg: Option<CExpr>,
    pub filter: Option<CExpr>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Access {
    /// Lecture d'une ligne par identifiant.
    Point { id: CExpr },
    /// Parcours de toute la table dans l'ordre de la clé primaire. N'existe
    /// que dans une unité `operator`, ou pour la table qu'une vue déclare
    /// par `scan (...)`.
    Scan,
    /// Parcours d'un index sur un préfixe d'égalités, avec bornes éventuelles
    /// sur la colonne suivante. `(expr, inclusif)`.
    Range {
        index: usize,
        eq: Vec<CExpr>,
        /// Colonne de la table que chaque égalité de `eq` borne, dans le même
        /// ordre. Connue même quand l'index n'existe pas encore (première
        /// passe) : le contrôle des écritures (E0305) s'y fie.
        eq_cols: Vec<usize>,
        lo: Option<(CExpr, bool)>,
        hi: Option<(CExpr, bool)>,
        /// `starts_with(colonne, préfixe)` sur la colonne suivante, à la
        /// place de `lo` et `hi` : les textes non nuls qui commencent par
        /// cette valeur. Un préfixe nul ne rend aucune ligne.
        prefix: Option<CExpr>,
        /// Les égalités couvrent un index `unique` : une ligne au plus.
        at_most_one: bool,
    },
    /// Recherche plein texte (`matches(x.a, x.b, :q)`) par l'index de
    /// recherche `search` de la table (`TableDef::searches`), dans la
    /// partition que fixent les égalités `eq` (colonnes `eq_cols`, dans
    /// l'ordre de l'index). Rend les lignes qui ont tous les mots de `query`,
    /// le dernier pouvant n'être qu'un début de mot, dans l'ordre `order`.
    Search {
        search: usize,
        eq: Vec<CExpr>,
        eq_cols: Vec<usize>,
        query: CExpr,
        order: SearchOrder,
        /// Recherche géographique (`within`, `inside`) par l'index de
        /// cellules `search` : `query` est alors la constante nulle.
        geo: Option<GeoQuery>,
    },
}

/// Zone d'une recherche géographique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeoShape {
    /// `within(x.lat, x.lon, lat, lon, km)` : à au plus `km` kilomètres du
    /// centre.
    Within,
    /// `inside(x.lat, x.lon, south, west, north, east)` : dans le rectangle,
    /// qui passe l'antiméridien quand `west > east`.
    Inside,
}

/// Arguments d'une recherche géographique : `[lat, lon, km]` ou `[south,
/// west, north, east]`, chacun avec son échelle (0 pour un `int`).
#[derive(Clone, Debug, PartialEq)]
pub struct GeoQuery {
    pub shape: GeoShape,
    pub args: Vec<CExpr>,
    pub scales: Vec<u8>,
}

/// Ordre des lignes d'une recherche, tel que l'écrit le `order by` de la vue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchOrder {
    /// `order by rank desc, x.id desc` : les plus pertinentes d'abord.
    /// Toutes les lignes trouvées sont lues pour être classées.
    Rank,
    /// `order by x.id desc` : les plus récentes d'abord, lues au fil de
    /// l'index, une page à la fois. Pour une recherche géographique,
    /// toutes les lignes de la zone sont lues, puis rangées.
    Recent,
    /// `order by distance, x.id` : les plus proches du centre d'un
    /// `within(...)` d'abord, à distance égale le plus petit `id`. Lues par
    /// anneaux de rayon croissant.
    Distance,
}

impl Access {
    /// Expressions de l'accès : valeurs des égalités, bornes, préfixe, texte
    /// cherché.
    pub fn exprs(&self) -> Vec<&CExpr> {
        match self {
            Access::Point { id } => vec![id],
            Access::Scan => Vec::new(),
            Access::Range { eq, lo, hi, prefix, .. } => eq
                .iter()
                .chain(prefix)
                .chain([lo, hi].into_iter().flatten().map(|b| &b.0))
                .collect(),
            Access::Search { eq, query, geo, .. } => eq
                .iter()
                .chain([query])
                .chain(geo.iter().flat_map(|g| g.args.iter()))
                .collect(),
        }
    }
}

/// Une table dans l'ordre de jointure choisi.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub slot: usize,
    pub table: usize,
    pub access: Access,
    /// L'index contient toutes les colonnes lues : la ligne n'est pas chargée.
    pub index_only: bool,
    /// Index compté (issue #29) : `Access::Range::index` désigne alors un
    /// index de `TableDef::counts`, une entrée par valeur distincte de ses
    /// colonnes. La dernière table d'une requête groupée seulement ; chaque
    /// entrée pèse dans les agrégats le nombre de lignes qu'elle porte.
    pub counted: bool,
    /// Aucune égalité sur un paramètre, la session ou une jointure ne borne
    /// cet accès : admis dans une unité `operator`, et pour la table filtrée
    /// d'une vue qui la déclare par `scan (...)`.
    pub unbounded: bool,
    pub left: bool,
    /// Conditions qui décident si une ligne lue correspond.
    pub on: Vec<CExpr>,
    /// Conditions du `where` évaluées une fois la table liée (ligne nulle
    /// comprise pour un `left join`).
    pub post: Vec<CExpr>,
    /// Présélection par trigrammes (15 décembre 2026) : la table menante
    /// d'une vue, filtrée par `contains`, sans égalité qui la borne.
    pub prefilter: Option<Prefilter>,
    /// Ce que le parcours demande à son index après ses égalités : (colonne,
    /// décroissant, nuls d'abord). Rempli à la première passe seulement (les
    /// index ne sont pas encore construits) ; elle en tire la demande d'un
    /// index couvrant pour un agrégat (15 décembre 2026). Vide ensuite.
    pub tail: Vec<(usize, bool, bool)>,
}

/// Lignes qu'une présélection retient au plus. Elle les lit toutes pour les
/// ranger, quand le parcours s'arrête à sa page : pour `n` lignes dans la
/// table et une page de `p`, le parcours lit moins dès que plus de
/// `sqrt(p × n)` lignes passent le filtre. La borne est la moitié de ce
/// seuil (lire une ligne par son `id` coûte plus que la suivre dans
/// l'index), entre `PREFILTER_MIN_ROWS` et `PREFILTER_MAX_ROWS` ; sans page
/// (agrégat, tri en mémoire), le parcours lirait tout : `PREFILTER_MAX_ROWS`.
pub const PREFILTER_MAX_ROWS: usize = 4096;
pub const PREFILTER_MIN_ROWS: usize = 32;

/// La borne d'une présélection : `rows` lignes dans la table (`None` :
/// inconnu), `page` lignes rendues au plus (`None` : toutes).
pub fn prefilter_cap(rows: Option<u64>, page: Option<u64>) -> usize {
    let (Some(n), Some(p)) = (rows, page) else {
        return PREFILTER_MAX_ROWS;
    };
    let half = ((n as f64) * (p.max(1) as f64)).sqrt() / 2.0;
    (half as usize).clamp(PREFILTER_MIN_ROWS, PREFILTER_MAX_ROWS)
}

/// Présélection des lignes d'un parcours filtré par `contains` (15 décembre
/// 2026). Une condition de la vue, vraie pour toute ligne rendue, est un
/// `or` dont chaque terme est connu : l'exécution en tire, par les index de
/// trigrammes, les lignes qui peuvent la satisfaire. Peu nombreuses, elles
/// sont lues par leur `id` et rangées dans l'ordre de l'index du plan ;
/// sinon (terme fréquent, motif vide, terme libre vrai) le parcours se fait
/// comme sans présélection. Les filtres du plan restent tous évalués : la
/// présélection ne change jamais les lignes rendues, seulement celles lues.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefilter {
    pub terms: Vec<PreTerm>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreTerm {
    /// Terme qui ne lit aucune ligne (`:q is null`) : vrai, il ne borne
    /// rien et le parcours se fait en entier.
    Free(CExpr),
    /// `contains(x.col, motif)` sur la table menante : index de trigrammes
    /// `search` de cette table. `all` : `contains_all(x.col, mots)` (issue
    /// #41), les candidats de chaque mot intersectés ; un mot trop fréquent
    /// ne borne rien et se vérifie sur la ligne.
    Own { search: usize, needle: CExpr, all: bool },
    /// `contains(j.col, motif)` sur une table jointe par `j.key = x.col` :
    /// les lignes de `j` trouvées par son index de trigrammes `search` et
    /// vérifiées par `cond`, puis celles de la table menante par son index
    /// `via`, qui commence par la colonne de jointure.
    Joined {
        /// Rang de la table jointe dans `Query::steps`.
        step: usize,
        search: usize,
        needle: CExpr,
        /// Le `contains(...)` entier, évalué sur la ligne jointe seule.
        cond: CExpr,
        /// Colonne de la table jointe que la jointure compare (0 : `id`).
        key: usize,
        via: usize,
    },
    /// `starts_with(x.col, préfixe)` sur la table menante, lue dans l'ordre
    /// d'un autre index (issue #32) : les `id` de l'intervalle du préfixe
    /// dans l'index `via`, qui commence par cette colonne.
    Prefix { via: usize, prefix: CExpr },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SortKey {
    pub expr: CExpr,
    pub desc: bool,
    pub nulls_first: bool,
}

/// `from generate_series(first, last[, step]) g` : la première source d'une
/// requête. Les bornes ne lisent aucune colonne : elles sont évaluées une
/// fois. Plus de `SERIES_MAX_VALUES` valeurs, ou un pas négatif ou nul,
/// arrêtent l'exécution (`overflow`).
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    /// Emplacement qui porte la valeur courante.
    pub slot: usize,
    pub first: CExpr,
    pub last: CExpr,
    /// `None` : pas de 1.
    pub step: Option<CExpr>,
    /// Conditions qui ne lisent que la suite : évaluées pour chaque valeur,
    /// avant toute table.
    pub filter: Vec<CExpr>,
    /// `from json_each(j, '/p') e` : la source est le tableau désigné, pas
    /// une suite d'entiers ; `first`, `last` et `step` ne sont alors pas lus.
    pub each: Option<Box<JsonEach>>,
}

/// `from json_each(j, '/p') e` : une ligne par élément du tableau que le
/// pointeur littéral désigne dans `doc`, évalué une fois. Document nul, chemin
/// absent ou autre chose qu'un tableau : aucune ligne. Plus de
/// `JSON_EACH_MAX_ROWS` éléments : l'exécution échoue (`too_costly`).
#[derive(Clone, Debug, PartialEq)]
pub struct JsonEach {
    pub doc: CExpr,
    /// Le pointeur tel qu'écrit dans la source (`'/offers'`).
    pub pointer: String,
    /// Ses jetons, `~0` et `~1` décodés.
    pub tokens: Vec<String>,
}

/// Nombre maximal de valeurs d'une suite `generate_series`.
pub const SERIES_MAX_VALUES: i64 = 1000;

/// Nombre maximal d'éléments qu'une source `json_each` lit.
pub const JSON_EACH_MAX_ROWS: usize = 10_000;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    /// Conditions sans colonne de cette requête, évaluées une fois.
    pub pre: Vec<CExpr>,
    /// Suite qui mène la requête : les tables de `steps` sont lues pour
    /// chacune de ses valeurs.
    pub series: Option<Box<Series>>,
    pub steps: Vec<Step>,
    pub grouped: bool,
    pub group_by: Vec<CExpr>,
    pub aggs: Vec<AggSpec>,
    pub project: Vec<CExpr>,
    /// Tri en mémoire ; vide si l'index sert l'ordre.
    pub sort: Vec<SortKey>,
    pub limit: Option<u64>,
    /// `array(select ... limit <expr> max n offset <expr>)` (#39) : la
    /// taille calculée pour chaque ligne extérieure, de 1 à `limit`, et les
    /// lignes sautées, dans l'ordre de l'index (jamais un tri en mémoire).
    /// Hors bornes, ou `null` : `invalid_param`.
    pub limit_by: Option<Box<CExpr>>,
    pub offset: Option<Box<CExpr>>,
    /// Taille de page : pagination par curseur sur l'index de la première
    /// table.
    pub page: Option<u64>,
    /// `page n max m` : la plus grande taille de page que l'appelant peut
    /// demander par le paramètre implicite `limit`. `None` : la taille est
    /// fixe.
    pub page_max: Option<u64>,
    /// `page n numbered k` (issue #4) : le plus grand numéro de page et le
    /// rang du paramètre implicite `page` parmi ceux de la vue.
    pub numbered: Option<Numbered>,
    /// Page fusionnée (issue #12) : la table lue juste avant la table
    /// menante rend plusieurs lignes (« ceux que je suis »), et chacune
    /// ouvre un intervalle de l'index de la table menante (« leurs
    /// messages »), rangé dans l'ordre de la vue. Les intervalles sont
    /// fusionnés ; le curseur est la clé d'index sans son préfixe
    /// d'égalités, commun à tous.
    pub merge: bool,
}

/// Lignes qu'une page numérotée peut sauter au plus : k × taille de page
/// (issue #4).
pub const NUMBERED_ROWS: u64 = 100_000;

/// `page n numbered k` : la page N se lit en sautant (N − 1) pages de
/// lignes qui passent les conditions ; N va de 1 à `max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbered {
    pub max: u64,
    pub param: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Policy {
    Public,
    Authenticated,
    /// Implique `authenticated`, sauf si elle lit `session.visitor`
    /// (issue #5) : elle se juge alors pour tout appelant.
    Expr(CExpr),
    /// Réservé à l'opérateur : ni session ni jeton d'API, `session.user_id`
    /// vaut `null`. Atteint par `expose` et par `schedule` seulement.
    Operator,
}

impl Policy {
    /// La règle peut admettre un visiteur sans compte : `public`, ou une
    /// condition qui lit `session.visitor` (issue #5).
    pub fn admits_anonymous(&self) -> bool {
        match self {
            Policy::Public => true,
            Policy::Expr(e) => crate::compile::any_expr_all(e, &|x| matches!(x, CExpr::SessionVisitor)),
            Policy::Authenticated | Policy::Operator => false,
        }
    }
}

/// Débit déclaré dans la règle d'une vue ou d'une action (banc n° 4,
/// 14 décembre 2026) : `limit 10 failures per interval '10 minutes'`. Au
/// plus `count` appels par fenêtre glissante de `micros`, comptés par
/// adresse cliente (adresse IPv4, /64 et /48 en IPv6), ou par compte avec
/// `by account`. Avec `failures`, seuls les appels refusés comptent.
/// L'opérateur, les planifications et les suites d'effet n'ont pas de débit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub count: u32,
    pub failures: bool,
    pub micros: i64,
    pub by_account: bool,
    /// Texte de l'intervalle : `10 minutes`.
    pub interval: String,
}

/// Bornes d'un débit déclaré. La mémoire d'une clé ne dépend ni de `count`
/// ni de la durée : jusqu'à `LIMIT_EXACT` appels, un instant par appel
/// (fenêtre glissante exacte) ; au-delà, 31 périodes par fenêtre (rapport
/// n° 70).
pub const LIMIT_EXACT: u32 = 16;
pub const LIMIT_MAX_COUNT: u64 = 100_000;
pub const LIMIT_MAX_MICROS: i64 = 86_400_000_000;

impl Limit {
    /// La règle telle que la source l'écrit : `policy_text` (la règle, puis
    /// ses dérogations) avec le débit à sa place, après la règle.
    pub fn in_policy(limit: Option<&Limit>, policy_text: &str) -> String {
        let Some(l) = limit else {
            return policy_text.to_string();
        };
        let cut = [" unscoped (", " unguarded ("]
            .iter()
            .filter_map(|m| policy_text.rfind(m))
            .min()
            .unwrap_or(policy_text.len());
        format!("{} limit {}{}", &policy_text[..cut], l.text(), &policy_text[cut..])
    }

    /// Tel que la source l'écrit, sans le mot `limit`.
    pub fn text(&self) -> String {
        format!(
            "{}{} per interval '{}'{}",
            self.count,
            if self.failures { " failures" } else { "" },
            self.interval,
            if self.by_account { " by account" } else { "" }
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub name: String,
    pub params: Vec<ParamDef>,
    pub returns_one: bool,
    pub policy: Policy,
    /// Débit déclaré dans la règle (`limit ...`).
    pub limit: Option<Limit>,
    /// Texte de la règle, pour `lingot access`.
    pub policy_text: String,
    /// `else not_found` (issue #11) : un refus de la condition répond 404.
    pub not_found: bool,
    /// `<garde> else not_found and <suite>` (issue #40) : un refus répond
    /// 404 si la garde est fausse, 403 sinon. `None` : tout refus suit
    /// `not_found`.
    pub not_found_unless: Option<CExpr>,
    /// Conditions du `where` (et des `join ... on`) qui dépendent de
    /// `session.user_id`, directement ou par un prédicat : texte source, pour
    /// `lingot access`.
    pub user_conds: Vec<String>,
    /// Conditions d'entrée (`check ... else 'code'`), dans l'ordre de la
    /// source : jugées après la règle d'accès, avant le curseur et la
    /// requête. Vide pour la plupart des vues.
    pub checks: Vec<ViewCheck>,
    pub query: Query,
    pub out: Vec<Field>,
    pub nslots: usize,
    /// `sort (...)` (tranche 3, 9 décembre 2026) : (clé, vue), une par
    /// colonne et par sens (`name`, `-name`). Chaque vue est celle-ci, son
    /// tri remplacé, sans `sorts`. Vide sans la déclaration.
    pub sorts: Vec<(String, View)>,
    /// La clé que l'ordre écrit sert déjà, si sa première colonne est
    /// triable : la colonne montrée triée quand `sort` est absent.
    pub default_sort: Option<String>,
    /// Filtres facultatifs servis par un index (28 décembre 2026) : pour un
    /// terme `(:p is null or x.col = :p)` de la table menante, (rang de `p`,
    /// la vue où le terme devient `x.col = :p`). Prise quand `p` n'est pas
    /// nul (la première de la liste dont le paramètre est donné).
    pub filtered: Vec<(usize, View)>,
}

impl View {
    /// La variante qui sert ces paramètres : la première dont le paramètre
    /// est donné, puis ses propres variantes ; sinon la vue elle-même.
    pub fn for_params(&self, params: &[Value]) -> &View {
        for (p, v) in &self.filtered {
            if params.get(*p).is_some_and(|x| !x.is_null()) {
                return v.for_params(params);
            }
        }
        self
    }
}

/// Condition d'entrée d'une vue. Elle échoue si `cond` ne vaut pas `true`
/// (`null` compris) ; la vue rend alors `code`, avec `status` par HTTP.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewCheck {
    pub cond: CExpr,
    pub code: String,
    /// L'un de `CHECK_STATUSES` ; 400 sans `status`.
    pub status: u16,
    /// Texte de la condition, pour `lingot explain`.
    pub text: String,
}

impl Step {
    /// L'accès rend une ligne au plus : lecture par `id`, ou égalités sur
    /// toutes les colonnes d'un index `unique`.
    pub fn single(&self) -> bool {
        matches!(
            self.access,
            Access::Point { .. } | Access::Range { at_most_one: true, .. }
        )
    }
}

impl Query {
    /// Rang de la table qui mène la requête : la première qui peut rendre
    /// plusieurs lignes. Les tables lues avant elle rendent une ligne au plus
    /// (`join profiles a on a.user_id = p.author_id where a.handle =
    /// :handle`) : elles sont lues une fois, puis la table menante est
    /// parcourue dans l'ordre de son index, qui porte le tri et le curseur
    /// d'une vue paginée. 0 si toutes rendent une ligne au plus.
    pub fn lead(&self) -> usize {
        let first = self.steps.iter().position(|s| !s.single()).unwrap_or(0);
        first + usize::from(self.merge && first + 1 < self.steps.len())
    }

    /// Page fusionnée : rang de la table dont chaque ligne ouvre un
    /// intervalle de la table menante.
    pub fn merge_source(&self) -> Option<usize> {
        let li = self.lead();
        (self.merge && li > 0).then(|| li - 1)
    }

    /// Sa table menante se lit-elle à rebours (page précédente, tranche 4) ?
    /// Oui dans l'ordre d'un index ou de la clé primaire ; non pour une
    /// recherche ou une carte, rangées par pertinence ou par distance.
    pub fn reads_backward(&self) -> bool {
        self.series.is_none()
            && !self.grouped
            && self
                .steps
                .get(self.lead())
                .is_none_or(|s| !matches!(s.access, Access::Search { .. }))
    }

    /// Expressions de la suite : bornes, pas, document d'un `json_each` et
    /// filtres. Vide sans suite.
    pub fn series_exprs(&self) -> impl Iterator<Item = &CExpr> {
        self.series.iter().flat_map(|g| {
            [&g.first, &g.last]
                .into_iter()
                .chain(&g.step)
                .chain(g.each.iter().map(|e| &e.doc))
                .chain(&g.filter)
        })
    }
}

/// Une clé de tri que la vue ne déclare pas (`?sort=` hors de `sort (...)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownSort;

impl View {
    /// La vue qui sert le tri `key` (`name`, `-name`) ; `None` (tri absent ou
    /// vide) : elle-même. `Err` : une clé qu'elle ne déclare pas.
    pub fn sorted(&self, key: Option<&str>) -> Result<&View, UnknownSort> {
        match key.filter(|k| !k.is_empty()) {
            None => Ok(self),
            Some(k) => self.sorts.iter().find(|s| s.0 == k).map(|s| &s.1).ok_or(UnknownSort),
        }
    }

    /// Ce qu'attend le paramètre `sort` de cette vue, pour un message.
    pub fn sort_expected(&self) -> String {
        let keys: Vec<&str> = self.sorts.iter().map(|s| s.0.as_str()).collect();
        format!("one of {}", keys.join(", "))
    }

    pub fn paged(&self) -> bool {
        self.query.page.is_some()
    }

    /// Ce que la vue rend dépend de la session : sa règle admet selon
    /// l'appelant (tout sauf `public`), ou elle lit `session.user_id`
    /// quelque part. Un curseur d'une telle vue est lié à son lecteur
    /// (rapport n° 49, M1) ; une page `cache` ne la charge pas (E0523).
    ///
    /// Rapport n° 51, C1 : un seul parcours exhaustif, partagé par tous ceux
    /// qui demandent si une vue dépend de la session. Il lit toute la
    /// requête (conditions, accès, projection, `group by`, agrégats et leur
    /// `filter (where ...)`, `order by`), chaque sous-requête en entier
    /// (`array(...)` et son tri, `exists`, sous-requête scalaire), les
    /// `check`, et chaque variante de `sort (...)`. Les prédicats et les
    /// fonctions sont dépliés dans l'arbre à la compilation : leur corps
    /// est lu là où ils sont appelés.
    pub fn reads_session(&self) -> bool {
        !matches!(self.policy, Policy::Public) || self.reads_session_user()
    }

    /// La vue lit `session.user_id` en un point quelconque de son arbre,
    /// sa règle mise à part (voir [`View::reads_session`]).
    pub fn reads_session_user(&self) -> bool {
        // Issue #5 : le navigateur aussi est l'appelant.
        let user = |e: &CExpr| matches!(e, CExpr::SessionUser | CExpr::SessionVisitor);
        crate::compile::any_query_all(&self.query, &user)
            || self.checks.iter().any(|c| crate::compile::any_expr_all(&c.cond, &user))
            || self.sorts.iter().any(|(_, v)| v.reads_session_user())
    }

    /// Plus grande taille de page que l'appelant peut demander par `limit`
    /// (`page n max m`) ; `None` si la vue ne reçoit pas `limit`.
    pub fn page_max(&self) -> Option<u64> {
        self.query.page_max
    }

    /// Statut HTTP d'un code d'erreur de cette vue : celui de son `check`,
    /// 400 pour les codes produits par Lingot (`overflow`...).
    pub fn status_of(&self, code: &str) -> u16 {
        self.checks.iter().find(|c| c.code == code).map_or(400, |c| c.status)
    }

    /// La vue parcourt une table qu'elle déclare par `scan (...)` : un accès
    /// sans égalité bornante, hors d'une unité `operator`.
    pub fn declared_scan(&self) -> bool {
        self.policy != Policy::Operator && self.query.steps.iter().any(|s| s.unbounded)
    }

    /// Les appels par ligne de la vue : (colonne rendue, fonction), dans
    /// l'ordre de la projection. Vide pour la plupart des vues.
    pub fn row_calls(&self) -> Vec<(&str, &std::sync::Arc<ExtFn>)> {
        self.query
            .project
            .iter()
            .zip(&self.out)
            .filter_map(|(e, f)| match e {
                CExpr::Ext(func, _) => Some((f.name.as_str(), func)),
                _ => None,
            })
            .collect()
    }

    /// Lignes qu'une lecture de la vue rend au plus : 1 pour `returns one`,
    /// `limit n`, ou la plus grande page (`page n max m`).
    pub fn rows_max(&self) -> u64 {
        if self.returns_one {
            return 1;
        }
        self.query
            .page_max
            .or(self.query.page)
            .or(self.query.limit)
            .unwrap_or(1000)
    }

    /// Appels d'extension qu'une lecture fait au plus : un par ligne rendue
    /// et par colonne calculée. 0 : la vue n'appelle aucun module.
    pub fn calls_max(&self) -> u64 {
        self.rows_max() * self.row_calls().len() as u64
    }

    /// La vue rend un fichier : une seule colonne `file`, `returns one`. Elle
    /// ne se lit que par `download`.
    pub fn is_file(&self) -> bool {
        self.out.iter().any(|f| f.ty == Ty::Scalar(ColType::File))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Signup,
    Login,
    Logout,
    CreateToken,
    /// `auth_revoke_tokens(label text = null)` : supprime les jetons d'API du
    /// compte courant qui portent ce libellé, tous sans libellé. Seule action
    /// `auth_*` intégrée qu'une route `expose` peut porter : un jeton sert à
    /// se révoquer.
    RevokeTokens,
    /// `clock_set(now timestamp = null)` : fige l'horloge de la source, ou la
    /// rend réelle.
    ClockSet,
    /// `clock_read()` : l'instant que voit la source, et s'il est figé.
    ClockRead,
}

impl Builtin {
    /// Les deux actions de l'horloge, `operator` d'office.
    pub fn is_clock(self) -> bool {
        matches!(self, Builtin::ClockSet | Builtin::ClockRead)
    }
}

/// Noms des actions de l'horloge : réservés, avec ou sans `[operator]`.
pub const CLOCK_ACTIONS: [&str; 2] = ["clock_set", "clock_read"];

/// `on conflict (cible) do update set ... [where ...]` d'un `insert`. Une
/// ligne proposée dont la clé `index` existe déjà met à jour cette ligne au
/// lieu d'être insérée : `cur` est lié à la ligne présente (le nom de la
/// table), `excluded` à la ligne proposée, défauts appliqués. Les autres
/// contraintes `unique` restent des erreurs (`unique_violation`), et une
/// même instruction ne touche pas deux fois la même ligne.
#[derive(Clone, Debug, PartialEq)]
pub struct Upsert {
    /// Index de la contrainte `unique` nommée par la cible.
    pub index: usize,
    pub cur: usize,
    pub excluded: usize,
    pub sets: Vec<(usize, CExpr)>,
    pub cond: Option<CExpr>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CStmt {
    Check {
        cond: CExpr,
        code: String,
    },
    /// `values (...)` : une expression par colonne de la table (défauts
    /// compris, `None` = défaut dynamique appliqué à l'exécution).
    InsertValues {
        table: usize,
        values: Vec<InsertValue>,
        on_conflict_nothing: bool,
        /// `on conflict (...) do update` : la ligne déjà présente est mise
        /// à jour.
        upsert: Option<Box<Upsert>>,
        let_param: Option<(usize, usize)>,
        /// `let n = insert ...` sans `returning` : variable qui reçoit le
        /// nombre de lignes écrites (0 quand `on conflict do nothing`
        /// ignore la ligne).
        count_param: Option<usize>,
    },
    /// `let nom = select <expr> from ...` : la requête rend une ligne au plus
    /// et une colonne ; sans ligne, la variable `param` vaut `null`.
    LetSelect {
        param: usize,
        query: Query,
    },
    /// `insert ... select` : la requête rend les colonnes `cols`.
    /// `batch` : `in batches`, l'instruction s'exécute après la validation.
    InsertSelect {
        table: usize,
        cols: Vec<usize>,
        defaults: Vec<InsertValue>,
        query: Query,
        on_conflict_nothing: bool,
        upsert: Option<Box<Upsert>>,
        batch: Option<Batch>,
        /// `let n = insert ... select ...` : le nombre de lignes écrites.
        count_param: Option<usize>,
    },
    /// `let_param` : variable qui reçoit le nombre de lignes touchées.
    Update {
        table: usize,
        query: Query,
        sets: Vec<(usize, CExpr)>,
        let_param: Option<usize>,
        batch: Option<Batch>,
    },
    Delete {
        table: usize,
        query: Query,
        let_param: Option<usize>,
        batch: Option<Batch>,
    },
    Return {
        items: Vec<(String, CExpr, ColType)>,
    },
    /// `let nom = <expr>;` : une valeur calculée sans requête.
    Let {
        param: usize,
        expr: CExpr,
    },
    /// `let nom = f(args);`, `f` étant une `extern function` : l'appel d'un
    /// module d'extension. Un argument `null` donne `null` sans appel.
    LetExtern {
        param: usize,
        func: std::sync::Arc<ExtFn>,
        args: Vec<CExpr>,
        /// Les arguments ne dépendent que de l'entrée de l'action (ses
        /// paramètres, des constantes, le résultat d'un appel lui-même
        /// `early`) : le serveur fait l'appel avant d'ouvrir la transaction,
        /// hors du fil d'écriture. Sinon l'appel a lieu dans la transaction.
        early: bool,
    },
    /// `let nom = random_token();` : 32 octets d'aléa, en base64 d'URL.
    LetToken {
        param: usize,
    },
    /// `let nom = random_code(n);` : `n` chiffres décimaux tirés de la même
    /// source d'aléa, chacun uniforme (12 décembre 2026, banc n° 3).
    LetCode {
        param: usize,
        digits: u8,
    },
    /// `let uid = auth_signup(:email, :password);` : crée le compte dans la
    /// transaction ; `param` reçoit son `id`. Le hachage arrive tout fait.
    Signup {
        param: usize,
    },
    /// `let uid = auth_login(:email, :password);` : le mot de passe a été
    /// vérifié hors du fil d'écriture ; `param` reçoit l'`id` du compte.
    Login {
        param: usize,
    },
    /// `auth_set_password(<id>, :password);` : remplace le mot de passe du
    /// compte et ferme toutes ses sessions.
    SetPassword {
        user: CExpr,
    },
    /// `auth_revoke_tokens(<id>, <libellé>);` : supprime les jetons d'API du
    /// compte qui portent ce libellé, tous si le libellé vaut `null`.
    RevokeTokens {
        user: CExpr,
        label: CExpr,
    },
    /// `perform <effet>(...);` : inscrit un travail dans la transaction.
    /// `args` et `types` ont un élément par paramètre de l'effet.
    Perform {
        effect: usize,
        name: String,
        /// Noms des paramètres de l'effet, gardés avec le travail.
        names: Vec<String>,
        types: Vec<ColType>,
        args: Vec<CExpr>,
    },
}

/// `in batches` : l'instruction n'écrit rien pendant l'action. Un travail
/// est inscrit dans sa transaction ; il s'exécute après la validation, par
/// lots, chacun dans sa propre transaction. Si la requête de l'instruction
/// peut rendre plusieurs lignes, elle porte `page` : le curseur du travail
/// est la clé d'index de sa table menante.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    /// Paramètres et variables `let` que l'instruction lit (indices dans les
    /// valeurs de l'action) : le travail garde leurs valeurs, par nom.
    pub reads: Vec<usize>,
    /// Empreinte de l'instruction compilée et des tables qu'elle touche. Un
    /// travail inscrit sous une autre empreinte n'est jamais exécuté.
    pub print: u128,
}

impl CStmt {
    /// L'instruction est-elle par lots ?
    pub fn batch(&self) -> Option<&Batch> {
        match self {
            CStmt::InsertSelect { batch, .. } | CStmt::Update { batch, .. } | CStmt::Delete { batch, .. } => {
                batch.as_ref()
            }
            _ => None,
        }
    }

    /// Verbe et table d'une écriture, pour l'affichage : `insert into feed`.
    pub fn write_label(&self, schema: &Schema) -> Option<String> {
        let (verb, table) = match self {
            CStmt::InsertValues { table, .. } | CStmt::InsertSelect { table, .. } => ("insert into", *table),
            CStmt::Update { table, .. } => ("update", *table),
            CStmt::Delete { table, .. } => ("delete from", *table),
            _ => return None,
        };
        Some(format!("{verb} {}", schema.tables[table].name))
    }
}

/// Appels d'authentification d'une action. Chacun figure une fois au plus :
/// le serveur hache ou vérifie les mots de passe avant le fil d'écriture.
/// Les entiers sont des indices de paramètres déclarés.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthCalls {
    /// `auth_signup` : (adresse, mot de passe).
    pub signup: Option<(usize, usize)>,
    /// `auth_login` : (adresse, mot de passe).
    pub login: Option<(usize, usize)>,
    /// `auth_set_password` : le nouveau mot de passe.
    pub set_password: Option<usize>,
    /// `auth_revoke_tokens` : rien à préparer, et autant d'appels que l'action
    /// en écrit.
    pub revoke_tokens: bool,
}

impl AuthCalls {
    pub fn is_empty(&self) -> bool {
        !self.takes_password() && !self.revoke_tokens
    }

    /// L'action reçoit-elle un mot de passe, que le serveur vérifie ou hache
    /// avant le fil d'écriture ?
    pub fn takes_password(&self) -> bool {
        self.signup.is_some() || self.login.is_some() || self.set_password.is_some()
    }

    /// Noms des appels présents, pour `lingot access`.
    pub fn names(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.signup.is_some() {
            out.push("auth_signup");
        }
        if self.login.is_some() {
            out.push("auth_login");
        }
        if self.set_password.is_some() {
            out.push("auth_set_password");
        }
        if self.revoke_tokens {
            out.push("auth_revoke_tokens");
        }
        out
    }
}

/// Statuts qu'un `check ... status <n>` peut donner.
pub const CHECK_STATUSES: [u16; 5] = [400, 403, 404, 409, 422];

/// Taille maximale, en octets, de la valeur `redirect` d'une action.
pub const REDIRECT_MAX_BYTES: usize = 2000;

#[derive(Clone, Debug, PartialEq)]
pub enum InsertValue {
    Expr(CExpr),
    Now,
    Today,
    SessionUser,
    /// `default session.visitor` (issue #5).
    SessionVisitor,
    /// Colonne fournie par le `select`.
    FromSelect(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub params: Vec<ParamDef>,
    /// Nombre de variables `let`, rangées après les paramètres.
    pub nlets: usize,
    /// Nom et type de chaque variable `let`, dans le même ordre.
    pub lets: Vec<ParamDef>,
    pub policy: Policy,
    /// Débit déclaré dans la règle (`limit ...`).
    pub limit: Option<Limit>,
    pub policy_text: String,
    /// `else not_found` (issue #11) : un refus de la condition répond 404.
    pub not_found: bool,
    /// `<garde> else not_found and <suite>` (issue #40) : un refus répond
    /// 404 si la garde est fausse, 403 sinon. `None` : tout refus suit
    /// `not_found`.
    pub not_found_unless: Option<CExpr>,
    /// Issue #11 : rangs des paramètres déclarés `= absent`. Le k-ième a son
    /// drapeau (vrai quand il manque) au rang `params.len() + k`.
    pub absent: Vec<usize>,
    /// Rapport n° 84, M4 : ceux qu'un `set` écrit dans une colonne
    /// `not null` ; `null` envoyé est refusé, le champ nommé.
    pub absent_not_null: Vec<usize>,
    pub stmts: Vec<CStmt>,
    pub returns: Vec<(String, ColType)>,
    pub builtin: Option<Builtin>,
    pub nslots: usize,
    /// Codes d'erreur que l'action peut rendre.
    pub error_codes: Vec<String>,
    /// Codes dont le statut par l'API n'est pas 400 (`check ... status n`).
    pub statuses: Vec<(String, u16)>,
    /// Appels `auth_*` du corps.
    pub auth: AuthCalls,
    /// Paramètres secrets (mots de passe) : jamais écrits au journal.
    pub secrets: Vec<usize>,
    /// Tables nommées par `unscoped (...)` dans la règle : leurs écritures
    /// ne sont pas soumises au contrôle E0305. Affichées par `lingot access`.
    pub unscoped: Vec<usize>,
    /// Alias de chaque table lue : (emplacement, alias). `lingot explain` et
    /// `lingot access` les citent quand une table est lue deux fois.
    pub aliases: Vec<(usize, String)>,
    /// Champ fautif de chaque code d'erreur, quand il est connu : (code,
    /// rang du paramètre). Un `check` qui ne lit qu'un paramètre, une
    /// contrainte `unique` dont une seule colonne, hors références, reçoit
    /// un paramètre. Un code ambigu n'y figure pas. Lu par
    /// `request.error_field`.
    pub fields: Vec<(String, usize)>,
    /// Paramètres `file as image(n)` : (rang du paramètre, côté du carré en
    /// pixels). L'image reçue est réduite avant que l'action ne s'exécute.
    pub images: Vec<(usize, u32)>,
}

/// Octets de corps accordés à une action pour un octet de colonne `text`
/// relevée (`max_bytes`) qu'un de ses paramètres remplit : un formulaire
/// `application/x-www-form-urlencoded` écrit un octet hors ASCII en trois
/// (`%C3`), un corps JSON un caractère en `\uXXXX`.
pub const TEXT_BODY_FACTOR: usize = 3;

/// Corps d'une requête sans fichier ni colonne relevée : 64 Kio.
pub const BODY_DEFAULT_BYTES: usize = 65_536;

impl Action {
    /// Place que les colonnes `text` relevées (`max_bytes`, 13 décembre
    /// 2026) demandent au corps de la requête : pour chaque paramètre `text`
    /// déclaré que l'action écrit dans une telle colonne, tel quel ou pris
    /// dans le calcul de la valeur (`values (:body)`, `set body =
    /// trim(:body)`, `do update set`), la limite de la colonne (la plus
    /// grande s'il en remplit plusieurs). Un paramètre passé par un `let`
    /// (`let b = trim(:body)`, puis `values (:b)`) compte aussi, pour la
    /// limite de la colonne bornée à `TEXT_MAX_BYTES`, la plus grande valeur
    /// qu'un `let` tienne (retours de Notes v0.3, 29 décembre 2026 : 20 000
    /// « é » d'un formulaire répondaient 413).
    pub fn text_room(&self, schema: &Schema) -> usize {
        let np = self.params.len();
        // Pour chaque `let` (rangé après les paramètres), les paramètres
        // `text` dont sa valeur dépend, de proche en proche.
        let mut from: Vec<Vec<usize>> = vec![Vec::new(); self.nlets];
        for st in &self.stmts {
            if let CStmt::Let { param, expr } = st
                && *param >= np
                && *param - np < from.len()
            {
                let mut deps = Vec::new();
                for q in 0..np + self.nlets {
                    if !crate::compile::any_expr_all(expr, &|x| matches!(x, CExpr::Param(r) if *r == q)) {
                        continue;
                    }
                    if let Some(def) = self.params.get(q) {
                        if def.ty == ColType::Text && !deps.contains(&q) {
                            deps.push(q);
                        }
                    } else if let Some(more) = from.get(q - np) {
                        for &d in more {
                            if !deps.contains(&d) {
                                deps.push(d);
                            }
                        }
                    }
                }
                from[*param - np] = deps;
            }
        }
        let from = &from;
        let mut room: Vec<(usize, usize)> = Vec::new();
        let mut note = |table: usize, col: usize, e: &CExpr| {
            let Some(c) = schema.tables[table].cols.get(col) else {
                return;
            };
            let Some(max) = c.max_bytes.filter(|_| c.ty == ColType::Text) else {
                return;
            };
            // Rapport n° 67 (m4) : le paramètre tel quel, ou pris dans le
            // calcul de la valeur écrite (`trim(:body)`, `:a || :b`), qui
            // suit lui aussi la limite de la colonne (`Exec::eval_into`).
            let mut grant = |p: usize, max: usize| match room.iter_mut().find(|r| r.0 == p) {
                Some(r) => r.1 = r.1.max(max),
                None => room.push((p, max)),
            };
            for (p, _) in self.params.iter().enumerate().filter(|(_, d)| d.ty == ColType::Text) {
                if crate::compile::any_expr_all(e, &|x| matches!(x, CExpr::Param(q) if *q == p)) {
                    grant(p, max);
                }
            }
            for (k, deps) in from.iter().enumerate() {
                if !deps.is_empty()
                    && crate::compile::any_expr_all(e, &|x| matches!(x, CExpr::Param(q) if *q == np + k))
                {
                    for &p in deps {
                        grant(p, max.min(TEXT_MAX_BYTES));
                    }
                }
            }
        };
        for st in &self.stmts {
            match st {
                CStmt::InsertValues {
                    table, values, upsert, ..
                } => {
                    for (col, v) in values.iter().enumerate() {
                        if let InsertValue::Expr(e) = v {
                            note(*table, col, e);
                        }
                    }
                    for (col, e) in upsert.iter().flat_map(|u| &u.sets) {
                        note(*table, *col, e);
                    }
                }
                CStmt::InsertSelect { table, upsert, .. } => {
                    for (col, e) in upsert.iter().flat_map(|u| &u.sets) {
                        note(*table, *col, e);
                    }
                }
                CStmt::Update { table, sets, .. } => {
                    for (col, e) in sets {
                        note(*table, *col, e);
                    }
                }
                _ => {}
            }
        }
        room.iter().map(|r| r.1).sum()
    }

    /// Octets admis pour le corps d'une requête qui appelle cette action,
    /// hors fichiers : 64 Kio, plus trois fois la place de ses colonnes
    /// relevées (`text_room`, `TEXT_BODY_FACTOR`).
    pub fn body_bytes(&self, schema: &Schema) -> usize {
        BODY_DEFAULT_BYTES + TEXT_BODY_FACTOR * self.text_room(schema)
    }

    /// Côté du carré de réduction du paramètre de rang `i`, s'il est déclaré
    /// `as image(n)`.
    pub fn image_side(&self, i: usize) -> Option<u32> {
        self.images.iter().find(|m| m.0 == i).map(|m| m.1)
    }

    /// Le paramètre fautif d'un code d'erreur, s'il est connu.
    pub fn field_of(&self, code: &str) -> Option<&str> {
        let i = self.fields.iter().find(|f| f.0 == code)?.1;
        self.params.get(i).map(|p| p.name.as_str())
    }

    /// Le paramètre de rang `i` peut-il être réécrit dans la page de retour
    /// (`request.input.<nom>`) ? Ni un mot de passe (secret, ou nommé
    /// `password` comme celui des actions intégrées), ni un fichier.
    pub fn echoes(&self, i: usize) -> bool {
        self.params
            .get(i)
            .is_some_and(|p| p.ty != ColType::File && p.name != "password" && !self.secrets.contains(&i))
    }

    /// Statut HTTP d'un code d'erreur de cette action, par l'API.
    pub fn status_of(&self, code: &str) -> u16 {
        self.statuses.iter().find(|s| s.0 == code).map_or(400, |s| s.1)
    }

    /// Nombre de paramètres `file` : non nul, l'action ne se joint que par un
    /// formulaire `multipart/form-data`.
    pub fn file_params(&self) -> usize {
        self.params.iter().filter(|p| p.ty == ColType::File).count()
    }

    /// Nom et type de la valeur de rang `i` : un paramètre, puis les `let`.
    pub fn value_def(&self, i: usize) -> Option<&ParamDef> {
        match i.checked_sub(self.params.len()) {
            None => self.params.get(i),
            Some(l) => self.lets.get(l),
        }
    }

    /// L'action porte-t-elle une instruction `in batches` ?
    pub fn batched(&self) -> bool {
        self.stmts.iter().any(|s| s.batch().is_some())
    }

    /// Position de la valeur `redirect` dans `returns`, si l'action en rend une.
    pub fn redirect(&self) -> Option<usize> {
        self.returns.iter().position(|r| r.0 == "redirect")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Lit(String),
    /// Indice du paramètre.
    Param(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArgSrc {
    Param(usize),
    /// Paramètre `int` passé à un argument `decimal(s)` : la même valeur, à
    /// cette échelle, exactement. Hors des 64 bits, l'appel s'arrête
    /// (`overflow`), comme tout `int` promu.
    Scaled(usize, u8),
    Const(Value),
    SessionUser,
    /// Argument absent : défaut de la vue.
    Default,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    pub name: String,
    pub view: usize,
    /// Un argument par paramètre de la vue.
    pub args: Vec<ArgSrc>,
    /// Source du curseur pour une vue paginée.
    pub cursor: Option<usize>,
    /// Paramètre `int` de la page qui porte la taille de page (`limit =>
    /// :limit`), pour une vue `page n max m` ; `null` vaut la taille par
    /// défaut.
    pub limit: Option<usize>,
    /// Paramètre `text` de la page qui choisit le tri (`sort => :sort`) d'une
    /// vue `sort (...)` ; `null` vaut l'ordre de la vue.
    pub sort: Option<usize>,
    /// `load x = a(...) or b(...)` : les vues suivantes, essayées dans
    /// l'ordre quand la règle de la précédente refuse l'appelant. Vide pour
    /// un chargement ordinaire.
    pub alts: Vec<LoadAlt>,
    /// Chargement d'une déclaration `layout` : une vue `returns one` sans
    /// ligne laisse ses champs à `null` au lieu de répondre 404.
    pub optional: bool,
    /// `when (...)` de chaque vue de l'`or`, dans l'ordre de `calls()` :
    /// une vue dont la condition n'est pas vraie est sautée. Vide : aucune.
    pub whens: Vec<Option<When>>,
}

/// Condition d'un `when (...)` de `load` (29 décembre 2026, retours
/// d'Atlas v0.3), sur les paramètres de la page (rang dans `Page.params`).
/// Logique à trois valeurs, comme SQL : une comparaison à `null` n'est pas
/// vraie, et `not` d'une comparaison inconnue non plus.
#[derive(Clone, Debug, PartialEq)]
pub enum When {
    /// `:p is null`.
    Null(usize),
    /// `:p = <littéral>`.
    Eq(usize, Value),
    /// `:p in (<littéraux>)`.
    In(usize, Vec<Value>),
    Not(Box<When>),
    And(Box<When>, Box<When>),
    Or(Box<When>, Box<When>),
}

impl When {
    /// Vrai, faux ou inconnu (`None`).
    pub fn eval(&self, params: &[Value]) -> Option<bool> {
        let get = |i: &usize| params.get(*i).unwrap_or(&Value::Null);
        match self {
            When::Null(i) => Some(matches!(get(i), Value::Null)),
            When::Eq(i, v) => match get(i) {
                Value::Null => None,
                x => Some(x == v),
            },
            When::In(i, vs) => match get(i) {
                Value::Null => None,
                x => Some(vs.contains(x)),
            },
            When::Not(w) => w.eval(params).map(|b| !b),
            When::And(a, b) => match (a.eval(params), b.eval(params)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            When::Or(a, b) => match (a.eval(params), b.eval(params)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
        }
    }

    pub fn holds(&self, params: &[Value]) -> bool {
        self.eval(params) == Some(true)
    }
}

/// Une vue de plus d'un `load ... or ...` : mêmes colonnes et même forme que
/// la première, ses propres arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadAlt {
    pub view: usize,
    pub args: Vec<ArgSrc>,
    pub cursor: Option<usize>,
    pub limit: Option<usize>,
    pub sort: Option<usize>,
}

impl Load {
    /// La vue de rang `i` dans `calls()` peut-elle répondre, d'après son
    /// `when (...)` ?
    pub fn open(&self, i: usize, params: &[Value]) -> bool {
        self.whens
            .get(i)
            .and_then(Option::as_ref)
            .is_none_or(|w| w.holds(params))
    }

    /// Les vues du chargement, dans l'ordre où elles sont essayées : (vue,
    /// arguments, curseur, taille, tri).
    #[allow(clippy::type_complexity)]
    pub fn calls(&self) -> impl Iterator<Item = (usize, &[ArgSrc], Option<usize>, Option<usize>, Option<usize>)> {
        std::iter::once((self.view, self.args.as_slice(), self.cursor, self.limit, self.sort)).chain(
            self.alts
                .iter()
                .map(|a| (a.view, a.args.as_slice(), a.cursor, a.limit, a.sort)),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub path: String,
    pub segs: Vec<Seg>,
    pub params: Vec<ParamDef>,
    /// `else 'code'` de chaque paramètre : le code que `request.error` porte
    /// quand la valeur de la chaîne de requête est mal formée (le paramètre
    /// prend alors son défaut). `None` : la page répond 400.
    pub else_codes: Vec<Option<String>>,
    pub authenticated: bool,
    pub loads: Vec<Load>,
    pub template: Vec<Op>,
    /// Nombre de variables de boucle.
    pub nvars: usize,
    /// Mise en page de ses pages d'erreur (rang dans
    /// `Program::error_layouts`).
    pub error_layout: Option<usize>,
    /// `cache interval '...'` (9 décembre 2026) : secondes de
    /// `Cache-Control: public, max-age=...`. `None` : `no-store`.
    pub cache: Option<u32>,
    /// `sitemap <vue>` (30 décembre 2026) : la vue qui donne les adresses
    /// de la page pour `/sitemap.xml`.
    /// Paramètre de la page passé au `page` d'une vue `numbered`
    /// (30 décembre 2026, site zockerfux) : le `canonical` le garde
    /// au-delà de 1, car la page N d'une liste n'est pas la page 1.
    pub canonical_page: Option<usize>,
    pub sitemap: Option<SitemapSource>,
}

/// La mise en page d'un `layout` préparée pour les pages d'erreur : ses
/// seuls chargements, et `{{> content}}` devenu [`Op::Slot`]. Rien de la
/// page refusée n'y entre.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorLayout {
    pub file: String,
    pub loads: Vec<Load>,
    pub template: Vec<Op>,
    pub nvars: usize,
    /// Rapport n° 52 : la mise en page avec `templates/404.html` à la place
    /// de `{{> content}}` (et son `{{#head}}`), et son nombre de variables.
    /// Rendue pour une réponse 404.
    pub not_found: Option<(Vec<Op>, usize)>,
}

/// `download "<chemin>" (...) from <vue>(...)` : route `GET` qui rend en
/// téléchargement le fichier d'une vue, sous la règle de cette vue.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub path: String,
    pub segs: Vec<Seg>,
    pub params: Vec<ParamDef>,
    pub view: usize,
    /// Un argument par paramètre de la vue.
    pub args: Vec<ArgSrc>,
    /// `from a(...) or b(...)` : rangs, dans `Program::downloads`, des
    /// téléchargements des vues suivantes (même chemin, mêmes paramètres).
    /// Le premier dont la règle de la vue admet l'appelant répond.
    pub alts: Vec<usize>,
    /// Ce téléchargement est l'une des vues suivantes d'un `or` : il n'a
    /// pas de route à lui, celui qui le cite dans `alts` y mène.
    pub alt: bool,
    /// `as image` : servie `inline` (`<img src>`), pour les seuls types
    /// d'image reconnus au contenu ; tout autre fichier répond 404.
    pub image: bool,
    /// Image qu'un cache partagé peut garder (`Cache-Control: public`) : la
    /// règle de la vue est `public`, et ni la requête, ni ses `check`, ni
    /// ses arguments ne lisent `session.user_id`. Le même chemin rend donc
    /// la même image à tout appelant. Faux pour toute autre route.
    pub shared: bool,
    /// `as csv` : la route sert les lignes d'une vue de liste en CSV.
    pub csv: Option<Csv>,
    /// `through f` : le résultat de la vue, écrit en JSON comme le rendrait
    /// une route `expose`, est passé à cette fonction d'extension, qui rend
    /// le fichier servi. La vue n'est alors pas une vue de fichier.
    pub through: Option<std::sync::Arc<ExtFn>>,
    /// `through f type "..."` (issue #7) : le type servi, pris dans
    /// `THROUGH_TYPES` ; `None` : le type reconnu au contenu.
    pub through_type: Option<String>,
    /// `sort => :p` d'un export (issue #38) : le rang du paramètre de la
    /// route qui choisit le tri parmi ceux que la vue déclare.
    pub sort: Option<usize>,
}

/// Types qu'un `download ... through f type "..."` peut déclarer, avec
/// l'en-tête servi. Une liste fermée : des formats de données, jamais un
/// type que le navigateur exécuterait (HTML, SVG, JavaScript). Le fichier
/// part toujours en pièce jointe, `nosniff` et sous `sandbox`.
/// Un type `text/...` peut nommer son jeu de caractères parmi
/// `THROUGH_CHARSETS` (rapport n° 81, m5) : `text/csv; charset=windows-1252`
/// pour un tableur qui l'attend.
pub const THROUGH_CHARSETS: &[&str] = &["utf-8", "windows-1252", "iso-8859-1", "iso-8859-15"];

pub const THROUGH_TYPES: &[(&str, &str)] = &[
    ("text/csv", "text/csv; charset=utf-8"),
    ("text/plain", "text/plain; charset=utf-8"),
    ("text/calendar", "text/calendar; charset=utf-8"),
    ("text/tab-separated-values", "text/tab-separated-values; charset=utf-8"),
    ("application/x-ndjson", "application/x-ndjson"),
    ("application/vnd.ms-excel", "application/vnd.ms-excel"),
    ("application/json", "application/json"),
    ("application/xml", "application/xml"),
    ("application/pdf", "application/pdf"),
    ("application/zip", "application/zip"),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
];

/// Export CSV d'une route `download ... as csv` (8 décembre 2026).
#[derive(Clone, Debug, PartialEq)]
pub struct Csv {
    /// Nom du fichier proposé au navigateur : le dernier segment du chemin,
    /// littéral, vérifié à la compilation (`posts.csv`).
    pub file_name: String,
    /// En-tête de chaque colonne, dans l'ordre de la projection.
    pub headers: Vec<CsvHeader>,
    /// Type de chaque colonne.
    pub types: Vec<ColType>,
    /// `as csv local` (issue #8) : la forme de la langue de la requête ;
    /// sinon RFC 4180 (virgule, point décimal), quelle que soit la langue.
    pub local: bool,
    /// `as json` (issue #38) : `{"rows": [...]}`, chaque ligne écrite comme
    /// par l'API ; `headers`, `types` et `local` ne servent pas.
    pub json: bool,
    /// `as csv plain` (issue #38) : sans marque d'ordre des octets.
    pub plain: bool,
    /// `max n` (issue #38) : les n premières lignes, le fichier complet.
    pub max: Option<u64>,
}

/// En-tête d'une colonne CSV : le nom de la colonne (`author.handle` pour un
/// alias pointé), ou, dans une application traduite, le message
/// `csv.<vue>.<colonne>` (rang dans `I18n::keys`).
#[derive(Clone, Debug, PartialEq)]
pub enum CsvHeader {
    Name(String),
    Message(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Api {
    pub is_view: bool,
    pub method: Method,
    /// La cible est une unité `operator` : la route exige le secret.
    pub operator: bool,
    pub target: usize,
    /// `expose view a or b as get ...` : les vues suivantes, de mêmes
    /// paramètres, colonnes et forme, essayées dans l'ordre quand la règle
    /// de la précédente refuse l'appelant. Vide pour une route ordinaire.
    pub alts: Vec<usize>,
    /// `when (...)` de chaque vue (`target` puis `alts`), sur les paramètres
    /// des vues (#43) : une vue dont la condition n'est pas vraie est
    /// sautée. Vide : aucun.
    pub whens: Vec<Option<When>>,
    pub path: String,
    pub segs: Vec<ApiSeg>,
    pub status: u16,
    /// `returns <vue>(...)` : la réponse d'une action est celle de cette vue.
    /// `None` pour une vue et pour une action qui répond par son `return`.
    pub returns: Option<ApiReturns>,
    /// `rows only` : la réponse ne porte pas `next_cursor`.
    pub rows_only: bool,
}

/// Vue `returns one` qui forme la réponse d'une action exposée : lue après
/// la validation de l'action, dans une nouvelle transaction de lecture, sous
/// sa propre règle et avec les droits de l'appelant.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiReturns {
    pub view: usize,
    /// Un argument par paramètre de la vue.
    pub args: Vec<RetSrc>,
}

/// Origine d'un argument de la vue d'un `returns`.
#[derive(Clone, Debug, PartialEq)]
pub enum RetSrc {
    /// Rang dans les valeurs rendues par le `return` de l'action.
    Value(usize),
    /// Rang dans les paramètres de l'action.
    Param(usize),
    /// Argument absent : défaut de la vue.
    Default,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApiSeg {
    Lit(String),
    /// Indice du paramètre de la vue ou de l'action.
    Param(usize),
}

/// Origine d'une valeur dans un gabarit.
#[derive(Clone, Debug, PartialEq)]
pub enum Src {
    /// Champ du résultat d'un `load` (objet d'une vue `returns one`).
    LoadField {
        load: usize,
        field: usize,
    },
    /// Lignes d'une vue.
    LoadRows {
        load: usize,
    },
    LoadCursor {
        load: usize,
    },
    /// Curseur de la page précédente d'une vue paginée (tranche 4).
    LoadPrev {
        load: usize,
    },
    /// `x.next_page` d'une liste `numbered` (30 décembre 2026, #44) : le
    /// numéro suivant, lu dans le paramètre `param` de la page, ou `null`
    /// sans page suivante (pas de curseur suivant, ou `max` atteint).
    LoadNextPage {
        load: usize,
        param: usize,
        max: u64,
    },
    /// `x.prev_page` : le numéro précédent, `null` sur la page 1.
    LoadPrevPage {
        param: usize,
    },
    /// Champ de la ligne courante d'une boucle.
    VarField {
        var: usize,
        field: usize,
    },
    Param(usize),
    SessionUser,
    RequestPath,
    /// Le thème de la requête (tranche 4) : `[ui] theme`, ou celui que le
    /// cookie `lingot_theme` choisit parmi `[ui] themes`.
    RequestTheme,
    RequestError,
    RequestResult(String),
    /// `request.error_field` : le paramètre en cause du dernier échec.
    RequestErrorField,
    /// `request.retry_after` : secondes à attendre après `rate_limited`
    /// d'un débit déclaré (`limit ...`), `null` sinon.
    RequestRetryAfter,
    /// `request.input.<nom>` : la valeur saisie dans ce champ lors du
    /// dernier échec (ni mot de passe, ni fichier).
    RequestInput(String),
    /// `request.lang` : le code de la langue choisie pour la requête.
    RequestLang,
    /// `request.target` : chemin et chaîne de requête de la page (après le
    /// rapport n° 43, pour revenir sur la même recherche).
    RequestTarget,
    /// `request.url` (rapport n° 52) : l'adresse absolue de la page sur
    /// `[seo] origin`, sans chaîne de requête, celle du `canonical`.
    RequestUrl,
    /// `request.section` (rapport n° 52, B7) : le premier segment de
    /// l'adresse de la page, sans le préfixe de langue (`docs` pour
    /// `/en/docs/access/`, vide pour `/` et pour une page d'erreur).
    RequestSection,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cond {
    /// Vrai si la valeur n'est ni nulle, ni fausse, ni vide.
    Truthy(Src),
    Eq(Src, Value),
    EqSrc(Src, Src),
    /// Comparaison d'ordre avec un littéral (banc n° 1) : fausse si la
    /// valeur est nulle.
    Ord(Src, lingot_syntax::template::OrdOp, Value),
    /// Comparaison d'ordre entre deux valeurs de même type.
    OrdSrc(Src, lingot_syntax::template::OrdOp, Src),
    Const(bool),
    Not(Box<Cond>),
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    /// Le dernier formulaire ouvert au point rendu est celui dont l'envoi a
    /// échoué : même action, même rang parmi les formulaires de cette
    /// action sur la page (`_form`, 1 s'il manque). Posée par Lingot sur un
    /// champ `ui` et son message (rapport n° 46, H1).
    FailedForm,
}

/// Une vue qui lit `table` sans appeler `predicate`, que `by` autres vues
/// (la majorité de celles qui lisent la table) appliquent à ses lignes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unguarded {
    pub view: String,
    pub table: String,
    pub predicate: String,
    pub by: usize,
    /// La correction exacte quand la règle de la vue appelle déjà le
    /// prédicat sur un paramètre : `n.notebook_id = :notebook_id`
    /// (retours de Notes v0.2).
    pub tie: Option<String>,
}

/// Mise en forme d'une sortie de gabarit.
#[derive(Clone, Debug, PartialEq)]
pub enum FmtOp {
    /// Forme longue d'une `date` ou d'un `timestamp`. Rang dans
    /// `i18n::LOCALES` ; `None` : la langue de la requête.
    Date(Option<usize>),
    /// Un `int` en plus petite unité d'une devise, écrit comme un montant.
    /// Rang de la devise dans `i18n::CURRENCIES`, puis de la langue dans
    /// `i18n::LOCALES` (`None` : la langue de la requête).
    Money { currency: usize, locale: Option<usize> },
    /// Un `int` (`scale` nul) ou un `decimal(scale)`, groupé par milliers
    /// dans la langue `locale` (`None` : celle de la requête).
    Number { locale: Option<usize>, scale: Option<u8> },
    /// Texte échappé ; `#mot` et `@nom` liés aux préfixes donnés.
    Links {
        tag: Option<String>,
        mention: Option<String>,
    },
    /// Un `timestamp` dans la valeur d'un champ `datetime-local`, `date` ou
    /// `time` : l'heure du fuseau de l'application, sous la forme que le
    /// champ lit (rapport n° 65, N4).
    Input(InputKind),
}

/// Un agenda compilé (`ui="scheduler"`, tranche 6) : le serveur écrit son
/// en-tête, ses jours et la place de chaque événement.
#[derive(Clone, Debug, PartialEq)]
pub struct SchedulerOp {
    /// La balise jusqu'à `class="ui-scheduler`, puis sa fin.
    pub open: Vec<Op>,
    pub rest: Vec<Op>,
    /// Les événements, la variable de la boucle et le lien de chacun.
    pub src: Src,
    pub var: usize,
    pub body: Vec<Op>,
    /// Début et fin : la valeur, et si c'est une `date` (un jour entier).
    pub start: (Src, bool),
    pub end: Option<(Src, bool)>,
    /// La catégorie (un texte ou une énumération), pour la couleur.
    pub category: Option<Src>,
    /// Paramètres de la page qui portent le jour et la vue : (rang, nom).
    pub date: Option<(usize, String)>,
    pub view: Option<(usize, String)>,
    /// Les sept textes, séparés par `|`, échappés pour un attribut.
    pub labels: Vec<Op>,
    /// Vue par défaut : 0 jour, 1 semaine, 2 mois.
    pub default_view: u8,
    /// La semaine commence le dimanche.
    pub sunday: bool,
    /// Rang de la langue dans `i18n::LOCALES` ; `None` : celle de la requête.
    pub locale: Option<usize>,
    /// La borne de la vue lue (`limit n`) : atteinte, l'agenda dit que des
    /// événements peuvent manquer (rapport n° 64, m2).
    pub limit: Option<usize>,
}

/// Le type d'un graphique.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
    Pie,
    Donut,
    Sparkline,
}

/// Un graphique compilé (`ui="chart"`, 14 décembre 2026) : le serveur écrit
/// son SVG, sa légende et la table de ses données.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartOp {
    /// La balise entière.
    pub open: Vec<Op>,
    /// Les points et la variable de la boucle.
    pub src: Src,
    pub var: usize,
    /// Ce que l'axe montre, avec son type ; absent d'un sparkline.
    pub x: Option<(Src, ColType)>,
    /// La valeur : un `int` (échelle 0) ou un `decimal`.
    pub y: (Src, u8),
    /// La série : un texte ou une énumération.
    pub series: Option<(Src, ColType)>,
    /// Les textes, séparés par `|`, échappés pour un attribut.
    pub labels: Vec<Op>,
    pub kind: ChartKind,
    pub horizontal: bool,
    pub stacked: bool,
    pub zero: bool,
    /// 0 : `small`, 1, 2 : `large`.
    pub size: u8,
    /// Points dessinés, au plus.
    pub max: usize,
    /// Rang de la langue dans `i18n::LOCALES` ; `None` : celle de la requête.
    pub locale: Option<usize>,
}

/// Instruction d'un gabarit compilé.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Text(String),
    /// Sortie mise en forme (banc n° 1) : `{{date x}}`, `{{links x ...}}`.
    Fmt {
        src: Src,
        kind: FmtOp,
    },
    Out {
        src: Src,
        ty: ColType,
        ctx: EscCtx,
    },
    If {
        cond: Cond,
        then: Vec<Op>,
        els: Vec<Op>,
    },
    Each {
        src: Src,
        var: usize,
        body: Vec<Op>,
        els: Vec<Op>,
    },
    /// Balise ouvrante d'un formulaire d'action et ses champs cachés.
    Form {
        action: usize,
        attrs: Vec<Op>,
        then: Option<Vec<Op>>,
        /// Ajouter le champ caché `_form` (le formulaire a un champ `ui`).
        keyed: bool,
    },
    /// Place du contenu dans une mise en page d'erreur : le titre et la
    /// phrase de l'erreur.
    Slot,
    /// Message `key` (rang dans `I18n::keys`) dans la langue de la requête ;
    /// les valeurs des paramètres dans l'ordre de `MsgKey::params`, avec
    /// leur type (qui choisit la mise en forme).
    Msg {
        key: usize,
        args: Vec<(Src, ColType)>,
        ctx: EscCtx,
    },
    /// Tranche 3 : une adresse `?...` faite de la chaîne de requête de la
    /// page, sans les paramètres `drop`, suivie de `set`. Écrite dans un
    /// attribut d'URL, encodée.
    Query {
        drop: Vec<String>,
        set: Vec<(String, QueryValue)>,
    },
    /// Langue dans le chemin (9 décembre 2026) : `/<code>` de la langue de
    /// la requête, rien pour la langue par défaut. Au début de l'adresse
    /// d'un lien vers une page.
    LangPrefix,
    /// Langue dans le chemin : l'adresse de la page courante, chaîne de
    /// requête comprise, dans la langue de rang donné.
    LangHref(usize),
    /// Langue dans le chemin : `<link rel="canonical">` et un
    /// `<link rel="alternate" hreflang>` par langue, `x-default` compris,
    /// écrits avant `</head>`.
    HeadLinks,
    /// `[seo] origin`, échappé comme un attribut (30 décembre 2026) : devant
    /// le chemin local d'une meta d'image.
    SeoOrigin,
    /// Onglet de navigation : ` aria-current="page"` si l'adresse rendue
    /// par `href` est le chemin de la page servie (banc n° 1).
    Current {
        href: Vec<Op>,
        /// Tranche 6 : un lien d'un `ui="steps"`, marqué `step`.
        step: bool,
    },
    /// Fin d'un `ui="steps"` marqué par Lingot (rapport n° 64, M3) : un seul
    /// de ses liens vers l'adresse servie est l'étape courante.
    StepsEnd,
    /// Tranche 6 (12 décembre 2026) : les demi-étoiles (0 à 10) d'une note
    /// lue, d'après un `int` ou un `decimal` d'échelle `scale`.
    Stars {
        src: Src,
        scale: u8,
    },
    /// Tranche 6 : un agenda, écrit au rendu.
    Scheduler(Box<SchedulerOp>),
    /// Un graphique, écrit au rendu.
    Chart(Box<ChartOp>),
    /// Hôte d'un module client (10 décembre 2026) : écrit, à la fin de sa
    /// balise, `data-lingot-json` (le chargement, en JSON, comme le rend
    /// l'API) et `data-lingot-csrf` (si le module appelle des actions).
    Module {
        /// Nom du module (`client/<nom>.js`).
        name: String,
        data: Option<ModuleData>,
        /// Actions que le module peut appeler (rangs dans
        /// `Program::actions`) : leur route `POST /_action/<nom>` existe.
        actions: Vec<usize>,
    },
}

/// Le chargement que lit un module client.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleData {
    /// Rang du chargement dans ceux de la page.
    pub load: usize,
    /// Colonnes de sa vue.
    pub fields: Vec<Field>,
    /// Vue `returns one` : un objet ; sinon `{"rows": [...], "next_cursor"}`.
    pub one: bool,
}

/// Valeur d'un paramètre écrit par [`Op::Query`].
#[derive(Clone, Debug, PartialEq)]
pub enum QueryValue {
    /// Une clé fixée à la compilation (un tri déclaré).
    Text(String),
    /// Le curseur suivant du chargement.
    Cursor(usize),
    /// Le curseur de la page précédente du chargement (tranche 4).
    Before(usize),
}

/// Une fonction d'extension : `extern function nom(params) returns <type>
/// from "module.wasm";`. Le module est chargé et ses exports contrôlés à la
/// vérification ; l'exécution l'appelle tel quel.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtFn {
    pub name: String,
    /// Nom du fichier dans `ext/`.
    pub module_name: String,
    pub module: std::sync::Arc<lingot_ext::Module>,
    pub params: Vec<(String, ColType)>,
    pub ret: ColType,
    /// La signature à la frontière, déduite des types déclarés.
    pub sig: lingot_ext::Sig,
    /// Bornes d'un appel : le carburant de l'action avant la transaction,
    /// la mémoire, et la taille du résultat selon son type (`[extensions]`).
    pub limits: lingot_ext::Limits,
    /// Carburant de l'action pour ses appels faits dans la transaction.
    pub tx_fuel: u64,
    /// Carburant d'une lecture de vue pour ses appels par ligne.
    pub view_fuel: u64,
    /// Taille d'un argument `file`, au plus.
    pub file_bytes: usize,
    /// Taille d'un résultat `json` une fois compact, au plus.
    pub json_bytes: usize,
    /// Où la déclaration nomme le module : fichier, ligne, colonne.
    pub at: (String, u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// Un gabarit porte `lingot-live` : le serveur sert le flux et le
    /// script de mise à jour en direct.
    pub live: bool,
    /// La source lit `session.visitor` (issue #5).
    pub uses_visitor: bool,
    pub config: Config,
    pub schema: Schema,
    pub views: Vec<View>,
    pub actions: Vec<Action>,
    pub pages: Vec<Page>,
    pub apis: Vec<Api>,
    /// Fichiers de `static/`, servis sous `/static/<nom>`.
    pub statics: Vec<StaticFile>,
    /// Fichiers de `public/`, servis à la racine (`/robots.txt`,
    /// `/.well-known/<nom>`), et le `sitemap.xml` produit par Lingot
    /// (9 décembre 2026).
    pub publics: Vec<StaticFile>,
    /// `/sitemap.xml` fait à la demande (30 décembre 2026) : une page au
    /// moins déclare `sitemap <vue>`. Sinon il est dans `publics`.
    pub sitemap: Option<SitemapPlan>,
    /// Feuille de style d'une application `[ui]`.
    pub stylesheet: Option<Stylesheet>,
    /// Modules client de l'application (10 décembre 2026) : le chargeur de
    /// Lingot et les fichiers de `client/`. `None` sans hôte `lingot-module`.
    pub client: Option<ClientAssets>,
    /// JavaScript de chaque page qui en charge (10 décembre 2026), pour
    /// `lingot check` et `lingot access`.
    pub page_js: Vec<PageJs>,
    /// Travaux planifiés par `schedule`.
    pub schedules: Vec<Schedule>,
    /// Mises en page des pages d'erreur, une par `layout` utilisable.
    pub error_layouts: Vec<ErrorLayout>,
    /// Celle d'une route inconnue : la mise en page de la page de connexion.
    pub fallback_layout: Option<usize>,
    /// Déclarations `migrate` : ce que la migration du schéma a le droit de
    /// supprimer ou de renommer.
    pub migrations: Vec<lingot_store::migrate::Directive>,
    /// Routes de téléchargement déclarées par `download`.
    pub downloads: Vec<Download>,
    /// Prédicats déclarés, dans l'ordre de la source, pour `lingot access`.
    pub predicates: Vec<PredicateText>,
    /// Appels sortants déclarés par `effect`.
    pub effects: Vec<Effect>,
    /// Fonctions d'extension déclarées par `extern function`, dans l'ordre
    /// de la source.
    pub externs: Vec<std::sync::Arc<ExtFn>>,
    /// Colonnes qui désignent une ligne (clés étrangères et colonnes de
    /// compte), de confiance ou non (`authority.rs`), pour `lingot access`.
    pub authority: Vec<AuthorityCol>,
    /// Rôles globaux prouvés (12 décembre 2026) : (épreuve, actions dont
    /// une branche de la règle l'exige et dont elle couvre les écritures).
    pub global_roles: Vec<(String, Vec<String>)>,
    /// Écritures couvertes par un jeton (13 décembre 2026, `tokens.rs`) :
    /// (colonne du jeton et ce qui la prouve, actions qui écrivent la ligne
    /// qu'il désigne).
    pub token_writes: Vec<(String, Vec<String>)>,
    /// Rapport n° 67 (m1) : actions qui fixent le mot de passe d'un compte
    /// que leur règle ne contrôle pas, sous `unscoped (auth_user)` : (action,
    /// rôles globaux prouvés que sa règle exige d'un bout à l'autre). Qui
    /// les appelle ouvre une session sous le compte d'un autre : la preuve
    /// d'un rôle global le dit.
    pub password_setters: Vec<(String, Vec<String>)>,
    /// Notes de `lingot check` : `unscoped` qu'un rôle global prouvé rend
    /// inutile.
    pub role_notes: Vec<String>,
    /// Vues qui lisent une table sans le prédicat que la plupart des autres
    /// lui appliquent (banc n° 1), pour `lingot access`.
    pub unguarded: Vec<Unguarded>,
    /// (vue, table) : `unguarded (table)` déclaré sur une vue dont chaque
    /// lecture de la table est gardée (rapport n° 63, m13).
    pub unguarded_unneeded: Vec<(String, String)>,
    /// Feuilles de l'application : poids et notes (rapport n° 62).
    pub app_css: AppCss,
    /// Traductions : langues et catalogues compilés ; `None` sans `[i18n]`.
    pub i18n: Option<crate::i18n::I18n>,
    /// Interface riche, tranche 3 (10 décembre 2026) : (action, paramètre)
    /// nommés par un `<select multiple>`. Le formulaire envoie ce nom
    /// plusieurs fois ; le serveur en fait une liste `json` d'identifiants.
    pub multi_params: Vec<(usize, usize)>,
    /// Vues interrogées par un champ `ui="reference <vue>"` : servies sous
    /// `GET /_lingot/ui/reference/<vue>`.
    pub references: Vec<usize>,
    /// Essais déclarés (`test`, issue #15) : `lingot test` seulement.
    pub tests: Vec<Test>,
}

/// Une colonne qui désigne une ligne : une règle d'accès ne s'appuie sur
/// elle que si elle est de confiance, c'est-à-dire si chaque écriture de
/// l'application y met une valeur que son auteur contrôle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthorityCol {
    pub table: String,
    pub column: String,
    pub trusted: bool,
    /// Pour une colonne écartée : l'écriture qui l'écarte, lisible
    /// (`action new_list (actions.lingot:3) inserts :parent ...`).
    pub why: Option<String>,
    /// Une colonne de rôle (`roles.rs`) : une règle compare sa valeur sur
    /// la ligne de l'utilisateur, plutôt qu'une colonne qui désigne une ligne.
    pub role: bool,
    /// Une table de preuve dérivée (`derived.rs`) : `column` est sa colonne
    /// en cascade si elle est retenue, la colonne remplie par l'écriture
    /// dérivée sinon.
    pub derived: bool,
}

/// `effect <nom>(...) as <méthode> "<url>" ...` : un appel HTTP sortant. Le
/// schéma, l'hôte et le port sont fixés à la compilation ; les valeurs ne
/// remplissent que des segments du chemin, la requête, les en-têtes et le
/// corps, chacun encodé pour sa place.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: String,
    pub params: Vec<ParamDef>,
    pub method: Method,
    pub https: bool,
    /// Hôte en minuscules ; `::1` sans crochets.
    pub host: String,
    pub port: u16,
    /// Le chemin, `/` compris : littéraux tels quels, paramètres encodés.
    pub path: Vec<EffectSeg>,
    pub query: Vec<(String, EffectValue)>,
    /// (nom, morceaux de la valeur)
    pub headers: Vec<(String, Vec<EffectText>)>,
    /// `json (...)` : un objet plat.
    pub json: Option<Vec<(String, EffectValue)>>,
    /// Nombre total de tentatives.
    pub retry: u32,
    /// Issue #12 : `retry n every interval '…'`, l'attente constante entre
    /// deux tentatives, en secondes ; `None` : 10 s, 1 min, 5 min, 30 min, 2 h.
    pub retry_every: Option<u64>,
    pub then: Option<EffectCall>,
    pub els: Option<EffectCall>,
    /// Noms des secrets lus par les en-têtes (`secret('NOM')`).
    pub secrets: Vec<String>,
    /// Issue #12 : `"{origin:NOM}/chemin"`, l'origine (schéma, hôte, port,
    /// préfixe de chemin) lue au démarrage dans `LINGOT_ORIGIN_<NOM>`.
    /// Tant qu'elle ne l'est pas, `host` est vide.
    pub origin: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectSeg {
    Lit(String),
    /// Indice du paramètre, encodé en pourcentage.
    Param(usize),
}

/// Valeur d'une paire de `query (...)` ou de `json (...)`.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectValue {
    /// Littéral : `null`, booléen, entier ou texte.
    Const(Value),
    Param(usize),
}

/// Morceau de la valeur d'un en-tête.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectText {
    Lit(String),
    Param(usize),
    /// Indice dans `Effect::secrets`.
    Secret(usize),
}

/// Action lancée après la réponse (`then`) ou l'échec définitif (`else`) :
/// une action `operator`, exécutée sans utilisateur. `args` a un élément par
/// paramètre de l'action.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectCall {
    pub action: usize,
    pub args: Vec<EffectArg>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectArg {
    Const(Value),
    /// Paramètre de l'effet.
    Param(usize),
    /// `response.status` : 0 sans réponse.
    Status,
    /// `response.body` : texte, tronqué à `EFFECT_BODY_MAX` octets.
    Body,
    /// `response.json` : le corps entier analysé comme valeur `json`
    /// (forme compacte) ; nul s'il dépasse `EFFECT_BODY_MAX` octets ou n'est
    /// pas un document valide.
    Json,
}

/// Texte d'un prédicat : son nom, ses paramètres (`id id, day date`) et son
/// corps réécrit sur une ligne.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PredicateText {
    pub name: String,
    pub params: String,
    pub body: String,
}

/// `schedule <action> every interval '...'` : une action `operator` lancée
/// par le serveur à intervalle fixe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub action: usize,
    pub every_micros: i64,
}

/// Bornes de l'intervalle d'un `schedule` : une seconde, un jour.
pub const SCHEDULE_MIN_MICROS: i64 = 1_000_000;
pub const SCHEDULE_MAX_MICROS: i64 = 86_400_000_000;

/// Un fichier statique, chargé en mémoire à la vérification.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticFile {
    pub name: String,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    /// Empreinte du contenu, entre guillemets : la valeur de l'en-tête `ETag`.
    pub etag: String,
}

/// Extensions admises dans `static/` et leur type de contenu. Ni HTML ni
/// JavaScript : Lingot n'envoie aucun script au navigateur.
pub const STATIC_TYPES: &[(&str, &str)] = &[
    ("css", "text/css; charset=utf-8"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("woff2", "font/woff2"),
    ("txt", "text/plain; charset=utf-8"),
];
pub const STATIC_MAX_BYTES: usize = 2 << 20;
pub const STATIC_MAX_FILES: usize = 200;

/// Extensions admises dans `public/` (9 décembre 2026) : celles de
/// `static/`, et `xml` (sitemap). Ni HTML ni JavaScript.
pub const PUBLIC_TYPES: &[(&str, &str)] = &[
    ("txt", "text/plain; charset=utf-8"),
    ("xml", "application/xml; charset=utf-8"),
    ("ico", "image/x-icon"),
    ("png", "image/png"),
    ("svg", "image/svg+xml"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("css", "text/css; charset=utf-8"),
    ("woff2", "font/woff2"),
];
/// Taille d'un fichier de `public/` : 1 Mio au plus ; 50 fichiers au plus.
pub const PUBLIC_MAX_BYTES: usize = 1 << 20;
pub const PUBLIC_MAX_FILES: usize = 50;
/// Niveaux de dossiers sous `public/` (rapport n° 52, B4) : trois au plus,
/// `public/a/b/c/fichier.txt`.
pub const PUBLIC_MAX_DEPTH: usize = 3;
/// Durée de `cache` : d'une seconde à un jour.
pub const CACHE_MAX_SECONDS: i64 = 86_400;

impl Program {
    /// Les scripts que le serveur sert sous un nom à empreinte, dans
    /// l'ordre de leur rang de route : modules des composants et
    /// bibliothèques embarquées, puis le chargeur et les modules client.
    pub fn scripts(&self) -> impl Iterator<Item = &Script> {
        self.stylesheet.iter().flat_map(|s| s.scripts.iter()).chain(
            self.client
                .iter()
                .flat_map(|c| std::iter::once(&c.loader).chain(c.modules.iter())),
        )
    }

    pub fn view(&self, name: &str) -> Option<usize> {
        self.views.iter().position(|v| v.name == name)
    }

    pub fn action(&self, name: &str) -> Option<usize> {
        self.actions.iter().position(|a| a.name == name)
    }

    /// Pour chaque action : un formulaire la poste-t-il ? Une action n'a de
    /// route `POST /_action/<nom>` que si un gabarit porte ce formulaire :
    /// une action intégrée que l'application enveloppe (`auth_signup` appelée
    /// par sa propre action d'inscription) ou une action réservée à l'API n'a
    /// pas de porte que l'auteur n'a pas écrite. Une action `operator` n'a
    /// jamais de formulaire.
    pub fn form_routes(&self) -> Vec<bool> {
        fn mark(ops: &[Op], posted: &mut [bool]) {
            for op in ops {
                match op {
                    Op::Form { action, .. } => posted[*action] = true,
                    Op::Module { actions, .. } => {
                        for a in actions {
                            posted[*a] = true;
                        }
                    }
                    Op::If { then, els, .. } => {
                        mark(then, posted);
                        mark(els, posted);
                    }
                    Op::Each { body, els, .. } => {
                        mark(body, posted);
                        mark(els, posted);
                    }
                    _ => {}
                }
            }
        }
        let mut posted = vec![false; self.actions.len()];
        for page in &self.pages {
            mark(&page.template, &mut posted);
        }
        for (i, a) in self.actions.iter().enumerate() {
            posted[i] &= a.policy != Policy::Operator;
        }
        posted
    }

    /// Un formulaire d'une page poste l'action (sinon, si elle a une route
    /// de formulaire, c'est qu'un module client l'appelle).
    pub fn posted_by_form(&self, action: usize) -> bool {
        fn posts(ops: &[Op], action: usize) -> bool {
            ops.iter().any(|op| match op {
                Op::Form { action: a, .. } => *a == action,
                Op::If { then, els, .. } => posts(then, action) || posts(els, action),
                Op::Each { body, els, .. } => posts(body, action) || posts(els, action),
                _ => false,
            })
        }
        self.pages.iter().any(|p| posts(&p.template, action))
    }

    /// La page exige une session : elle est `authenticated`, ou l'un de ses
    /// `load` n'a aucune vue `public`.
    pub fn page_session(&self, page: &Page) -> bool {
        page.authenticated
            || page
                .loads
                .iter()
                .any(|l| l.calls().all(|c| !self.views[c.0].policy.admits_anonymous()))
    }

    /// Noms des secrets que lisent les effets, sans doublon, triés.
    /// Issue #12 : les origines d'effet que l'environnement n'a pas
    /// données (variable absente ou URL refusée).
    pub fn missing_origins(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .effects
            .iter()
            .filter(|e| e.host.is_empty())
            .filter_map(|e| e.origin.as_deref())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    pub fn secret_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .effects
            .iter()
            .flat_map(|e| e.secrets.iter().map(String::as_str))
            // Le secret du client de chaque fournisseur d'identité.
            .chain(self.config.oidc.iter().map(|o| o.secret.as_str()))
            .collect();
        // Le secret du webhook des alertes (`[monitor.alerts] secret`).
        if let Some(s) = self.config.monitor_alerts.as_ref().and_then(|a| a.secret.as_deref()) {
            names.push(s);
        }
        // Les clés du seau S3 (`[storage] access_key`, `secret_key`).
        if let Some(s3) = &self.config.storage.s3 {
            names.push(&s3.access_key);
            names.push(&s3.secret_key);
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Nombre d'actions déclarées par l'application (sans les intégrées).
    pub fn declared_actions(&self) -> usize {
        self.actions.iter().filter(|a| a.builtin.is_none()).count()
    }
}

/// Un essai déclaré (`test`, issue #15) : joué par `lingot test` sur une
/// base neuve, ignoré par le serveur.
#[derive(Clone, Debug, PartialEq)]
pub struct Test {
    pub name: String,
    pub file: String,
    pub line: u32,
    /// Dossier de CSV importés avant la première étape, relatif au dossier
    /// de l'application.
    pub seed: Option<String>,
    pub steps: Vec<TestStep>,
    /// Comptes nommés par les `as '<email>'` de l'essai, créés avant la
    /// première étape (en minuscules).
    pub accounts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TestStep {
    pub line: u32,
    pub col: u32,
    pub bind: Option<String>,
    pub kind: TestKind,
    pub expects: Vec<TestExpect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestKind {
    As(lingot_syntax::ast::TestCaller),
    Do {
        action: String,
        args: Vec<(String, TestValue)>,
    },
    See {
        view: String,
        args: Vec<(String, TestValue)>,
    },
    Get {
        path: String,
    },
    /// `at '...'` : l'horloge figée à cet instant, en microsecondes.
    At(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestValue {
    Null,
    Bool(bool),
    Int(i64),
    Dec(i64, u8),
    Str(String),
    /// `:x.a.b` : le champ d'une valeur liée par `let x = ...`.
    Ref(String, Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TestExpect {
    Ok,
    Status(u16),
    Code(String),
    Rows(u64),
    Fields(Vec<(Vec<String>, TestValue)>),
    Contains(String),
    Lacks(String),
}
