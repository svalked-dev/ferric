//! Публичный C-ABI Ferric 1.12.2 для нативных модов.
//!
//! Граница между ядром и модом — **только** `#[repr(C)]` типы и function pointers.
//! Внутри мода можно писать любой Rust, но наружу нельзя передавать `String`,
//! `Vec`, `Result` и другие типы без стабильного ABI.

use std::ffi::{c_char, CStr, CString};

/// Версия ABI. Лоадер отклоняет моды с другой версией.
pub const API_VERSION: u32 = 1;
/// Символ, который должен экспортировать каждый мод-cdylib.
pub const ENTRY_SYMBOL: &str = "mc_mod_entry";

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    ServerStart = 1,
    ServerTick = 2,
    ServerStop = 3,
    PlayerJoin = 4,
    PlayerLeave = 5,
    BlockBreak = 6,
    BlockPlace = 7,
    Chat = 8,
}

impl EventKind {
    pub fn from_u32(v: u32) -> Option<Self> {
        Some(match v {
            1 => Self::ServerStart, 2 => Self::ServerTick, 3 => Self::ServerStop,
            4 => Self::PlayerJoin, 5 => Self::PlayerLeave, 6 => Self::BlockBreak,
            7 => Self::BlockPlace, 8 => Self::Chat, _ => return None,
        })
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LogLevel { Trace = 0, Debug = 1, Info = 2, Warn = 3, Error = 4 }

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct TickEvent {
    pub tick: u64,
    pub time: u64,
    pub delta_ms: f64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct PlayerEvent {
    pub entity_id: i32,
    pub name: *const c_char,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct BlockEvent {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub dimension: i32,
    pub old_block: u16,
    pub new_block: u16,
    pub by_player: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ChatEvent {
    pub sender: *const c_char,
    pub message: *const c_char,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ServerStartPayload { pub seed: u64 }

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ServerStopPayload { pub ticks: u64 }

#[repr(C)]
#[derive(Copy, Clone)]
pub union EventPayload {
    pub start: ServerStartPayload,
    pub end: ServerStopPayload,
    pub tick: TickEvent,
    pub player: PlayerEvent,
    pub block: BlockEvent,
    pub chat: ChatEvent,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct Event {
    pub kind: u32,
    pub payload: EventPayload,
}

/// Таблица функций, которую ядро передаёт моду в `init`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct LoaderApi {
    pub version: u32,
    pub log: unsafe extern "C" fn(level: LogLevel, message: *const c_char),
    pub register_block: unsafe extern "C" fn(name: *const c_char, hardness: f32) -> i32,
    pub register_item: unsafe extern "C" fn(name: *const c_char, max_stack: u8) -> i32,
    pub subscribe: unsafe extern "C" fn(event: u32) -> i32,
    pub get_tick: unsafe extern "C" fn() -> u64,
    pub get_block: unsafe extern "C" fn(x: i32, y: i32, z: i32) -> u16,
    pub set_block: unsafe extern "C" fn(x: i32, y: i32, z: i32, block: u16) -> i32,
    pub block_id: unsafe extern "C" fn(name: *const c_char) -> i32,
}

/// Дескриптор, который возвращает `mc_mod_entry()`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ModDescriptor {
    pub api_version: u32,
    pub id: *const c_char,
    pub version: *const c_char,
    pub name: *const c_char,
    pub init: unsafe extern "C" fn(api: *const LoaderApi) -> i32,
    pub on_event: Option<unsafe extern "C" fn(event: *const Event) -> i32>,
    pub shutdown: Option<unsafe extern "C" fn()>,
}

// Дескриптор содержит только указатели на статические C-строки и function
// pointers; моды объявляют его `static`, поэтому он должен быть Sync.
// # Safety
// Поля инициализируются константами и не изменяются после загрузки.
unsafe impl Sync for ModDescriptor {}
unsafe impl Send for ModDescriptor {}

pub type ModEntryFn = unsafe extern "C" fn() -> *const ModDescriptor;

/// Удобная обёртка над vtable для авторов модов.
#[derive(Copy, Clone)]
pub struct ModApi {
    ptr: *const LoaderApi,
}

impl ModApi {
    /// # Safety
    /// Указатель должен быть валидным в течение всего времени жизни мода
    /// (ядро передаёт его в `init` и не освобождает до выгрузки).
    pub unsafe fn from_ptr(ptr: *const LoaderApi) -> Self { Self { ptr } }

    fn api(&self) -> &LoaderApi { unsafe { &*self.ptr } }

    pub fn log(&self, level: LogLevel, message: &str) {
        let c = CString::new(message).unwrap_or_else(|_| CString::new("...").unwrap());
        unsafe { (self.api().log)(level, c.as_ptr()) }
    }
    pub fn info(&self, message: &str) { self.log(LogLevel::Info, message) }
    pub fn warn(&self, message: &str) { self.log(LogLevel::Warn, message) }
    pub fn error(&self, message: &str) { self.log(LogLevel::Error, message) }

    /// Регистрирует блок, возвращает его ID или -1.
    pub fn register_block(&self, name: &str, hardness: f32) -> Option<u16> {
        let c = CString::new(name).ok()?;
        let id = unsafe { (self.api().register_block)(c.as_ptr(), hardness) };
        (id >= 0).then_some(id as u16)
    }
    pub fn register_item(&self, name: &str, max_stack: u8) -> Option<u16> {
        let c = CString::new(name).ok()?;
        let id = unsafe { (self.api().register_item)(c.as_ptr(), max_stack) };
        (id >= 0).then_some(id as u16)
    }
    pub fn subscribe(&self, event: EventKind) {
        unsafe { (self.api().subscribe)(event as u32); }
    }
    pub fn tick(&self) -> u64 { unsafe { (self.api().get_tick)() } }
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 {
        unsafe { (self.api().get_block)(x, y, z) }
    }
    pub fn set_block(&self, x: i32, y: i32, z: i32, block: u16) -> bool {
        unsafe { (self.api().set_block)(x, y, z, block) == 0 }
    }
    pub fn block_id(&self, name: &str) -> Option<u16> {
        let c = CString::new(name).ok()?;
        let id = unsafe { (self.api().block_id)(c.as_ptr()) };
        (id >= 0).then_some(id as u16)
    }
}

/// Читает `*const c_char` из события. Указатель живёт только во время колбэка.
/// # Safety
/// Указатель должен быть ненулевым и валидным C-строкой.
pub unsafe fn event_str(ptr: *const c_char) -> &'static str {
    if ptr.is_null() { return ""; }
    CStr::from_ptr(ptr).to_str().unwrap_or("")
}
