//! Головной сервер Ferric 1.12.2: тик-цикл 20 TPS + загрузчик нативных модов.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::Parser;
use mc_api::{Event, EventKind, EventPayload, ServerStartPayload};
use mc_core::{vanilla_blocks, vanilla_items, World};
use mc_loader::ModHost;
use mc_world::AnvilWorld;

mod net;

#[derive(Parser, Debug)]
#[command(name = "ferric-server", version, about = "Ferric 1.12.2 — нативный сервер с mod loader")]
struct Args {
    /// Каталог мира
    #[arg(long, default_value = "./world")]
    world: PathBuf,
    /// Каталог с .so/.dll модами
    #[arg(long, default_value = "./mods")]
    mods: PathBuf,
    /// Seed генерации
    #[arg(long, default_value_t = 1_234_567)]
    seed: u64,
    /// Сколько тиков отработать (0 = бесконечно)
    #[arg(long, default_value_t = 200)]
    ticks: u64,
    /// Радиус чанков, генерируемых при пустом мире
    #[arg(long, default_value_t = 1)]
    radius: i32,
    /// Загружать сохранённые чанки из Anvil
    #[arg(long, default_value_t = true)]
    load: bool,
    /// Не спать между тиками (для тестов)
    #[arg(long)]
    no_sleep: bool,
    /// Адрес TCP для игрового/пинг-сервера (отключено по умолчанию)
    #[arg(long, default_value = "")]
    bind: String,
    /// Максимум игроков на listen-сокете
    #[arg(long, default_value_t = 20)]
    max_players: u16,
    /// Путь к classpath Java-моста (Bridge.java). Пусто = отключено.
    #[arg(long, default_value = "")]
    java_bridge: String,
    /// Путь к бинарнику java для моста
    #[arg(long, default_value = "java")]
    java_bin: String,
}

fn main() {
    let args = Args::parse();
    let mut anvil = AnvilWorld::open(&args.world).expect("не удалось открыть каталог мира");
    let mut world = World::new("Ferric", args.seed, 0);

    if args.load {
        match anvil.load_into(&mut world, args.radius) {
            Ok(n) if n > 0 => println!("Загружено чанков из Anvil: {n}"),
            _ => {
                for cx in -args.radius..=args.radius {
                    for cz in -args.radius..=args.radius { world.generate_chunk(cx, cz); }
                }
                println!("Сгенерировано чанков: {}", world.chunks.len());
            }
        }
    } else {
        for cx in -args.radius..=args.radius {
            for cz in -args.radius..=args.radius { world.generate_chunk(cx, cz); }
        }
    }

    let mut host = ModHost::new(vanilla_blocks(), vanilla_items(), world);

    // Сетевой слушатель по требованию (--bind). Протокол 340: статус/пинг/pre-login.
    let (net_tx, net_rx) = std::sync::mpsc::channel();
    let mut peers: Vec<std::sync::mpsc::Sender<Vec<u8>>> = Vec::new();
    if !args.bind.is_empty() {
        net::spawn_listener(&args.bind, args.max_players, args.seed, net_tx)
            .unwrap_or_else(|e| panic!("--bind {}: {e}", args.bind));
    }

    let count = host.load_dir(&args.mods).expect("ошибка чтения каталога модов");
    println!("Загружено модов: {count}");
    for m in host.mods() {
        println!("  · {} {} ({})", m.id, m.version, m.path.display());
    }

    // Опциональный Java-мост (серверная "обратка" с Java-процессом).
    let mut java_bridge = if !args.java_bridge.is_empty() {
        match mc_java_bridge::JavaBridge::start(&args.java_bin, &args.java_bridge) {
            Ok(b) => { println!("Java-мост подключён: {}", args.java_bridge); Some(b) }
            Err(e) => { eprintln!("Java-мост не запущен: {e}"); None }
        }
    } else { None };

    host.dispatch(&Event {
        kind: EventKind::ServerStart as u32,
        payload: EventPayload { start: ServerStartPayload { seed: args.seed } },
    });
    if let Some(b) = java_bridge.as_mut() { let _ = b.send_event("ServerStart", 0); }

    let step = Duration::from_millis(50); // 20 TPS
    let mut i = 0;
    loop {
        // Сетевые события (pre-login и т.п.) между тиками — моды их пока не видят,
        // но сервер не блокируется на I/O.
        while let Ok(msg) = net_rx.try_recv() {
            match msg {
                net::NetMessage::PreLogin { name, reply } => {
                    println!("[server] pre-login: {name}");
                    peers.push(reply);
                }
                net::NetMessage::Chat { message } => {
                    println!("[server] чат: {message}");
                    let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
                    let json = format!("{{\"text\":\"{}\"}}", escaped);
                    let pkt = mc_protocol::Packet::Chat { message: json }.encode_framed();
                    peers.retain(|p| p.send(pkt.clone()).is_ok());
                }
                net::NetMessage::Dig { x, y, z, status } => {
                    if status == 0 || status == 2 {
                        host.world.set_block_state(x, y, z, mc_core::BlockState::of(0));
                        let pkt = mc_protocol::Packet::BlockChange { x, y, z, block_state_id: 0 }.encode_framed();
                        peers.retain(|p| p.send(pkt.clone()).is_ok());
                    }
                }
                net::NetMessage::Place { x, y, z, face } => {
                    let (dx, dy, dz) = match face {
                        0 => (0,-1,0), 1 => (0,1,0), 2 => (0,0,-1), 3 => (0,0,1), 4 => (-1,0,0), 5 => (1,0,0),
                        _ => (0,1,0),
                    };
                    let (bx,by,bz) = (x+dx, y+dy, z+dz);
                    host.world.set_block_state(bx, by, bz, mc_core::BlockState::of(1));
                    let pkt = mc_protocol::Packet::BlockChange { x: bx, y: by, z: bz, block_state_id: 1 << 4 }.encode_framed();
                    peers.retain(|p| p.send(pkt.clone()).is_ok());
                }
                net::NetMessage::Raw { data } => {
                    println!("[server] сырой пакет от клиента: {} байт", data.len());
                }
                net::NetMessage::ConnectionClosed => {}
            }
        }

        let began = Instant::now();
        host.world.tick();
        host.dispatch_tick();
        if let Some(b) = java_bridge.as_mut() {
            if i % 100 == 0 { let _ = b.send_event("ServerTick", i); }
            // Сливаем ответы моста, чтобы не копить буфер.
            while let Some(line) = b.try_recv() {
                if line.contains("\"ok\"") { /* штатно */ }
                else { println!("[java-bridge] {line}"); }
            }
        }
        i += 1;
        // Периодический автосейв.
        if i % 600 == 0 {
            if let Ok(saved_now) = anvil.save_world(&host.world) {
                println!("[server] автосейв: {saved_now} чанков (tick {i})");
            }
        }
        if args.ticks > 0 && i >= args.ticks { break; }
        if !args.no_sleep {
            let elapsed = began.elapsed();
            if elapsed < step { std::thread::sleep(step - elapsed); }
        }
    }

    let saved = anvil.save_world(&host.world).expect("не удалось сохранить мир");
    host.dispatch(&Event {
        kind: EventKind::ServerStop as u32,
        payload: EventPayload { end: mc_api::ServerStopPayload { ticks: host.world.tick_count } },
    });
    if let Some(b) = java_bridge.as_mut() {
        let _ = b.send_event("ServerStop", i);
        b.shutdown();
    }
    host.shutdown();
    println!("Отработано тиков: {i}, сохранено чанков: {saved}, время игры: {}", host.world.time);
}
