//! lingot-ext : le bac à sable des fonctions d'extension (`extern function`).
//!
//! Un module d'extension est un fichier WebAssembly que l'application livre
//! dans `ext/`. Il porte le code métier que la source Lingot ne décrit pas.
//! Ce crate le charge, contrôle ses exports contre les signatures déclarées,
//! et exécute un appel sous des bornes.
//!
//! Garanties tenues ici :
//! - **aucune entrée-sortie** : un module qui importe quoi que ce soit est
//!   refusé au chargement ; il n'a ni horloge, ni aléa, ni fichier, ni réseau ;
//! - **aucun état** : chaque appel reçoit une instance neuve, rien ne survit
//!   d'un appel au suivant ;
//! - **déterminisme** : mêmes arguments, même résultat et même consommation
//!   de carburant, sur toute machine (NaN canoniques, compilation entière au
//!   chargement, pas de fil d'exécution) ;
//! - **bornes** : carburant (instructions), mémoire linéaire, taille du
//!   résultat ; un dépassement arrête l'appel sans toucher au processus.
//!
//! Convention d'appel (prototype) :
//!
//! | Type Lingot         | Paramètre WebAssembly         | Résultat WebAssembly |
//! |---------------------|-------------------------------|----------------------|
//! | `int`, `decimal(s)` | `i64`                         | `i64`                |
//! | `bool`              | `i32` (0 ou 1)                | `i32` (0 : faux)     |
//! | `text`, `json`      | `i32` adresse, `i32` longueur | `i64` : adresse << 32 \| longueur ; adresse 0 : `null` |
//! | `file`              | `i32` adresse, `i32` longueur (le contenu) | `i64`, comme un `text` : le nom, un saut de ligne, puis le contenu |
//!
//! Le module exporte `memory`, et `lingot_alloc(i32) -> i32` dès qu'une
//! fonction reçoit un `text`, un `json` ou un `file`.

use sha2::{Digest, Sha256};
use wasmi::{
    CompilationMode, Config, CustomFuelCosts, Engine, ExternType, Instance, Store, StoreLimits, StoreLimitsBuilder,
    TrapCode, Val, ValType,
};

/// Plus gros module admis : 16 Mio.
pub const MODULE_MAX_BYTES: usize = 16 << 20;

/// Tables d'un module, au plus, et éléments de chacune (rapport n° 61, M2 :
/// les tables échappaient à la borne de mémoire, 4 Go par appel). Un module
/// Rust a une table, de quelques centaines d'éléments.
pub const TABLES_MAX: usize = 4;
pub const TABLE_ELEMENTS_MAX: usize = 65_536;

/// Octets copiés ou remplis pour une unité de carburant (`memory.copy`,
/// `memory.fill`, `memory.init`, `table.*`). `wasmi` en compte 64 par
/// défaut : un budget durait 413 ms en copie de mémoire contre 80 ms en
/// arithmétique (rapport n° 61, M2). À 8, une opération de masse coûte au
/// moins autant de temps par unité que le reste (mesures dans la décision).
pub const BYTES_PER_FUEL: u32 = 8;

/// Forme d'une valeur à la frontière.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// `int`, `decimal(s)`.
    Int,
    Bool,
    /// `text`, `json` : octets UTF-8 ; `file` : octets quelconques.
    Bytes,
}

/// Signature déclarée d'une fonction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sig {
    pub params: Vec<Wire>,
    pub ret: Wire,
}

impl Sig {
    fn wasm_params(&self) -> Vec<ValType> {
        let mut out = Vec::new();
        for p in &self.params {
            match p {
                Wire::Int => out.push(ValType::I64),
                Wire::Bool => out.push(ValType::I32),
                Wire::Bytes => out.extend([ValType::I32, ValType::I32]),
            }
        }
        out
    }

    fn wasm_ret(&self) -> ValType {
        match self.ret {
            Wire::Int | Wire::Bytes => ValType::I64,
            Wire::Bool => ValType::I32,
        }
    }

    /// La signature WebAssembly attendue, écrite comme dans un module.
    pub fn wasm_text(&self) -> String {
        show(&self.wasm_params(), &[self.wasm_ret()])
    }
}

fn show(params: &[ValType], results: &[ValType]) -> String {
    let names = |ts: &[ValType]| {
        ts.iter()
            .map(|t| format!("{t:?}").to_lowercase())
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!("({}) -> ({})", names(params), names(results))
}

/// Argument d'un appel.
#[derive(Clone, Copy, Debug)]
pub enum Arg<'a> {
    Int(i64),
    Bool(bool),
    Bytes(&'a [u8]),
}

/// Résultat d'un appel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ret {
    Int(i64),
    Bool(bool),
    /// `None` : le module a rendu `null` (adresse 0).
    Bytes(Option<Vec<u8>>),
}

/// Bornes d'un appel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Carburant : une unité par instruction de l'interpréteur, à peu près.
    /// Compté de la même façon partout : la borne est rejouable.
    pub fuel: u64,
    /// Taille de la mémoire linéaire, en octets.
    pub memory_bytes: usize,
    /// Taille d'un résultat `text`, `json` ou `file`, en octets.
    pub result_bytes: usize,
}

/// Plafonds durs des bornes qu'une application déclare dans `[extensions]`
/// (11 décembre 2026) : (minimum, maximum). Les valeurs par défaut sont
/// celles de `Limits::default`. Hors de ces bornes, `lingot check` refuse
/// la clé : une application ne se donne pas un fil d'écriture retenu une
/// minute ni un appel de plusieurs gigaoctets.
pub mod caps {
    /// Carburant d'une action, appels faits avant la transaction : de 1
    /// million à 10 milliards (cent budgets par défaut, de l'ordre de 8 s
    /// d'un cœur).
    pub const FUEL: (u64, u64) = (1_000_000, 10_000_000_000);
    /// Carburant d'une action, appels faits dans la transaction : de 1
    /// million à 1 milliard (dix budgets par défaut : le fil d'écriture
    /// n'est jamais retenu plus d'une seconde environ).
    pub const TRANSACTION_FUEL: (u64, u64) = (1_000_000, 1_000_000_000);
    /// Mémoire d'un appel : de 2 Mio à 1 Gio.
    pub const MEMORY_BYTES: (u64, u64) = (2 << 20, 1 << 30);
    /// Résultat `text` : de 1 Kio à 64 Mio.
    pub const TEXT_BYTES: (u64, u64) = (1 << 10, 64 << 20);
    /// Résultat `json` : de 65 536 octets (un document rangé) à 16 Mio.
    pub const JSON_BYTES: (u64, u64) = (65_536, 16 << 20);
    /// Fichier passé à une fonction ou rendu par elle : de 1 Kio à 256 Mio.
    pub const FILE_BYTES: (u64, u64) = (1 << 10, 256 << 20);
    /// Carburant d'une lecture de vue, pour ses appels par ligne : de
    /// 100 000 à 1 milliard (moins d'une seconde d'un fil du serveur).
    pub const VIEW_FUEL: (u64, u64) = (100_000, 1_000_000_000);
}

/// Carburant par défaut d'une lecture de vue pour ses appels par ligne (13
/// décembre 2026) : 20 millions d'unités, environ 15 ms d'un cœur. C'est
/// mille lignes d'une fonction courte (10 781 unités mesurées), ou une page
/// de 50 lignes à 400 000 unités la ligne.
pub const VIEW_FUEL: u64 = 20_000_000;

/// Taille par défaut d'un fichier passé à une fonction ou rendu par elle :
/// 2 Mio, la borne par défaut d'un fichier envoyé (`[uploads]
/// max_file_bytes`).
pub const FILE_BYTES: usize = 2 << 20;

/// Longueur maximale, en octets, de la première ligne d'un résultat `file`
/// (le nom proposé par le module). Rapport n° 63, m1 : 4 096 au lieu de
/// 1 024. Lingot garde 255 caractères du nom ; à quatre octets le
/// caractère, un nom de 300 émojis (1 200 octets) faisait échouer l'appel
/// au lieu d'être tronqué.
pub const FILE_NAME_LINE_MAX: usize = 4096;

impl Default for Limits {
    /// 100 millions d'unités de carburant (de 20 à 90 ms d'un
    /// cœur selon le code, mesuré dans `docs/09-point-d-extension.md`), 32 Mio de mémoire,
    /// 1 Mio de résultat.
    fn default() -> Self {
        Limits {
            fuel: 100_000_000,
            memory_bytes: 32 << 20,
            result_bytes: 1 << 20,
        }
    }
}

/// Pourquoi un fichier n'est pas un module d'extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    TooBig(usize),
    /// Ni WebAssembly valide, ni dans les capacités de l'interpréteur.
    Invalid(String),
    /// Le module demande quelque chose à son hôte : `module.name`.
    Imports(Vec<String>),
    /// Une fonction de démarrage s'exécuterait hors de tout appel.
    Start,
    /// Pas de mémoire exportée sous le nom `memory`.
    NoMemory,
    /// Le module déclare plus que les bornes d'un appel (mémoire, tables),
    /// ou ne s'instancie pas : aucun appel ne pourrait l'exécuter.
    Bounds(String),
}

/// Pourquoi une fonction déclarée ne correspond pas au module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    /// Aucune fonction exportée de ce nom ; `available` : celles qui existent.
    Missing { available: Vec<String> },
    /// Types différents : signature trouvée, signature attendue.
    Mismatch { found: String, expected: String },
    /// La fonction reçoit un `text`, un `json` ou un `file`, et le module
    /// n'exporte pas
    /// `lingot_alloc(i32) -> i32`.
    NoAlloc,
}

/// Pourquoi un appel n'a pas rendu de valeur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// Carburant épuisé.
    Fuel,
    /// Mémoire linéaire, pile ou résultat au-delà de la borne.
    Memory,
    /// Le module s'est arrêté (panique, accès hors mémoire, division par
    /// zéro) ou n'a pas respecté la convention d'appel.
    Trap(String),
}

/// Comme `CallError`, en distinguant le résultat trop grand de la mémoire
/// (rapport n° 63, m5 : `too_costly` nomme la borne qui a cédé).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Carburant épuisé.
    Fuel,
    /// Mémoire linéaire ou pile au-delà de la borne.
    Memory,
    /// Résultat de cette taille, au-delà de `Limits::result_bytes`.
    Result(usize),
    Trap(String),
}

impl From<CallError> for Stop {
    fn from(e: CallError) -> Stop {
        match e {
            CallError::Fuel => Stop::Fuel,
            CallError::Memory => Stop::Memory,
            CallError::Trap(why) => Stop::Trap(why),
        }
    }
}

/// Un module chargé et contrôlé. Partageable entre fils : chaque appel crée
/// son propre magasin.
pub struct Module {
    engine: Engine,
    module: wasmi::Module,
    sha256: [u8; 32],
    size: usize,
}

impl std::fmt::Debug for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Module({}, {} bytes)", self.sha256_hex(), self.size)
    }
}

impl PartialEq for Module {
    fn eq(&self, other: &Self) -> bool {
        self.sha256 == other.sha256
    }
}

struct Host {
    limits: StoreLimits,
}

impl Module {
    /// Charge un module : valide et compile tout le code (une erreur de
    /// validation se voit à `lingot check`, pas au premier appel), refuse
    /// tout import et toute fonction de démarrage.
    pub fn load(bytes: &[u8]) -> Result<Module, LoadError> {
        Module::load_within(bytes, &Limits::default())
    }

    /// Comme `load`, sous les bornes que l'application déclare : un module
    /// dont la mémoire de départ dépasse `limits.memory_bytes` est refusé.
    pub fn load_within(bytes: &[u8], limits: &Limits) -> Result<Module, LoadError> {
        if bytes.len() > MODULE_MAX_BYTES {
            return Err(LoadError::TooBig(bytes.len()));
        }
        let mut config = Config::default();
        config
            .consume_fuel(true)
            // Tout est traduit au chargement : le carburant d'un appel ne
            // dépend pas des appels précédents.
            .compilation_mode(CompilationMode::Eager)
            // Les deux derniers champs sont les valeurs par défaut de
            // `wasmi` ; ils ne servent pas (tout est traduit au chargement,
            // hors carburant).
            .fuel_cost(CustomFuelCosts {
                bytes_copied_per_fuel: BYTES_PER_FUEL,
                fuel_per_bytes_translated: 7,
                fuel_per_bytes_validated: 2,
            })
            .allow_start_fn(false);
        let engine = Engine::new(&config);
        let module = wasmi::Module::new(&engine, bytes).map_err(|e| {
            let text = e.to_string();
            if text.contains("start") {
                LoadError::Start
            } else {
                LoadError::Invalid(text)
            }
        })?;
        let imports: Vec<String> = module
            .imports()
            .map(|i| format!("{}.{}", i.module(), i.name()))
            .collect();
        if !imports.is_empty() {
            return Err(LoadError::Imports(imports));
        }
        if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
            return Err(LoadError::NoMemory);
        }
        let loaded = Module {
            engine,
            module,
            sha256: Sha256::digest(bytes).into(),
            size: bytes.len(),
        };
        loaded.fits(limits)?;
        Ok(loaded)
    }

    /// Rapport n° 61, M2 et m3 : un module dont la mémoire ou les tables
    /// déclarées dépassent les bornes est refusé au chargement, pas au
    /// premier appel. L'instanciation d'essai se fait sous le limiteur de
    /// ressources : elle ne peut pas prendre plus que les bornes.
    fn fits(&self, limits: &Limits) -> Result<(), LoadError> {
        if let Some(bytes) = self.declared_memory()
            && bytes > limits.memory_bytes as u64
        {
            return Err(LoadError::Bounds(format!(
                "its memory starts at {bytes} bytes, over the {} bytes of a call",
                limits.memory_bytes
            )));
        }
        let mut store = self.store(limits);
        match Instance::new(&mut store, &self.module, &[]) {
            Ok(_) => Ok(()),
            Err(e) => Err(LoadError::Bounds(match call_error(e) {
                CallError::Memory | CallError::Fuel => bounds(limits),
                // Le limiteur de ressources a refusé une table ou une
                // mémoire à l'instanciation.
                CallError::Trap(why) if why.contains("limiter") || why.contains("too many") => bounds(limits),
                CallError::Trap(why) => format!("it cannot be instantiated: {why}"),
            })),
        }
    }
}

fn bounds(limits: &Limits) -> String {
    format!(
        "it declares more than a call may hold: {} bytes of memory, {TABLES_MAX} tables of {TABLE_ELEMENTS_MAX} elements",
        limits.memory_bytes
    )
}

impl Module {
    /// Octets de la mémoire exportée à l'instanciation.
    fn declared_memory(&self) -> Option<u64> {
        self.module
            .exports()
            .find(|e| e.name() == "memory")
            .and_then(|e| e.ty().memory().map(|m| m.minimum().saturating_mul(65_536)))
    }

    fn store(&self, limits: &Limits) -> Store<Host> {
        let host = Host {
            limits: StoreLimitsBuilder::new()
                .memory_size(limits.memory_bytes)
                .memories(1)
                .tables(TABLES_MAX)
                .table_elements(TABLE_ELEMENTS_MAX)
                .instances(1)
                .trap_on_grow_failure(true)
                .build(),
        };
        let mut store = Store::new(&self.engine, host);
        store.limiter(|h| &mut h.limits);
        store
    }

    /// Carburant compté pour créer l'instance d'un appel par ligne (13
    /// décembre 2026). L'interpréteur ne compte que les instructions du
    /// module : une fonction de quatre instructions coûtait 4 unités et
    /// 9,2 µs, le temps de créer son instance. Sans ce forfait, mille appels
    /// tenaient un fil 10 ms pour 4 000 unités, hors de toute borne. Mesuré :
    /// 5,7 µs pour une mémoire de départ de 128 Kio, 9,2 µs pour 1,1 Mio ;
    /// à 1 339 unités la microseconde, 8 000 unités plus une par 256 octets
    /// de mémoire déclarée.
    pub fn instance_fuel(&self) -> u64 {
        8_000 + self.declared_memory().unwrap_or(0) / 256
    }

    pub fn sha256_hex(&self) -> String {
        self.sha256.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Taille du fichier, en octets.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Noms des fonctions exportées, hors `lingot_alloc`, triés.
    pub fn functions(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .module
            .exports()
            .filter(|e| e.ty().func().is_some() && e.name() != "lingot_alloc")
            .map(|e| e.name().to_string())
            .collect();
        names.sort();
        names
    }

    /// Contrôle qu'une fonction déclarée est exportée avec ces types.
    pub fn check_export(&self, name: &str, sig: &Sig) -> Result<(), ExportError> {
        let Some(ExternType::Func(ty)) = self.module.get_export(name) else {
            return Err(ExportError::Missing {
                available: self.functions(),
            });
        };
        let (params, ret) = (sig.wasm_params(), sig.wasm_ret());
        if ty.params() != params.as_slice() || ty.results() != [ret] {
            return Err(ExportError::Mismatch {
                found: show(ty.params(), ty.results()),
                expected: sig.wasm_text(),
            });
        }
        if sig.params.contains(&Wire::Bytes) {
            let ok = matches!(
                self.module.get_export("lingot_alloc"),
                Some(ExternType::Func(a)) if a.params() == [ValType::I32] && a.results() == [ValType::I32]
            );
            if !ok {
                return Err(ExportError::NoAlloc);
            }
        }
        Ok(())
    }

    /// Appelle `name` dans une instance neuve, sous `limits`. Rend aussi le
    /// carburant consommé. `sig` a été contrôlée par `check_export`.
    pub fn call(&self, name: &str, sig: &Sig, args: &[Arg<'_>], limits: &Limits) -> Result<(Ret, u64), CallError> {
        self.call_bounded(name, sig, args, limits).map_err(|e| match e {
            Stop::Fuel => CallError::Fuel,
            Stop::Memory | Stop::Result(_) => CallError::Memory,
            Stop::Trap(why) => CallError::Trap(why),
        })
    }

    /// Comme `call`, en disant quelle borne a cédé.
    pub fn call_bounded(&self, name: &str, sig: &Sig, args: &[Arg<'_>], limits: &Limits) -> Result<(Ret, u64), Stop> {
        self.call_inner(name, sig, args, limits).map_err(|e| match e {
            Inner::Call(e) => e.into(),
            Inner::Result(len) => Stop::Result(len),
        })
    }

    fn call_inner(&self, name: &str, sig: &Sig, args: &[Arg<'_>], limits: &Limits) -> Result<(Ret, u64), Inner> {
        let mut store = self.store(limits);
        store.set_fuel(limits.fuel).map_err(internal)?;
        // Une mémoire déclarée plus grande que la borne : refusée avant
        // l'instanciation, qui ne dirait pas laquelle des bornes a cédé.
        if self
            .declared_memory()
            .is_some_and(|bytes| bytes > limits.memory_bytes as u64)
        {
            return Err(CallError::Memory.into());
        }
        let instance = Instance::new(&mut store, &self.module, &[]).map_err(call_error)?;
        Self::call_in(&mut store, &instance, name, sig, args, limits)
    }

    /// Mesure seulement (13 décembre 2026) : `n` appels dans **une** instance.
    /// C'est ce que l'appel par ligne gagnerait à garder son instance
    /// (0,8 µs contre 5,7 µs). Non retenu : l'instance garderait l'état du
    /// module d'une ligne à la suivante, et sa mémoire ne se remet pas à
    /// son état de départ (recopier l'image initiale laisse la taille de la
    /// mémoire, que l'allocateur du module refait grandir à chaque appel
    /// jusqu'à la borne ; les variables globales non exportées ne sont pas
    /// atteignables).
    #[doc(hidden)]
    pub fn call_reusing(
        &self,
        name: &str,
        sig: &Sig,
        args: &[Arg<'_>],
        limits: &Limits,
        n: usize,
    ) -> Result<(Ret, u64), CallError> {
        let mut store = self.store(limits);
        let instance = Instance::new(&mut store, &self.module, &[]).map_err(call_error)?;
        let mut last = Err(CallError::Trap("no call".into()));
        for _ in 0..n {
            store.set_fuel(limits.fuel).map_err(internal)?;
            last = Self::call_in(&mut store, &instance, name, sig, args, limits).map_err(|e| match e {
                Inner::Call(e) => e,
                Inner::Result(_) => CallError::Memory,
            });
        }
        last
    }

    fn call_in(
        store: &mut Store<Host>,
        instance: &Instance,
        name: &str,
        sig: &Sig,
        args: &[Arg<'_>],
        limits: &Limits,
    ) -> Result<(Ret, u64), Inner> {
        let mut store = store;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| CallError::Trap("no exported memory".into()))?;
        let func = instance
            .get_func(&store, name)
            .ok_or_else(|| CallError::Trap(format!("no exported function `{name}`")))?;
        let mut vals = Vec::with_capacity(args.len() + 2);
        for a in args {
            match *a {
                Arg::Int(v) => vals.push(Val::I64(v)),
                Arg::Bool(v) => vals.push(Val::I32(v as i32)),
                Arg::Bytes(b) => {
                    let len = u32::try_from(b.len()).map_err(|_| CallError::Memory)?;
                    let alloc = instance
                        .get_typed_func::<u32, u32>(&store, "lingot_alloc")
                        .map_err(|_| CallError::Trap("no `lingot_alloc(i32) -> i32`".into()))?;
                    let ptr = alloc
                        .call(&mut store, len)
                        .map_err(|e| grow_error(e, &*store, &memory, limits))?;
                    memory
                        .write(&mut store, ptr as usize, b)
                        .map_err(|_| CallError::Trap("`lingot_alloc` returned an address outside the memory".into()))?;
                    vals.push(Val::I32(ptr as i32));
                    vals.push(Val::I32(len as i32));
                }
            }
        }
        let mut out = [Val::I64(0)];
        func.call(&mut store, &vals, &mut out)
            .map_err(|e| grow_error(e, &*store, &memory, limits))?;
        let ret = match (sig.ret, &out[0]) {
            (Wire::Int, Val::I64(v)) => Ret::Int(*v),
            (Wire::Bool, Val::I32(v)) => Ret::Bool(*v != 0),
            (Wire::Bytes, Val::I64(v)) => {
                let (ptr, len) = ((*v as u64 >> 32) as usize, (*v as u64 & 0xffff_ffff) as usize);
                if ptr == 0 {
                    Ret::Bytes(None)
                } else if len > limits.result_bytes {
                    return Err(Inner::Result(len));
                } else {
                    let mut buf = vec![0u8; len];
                    memory
                        .read(&store, ptr, &mut buf)
                        .map_err(|_| CallError::Trap("the result lies outside the memory".into()))?;
                    Ret::Bytes(Some(buf))
                }
            }
            _ => return Err(CallError::Trap("the result has another type than declared".into()).into()),
        };
        let left = store.get_fuel().map_err(internal)?;
        Ok((ret, limits.fuel - left))
    }
}

/// Arrêt d'un appel, avant la mise en forme pour l'appelant.
enum Inner {
    Call(CallError),
    Result(usize),
}

impl From<CallError> for Inner {
    fn from(e: CallError) -> Inner {
        Inner::Call(e)
    }
}

fn internal(e: wasmi::Error) -> CallError {
    CallError::Trap(e.to_string())
}

/// Octets de mémoire qu'une unité de carburant laisse grandir (wasmi).
const GROW_BYTES_PER_FUEL: u64 = 64;

/// Comme `call_error`, en nommant la borne qui a réellement cédé quand une
/// allocation échoue (rapport n° 68, m1). Agrandir la mémoire coûte du
/// carburant ; faute de carburant, wasmi rend le même arrêt que pour une
/// mémoire pleine. Si ce qu'il reste de carburant ne suffisait pas à mener
/// la mémoire jusqu'à sa borne, c'est le carburant qui borne : relever
/// `memory_bytes` n'y changerait rien.
fn grow_error(e: wasmi::Error, store: &Store<Host>, memory: &wasmi::Memory, limits: &Limits) -> CallError {
    if e.as_trap_code() == Some(TrapCode::GrowthOperationLimited) {
        let size = memory.data_size(store) as u64;
        let left = store.get_fuel().unwrap_or(0);
        if size.saturating_add(left.saturating_mul(GROW_BYTES_PER_FUEL)) < limits.memory_bytes as u64 {
            return CallError::Fuel;
        }
    }
    call_error(e)
}

fn call_error(e: wasmi::Error) -> CallError {
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => CallError::Fuel,
        Some(TrapCode::GrowthOperationLimited | TrapCode::OutOfSystemMemory | TrapCode::StackOverflow) => {
            CallError::Memory
        }
        _ => CallError::Trap(e.to_string()),
    }
}
