# Архитектура Ferric 1.12.2

Проект — нативная перекомпиляция Minecraft 1.12.2 на Rust со встроенным
mod loader. Структура:

```
ferric-1.12.2/
├── Cargo.toml            # workspace
├── crates/
│   ├── mc-nbt/           # NBT (теги, Compound, gzip/zlib)
│   ├── mc-core/          # реестры (ID↔имя), блоки/items, чанки (секции), мир, генерация
│   ├── mc-world/         # Anvil .mca region + level.dat (сохранение/загрузка)
│   ├── mc-protocol/      # VarInt, пакеты протокола 340 (handshake/status/login/keepalive/chat)
│   ├── mc-api/           # C-ABI границы для модов (ModDescriptor, LoaderApi, события)
│   ├── mc-loader/        # загрузка cdylib-модов, подписки на события, dispatch
│   ├── mc-jar-inspect/   # inspect jar → план портирования; classes; map (CFR→MCP)
│   ├── mc-java-bridge/   # мост Rust↔Java (JSON-строки по stdin/stdout, без JNI)
│   └── mc-server/        # CLI: мир + тик-цикл 20 TPS + TCP (протокол 340) + загрузка модов
├── java/bridge/          # Java-сторона моста (Bridge.java)
├── mods/example-mod/    # пример cdylib-мода (регистрация блока/предмета, события)
├── reference/
│   ├── decompiled-obf/   # декомпилированный (obfuscated) vanilla jar
│   ├── decompiled-mcp/   # то же, но с MCP-именами (joined.tsrg)
│   └── mcp/config/       # joined.tsrg, fields.csv, methods.csv
└── docs/
    ├── ARCHITECTURE.md
    ├── PORTING_PROMPT.md   # готовый промпт для ИИ-агента по порту jar-модов
    └── generated/          # планы портирования, созданные mc-jar-inspect
```

## Модиционы (cdylib)

Мод экспортирует `mc_mod_entry() -> *const ModDescriptor`. Дескриптор
содержит C-строки и function pointers; ядро проверяет `api_version`,
вызывает `init(&LoaderApi)`, собирает подписки через `api.subscribe(...)`,
рассылает события `on_event(&Event)` для каждой подписанной моды.

Правило: между модами и ядром разрешён только `#[repr(C)]` (C ABI);
Rust-структуры не передаются через границу.

## События

`Event { kind: u32, payload: EventPayload (union) }`:
- `ServerStart`, `ServerTick`, `ServerStop`, `PlayerJoin`, `PlayerLeave`,
  `BlockBreak`, `BlockPlace`, `Chat`.

## Форматы

- NBT: все теги 1.12.2 + LongArray, gzip/zlib.
- Anvil: регион `r.x.z.mca`, 4096-байтовые секторы, zlib-чанки, таблица расположений.
- Чанк 1.12.2: секции 16×16×16, блок ID (8 бит + Add 4 бита), metadata (4 бита).
- Протокол: VarInt + framed-пакеты, protocol version 340.

## Что сделано в этой сессии

- Декомпиляция CFR + MCP-маппинг (`reference/decompiled-mcp`).
- Базовые форматы (NBT, Anvil/world/chunks/blocks/registry/items, protocol).
- Загрузчик модов + пример (`mods/example-mod`).
- Сервер: мир, тик-цикл, Anvil-save, TCP (status/ping/pre-login/disconnect).
- Инструмент анализа jar и маппинг декомпиляции.
- Доки с промптом порта джар-модов (`docs/PORTING_PROMPT.md`).

## Ограничения (известные)

- Полный вход игрока (Encrypt/Compress/LoginSuccess + спавн) не реализован.
- Дескриптор `BlockState` ограничен реестром; моды добавляют блоки через
  `api.register_block` (новый ID) либо используют vanilla IDs.
- Генерация мира: базовый Perlin-шум + 1.12.2-style oak-деревья (log id 17, листья id 18).
- Рендер и GUI отсутствуют (headless server).
