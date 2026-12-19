//! Инспектор джар-модов 1.12.2 + наложение MCP-маппингов на декомпиляцию.
//!
//!   mc-jar-inspect inspect <mod.jar> [--out docs/generated]
//!   mc-jar-inspect classes <jar> [--filter net/minecraft]
//!   mc-jar-inspect map --src reference/decompiled-obf --mappings reference/mcp/config/joined.tsrg --out reference/decompiled-mcp

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use thiserror::Error;
use zip::ZipArchive;

#[derive(Debug, Error)]
enum ToolError {
    #[error("io: {0}")] Io(#[from] std::io::Error),
    #[error("zip: {0}")] Zip(#[from] zip::result::ZipError),
    #[error("json: {0}")] Json(#[from] serde_json::Error),
    #[error("{0}")] Other(String),
}
type Result<T> = std::result::Result<T, ToolError>;

#[derive(Parser)]
#[command(name = "mc-jar-inspect", about = "Анализ джар-модов 1.12.2 и маппинг декомпиляции")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Анализирует мод-jar и пишет план портирования в Markdown
    Inspect {
        jar: PathBuf,
        #[arg(long, default_value = "docs/generated")]
        out: PathBuf,
    },
    /// Список классов в jar
    Classes {
        jar: PathBuf,
        #[arg(long, default_value = "")]
        filter: String,
    },
    /// Переименует обфускированные классы в MCP-имена
    Map {
        #[arg(long)] src: PathBuf,
        #[arg(long)] mappings: PathBuf,
        #[arg(long)] out: PathBuf,
    },
}

fn main() {
    if let Err(e) = run() {
        eprintln!("ошибка: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    match Cli::parse().cmd {
        Command::Inspect { jar, out } => inspect(&jar, &out),
        Command::Classes { jar, filter } => list_classes(&jar, &filter),
        Command::Map { src, mappings, out } => apply_mappings(&src, &mappings, &out),
    }
}

// ---------- classes ----------

fn list_classes(jar: &Path, filter: &str) -> Result<()> {
    let f = fs::File::open(jar)?;
    let mut zip = ZipArchive::new(f)?;
    let mut names = Vec::new();
    for i in 0..zip.len() {
        if let Ok(e) = zip.by_index(i) {
            let n = e.name().to_string();
            if n.ends_with(".class") && n.contains(filter) { names.push(n); }
        }
    }
    names.sort();
    println!("Классов: {}", names.len());
    for n in names { println!("{n}"); }
    Ok(())
}

// ---------- constant pool ----------

/// Достаёт все UTF8-строки из Java class-файла (constant pool).
fn class_strings(data: &[u8]) -> Result<Vec<String>> {
    fn u16at(d: &[u8], p: &mut usize) -> Result<u16> {
        if *p + 2 > d.len() { return Err(ToolError::Other("обрубленный class-файл".into())); }
        let v = u16::from_be_bytes([d[*p], d[*p+1]]); *p += 2; Ok(v)
    }
    if data.len() < 10 || &data[0..4] != b"\xCA\xFE\xBA\xBE" {
        return Err(ToolError::Other("не class-файл".into()));
    }
    let mut p = 8; // magic + minor + major
    let count = u16at(data, &mut p)? as usize;
    let mut strings = Vec::new();
    let mut i = 1;
    while i < count {
        if p >= data.len() { break; }
        let tag = data[p]; p += 1;
        match tag {
            1 => {
                let len = u16at(data, &mut p)? as usize;
                if p + len > data.len() { break; }
                strings.push(String::from_utf8_lossy(&data[p..p+len]).into_owned());
                p += len;
            }
            3 | 4 => p += 4,
            5 | 6 => { p += 8; i += 1; }
            7 | 8 | 16 | 19 | 20 => p += 2,
            9 | 10 | 11 | 12 | 17 | 18 => p += 4,
            15 => p += 3,
            _ => break,
        }
        if p > data.len() { break; }
        i += 1;
    }
    Ok(strings)
}

#[derive(Debug, Default)]
struct ModScan {
    classes: usize,
    forge_mod_classes: Vec<String>,
    subscribe_events: usize,
    candidates: HashSet<String>,
}

fn scan_jar(jar: &Path) -> Result<(ModScan, Vec<String>)> {
    let f = fs::File::open(jar)?;
    let mut zip = ZipArchive::new(f)?;
    let mut scan = ModScan::default();
    let mut mcmod = None;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().to_string();
        if name == "mcmod.info" {
            let mut s = String::new(); entry.read_to_string(&mut s)?;
            mcmod = Some(s);
            continue;
        }
        if !name.ends_with(".class") { continue; }
        scan.classes += 1;
        let mut bytes = Vec::new(); entry.read_to_end(&mut bytes)?;
        let Ok(strings) = class_strings(&bytes) else { continue };
        let has_mod = strings.iter().any(|s| s == "Lnet/minecraftforge/fml/common/Mod;" || s == "net/minecraftforge/fml/common/Mod");
        if has_mod { scan.forge_mod_classes.push(name.trim_end_matches(".class").replace('/', ".")); }
        if strings.iter().any(|s| s.contains("SubscribeEvent") || s.contains("EventHandler")) {
            scan.subscribe_events += 1;
        }
        for s in &strings {
            if s.len() >= 3 && s.len() <= 40
                && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                && !s.contains("net/minecraft") && !s.starts_with("field_") && !s.starts_with("func_") {
                scan.candidates.insert(s.clone());
            }
        }
    }
    Ok((scan, mcmod.into_iter().collect()))
}

// ---------- inspect ----------

fn inspect(jar: &Path, out: &Path) -> Result<()> {
    let (scan, mcmod) = scan_jar(jar)?;
    let jar_name = jar.file_name().unwrap_or_default().to_string_lossy();
    let jar_display = jar.display().to_string();
    let mut info_lines = Vec::new();
    if let Some(s) = mcmod.first() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
            let list = v.as_array().or_else(|| v.get("modList").and_then(|x| x.as_array()));
            if let Some(list) = list {
                for m in list {
                    let id = m.get("modid").and_then(|x| x.as_str()).unwrap_or("?");
                    let name = m.get("name").and_then(|x| x.as_str()).unwrap_or("?");
                    let ver = m.get("version").and_then(|x| x.as_str()).unwrap_or("?");
                    let deps = m.get("dependencies").and_then(|x| x.as_str()).unwrap_or("");
                    info_lines.push(format!("- `{id}` — {name} {ver}; dependencies: {deps}"));
                }
            }
        }
    }
    if info_lines.is_empty() { info_lines.push("- `mcmod.info` не найден — modid нужно взять из `@Mod`".to_string()); }

    let mut candidates: Vec<_> = scan.candidates.iter().collect();
    candidates.sort();
    let id_hint = candidates.first().map(|s| s.as_str()).unwrap_or("modid");

    let md = format!(r#"# План портирования: `{jar_name}`

> Сгенерировано `mc-jar-inspect`. Источник: `{jar_display}`.
> Перед работой прочитай `docs/PORTING_PROMPT.md` — там инструкция для ИИ-агента.

## Что найдено в jar

- Классов: {}
- Классов с `@Mod`: {}
- Классов, использующих `@SubscribeEvent`/`@EventHandler`: {}

@Mod-классы:

{}

`mcmod.info`:

{}

Вероятные modid (эвристика по константному пулу): {}

## Соответствия Forge 1.12.2 → Ferric

| Forge / Java | Ferric (Rust) |
|---|---|
| `@Mod(modid = "...")` | `ModDescriptor {{ id, .. }}` + `#[no_mangle] mc_mod_entry()` |
| `@EventHandler` / `@SubscribeEvent` | `api.subscribe(EventKind::…)` + `Some(on_event)` в дескрипторе |
| `FMLInitializationEvent` | `init(api: *const LoaderApi)` |
| `GameRegistry.registerBlock` | `api.register_block("modid:name", hardness)` |
| `GameRegistry.registerItem` | `api.register_item("modid:name", stack)` |
| `Blocks.*` / `Items.*` | `mc_core::vanilla_blocks()` / `vanilla_items()` + `api.block_id(name)` |
| `world.getBlockState(pos)` | `api.get_block(x, y, z)` |
| `world.setBlockState(pos, state)` | `api.set_block(x, y, z, id)` |
| `BlockState` + `IBlockState` (metadata 4 бита) | `mc_core::BlockState {{ block: u16, meta: u8 }}` |
| `TileEntity` | структура + ручная сериализация в NBT (`mc_nbt::Compound`) |
| `Capability` | трейт Rust + хранилище в мод-структуре |
| `Config` / `Configuration` | TOML + `serde` (добавить зависимость в мод) |
| `SimpleNetworkWrapper` | зарегистрировать пакет в `mc_protocol` и обработать в событии |
| `ClientProxy` / `ServerProxy` | `#[cfg]`-ветки или отдельные cdylib-моды |
| `EntityPlayer` | `mc_core::Entity` (добавить мод-поля в свою структуру) |

## План агента

1. Декомпилировать/прочитать `@Mod`-класс: `mc-jar-inspect classes <jar> --filter <package>`.
2. Для имени-маппинга использовать `reference/decompiled-mcp/` (получено `mc-jar-inspect map`).
3. Перенести в Rust по таблице выше; сохранить числовые ID блоков/предметов.
4. Покрыть тестами (`cargo test -p <mod>`), затем собрать `cdylib` и положить в `mods/`.
5. Проверить через `cargo run -p mc-server -- --mods ./mods --ticks 200`.

Предполагаемый modid: `{id_hint}`.
"#,
        scan.classes,
        scan.forge_mod_classes.len(),
        scan.subscribe_events,
        if scan.forge_mod_classes.is_empty() { "_(не найдено)_".to_string() }
            else { scan.forge_mod_classes.iter().map(|c| format!("- `{c}`")).collect::<Vec<_>>().join("\n") },
        info_lines.join("\n"),
        if candidates.is_empty() { "_(нет)_".to_string() } else { candidates.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", ") },
    );

    fs::create_dir_all(out)?;
    let file = out.join(format!("{}-port-plan.md", id_hint));
    fs::write(&file, md)?;
    println!("План портирования: {}", file.display());
    println!("Классов: {}, @Mod: {}, event-классов: {}", scan.classes, scan.forge_mod_classes.len(), scan.subscribe_events);
    Ok(())
}

// ---------- MCP mapper ----------

#[derive(Default)]
struct Mappings {
    classes: HashMap<String, String>,
    /// obf class → (obf member → mcp member), только однозначные
    members: HashMap<String, HashMap<String, String>>,
}

fn parse_tsrg(path: &Path) -> Result<Mappings> {
    let text = fs::read_to_string(path)?;
    let mut map = Mappings::default();
    let mut current: Option<String> = None;
    let mut counts: HashMap<String, HashMap<String, HashSet<String>>> = HashMap::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') { continue; }
        if !line.starts_with(char::is_whitespace) {
            let mut it = line.split_whitespace();
            if let (Some(obf), Some(mcp)) = (it.next(), it.next()) {
                current = Some(obf.to_string());
                map.classes.insert(obf.to_string(), mcp.to_string());
            }
            continue;
        }
        let Some(class) = current.as_ref() else { continue };
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() { continue; }
        let (obf, mcp) = if parts.len() >= 3 { (parts[0], parts[2]) } else { (parts[0], parts[1]) };
        counts.entry(class.clone()).or_default()
            .entry(obf.to_string()).or_default().insert(mcp.to_string());
    }
    for (class, members) in counts {
        let unambiguous: HashMap<String, String> = members.into_iter()
            .filter_map(|(k, v)| if v.len() == 1 { v.into_iter().next().map(|v| (k, v)) } else { None })
            .collect();
        map.members.insert(class, unambiguous);
    }
    Ok(map)
}

fn simple_class_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn apply_mappings(src: &Path, mappings: &Path, out: &Path) -> Result<()> {
    let map = parse_tsrg(mappings)?;
    println!("Загружено классов в маппинге: {}", map.classes.len());
    let mut files: Vec<PathBuf> = Vec::new();
    collect_java(src, &mut files)?;
    let mut written = 0;
    for file in files {
        let rel = file.strip_prefix(src).unwrap_or(&file);
        let obf_name = rel.with_extension("").to_string_lossy().replace('\\', "/");
        let Some(mcp_path) = map.classes.get(&obf_name) else { continue };
        let target = out.join(format!("{mcp_path}.java"));
        if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; }
        let code = fs::read_to_string(&file)?;
        let rewritten = rewrite_source(&code, &obf_name, mcp_path, &map);
        fs::write(target, rewritten)?;
        written += 1;
    }
    fs::write(out.join("README.md"),
        "Декомпиляция CFR 0.152 с наложенными MCP-именами (joined.tsrg, Minecraft 1.12.2).\n\
         Имена классов и файлов переименованы; однозначные поля/методы — тоже.\n\
         Перегруженные методы оставлены как есть: смотри `joined.tsrg`.\n")?;
    println!("Переименовано файлов: {written} → {}", out.display());
    Ok(())
}

fn collect_java(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if p.is_dir() { collect_java(&p, out)?; }
        else if p.extension().and_then(|x| x.to_str()) == Some("java") { out.push(p); }
    }
    Ok(())
}

fn rewrite_source(code: &str, obf_class: &str, mcp_path: &str, map: &Mappings) -> String {
    let target_simple = simple_class_name(mcp_path);
    let members = map.members.get(obf_class);
    // Быстрая проверка: если ни одного известного токена — только package/class.
    let mut out = String::with_capacity(code.len());
    let bytes = code.as_bytes();
    let mut last = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$') { i += 1; }
            let token = &code[start..i];
            let mut j = start;
            while j > 0 && bytes[j - 1].is_ascii_whitespace() { j -= 1; }
            let prev = if j > 0 { Some(bytes[j - 1] as char) } else { None };
            let replacement =
                if token == simple_class_name(obf_class) { Some(target_simple.to_string()) }
                else if prev == Some('.') {
                    // после точки — только поле/метод, не класс
                    members.and_then(|m| m.get(token)).cloned()
                } else {
                    map.classes.get(token).map(|p| simple_class_name(p).to_string())
                };
            if let Some(rep) = replacement {
                out.push_str(&code[last..start]);
                out.push_str(&rep);
                last = i;
            }
        } else { i += 1; }
    }
    out.push_str(&code[last..]);

    // package-директива → из MCP-пути
    let desired_pkg = mcp_path.rsplit_once('/').map(|(p, _)| p.replace('/', ".")).unwrap_or_default();
    if let Some(pos) = out.find("package ") {
        if let Some(end) = out[pos..].find(';') {
            out.replace_range(pos + 8 .. pos + end, &desired_pkg);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_constant_pool() {
        // минимальный class: magic, version, 3entry cp (Utf8 "abc")
        let mut d = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 52, 0, 2, 1, 0, 3, b'a', b'b', b'c'];
        d.extend_from_slice(&[0; 8]);
        let s = class_strings(&d).unwrap();
        assert_eq!(s, vec!["abc"]);
    }

    #[test]
    fn simple_names() {
        assert_eq!(simple_class_name("net/minecraft/block/Block"), "Block");
        assert_eq!(simple_class_name("net/minecraft/util/math/BlockPos$MutableBlockPos"), "BlockPos$MutableBlockPos");
    }
}
