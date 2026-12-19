# Ferric 1.12.2

Полностью нативный (без JVM) порт Minecraft 1.12.2 на Rust со встроенным
загрузчиком нативных модов и утилитами для портирования Java-модов.

## Crate

| Crate | Что внутри |
|---|---|
| `mc-nbt` | NBT: теги, Compound, gzip/zlib, roundtrip |
| `mc-core` | Реестры (регистрация по ID), блоки с metadata 4 бита, предметы, чанки/секции Anvil, мир с генерацией и tick'ами |
| `mc-world` | Region `.mca` файлы, `level.dat`, сохранение/загрузка мира |
| `mc-protocol` | VarInt + пакеты протокола 340 (handshake/status/login/keepalive/chat) |
| `mc-api` | C-ABI для модов: `ModDescriptor`, `LoaderApi`, события |
| `mc-loader` | Загрузчик cdylib из каталога, подписки на события, dispatch |
| `mc-server` | CLI сервер: тик-цикл 20 TPS, загрузка Anvil, save on shutdown |
| `mc-jar-inspect` | Анализ jar (`inspect`), список классов (`classes`) и маппинг декомпиляции CFR → MCP имена (`map`) |
| `example-mod` | Пример мода: регистрирует блок/предмет, слушает события, ставит блоки |

## Быстрый старт

```bash
cargo build --workspace
cargo test --workspace            # все тесты проходят

# пример мода + сервер
cp target/debug/libexample_mod.so mods/
cargo run -p mc-server -- --world ./world --mods ./mods --ticks 200 --radius 1
```

## Порт Java-мода в Rust

1. Декомпилируй jar (CFR скачан в `tools/cfr-0.152.jar`) или используй уже готовое:
   ```bash
   java -jar tools/cfr-0.152.jar mod.jar --outputdir reference/decompiled-obf
   cargo run -p mc-jar-inspect -- map \
       --src reference/decompiled-obf \
       --mappings reference/mcp/config/joined.tsrg \
       --out reference/decompiled-mcp
   ```
2. Просканируй jar и получи план портирования:
   ```bash
   cargo run -p mc-jar-inspect -- inspect my-mod.jar --out docs/generated
   ```
3. Перенеси логику в Rust-мод по таблице Forge→Rust из плана (см. ниже).

### Ключевые соответствия Forge → Ferric

| Forge / Java | Ferric |
|---|---|
| `@Mod(modid="...")` + entry | `ModDescriptor` + `#[no_mangle] mc_mod_entry()` |
| `FMLInitializationEvent` | `init(api: *const LoaderApi)` |
| `@SubscribeEvent` | `api.subscribe(EventKind::…)` + колбэк `on_event` |
| `GameRegistry.registerBlock` | `api.register_block("mod:name", hardness)` |
| `Blocks.STONE` | `api.block_id("minecraft:stone")` (vanilla IDs совпадают) |
| `world.setBlockState(pos, s)` | `api.set_block(x,y,z,id)` |
| TileEntity | структура + NBT через `mc_nbt` |

См. `crates/mc-jar-inspect/src/main.rs` — таблица соответствует.

## Модификация API

Чтобы добавить новый тип события/функцию в ABI: добавь поле в `LoaderApi`
в `mc-api`, обёртку в `ModApi`, реализацию в `mc-loader`, версию bump.

## Roadmap

- [x] Ядро форматов (NBT, Anvil, BlockState, Protocol)
- [x] Загрузчик модов + пример
- [x] Утилиты анализа джар и маппингов
- [x] Сеть: TCP-слушатель protocol 340 — список серверов (status/ping), pre-login с offline UUID (offline_uuid проверен на реальном векторе vanilla) и LoginSuccess (id 0x02) с переходом в play-state (проверено живым клиентом-заглушкой; полный игровой handshake — следующий шаг)
- [ ] Клиентский рендер (glfw/wgpu поверх natives)
- [ ] Генерация мира: перспективные структуры (пещеры, снежные слои, семена).
- [ ] Редстоун, мобильность сущностей, ticking storage

## Документация

- [Архитектура](ARCHITECTURE.md)
- [Промпт для ИИ-агента](PORTING_PROMPT.md)
