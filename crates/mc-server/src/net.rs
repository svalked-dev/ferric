//! TCP networking for 1.12.2 (protocol 340): status, login, play.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use mc_core::World;
use mc_protocol::{self, decode_frame_parts, decode_varint, encode_varint, varint_len, Packet, PROTOCOL_VERSION};

#[derive(Debug)]
pub enum NetMessage {
    Login { name: String, uuid: String, entity_id: i32, x: f64, y: f64, z: f64, reply: mpsc::Sender<Vec<u8>> },
    Chat { name: String, message: String },
    Move { name: String, x: f64, y: f64, z: f64, yaw: f32, pitch: f32, on_ground: bool, position_changed: bool, look_changed: bool },
    Dig { name: String, x: i32, y: i32, z: i32, status: i32 },
    Place { name: String, x: i32, y: i32, z: i32, face: i32 },
    Disconnected { name: String },
}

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

struct FrameReader { buf: Vec<u8> }
impl FrameReader {
    fn new() -> Self { Self { buf: Vec::new() } }
    fn poll_frame(&mut self) -> Option<Vec<u8>> {
        if self.buf.is_empty() { return None; }
        let mut pos = 0;
        let Ok(len) = decode_varint(&self.buf, &mut pos) else { return None };
        if len < 0 { return None; }
        let total = pos + len as usize;
        if self.buf.len() < total { return None; }
        Some(self.buf.drain(..total).collect())
    }
}

fn write_frame_uncompressed<W: Write>(w: &mut W, id: i32, body: &[u8]) -> std::io::Result<()> {
    let n = varint_len(id) + body.len();
    w.write_all(&varint_bytes(n as i32))?;
    w.write_all(&varint_bytes(id))?;
    w.write_all(body)?;
    Ok(())
}

fn varint_bytes(v: i32) -> Vec<u8> {
    let mut out = Vec::new();
    encode_varint(v, &mut out);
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
    let mut y = ((v >> 26) & 0xFFF) as i32;
    let mut z = (v & 0x3FFFFFF) as i32;
    if y >= 0x800 { y -= 0x1000; }
    if z >= 1 << 25 { z -= 1 << 26; }
    (x, y, z)
}

fn encode_packet(pkt: &Packet, compression: Option<i32>) -> Vec<u8> {
    match compression {
        Some(th) => pkt.encode_framed_compressed(th),
        None => pkt.encode_framed(),
    }
}

fn ulyanovsk_time_of_day() -> i64 {
    // UTC+4 (Ulyanovsk)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let local = ((now + 4 * 3600) % 86400 + 86400) % 86400;
    let hours = local / 3600;
    let minutes = (local % 3600) / 60;
    let seconds = local % 60;
    ((hours * 1000 + minutes * 1000 / 60 + seconds * 1000 / 3600) - 6000 + 24000) % 24000
}

fn send_join_sequence<W: Write>(w: &mut W, seed: u64, flat: bool, compression: Option<i32>, entity_id: i32) -> std::io::Result<(f64, f64, f64)> {
    let mut world = if flat { World::new_flat("Ferric", seed, 0) } else { World::new("Ferric", seed, 0) };
    for cx in -2..=2 {
        for cz in -2..=2 {
            world.generate_chunk(cx, cz);
        }
    }

    let mut spawn_y: i32 = 80;
    if let Some(c) = world.chunk(0, 0) {
        for y in (1..256).rev() {
            if c.get_block(8, y, 8) != 0 { spawn_y = y + 2; break; }
        }
    }
    let spawn_x = 8.5;
    let spawn_y_f = spawn_y as f64;
    let spawn_z = 8.5;

    let join = Packet::JoinGame {
        entity_id,
        gamemode: 0, // survival
        dimension: 0,
        difficulty: 1,
        max_players: 20,
        level_type: "default".into(),
        reduced_debug: false,
    };
    w.write_all(&encode_packet(&join, compression))?;

    let brand_name = "Ferric";
    let mut b = Vec::new();
    encode_varint(brand_name.len() as i32, &mut b);
    b.extend_from_slice(brand_name.as_bytes());
    let brand_pkt = Packet::PluginMessage { channel: "MC|Brand".into(), data: b };
    w.write_all(&encode_packet(&brand_pkt, compression))?;

    let spawn = Packet::SpawnPosition { x: 8, y: spawn_y, z: 8 };
    w.write_all(&encode_packet(&spawn, compression))?;

    let abilities = Packet::PlayerAbilities { flags: 0x0D, fly_speed: 0.05, fov_modifier: 0.1 };
    w.write_all(&encode_packet(&abilities, compression))?;

    let health = Packet::UpdateHealth { health: 20.0, food: 20, saturation: 5.0 };
    w.write_all(&encode_packet(&health, compression))?;
    let held = Packet::HeldItemChange { slot: 0 };
    w.write_all(&encode_packet(&held, compression))?;

    // starter items
    let items: [(i16, i16, u8, i16); 5] = [
        (36, 1, 64, 0),   // stone
        (37, 3, 64, 0),   // dirt
        (38, 17, 64, 0),  // log
        (39, 278, 1, 0),  // diamond pickaxe
        (40, 297, 16, 0), // bread
    ];
    for (slot, item_id, count, damage) in items {
        let pkt = Packet::SetSlot { window_id: 0, slot, item_id, count, damage };
        w.write_all(&encode_packet(&pkt, compression))?;
    }

    let pos = Packet::PlayerPositionAndLook {
        x: spawn_x, y: spawn_y_f, z: spawn_z, yaw: 0.0, pitch: 0.0, flags: 0, teleport_id: 1,
    };
    w.write_all(&encode_packet(&pos, compression))?;

    // chunks are sent by main after login message is processed

    let time = Packet::TimeUpdate { world_age: 0, time_of_day: ulyanovsk_time_of_day() };
    w.write_all(&encode_packet(&time, compression))?;

    let welcome = Packet::Chat { message: "{\"text\":\"ferric 1.12.2: connected\"}".into(), position: 0 };
    w.write_all(&encode_packet(&welcome, compression))?;
    let rust_msg = Packet::Chat { message: "{\"text\":\"this server running on rust\"}".into(), position: 0 };
    w.write_all(&encode_packet(&rust_msg, compression))?;

    Ok((spawn_x, spawn_y_f, spawn_z))
}

/// Reframe an already-framed uncompressed packet into compressed framing.
fn reframe_raw_compressed(raw_framed: &[u8], threshold: i32) -> std::io::Result<Vec<u8>> {
    let mut pos = 0;
    let len = decode_varint(raw_framed, &mut pos).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))? as usize;
    let end = pos + len;
    let inner = &raw_framed[pos..end]; // id + body
    let (data_length, data) = if inner.len() >= threshold as usize {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write as _;
        enc.write_all(inner)?;
        let compressed = enc.finish()?;
        (inner.len() as i32, compressed)
    } else {
        (0i32, inner.to_vec())
    };
    let payload_len = varint_len(data_length) + data.len();
    let mut out = Vec::with_capacity(varint_len(payload_len as i32) + payload_len);
    encode_varint(payload_len as i32, &mut out);
    encode_varint(data_length, &mut out);
    out.extend_from_slice(&data);
    Ok(out)
}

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

static NEXT_ENTITY_ID: AtomicI32 = AtomicI32::new(2);

pub fn spawn_listener(addr: &str, max_players: u16, seed: u64, flat: bool, tx: mpsc::Sender<NetMessage>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    let online = Arc::new(AtomicUsize::new(0));
    println!("[net] listening {addr} (max players: {max_players})");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => {
                    let online = Arc::clone(&online);
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        online.fetch_add(1, Ordering::Relaxed);
                        let res = handle_conn(s, max_players, seed, flat, online.clone(), &tx);
                        online.fetch_sub(1, Ordering::Relaxed);
                        if let Err(e) = res { eprintln!("[net] {e}"); }
                    });
                }
                Err(e) => eprintln!("[net] accept: {e}"),
            }
        }
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnState { Handshake, Status, Login, Play }

fn handle_conn(mut stream: TcpStream, max_players: u16, seed: u64, flat: bool, online: Arc<AtomicUsize>, tx: &mpsc::Sender<NetMessage>) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(200)))?;
    let peer = stream.peer_addr()?;
    let mut fr = FrameReader::new();
    let mut state = ConnState::Handshake;
    let mut saw_ping_pong = false;
    let mut last_keepalive_sent = std::time::Instant::now();
    let mut last_keepalive_ack = std::time::Instant::now();
    let mut keepalive_id: i64 = 1;
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    let mut compression: Option<i32> = None;
    let mut player_name: Option<String> = None;
    // last known position for server-side tracking (used when only look packets arrive)
    let mut pos_x = 8.5f64;
    let mut pos_y = 80.0f64;
    let mut pos_z = 8.5f64;
    let mut yaw = 0.0f32;
    let mut pitch = 0.0f32;
    let mut on_ground = false;

    loop {
        let mut tmp = [0u8; 4096];
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => fr.buf.extend_from_slice(&tmp[..n]),
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e),
        }

        while let Some(frame) = fr.poll_frame() {
            let (id, body) = match decode_frame_parts(&frame, compression) {
                Ok((id, body, _)) => (id, body),
                Err(e) => {
                    eprintln!("[net] {peer} decode error: {e} (frame len {})", frame.len());
                    break;
                }
            };

            match (state, id) {
                (ConnState::Handshake, 0x00) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    let protocol = match r.varint() { Ok(v) => v, Err(_) => return Ok(()) };
                    let _host = match r.string() { Ok(h) => h, Err(_) => return Ok(()) };
                    let _port = match r.u16() { Ok(p) => p, Err(_) => return Ok(()) };
                    let next = match r.varint() { Ok(v) => v, Err(_) => return Ok(()) };
                    if protocol != PROTOCOL_VERSION { return Ok(()); }
                    state = match next { 1 => ConnState::Status, 2 => ConnState::Login, _ => return Ok(()) };
                }
                (ConnState::Status, 0x00) => {
                    let desc = format!(r#"{{"version":{{"name":"1.12.2","protocol":{}}},"players":{{"max":{},"online":{}}},"description":"ferric 1.12.2 (wip)"}}"#,
                        PROTOCOL_VERSION, max_players, online.load(Ordering::Relaxed));
                    write_frame_uncompressed(&mut stream, 0x00, &body_string(&desc))?;
                }
                (ConnState::Status, 0x01) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    let payload = match r.i64() { Ok(v) => v, Err(_) => continue };
                    let mut echo = Vec::with_capacity(8);
                    echo.extend_from_slice(&payload.to_be_bytes());
                    write_frame_uncompressed(&mut stream, 0x01, &echo)?;
                    saw_ping_pong = true;
                }
                (ConnState::Login, 0x00) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    let name = match r.string() { Ok(n) => n, Err(_) => break };
                    let uuid = offline_uuid(&name);

                    // SetCompression (login, 0x03) then enable compression for following packets.
                    let threshold: i32 = 256;
                    let set_comp = Packet::SetCompression { threshold };
                    stream.write_all(&set_comp.encode_framed())?; // sent uncompressed
                    compression = Some(threshold);

                    let login_ok = Packet::LoginSuccess { uuid: uuid.clone(), username: name.clone() };
                    stream.write_all(&encode_packet(&login_ok, compression))?;

                    let entity_id = NEXT_ENTITY_ID.fetch_add(1, Ordering::Relaxed);
                    let (sx, sy, sz) = send_join_sequence(&mut stream, seed, flat, compression, entity_id)?;
                    pos_x = sx; pos_y = sy; pos_z = sz;

                    let _ = tx.send(NetMessage::Login { name: name.clone(), uuid: uuid.clone(), entity_id, x: pos_x, y: pos_y, z: pos_z, reply: out_tx.clone() });
                    player_name = Some(name.clone());
                    state = ConnState::Play;
                    println!("[net] {} login as \"{}\" uuid {} (play)", peer, name, uuid);
                }
                (ConnState::Play, 0x00) => {
                    println!("[net] {} teleport confirm", peer);
                }
                (ConnState::Play, 0x0B) => {
                    last_keepalive_ack = std::time::Instant::now();
                }
                (ConnState::Play, 0x02) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    if let Ok(msg) = r.string() {
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Chat { name: name.clone(), message: msg });
                        }
                    }
                }
                (ConnState::Play, 0x0C) => {
                    // Player (on_ground)
                    let mut r = mc_protocol::Reader::new(&body);
                    if let Ok(og) = r.bool() {
                        on_ground = og;
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Move { name: name.clone(), x: pos_x, y: pos_y, z: pos_z, yaw, pitch, on_ground, position_changed: false, look_changed: false });
                        }
                    }
                }
                (ConnState::Play, 0x0D) => {
                    // Player Position
                    let mut r = mc_protocol::Reader::new(&body);
                    if let (Ok(x), Ok(y), Ok(z), Ok(og)) = (r.f64(), r.f64(), r.f64(), r.bool()) {
                        pos_x = x; pos_y = y; pos_z = z; on_ground = og;
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Move { name: name.clone(), x, y, z, yaw, pitch, on_ground, position_changed: true, look_changed: false });
                        }
                    }
                }
                (ConnState::Play, 0x0E) => {
                    // Player Position And Look
                    let mut r = mc_protocol::Reader::new(&body);
                    if let (Ok(x), Ok(y), Ok(z), Ok(ya), Ok(pi), Ok(og)) = (r.f64(), r.f64(), r.f64(), r.f32(), r.f32(), r.bool()) {
                        pos_x = x; pos_y = y; pos_z = z; yaw = ya; pitch = pi; on_ground = og;
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Move { name: name.clone(), x, y, z, yaw, pitch, on_ground, position_changed: true, look_changed: true });
                        }
                    }
                }
                (ConnState::Play, 0x0F) => {
                    // Player Look
                    let mut r = mc_protocol::Reader::new(&body);
                    if let (Ok(ya), Ok(pi), Ok(og)) = (r.f32(), r.f32(), r.bool()) {
                        yaw = ya; pitch = pi; on_ground = og;
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Move { name: name.clone(), x: pos_x, y: pos_y, z: pos_z, yaw, pitch, on_ground, position_changed: false, look_changed: true });
                        }
                    }
                }
                (ConnState::Play, 0x14) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    if let (Ok(status), Ok(pos), Ok(_face)) = (r.varint(), r.i64(), r.u8()) {
                        let (x, y, z) = decode_position(pos);
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Dig { name: name.clone(), x, y, z, status });
                        }
                    }
                }
                (ConnState::Play, 0x1F) => {
                    let mut r = mc_protocol::Reader::new(&body);
                    if let (Ok(pos), Ok(face), Ok(_hand), Ok(_cx), Ok(_cy), Ok(_cz)) =
                        (r.i64(), r.varint(), r.varint(), r.f32(), r.f32(), r.f32()) {
                        let (x, y, z) = decode_position(pos);
                        if let Some(name) = &player_name {
                            let _ = tx.send(NetMessage::Place { name: name.clone(), x, y, z, face });
                        }
                    }
                }
                (ConnState::Play, _id) => {
                    // ignore other play packets
                }
                _ => {
                    if state != ConnState::Play { return Ok(()); }
                }
            }
        }

        if saw_ping_pong { break; }
        if state == ConnState::Play {
            if last_keepalive_ack.elapsed() >= Duration::from_secs(30) {
                println!("[net] {} keepalive timeout", peer);
                break;
            }
            if last_keepalive_sent.elapsed() >= Duration::from_secs(5) {
                let ka = Packet::KeepAlive { id: keepalive_id };
                stream.write_all(&encode_packet(&ka, compression))?;
                let time = Packet::TimeUpdate { world_age: (keepalive_id as i64) * 100, time_of_day: ulyanovsk_time_of_day() };
                stream.write_all(&encode_packet(&time, compression))?;
                keepalive_id = keepalive_id.wrapping_add(1);
                last_keepalive_sent = std::time::Instant::now();
            }
        }
        while let Ok(frame) = out_rx.try_recv() {
            stream.write_all(&frame)?;
        }
    }

    if let Some(name) = player_name {
        let _ = tx.send(NetMessage::Disconnected { name });
    }
    println!("[net] {} disconnected", peer);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_vanilla() {
        assert_eq!(offline_uuid("Dinnerbone"), "4d258a81-2358-3084-8166-05b9faccad80");
        let u = offline_uuid("TestPlayer");
        assert_eq!(u.len(), 36);
        assert_eq!(u.chars().nth(14), Some('3'));
        assert_eq!(u.chars().filter(|c| *c != '-').count(), 32);
    }

    #[test]
    fn login_success_frame_has_id_2() {
        let uuid = offline_uuid("IvanTest");
        let mut body = body_string(&uuid);
        body.extend_from_slice(&body_string("IvanTest"));
        let mut sink: Vec<u8> = Vec::new();
        write_frame_uncompressed(&mut sink, 0x02, &body).unwrap();
        assert_eq!(sink[0], 47);
        assert_eq!(sink[1], 0x02);
    }

    #[test]
    fn decode_position_roundtrip() {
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
        let mut a = varint_bytes(0x02); a.push(0x00); a.push(0x01);
        let mut b = varint_bytes(0x03); b.push(0x00); b.extend_from_slice(b"\x02\x03");
        fr.buf = [a.clone(), b.clone()].concat();
        assert_eq!(fr.poll_frame().unwrap(), a);
        assert_eq!(fr.poll_frame().unwrap(), b);
        assert!(fr.poll_frame().is_none());
    }
}
