//! Пример нативного мода для Ferric 1.12.2.
//! Демонстрирует registry, подписку на события и запись блоков через C ABI.

use std::ffi::CStr;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

use mc_api::{Event, EventKind, LoaderApi, ModApi, ModDescriptor, API_VERSION};

static ID: &CStr = c"example_mod";
static NAME: &CStr = c"Example Mod";
static VERSION: &CStr = c"0.1.0";
static BLOCK_ID: AtomicU16 = AtomicU16::new(0);
static API_PTR: AtomicUsize = AtomicUsize::new(0);

static DESCRIPTOR: ModDescriptor = ModDescriptor {
    api_version: API_VERSION,
    id: ID.as_ptr(),
    name: NAME.as_ptr(),
    version: VERSION.as_ptr(),
    init,
    on_event: Some(on_event),
    shutdown: Some(shutdown),
};

/// Точка входа, которую ищет загрузчик (`mc-api::ENTRY_SYMBOL`).
/// # Safety
/// Этот символ вызывается только загрузчиком с указателем на совместимый `LoaderApi`.
#[no_mangle]
pub unsafe extern "C" fn mc_mod_entry() -> *const ModDescriptor { &DESCRIPTOR }

unsafe extern "C" fn init(api_ptr: *const LoaderApi) -> i32 {
    let api = ModApi::from_ptr(api_ptr);
    API_PTR.store(api_ptr as usize, Ordering::SeqCst);
    api.info("example_mod: инициализация");

    if let Some(id) = api.register_block("example:glow_block", 0.5) {
        BLOCK_ID.store(id, Ordering::SeqCst);
        api.info(&format!("example_mod: блок example:glow_block → id={id}"));
    } else {
        api.error("example_mod: не удалось зарегистрировать блок");
    }
    api.register_item("example:wand", 1);

    api.subscribe(EventKind::ServerStart);
    api.subscribe(EventKind::ServerTick);
    api.subscribe(EventKind::ServerStop);
    0
}

unsafe extern "C" fn on_event(event: *const Event) -> i32 {
    if event.is_null() { return 1; }
    let event = &*event;
    let Some(kind) = EventKind::from_u32(event.kind) else { return 0 };
    let ptr = API_PTR.load(Ordering::SeqCst);
    if ptr == 0 { return 0; }
    let api = ModApi::from_ptr(ptr as *const LoaderApi);

    match kind {
        EventKind::ServerStart => api.info("example_mod: сервер запущен"),
        EventKind::ServerTick => {
            let tick = event.payload.tick.tick;
            if tick > 0 && tick.is_multiple_of(100) {
                let id = BLOCK_ID.load(Ordering::SeqCst);
                if id != 0 {
                    let y = 70 + ((tick / 100) % 5) as i32;
                    api.set_block(0, y, 0, id);
                    if tick == 100 { api.info("example_mod: ставит блок каждые 100 тиков"); }
                }
            }
        }
        EventKind::ServerStop => api.info("example_mod: сервер остановлен"),
        _ => {}
    }
    0
}

unsafe extern "C" fn shutdown() { API_PTR.store(0, Ordering::SeqCst); }
