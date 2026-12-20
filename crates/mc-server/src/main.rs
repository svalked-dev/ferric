//! Головной сервер Ferric 1.12.2: тик-цикл 20 TPS + загрузчик нативных модов.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::Parser;
use mc_api::{Event, EventKind, EventPayload, ServerStartPayload};
use mc_core::{vanilla_blocks, vanilla_items, BlockState, World};
use mc_loader::ModHost;
use mc_protocol::Packet;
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
    /// Плоский мир
    #[arg(long, default_value_t = false)]
    flat: bool,
    /// Режим игры (0 survival, 1 creative)
    #[arg(long, default_value_t = 0)]
    gamemode: i32,
}

struct Player {
    entity_id: i32,
    name: String,
    uuid: String,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    on_ground: bool,
    reply: std::sync::mpsc::Sender<Vec<u8>>,
    sent_chunks: HashSet<(i32, i32)>,
    selected_slot: u8, // 0-8 hotbar
    hotbar: [Option<(i16, u8, i16)>; 9], // (item_id, count, damage)
}

fn selected_block(player: &Player) -> Option<BlockState> {
    let slot = player.selected_slot as usize;
    let (item_id, _count, damage) = player.hotbar.get(slot).copied().flatten()?;
    if item_id <= 0 { return None; }
    // simple mapping: for common blocks item id == block id, damage == meta
    let meta = if damage >= 0 { (damage as u8) & 0x0F } else { 0 };
    Some(BlockState::new(item_id as u16, meta))
}

fn angle_byte(deg: f32) -> u8 {
    ((deg / 360.0 * 256.0).round() as i32 & 0xFF) as u8
}

fn encode(pkt: &Packet) -> Vec<u8> {
    pkt.encode_framed_compressed(256)
}

fn broadcast(players: &[Player], pkt: &Packet, except: Option<&str>) {
    let frame = encode(pkt);
    for p in players {
        if except.map(|n| n == p.name).unwrap_or(false) { continue; }
        let _ = p.reply.send(frame.clone());
    }
}

fn chunk_to_network(chunk: &mc_core::Chunk) -> ([Option<[u16; 4096]>; 16], [u8; 256]) {
    let mut sections: [Option<[u16; 4096]>; 16] = std::array::from_fn(|_| None);
    for (sy, section) in sections.iter_mut().enumerate() {
        let y0 = (sy as i32) * 16;
        let mut any = false;
        let mut sec = [0u16; 4096];
        for y in 0..16i32 {
            for z in 0..16i32 {
                for x in 0..16i32 {
                    let st = chunk.get_state(x, y0 + y, z);
                    let v = (st.block << 4) | (st.meta as u16 & 0xF);
                    if v != 0 { any = true; }
                    sec[(y as usize) * 256 + (z as usize) * 16 + (x as usize)] = v;
                }
            }
        }
        if any { *section = Some(sec); }
    }
    let mut biomes = [1u8; 256];
    biomes.copy_from_slice(&chunk.biomes);
    (sections, biomes)
}

fn encode_chunk_packet(cx: i32, cz: i32, world: &mut World) -> Vec<u8> {
    world.generate_chunk(cx, cz);
    let (sections, biomes) = chunk_to_network(world.chunk(cx, cz).unwrap());
    let raw = mc_protocol::encode_chunk_data_packet(cx, cz, true, &sections, &biomes);
    // reframe with compression (threshold 256)
    // raw is [VarInt len][VarInt id][body]
    let mut pos = 0usize;
    let len = mc_protocol::decode_varint(&raw, &mut pos).unwrap_or(0) as usize;
    let inner = &raw[pos..pos+len]; // id+body
    // compress inner
    let (data_length, data) = if inner.len() >= 256 {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write as _;
        let _ = enc.write_all(inner);
        let compressed = enc.finish().unwrap_or_else(|_| inner.to_vec());
        (inner.len() as i32, compressed)
    } else {
        (0i32, inner.to_vec())
    };
    let payload_len = mc_protocol::varint_len(data_length) + data.len();
    let mut out = Vec::with_capacity(mc_protocol::varint_len(payload_len as i32) + payload_len);
    mc_protocol::encode_varint(payload_len as i32, &mut out);
    mc_protocol::encode_varint(data_length, &mut out);
    out.extend_from_slice(&data);
    out
}

fn send_chunks_around(player: &mut Player, world: &mut World, radius: i32) {
    let pcx = (player.x.floor() as i32).div_euclid(16);
    let pcz = (player.z.floor() as i32).div_euclid(16);
    for cx in (pcx - radius)..=(pcx + radius) {
        for cz in (pcz - radius)..=(pcz + radius) {
            if player.sent_chunks.insert((cx, cz)) {
                let pkt = encode_chunk_packet(cx, cz, world);
                let _ = player.reply.send(pkt);
            }
        }
    }
    // unload chunks outside radius
    let to_unload: Vec<(i32, i32)> = player.sent_chunks
        .iter()
        .copied()
        .filter(|(cx, cz)| (*cx - pcx).abs() > radius || (*cz - pcz).abs() > radius)
        .collect();
    for (cx, cz) in to_unload {
        player.sent_chunks.remove(&(cx, cz));
        let _ = player.reply.send(encode(&Packet::UnloadChunk { chunk_x: cx, chunk_z: cz }));
    }
}

fn main() {
    let args = Args::parse();
    let mut anvil = AnvilWorld::open(&args.world).expect("не удалось открыть каталог мира");
    let mut world = if args.flat { World::new_flat("Ferric", args.seed, 0) } else { World::new("Ferric", args.seed, 0) };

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

    // Сетевой слушатель по требованию (--bind). Протокол 340.
    let (net_tx, net_rx) = std::sync::mpsc::channel();
    let mut players: Vec<Player> = Vec::new();
    if !args.bind.is_empty() {
        net::spawn_listener(&args.bind, args.max_players, args.seed, args.flat, args.gamemode, net_tx)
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
                net::NetMessage::Login { name, uuid, entity_id, x, y, z, reply } => {
                    println!("[server] login: {name} ({entity_id})");

                    for existing in &players {
                        let add = Packet::PlayerListItemAdd {
                            uuid: existing.uuid.clone(),
                            name: existing.name.clone(),
                            gamemode: args.gamemode,
                            ping: 0,
                        };
                        let _ = reply.send(encode(&add));
                        let spawn = Packet::SpawnPlayer {
                            entity_id: existing.entity_id,
                            uuid: existing.uuid.clone(),
                            x: existing.x, y: existing.y, z: existing.z,
                            yaw: angle_byte(existing.yaw),
                            pitch: angle_byte(existing.pitch),
                        };
                        let _ = reply.send(encode(&spawn));
                    }

                    let add_new = Packet::PlayerListItemAdd {
                        uuid: uuid.clone(), name: name.clone(), gamemode: args.gamemode, ping: 0,
                    };
                    let _ = reply.send(encode(&add_new));
                    broadcast(&players, &add_new, None);

                    let spawn_new = Packet::SpawnPlayer {
                        entity_id, uuid: uuid.clone(), x, y, z, yaw: 0, pitch: 0,
                    };
                    broadcast(&players, &spawn_new, None);

                    let mut hotbar: [Option<(i16,u8,i16)>; 9] = [None; 9];
                    // must match starter items in net.rs
                    hotbar[0] = Some((1, 64, 0));   // stone
                    hotbar[1] = Some((3, 64, 0));   // dirt
                    hotbar[2] = Some((17, 64, 0));  // log
                    hotbar[3] = Some((278, 1, 0));  // diamond pickaxe
                    hotbar[4] = Some((297, 16, 0)); // bread
                    let mut player = Player { entity_id, name, uuid, x, y, z, yaw: 0.0, pitch: 0.0, on_ground: false, reply, sent_chunks: HashSet::new(), selected_slot: 0, hotbar };
                    send_chunks_around(&mut player, &mut host.world, 4);
                    players.push(player);
                }
                                net::NetMessage::Chat { name, message } => {
                    println!("[chat] <{name}> {message}");
                    if message.starts_with('/') {
                        let parts: Vec<&str> = message.trim().split_whitespace().collect();
                        let cmd = parts.get(0).copied().unwrap_or("");
                        let send_chat = |p: &Player, text: &str| {
                            let json = format!("{{\"text\":\"{}\"}}", text.replace('\\', "\\\\").replace('"', "\\\""));
                            let _ = p.reply.send(encode(&Packet::Chat { message: json, position: 0 }));
                        };
                        match cmd {
                            "/help" => {
                                if let Some(p) = players.iter().find(|p| p.name == name) {
                                    send_chat(p, "commands: /help /gamemode <0|1|survival|creative> /give <item_id> [count] [damage] /time set <value> /tp <x> <y> <z>");
                                }
                            }
                            "/gamemode" => {
                                let gm = match parts.get(1).copied() {
                                    Some("0") | Some("survival") | Some("s") => Some(0i32),
                                    Some("1") | Some("creative") | Some("c") => Some(1i32),
                                    _ => None,
                                };
                                if let Some(gm) = gm {
                                    if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                                        let _ = p.reply.send(encode(&Packet::ChangeGameState { reason: 3, value: gm as f32 }));
                                        let flags = if gm == 1 { 0x0D } else { 0x00 };
                                        let _ = p.reply.send(encode(&Packet::PlayerAbilities { flags, fly_speed: 0.05, fov_modifier: 0.1 }));
                                        send_chat(p, &format!("gamemode set to {}", gm));
                                    }
                                } else if let Some(p) = players.iter().find(|p| p.name == name) {
                                    send_chat(p, "usage: /gamemode <0|1|survival|creative>");
                                }
                            }
                            "/give" => {
                                let item_id: i16 = parts.get(1).and_then(|v| v.parse().ok()).unwrap_or(-1);
                                let count: u8 = parts.get(2).and_then(|v| v.parse().ok()).unwrap_or(64);
                                let damage: i16 = parts.get(3).and_then(|v| v.parse().ok()).unwrap_or(0);
                                if item_id < 0 {
                                    if let Some(p) = players.iter().find(|p| p.name == name) { send_chat(p, "usage: /give <item_id> [count] [damage]"); }
                                } else if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                                    let slot_idx = p.selected_slot as usize;
                                    p.hotbar[slot_idx] = Some((item_id, count, damage));
                                    let window_slot = (36 + slot_idx) as i16;
                                    let _ = p.reply.send(encode(&Packet::SetSlot { window_id: 0, slot: window_slot, item_id, count, damage }));
                                    send_chat(p, &format!("gave {} x{}", item_id, count));
                                }
                            }
                            "/time" => {
                                if parts.get(1).copied() == Some("set") {
                                    let v: i64 = parts.get(2).and_then(|v| v.parse().ok()).unwrap_or(1000);
                                    broadcast(&players, &Packet::TimeUpdate { world_age: host.world.total_time as i64, time_of_day: v }, None);
                                    if let Some(p) = players.iter().find(|p| p.name == name) { send_chat(p, &format!("time set to {}", v)); }
                                } else if let Some(p) = players.iter().find(|p| p.name == name) {
                                    send_chat(p, "usage: /time set <value>");
                                }
                            }
                            "/tp" => {
                                if parts.len() == 4 {
                                    if let (Ok(x), Ok(y), Ok(z)) = (parts[1].parse::<f64>(), parts[2].parse::<f64>(), parts[3].parse::<f64>()) {
                                        if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                                            p.x = x; p.y = y; p.z = z;
                                            let _ = p.reply.send(encode(&Packet::PlayerPositionAndLook { x, y, z, yaw: p.yaw, pitch: p.pitch, flags: 0, teleport_id: 2 }));
                                            send_chat(p, &format!("teleported to {} {} {}", x, y, z));
                                        }
                                    } else if let Some(p) = players.iter().find(|p| p.name == name) {
                                        send_chat(p, "usage: /tp <x> <y> <z>");
                                    }
                                } else if let Some(p) = players.iter().find(|p| p.name == name) {
                                    send_chat(p, "usage: /tp <x> <y> <z>");
                                }
                            }
                            _ => {
                                if let Some(p) = players.iter().find(|p| p.name == name) { send_chat(p, "unknown command. try /help"); }
                            }
                        }
                    } else {
                        let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
                        let json = format!("{{\"text\":\"<{}> {}\"}}", name, escaped);
                        broadcast(&players, &Packet::Chat { message: json, position: 0 }, None);
                    }
                }
net::NetMessage::Move { name, x, y, z, yaw, pitch, on_ground, position_changed, look_changed } => {
                    let mut updates: Vec<Packet> = Vec::new();
                    let mut head_yaw: Option<(i32, u8)> = None;
                    if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                        let dx = ((x * 32.0 - p.x * 32.0) * 128.0) as i32;
                        let dy = ((y * 32.0 - p.y * 32.0) * 128.0) as i32;
                        let dz = ((z * 32.0 - p.z * 32.0) * 128.0) as i32;
                        let yaw_b = angle_byte(yaw);
                        let pitch_b = angle_byte(pitch);
                        let moved = position_changed && (dx != 0 || dy != 0 || dz != 0);
                        let big_move = dx < i16::MIN as i32 || dx > i16::MAX as i32
                            || dy < i16::MIN as i32 || dy > i16::MAX as i32
                            || dz < i16::MIN as i32 || dz > i16::MAX as i32;

                        if position_changed && big_move {
                            updates.push(Packet::EntityTeleport {
                                entity_id: p.entity_id, x, y, z, yaw: yaw_b, pitch: pitch_b, on_ground,
                            });
                        } else if moved && look_changed {
                            updates.push(Packet::EntityLookAndRelativeMove {
                                entity_id: p.entity_id, dx: dx as i16, dy: dy as i16, dz: dz as i16,
                                yaw: yaw_b, pitch: pitch_b, on_ground,
                            });
                        } else if moved {
                            updates.push(Packet::EntityRelativeMove {
                                entity_id: p.entity_id, dx: dx as i16, dy: dy as i16, dz: dz as i16, on_ground,
                            });
                        } else if look_changed {
                            updates.push(Packet::EntityLook {
                                entity_id: p.entity_id, yaw: yaw_b, pitch: pitch_b, on_ground,
                            });
                        }
                        if look_changed { head_yaw = Some((p.entity_id, yaw_b)); }
                        p.x = x; p.y = y; p.z = z; p.yaw = yaw; p.pitch = pitch; p.on_ground = on_ground;
                    }
                    for pkt in &updates { broadcast(&players, pkt, Some(&name)); }
                    if let Some((entity_id, yaw_b)) = head_yaw {
                        broadcast(&players, &Packet::EntityHeadLook { entity_id, yaw: yaw_b }, Some(&name));
                    }
                    if position_changed {
                        if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                            send_chunks_around(p, &mut host.world, 4);
                        }
                    }
                }
                net::NetMessage::Dig { x, y, z, status } => {
                    // 0=started, 1=cancelled, 2=finished, 3=drop stack, 4=drop item, 5=shoot/eat, 6=swap hand
                    if status == 2 {
                        host.world.set_block_state(x, y, z, BlockState::of(0));
                        broadcast(&players, &Packet::BlockChange { x, y, z, block_state_id: 0 }, None);
                    }
                }
                net::NetMessage::HeldItemChange { name, slot } => {
                    if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                        if (0..=8).contains(&slot) {
                            p.selected_slot = slot as u8;
                        }
                    }
                }
                net::NetMessage::CreativeSetSlot { name, slot, item_id, count, damage } => {
                    if let Some(p) = players.iter_mut().find(|p| p.name == name) {
                        // hotbar slots are 36..=44 in player inventory window (window 0)
                        if (36..=44).contains(&slot) {
                            let idx = (slot - 36) as usize;
                            p.hotbar[idx] = if item_id >= 0 && count > 0 { Some((item_id, count, damage)) } else { None };
                        }
                    }
                }
                net::NetMessage::Place { name, x, y, z, face } => {
                    let (dx, dy, dz) = match face {
                        0 => (0,-1,0), 1 => (0,1,0), 2 => (0,0,-1), 3 => (0,0,1), 4 => (-1,0,0), 5 => (1,0,0),
                        _ => (0,1,0),
                    };
                    let (bx,by,bz) = (x+dx, y+dy, z+dz);
                    let block = players.iter().find(|p| p.name == name).and_then(selected_block).unwrap_or(BlockState::of(1));
                    host.world.set_block_state(bx, by, bz, block);
                    let block_state_id = ((block.block as i32) << 4) | ((block.meta as i32) & 0xF);
                    broadcast(&players, &Packet::BlockChange { x: bx, y: by, z: bz, block_state_id }, None);
                }
                net::NetMessage::Disconnected { name } => {
                    if let Some(idx) = players.iter().position(|p| p.name == name) {
                        let removed = players.remove(idx);
                        println!("[server] disconnect: {}", removed.name);
                        broadcast(&players, &Packet::DestroyEntities { entity_ids: vec![removed.entity_id] }, None);
                        broadcast(&players, &Packet::PlayerListItemRemove { uuid: removed.uuid.clone() }, None);
                    }
                }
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
