//! TCP-сеть: серверный список пинга и pre-login по протоколу 340.
//! Полная игровая синхронизация пока вне scope — логин завершается честным Disconnect.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use mc_protocol::{decode_varint, varint_len, PROTOCOL_VERSION};
use mc_core::World;

use std::sync::mpsc;

#[derive(Debug)]
pub enum NetMessage {
    /// Игрок прошёл pre-login (имя из handshake/login start). reply — канал для отправки framed-пакетов клиенту.
    PreLogin { name: String, reply: mpsc::Sender<Vec<u8>> },
    /// Чат-сообщение от клиента.
    Chat { message: String },
    /// Игрок начал/закончил копать блок (status 0=start,2=finish).
    Dig { x: i32, y: i32, z: i32, status: i32 },
    /// Игрок поставил блок (упрощённо: позиция опорного блока + грань).
    Place { x: i32, y: i32, z: i32, face: i32 },
    /// Сырой кадр от клиента (в полной игре будет парсинг пакета).
    Raw { data: Vec<u8> },
    ConnectionClosed,
}

/// UUID «OfflinePlayer:name», как вычисляет ванильный сервер без лицензии.
pub fn offline_uuid(name: &str) -> String {
    let mut d = md5_bytes(format!("OfflinePlayer:{name}").as_bytes());
    d[6] = (d[6] & 0x0f) | 0x30; // version 3
    d[8] = (d[8] & 0x3f) | 0x80; // RFC 4122 variant
    let hex = d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

fn md5_bytes(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7,12,17,22,7,12,17,22,7,12,17,22,7,12,17,22,
        5,9,14,20,5,9,14,20,5,9,14,20,5,9,14,20,
        4,11,16,23,4,11,16,23,4,11,16,23,4,11,16,23,
        6,10,15,21,6,10,15,21,6,10,15,21,6,10,15,21,
    ];
    let k: [u32; 64] = std::array::from_fn(|i| (((i as f64 + 1.0).sin()).abs() * 4_294_967_296.0).floor() as u32);

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in msg.chunks(64) {
        let m: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap()));
        let mut a = a0; let mut b = b0; let mut c = c0; let mut d = d0;
        for i in 0..64 {
            let (f, idx) = match i / 16 {
                0 => ((b & c) | ((!b) & d), i),
                1 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            b = b.wrapping_add((a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[idx])).rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

/// Буфер входящих кадров с посимвольным разбором VarInt длины.
struct FrameReader { buf: Vec<u8> }
impl FrameReader {
    fn new() -> Self { Self { buf: Vec::new() } }
    fn poll_frame(&mut self) -> Option<Vec<u8>> {
        if self.buf.is_empty() { return None; }
        let mut pos = 0;
        let Ok(len) = decode_varint(&self.buf, &mut pos) else { return None };
        if len < 0 { panic!("negative frame length"); }
        let total = pos + len as usize;
        if self.buf.len() < total { return None; }
        Some(self.buf.drain(..total).collect())
    }
}

fn write_frame<W: Write>(w: &mut W, id: i32, body: &[u8]) -> std::io::Result<()> {
    let n = varint_len(id) + body.len();
    w.write_all(&varint_bytes(n as i32))?;
    w.write_all(&varint_bytes(id))?;
    w.write_all(body)?;
    Ok(())
}

fn varint_bytes(v: i32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut x = v as u32;
    loop {
        if x & !0x7f == 0 { out.push(x as u8); break; }
        out.push(((x & 0x7f) | 0x80) as u8);
        x >>= 7;
    }
    out
}

fn body_string(s: &str) -> Vec<u8> {
    let mut w = Vec::with_capacity(s.len() + 5);
    w.extend_from_slice(&varint_bytes(s.len() as i32));
    w.extend_from_slice(s.as_bytes());
    w
}

fn decode_position(v: i64) -> (i32, i32, i32) {
    let x = (v >> 38) as i32;
    let y = ((v >> 26) & 0xFFF) as i32;
    let mut z = (v & 0x3FFFFFF) as i32;
    // sign-extend 26-bit
    if z >= 1 << 25 { z -= 1 << 26; }
    (x, y, z)
}

/// Минимальная последовательность для входа в мир (1.12.2, protocol 340).
fn send_join_sequence<W: Write>(w: &mut W, seed: u64) -> std::io::Result<()> {
    use mc_protocol::Packet;
    // JoinGame: entity_id=1, survival(0), overworld(0), normal(1), max 20, default, no reduced debug
    let join = Packet::JoinGame {
        entity_id: 1,
        gamemode: 0,
        dimension: 0,
        difficulty: 1,
        max_players: 20,
        level_type: "default".into(),
        reduced_debug: false,
    };
    w.write_all(&join.encode_framed())?;

    // Отправляем реальные (детерминированные) чанки вокруг спавна.
    let mut world = World::new("Ferric", seed, 0);
    for cx in -2..=2 {
        for cz in -2..=2 {
            world.generate_chunk(cx, cz);
            let (sections, biomes) = chunk_to_network(world.chunk(cx, cz).unwrap());
            let pkt = mc_protocol::encode_chunk_data_packet(cx, cz, true, &sections, &biomes);
            w.write_all(&pkt)?;
        }
    }

    // Spawn на поверхности
    let mut spawn_y: i32 = 80;
    if let Some(c) = world.chunk(0, 0) {
        for y in (1..256).rev() {
            if c.get_block(8, y, 8) != 0 { spawn_y = y + 2; break; }
        }
    }
    let spawn = Packet::SpawnPosition { x: 8, y: spawn_y, z: 8 };
    w.write_all(&spawn.encode_framed())?;

    // PlayerAbilities: no flags, 0.05 fly speed, 0.1 fov
    let abilities = Packet::PlayerAbilities { flags: 0, fly_speed: 0.05, fov_modifier: 0.1 };
    w.write_all(&abilities.encode_framed())?;

    // TimeUpdate
    let time = mc_protocol::Packet::TimeUpdate { world_age: 0, time_of_day: 1000 };
    w.write_all(&time.encode_framed())?;

    // Server brand (F3)
    let brand_name = "Ferric";
    let mut b = Vec::new();
    mc_protocol::encode_varint(brand_name.len() as i32, &mut b);
    b.extend_from_slice(brand_name.as_bytes());
    let brand_pkt = mc_protocol::Packet::PluginMessage { channel: "MC|Brand".into(), data: b };
    w.write_all(&brand_pkt.encode_framed())?;

    // Приветственное сообщение чата
    let welcome = mc_protocol::Packet::Chat { message: "{\"text\":\"Ferric 1.12.2: подключено.\"}".into() };
    w.write_all(&welcome.encode_framed())?;
    let rust_msg = mc_protocol::Packet::Chat { message: "{\"text\":\"this server running on rust\"}".into() };
    w.write_all(&rust_msg.encode_framed())?;

    // PlayerPositionAndLook: поставить игрока над поверхностью
    let pos = Packet::PlayerPositionAndLook {
        x: 8.5, y: spawn_y as f64, z: 8.5, yaw: 0.0, pitch: 0.0, flags: 0, teleport_id: 1,
    };
    w.write_all(&pos.encode_framed())?;
    Ok(())
}

/// Конвертация чанка mc-core в сетевой формат (секции 1.12.2).
fn chunk_to_network(chunk: &mc_core::Chunk) -> ([Option<[u16; 4096]>; 16], [u8; 256]) {
    let mut sections: [Option<[u16; 4096]>; 16] = std::array::from_fn(|_| None);
    for sy in 0..16usize {
        let y0 = (sy as i32) * 16;
        let mut any = false;
        let mut sec = [0u16; 4096];
        for y in 0..16i32 {
            for z in 0..16i32 {
                for x in 0..16i32 {
                    let st = chunk.get_state(x, y0 + y, z);
                    let v = ((st.block as u16) << 4) | ((st.meta as u16) & 0xF);
                    if v != 0 { any = true; }
                    sec[(y as usize) * 256 + (z as usize) * 16 + (x as usize)] = v;
                }
            }
        }
        if any { sections[sy] = Some(sec); }
    }
    let mut biomes = [1u8; 256];
    biomes.copy_from_slice(&chunk.biomes);
    (sections, biomes)
}

pub fn spawn_listener(addr: &str, max_players: u16, seed: u64, tx: mpsc::Sender<NetMessage>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    let online = Arc::new(AtomicUsize::new(0));
    println!("[net] слушаю {addr} (макс. игроков: {max_players})");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => {
                    let online = Arc::clone(&online);
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        online.fetch_add(1, Ordering::Relaxed);
                        let res = handle_conn(s, max_players, seed, online.clone(), &tx);
                        online.fetch_sub(1, Ordering::Relaxed);
                        if let Err(e) = res { eprintln!("[net] {e}"); }
                    });
                }
                Err(e) => eprintln!("[net] приём: {e}"),
            }
        }
    });
    Ok(())
}

fn handle_conn(mut stream: TcpStream, max_players: u16, seed: u64, online: Arc<AtomicUsize>, tx: &mpsc::Sender<NetMessage>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let peer = stream.peer_addr()?;
    let mut fr = FrameReader::new();
    let mut state = State::Handshake;
    let mut saw_ping_pong = false;
    let mut last_keepalive = std::time::Instant::now();
    let mut keepalive_id: i32 = 1;
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();

    loop {
        // Читаем в буфер до появления целого кадра.
        let mut tmp = [0u8; 4096];
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                fr.buf.extend_from_slice(&tmp[..n]);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e),
        }
        // Обрабатываем ВСЕ накопленные кадры.
        while let Some(frame) = fr.poll_frame() {
            if frame.is_empty() { continue; }
            let mut p = 0usize;
            let Ok(_len) = decode_varint(&frame, &mut p) else { break };
            let Ok(id) = decode_varint(&frame, &mut p) else { break };
            let body = &frame[p..];
            match (state, id) {
                (State::Handshake, 0x00) => {
                    let mut r = mc_protocol::Reader::new(body);
                    let protocol = match r.varint() { Ok(v) => v, Err(_) => return Ok(()) };
                    let _host = match r.string() { Ok(h) => h, Err(_) => return Ok(()) };
                    let _port = match r.u16() { Ok(p) => p, Err(_) => return Ok(()) };
                    let next = match r.varint() { Ok(v) => v, Err(_) => return Ok(()) };
                    if protocol != PROTOCOL_VERSION { return Ok(()); }
                    state = match next { 1 => State::Status, 2 => State::Login, _ => return Ok(()) };
                }
                (State::Status, 0x00) => {
                    let desc = format!(r#"{{"version":{{"name":"1.12.2","protocol":{}}},"players":{{"max":{},"online":{}}},"description":"Ferric 1.12.2 (dev)"}}"#,
                        PROTOCOL_VERSION, max_players, online.load(Ordering::Relaxed));
                    write_frame(&mut stream, 0x00, &body_string(&desc))?;
                }
                (State::Status, 0x01) => {
                    let mut r = mc_protocol::Reader::new(body);
                    let payload = match r.i64() { Ok(v) => v, Err(_) => continue };
                    let mut echo = Vec::with_capacity(8);
                    echo.extend_from_slice(&payload.to_be_bytes());
                    write_frame(&mut stream, 0x01, &echo)?;
                    saw_ping_pong = true;
                }
                (State::Login, 0x00) => {
                    let mut r = mc_protocol::Reader::new(body);
                    let name = match r.string() { Ok(n) => n, Err(_) => break };
                    let uuid = offline_uuid(&name);
                    let _ = tx.send(NetMessage::PreLogin { name: name.clone(), reply: out_tx.clone() });
                    // LoginSuccess (id 0x02): UUID + имя.
                    let mut ls = body_string(&uuid);
                    ls.extend_from_slice(&body_string(&name));
                    write_frame(&mut stream, 0x02, &ls)?;
                    // Минимальная последовательность входа в игру (protocol 340).
                    send_join_sequence(&mut stream, seed)?;
                    state = State::Play;
                    println!("[net] {} pre-login как «{name}», UUID {} (play)", peer, uuid);
                }
                (State::Play, 0x00) => {
                    // Teleport Confirm — клиент подтвердил телепорт.
                }
                (State::Play, 0x0B) => {
                    // KeepAlive serverbound — подтверждение от клиента.
                }
                (State::Play, 0x02) => {
                    // Chat message (serverbound)
                    let mut r = mc_protocol::Reader::new(body);
                    if let Ok(msg) = r.string() {
                        let _ = tx.send(NetMessage::Chat { message: msg });
                    }
                }
                (State::Play, 0x0C) | (State::Play, 0x0D) | (State::Play, 0x0E) | (State::Play, 0x0F) => {
                    // Player / Position / PositionAndLook / Look — пока игнорируем (нет сущности игрока).
                }
                (State::Play, 0x14) => {
                    // Player Digging
                    let mut r = mc_protocol::Reader::new(body);
                    if let (Ok(status), Ok(pos), Ok(_face)) = (r.varint(), r.i64(), r.u8()) {
                        let (x, y, z) = decode_position(pos);
                        let _ = tx.send(NetMessage::Dig { x, y, z, status });
                    }
                }
                (State::Play, 0x1F) => {
                    // Player Block Placement
                    let mut r = mc_protocol::Reader::new(body);
                    if let (Ok(pos), Ok(face), Ok(_hand), Ok(_cx), Ok(_cy), Ok(_cz)) =
                        (r.i64(), r.varint(), r.varint(), r.f32(), r.f32(), r.f32()) {
                        let (x, y, z) = decode_position(pos);
                        let _ = tx.send(NetMessage::Place { x, y, z, face });
                    }
                }
                (State::Play, 0x04) | (State::Play, 0x05) | (State::Play, 0x09) => {
                    // Client Settings / Transaction / Plugin Message — игнорируем.
                }
                (State::Play, _id) => {
                    // Прочие play-пакеты пока игнорируем.
                    let _ = tx.send(NetMessage::Raw { data: frame.clone() });
                }
                _ => {
                    // Неизвестный/неподдерживаемый пакет: в play игнорируем, иначе закрываем.
                    if state != State::Play { return Ok(()); }
                }
            }
        }
        if saw_ping_pong { break; }
        // KeepAlive в play-состоянии, чтобы клиент не отваливался по таймауту.
        if state == State::Play && last_keepalive.elapsed() >= Duration::from_secs(5) {
            let ka = mc_protocol::Packet::KeepAlive { id: keepalive_id };
            stream.write_all(&ka.encode_framed())?;
            let time = mc_protocol::Packet::TimeUpdate { world_age: (keepalive_id as i64) * 100, time_of_day: 1000 };
            stream.write_all(&time.encode_framed())?;
            keepalive_id = keepalive_id.wrapping_add(1);
            last_keepalive = std::time::Instant::now();
        }
        // Исходящие пакеты от главного потока (block changes и т.п.).
        while let Ok(frame) = out_rx.try_recv() {
            stream.write_all(&frame)?;
        }
    }
    println!("[net] {} закрыл соединение", peer);
    let _ = tx.send(NetMessage::ConnectionClosed);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State { Handshake, Status, Login, Play }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_vanilla() {
        // «OfflinePlayer:Dinnerbone» у ванильного сервера даёт этот UUID (проверено hashlib.md5).
        assert_eq!(offline_uuid("Dinnerbone"), "4d258a81-2358-3084-8166-05b9faccad80");
        let u = offline_uuid("TestPlayer");
        assert_eq!(u.len(), 36);
        // version nibble = первый символ третьей группы (индекс 14)
        assert_eq!(u.chars().nth(14), Some('3'));
        assert_eq!(u.chars().filter(|c| *c != '-').count(), 32);
    }

    #[test]
    fn login_success_frame_has_id_2() {
        let uuid = offline_uuid("IvanTest");
        let mut body = body_string(&uuid);
        body.extend_from_slice(&body_string("IvanTest"));
        let mut sink: Vec<u8> = Vec::new();
        write_frame(&mut sink, 0x02, &body).unwrap();
        // кадр = [varint(len)][id][тело]; id=2 (один байт)
        assert_eq!(sink[0], 47); // длина кадра = 1(id) + 1(len uuid) + 36 + 1(len name) + 8
        assert_eq!(sink[1], 0x02);
    }

    #[test]
    fn decode_position_roundtrip() {
        // pack like client: ((x & 0x3FFFFFF) << 38) | ((y & 0xFFF) << 26) | (z & 0x3FFFFFF)
        let (x,y,z) = (10i32, 64i32, -20i32);
        let v: i64 = ((x as i64 & 0x3FFFFFF) << 38) | ((y as i64 & 0xFFF) << 26) | (z as i64 & 0x3FFFFFF);
        assert_eq!(decode_position(v), (x,y,z));
        let (x,y,z) = (-100i32, 5i32, 300i32);
        let v: i64 = ((x as i64 & 0x3FFFFFF) << 38) | ((y as i64 & 0xFFF) << 26) | (z as i64 & 0x3FFFFFF);
        assert_eq!(decode_position(v), (x,y,z));
    }

    #[test]
    fn frame_poll_splits_two_frames() {
        let mut fr = FrameReader::new();
        // кадры: [varint(len)][id][body]
        let mut a = varint_bytes(0x02); a.push(0x00); a.push(0x01);       // id 0 + тело из 1 байта
        let mut b = varint_bytes(0x03); b.push(0x00); b.extend_from_slice(b"\x02\x03");
        fr.buf = [a.clone(), b.clone()].concat();
        assert_eq!(fr.poll_frame().unwrap(), a);
        assert_eq!(fr.poll_frame().unwrap(), b);
        assert!(fr.poll_frame().is_none());
    }
}
