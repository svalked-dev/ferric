//! Загрузчик нативных модов (`cdylib`) для Ferric 1.12.2.
//!
//! Мод экспортирует `mc_mod_entry() -> *const ModDescriptor`. Ядро вызывает
//! `init(&LoaderApi)`, собирает подписки на события и вызывает `on_event`.
//! Обратные вызовы C ABI не имеют `userdata`, поэтому во время вызова в
//! глобале хранится адрес активного `ModHost` (однопоточный сервер).

use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use libloading::{Library, Symbol};
use mc_api::{
    Event, EventKind, LoaderApi, LogLevel, ModDescriptor, ModEntryFn, API_VERSION, ENTRY_SYMBOL,
};
use mc_core::{register_mod_block, register_mod_item, BlockState, Registry, World, Block, Item};

#[derive(Debug, thiserror::Error)]
pub enum LoaderError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("не удалось загрузить «{0}»: {1}")]
    Library(String, String),
    #[error("в «{0}» нет символа {ENTRY_SYMBOL}")]
    NoEntry(String),
    #[error("мод вернул нулевой дескриптор: {0}")]
    NullDescriptor(String),
    #[error("мод «{0}» требует ABI {1}, поддерживается {API_VERSION}")]
    BadVersion(String, u32),
    #[error("у мода «{0}» пустое обязательное поле")]
    NullField(String),
    #[error("init «{0}» вернул код {1}")]
    InitFailed(String, i32),
}

pub type Result<T> = std::result::Result<T, LoaderError>;

/// Адрес активного хоста (usize вместо `*mut` — чтобы тип был `Send + Sync`).
static CURRENT_HOST: Mutex<Option<usize>> = Mutex::new(None);

struct HostGuard;
impl HostGuard {
    fn new(host: &mut ModHost) -> Self {
        *CURRENT_HOST.lock().unwrap() = Some(host as *mut ModHost as usize);
        Self
    }
}
impl Drop for HostGuard {
    fn drop(&mut self) { *CURRENT_HOST.lock().unwrap() = None; }
}

fn with_host<T>(f: impl FnOnce(&mut ModHost) -> T) -> T {
    let addr = CURRENT_HOST.lock().unwrap().expect("нет активного ModHost");
    let host = unsafe { &mut *(addr as *mut ModHost) };
    f(host)
}

// ---------- C ABI callbacks ----------

unsafe extern "C" fn cb_log(level: LogLevel, message: *const std::ffi::c_char) {
    if message.is_null() { return; }
    let text = CStr::from_ptr(message).to_string_lossy();
    with_host(|h| (h.log_sink)(level, &text));
}

unsafe extern "C" fn cb_register_block(name: *const std::ffi::c_char, hardness: f32) -> i32 {
    if name.is_null() { return -1; }
    let name = CStr::from_ptr(name).to_string_lossy().into_owned();
    with_host(|h| {
        let id = next_free(&h.blocks, 256);
        match register_mod_block(&mut h.blocks, id, &name, hardness) {
            Ok(id) => id as i32,
            Err(_) => -1,
        }
    })
}

unsafe extern "C" fn cb_register_item(name: *const std::ffi::c_char, stack: u8) -> i32 {
    if name.is_null() { return -1; }
    let name = CStr::from_ptr(name).to_string_lossy().into_owned();
    with_host(|h| {
        let id = next_free(&h.items, 1000);
        match register_mod_item(&mut h.items, id, &name, stack) {
            Ok(id) => id as i32,
            Err(_) => -1,
        }
    })
}

unsafe extern "C" fn cb_subscribe(event: u32) -> i32 {
    if EventKind::from_u32(event).is_none() { return -1; }
    with_host(|h| {
        if let Some(m) = h.mods.get_mut(h.current_mod) {
            if !m.subscriptions.contains(&event) { m.subscriptions.push(event); }
            0
        } else { -1 }
    })
}

unsafe extern "C" fn cb_get_tick() -> u64 { with_host(|h| h.world.tick_count) }
unsafe extern "C" fn cb_get_block(x: i32, y: i32, z: i32) -> u16 {
    with_host(|h| h.world.block(x, y, z))
}
unsafe extern "C" fn cb_set_block(x: i32, y: i32, z: i32, block: u16) -> i32 {
    with_host(|h| {
        h.world.set_block_state(x, y, z, BlockState::of(block));
        0
    })
}
unsafe extern "C" fn cb_block_id(name: *const std::ffi::c_char) -> i32 {
    if name.is_null() { return -1; }
    let name = CStr::from_ptr(name).to_string_lossy();
    with_host(|h| h.blocks.id_of(&name).map(|v| v as i32).unwrap_or(-1))
}

fn next_free<T>(registry: &Registry<T>, from: u16) -> u16 {
    let mut id = from;
    while registry.get(id).is_some() && id < u16::MAX { id += 1; }
    id
}

fn loader_api() -> LoaderApi {
    LoaderApi {
        version: API_VERSION,
        log: cb_log,
        register_block: cb_register_block,
        register_item: cb_register_item,
        subscribe: cb_subscribe,
        get_tick: cb_get_tick,
        get_block: cb_get_block,
        set_block: cb_set_block,
        block_id: cb_block_id,
    }
}

// ---------- загруженный мод ----------

struct LoadedMod {
    #[allow(dead_code)]
    library: Library,
    on_event: Option<unsafe extern "C" fn(event: *const Event) -> i32>,
    shutdown: Option<unsafe extern "C" fn()>,
    subscriptions: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
}

/// Владеет ядерными структурами и загруженными модами.
pub struct ModHost {
    pub blocks: Registry<Block>,
    pub items: Registry<Item>,
    pub world: World,
    pub log_sink: fn(LogLevel, &str),
    /// Стабильный адрес vtable: мод может хранить указатель между колбэками.
    api: LoaderApi,
    mods: Vec<LoadedMod>,
    infos: Vec<ModInfo>,
    current_mod: usize,
}

impl ModHost {
    pub fn new(blocks: Registry<Block>, items: Registry<Item>, world: World) -> Self {
        Self { blocks, items, world, log_sink: default_log, api: loader_api(),
               mods: Vec::new(), infos: Vec::new(), current_mod: 0 }
    }

    pub fn mods(&self) -> &[ModInfo] { &self.infos }

    /// Загружает все динамические библиотеки из каталога.
    pub fn load_dir(&mut self, dir: &Path) -> Result<usize> {
        if !dir.exists() { return Ok(0); }
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| matches!(p.extension().and_then(|e| e.to_str()),
                Some("so" | "dylib" | "dll")))
            .collect();
        paths.sort();
        let mut count = 0;
        for path in paths { if self.load_file(&path).is_ok() { count += 1; } }
        Ok(count)
    }

    /// Загружает один мод. Ошибки не скрываются.
    pub fn load_file(&mut self, path: &Path) -> Result<()> {
        let _guard = HostGuard::new(self);
        let display = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let lib = unsafe { Library::new(path) }
            .map_err(|e| LoaderError::Library(display.clone(), e.to_string()))?;
        unsafe {
            let entry: Symbol<ModEntryFn> = lib.get(ENTRY_SYMBOL.as_bytes())
                .map_err(|_| LoaderError::NoEntry(display.clone()))?;
            let desc_ptr = entry();
            if desc_ptr.is_null() { return Err(LoaderError::NullDescriptor(display)); }
            let desc: &ModDescriptor = &*desc_ptr;
            if desc.api_version != API_VERSION {
                return Err(LoaderError::BadVersion(display, desc.api_version));
            }
            if desc.id.is_null() || desc.name.is_null() || desc.version.is_null() || desc.init as usize == 0 {
                return Err(LoaderError::NullField(display));
            }
            let info = ModInfo {
                id: CStr::from_ptr(desc.id).to_string_lossy().into_owned(),
                name: CStr::from_ptr(desc.name).to_string_lossy().into_owned(),
                version: CStr::from_ptr(desc.version).to_string_lossy().into_owned(),
                path: path.to_path_buf(),
            };
            let api = std::ptr::addr_of!(self.api);
            self.current_mod = self.mods.len();
            // временно пушим заглушку, чтобы cb_subscribe knew индекс
            self.mods.push(LoadedMod {
                library: lib, on_event: desc.on_event,
                shutdown: desc.shutdown, subscriptions: Vec::new(),
            });
            self.infos.push(info.clone());
            let code = (desc.init)(api);
            if code != 0 {
                self.mods.pop();
                self.infos.pop();
                return Err(LoaderError::InitFailed(info.id, code));
            }
        }
        Ok(())
    }

    /// Рассылает событие всем подписанным модам.
    pub fn dispatch(&mut self, event: &Event) {
        if self.mods.is_empty() { return; }
        let _guard = HostGuard::new(self);
        for i in 0..self.mods.len() {
            self.current_mod = i;
            if !self.mods[i].subscriptions.contains(&event.kind) { continue; }
            if let Some(cb) = self.mods[i].on_event {
                unsafe { cb(event as *const Event); }
            }
        }
    }

    pub fn dispatch_tick(&mut self) {
        let event = Event {
            kind: EventKind::ServerTick as u32,
            payload: mc_api::EventPayload { tick: mc_api::TickEvent {
                tick: self.world.tick_count, time: self.world.time, delta_ms: 50.0,
            } },
        };
        self.dispatch(&event);
    }

    pub fn shutdown(&mut self) {
        let _guard = HostGuard::new(self);
        for m in self.mods.drain(..) {
            if let Some(cb) = m.shutdown { unsafe { cb(); } }
        }
    }
}

fn default_log(level: LogLevel, msg: &str) {
    let tag = match level {
        LogLevel::Trace => "TRACE", LogLevel::Debug => "DEBUG", LogLevel::Info => "INFO ",
        LogLevel::Warn => "WARN ", LogLevel::Error => "ERROR",
    };
    println!("[{tag}] {msg}");
}
