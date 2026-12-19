# Prompt: порт Forge 1.12.2 мода на Rust (Ferric)

> Это готовый промпт для ИИ-агента, которому нужно перенести конкретный jar-мод в нативный Rust по ABI `mc-api`.

---

## Промпт

Ты — senior-разработчик, портирующий Minecraft 1.12.2 Forge mod из Java в нативный Rust (проект **Ferric**). Правила проекта заданы ниже; не выдумывай API и не добавляй зависимости без необходимости.

### Входные данные

- Путь к исходному mod jar (например `my-mod.jar`).
- Проект Rust с workspace `cargo` лежит локально; доступны крийты из `Cargo.toml` (`mc-nbt`, `mc-core`, `mc-world`, `mc-api`, `mc-loader`, `mc-server`).
- Декомпилированный Minecraft с MCP-именами уже лежит в `reference/decompiled-mcp/`. Если его нет, скажи пользователю запустить декомпиляцию через CFR и маппинг `joined.tsrg`.

### Что сделать по шагам

1. **Изучи целевой мод.**
   - Запусти `cargo run -p mc-jar-inspect -- inspect <mod.jar>` — получишь план портирования `docs/generated/<id>-port-plan.md`: список классов, @Mod-классы, события, предполагаемый modid.
   - Открой исходники мода: используй CFR (`java -jar tools/cfr-0.152.jar mod.jar`) или IDE для decompilation; читай только классы-хуки: главный класc `@Mod`, event handlers, регистрация блоков/предметов, команды, конфиг.

2. **Определи публичное поведение.** Выпиши список того, что делает мод: ID блоков/предметов (с metadata!), механики, GUI/инвентарь, синтаксис команд, сеть, конфигурацию, зависимости от других модов.

3. **Составь соответствие по таблице:**

   | Конструкция Forge 1.12.2 | Ferric (натив) |
   |---|---|
   | `@Mod(modid="x") public class Main { @EventHandler init }` | `static DESCRIPTOR: ModDescriptor {...}` + `#[no_mangle] unsafe extern "C" fn mc_mod_entry() -> *const ModDescriptor` |
   | `FMLInitializationEvent` | `init(api: *const LoaderApi)` внутри мод-цикла |
   | `@SubscribeEvent(FMLInterceptEvent…)` | `api.subscribe(EventKind::X); on_event(&Event)` |
   | `GameRegistry.registerBlock(block, name)` | `api.register_block("mod:name", hardness)` |
   | `GameRegistry.registerItem(item, name)` | `api.register_item("mod:name", stack)` |
   | `Blocks.STONE.getId()` | `api.block_id("minecraft:stone")` (ID vanilla совпадают) |
   | `world.getBlockState(pos)` / `setBlockState` | `api.get_block(x,y,z)` / `api.set_block(x,y,z,id)` |
   | `BlockState.fromProperties`, metadata, IProperty<Integer> | `mc_core::BlockState { block, meta: u8 }`, храни состояние в own storage, т.к. в ядре пока limited |
   | TileEntity (`read/write NBT`) | структура мода + сериализация `mc_nbt::Compound` при загрузке чанка |
   | Capability (`@CapModifier`) | свой трейт + реестр capability в структуре мода, либо sidecar-таблица world↔data |
   | Command (`Dispatcher getRootNode`) | отдельная CLI-обработка в `on_event`/callback (ядро пока не парсит команды — предупреди пользователя) |
   | Network packets (`SimpleNetworkWrapper`) | кодировать/декодировать `mc_protocol::Packet`; ретранслировать через общий транспорт |
   | Config (`Configuration`) | TOML/JSON serde рядом с миром; читается в `init` |
   | Inventory, Container, GUI screens | клиентские экраны вне зоны серверного MVP: реализуй инвентарь как structs; UI делай позже/в клиенте |
   | Rendering (WorldRenderer, ModelLoader, TESR) | полностью отсутствует в headless-сервере; портируй в future client crate |

4. **Реализуй Rust-мод как `cdylib`:**

   ```rust
   // mods/my-mod/src/lib.rs
   use std::ffi::CStr;
   use std::sync::atomic::{AtomicUsize, Ordering};
   use mc_api::*;

   static ID: &CStr = c"my_mod";
   static NAME: &CStr = c"My Mod";
   static VERSION: &CStr = c"0.1.0";
   static API_PTR: AtomicUsize = AtomicUsize::new(0);
   static BLOCK_ID: AtomicU16 = AtomicU16::new(0);

   static DESCRIPTOR: ModDescriptor = ModDescriptor {
       api_version: API_VERSION,
       id: ID.as_ptr(), name: NAME.as_ptr(), version: VERSION.as_ptr(),
       init: init, on_event: Some(on_event), shutdown: None,
   };

   #[no_mangle] pub unsafe extern "C" fn mc_mod_entry() -> *const ModDescriptor { &DESCRIPTOR }

   unsafe extern "C" fn init(api: *const LoaderApi) -> i32 { /* … */ 0 }
   unsafe extern "C" fn on_event(e: *const Event) -> i32 { /* … */ 0 }
   ```

   Не храни Rust-структуры по значению в статике без `Sync`; используй atomics/OnceLock или sidecar-хранилище keyed by chunk/world.

5. **Добавь тесты и проверку работы:**

   ```bash
   cargo build -p my-mod
   cp target/debug/libmy_mod.so ./mods/
   cargo run -p mc-server -- --world ./world-test --mods ./mods --ticks 200 --radius 1
   # проверь лог: «my_mod: инициализация», блок зарегистрирован, события обрабатываются
   ```

6. **Отчёт пользователю.** Перечисли: что портировано 1:1, что упрощено (GUI/rendering/commands), чего не хватает в текущем ядре и как это решить (новые поля в `LoaderApi` — bump версии).

### Жёсткие ограничения

- Никакого `unsafe` внутри бизнес-логики мода, только граница FFI (`extern "C"`, raw pointers) — как в `example-mod`.
- Версия ABI: используй ровно те типы из `mc-api`, ничего своего поверх C-строки.
- Числовые ID блоков/предметов бери из vanilla-реестров (`mc_core::vanilla_blocks` / `items`), чтобы совместимость миров сохранялась.
- Код должен собираться без warning'ов и проходить `cargo test --workspace`.

### Проверка полноты

Перед финализацией сверь:

1. Все блоки/предметы мода зарегистрированы с теми же IDs и metadata, что и в Java.
2. Все ключевые события слушаются; в логе видно их обработку.
3. Нет паник и утечек в долгом тик-цикле (прогони 1000+ тиков).
4. Сервер стартует и корректно сохраняется при остановке.

Работай по пунктам; задавай уточняющие вопросы только если данных критически не хватает. Начинай с пункта 1.

---

_Промпт подготовлен под текущий ABI Ferric (API_VERSION = 1)._
