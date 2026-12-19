//! Минимальный протокол Minecraft 1.12.2 (protocol version 340).
//! VarInt, примитивы и часто используемые пакеты; телеметрия/шифрование — вне MVP.

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("неполный пакет: нужно {need}, есть {have}")]
    Underflow { need: usize, have: usize },
    #[error("VarInt слишком длинный")]
    VarIntTooLong,
    #[error("неизвестный packet id: {0}")]
    UnknownPacket(i32),
    #[error("строка слишком длинная: {0}")]
    TooLong(usize),
}

pub type Result<T> = std::result::Result<T, ProtoError>;

pub const PROTOCOL_VERSION: i32 = 340;

// ---------- VarInt ----------

pub fn encode_varint(value: i32, out: &mut Vec<u8>) {
    let mut v = value as u32;
    loop {
        if v & !0x7F == 0 { out.push(v as u8); break; }
        out.push(((v & 0x7F) | 0x80) as u8);
        v >>= 7;
    }
}

pub fn varint_len(value: i32) -> usize {
    let mut v = value as u32;
    let mut n = 1;
    while v & !0x7F != 0 { v >>= 7; n += 1; }
    n
}

pub fn decode_varint(buf: &[u8], pos: &mut usize) -> Result<i32> {
    let mut result = 0u32;
    for i in 0..5 {
        if *pos >= buf.len() { return Err(ProtoError::Underflow { need: 1, have: buf.len() - *pos }); }
        let b = buf[*pos]; *pos += 1;
        result |= ((b & 0x7F) as u32) << (7 * i);
        if b & 0x80 == 0 { return Ok(result as i32); }
    }
    Err(ProtoError::VarIntTooLong)
}

// ---------- курсор ----------

pub struct Reader<'a> { pub buf: &'a [u8], pub pos: usize }
impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    pub fn varint(&mut self) -> Result<i32> { decode_varint(self.buf, &mut self.pos) }
    pub fn bool(&mut self) -> Result<bool> { Ok(self.u8()? != 0) }
    pub fn u8(&mut self) -> Result<u8> {
        if self.pos >= self.buf.len() { return Err(ProtoError::Underflow { need: 1, have: 0 }); }
        let v = self.buf[self.pos]; self.pos += 1; Ok(v)
    }
    pub fn i8(&mut self) -> Result<i8> { Ok(self.u8()? as i8) }
    pub fn u16(&mut self) -> Result<u16> {
        if self.pos + 2 > self.buf.len() { return Err(ProtoError::Underflow { need: 2, have: self.buf.len() - self.pos }); }
        let v = u16::from_be_bytes(self.buf[self.pos..self.pos+2].try_into().unwrap());
        self.pos += 2; Ok(v)
    }
    pub fn i32(&mut self) -> Result<i32> {
        if self.pos + 4 > self.buf.len() { return Err(ProtoError::Underflow { need: 4, have: self.buf.len() - self.pos }); }
        let v = i32::from_be_bytes(self.buf[self.pos..self.pos+4].try_into().unwrap());
        self.pos += 4; Ok(v)
    }
    pub fn i64(&mut self) -> Result<i64> {
        if self.pos + 8 > self.buf.len() { return Err(ProtoError::Underflow { need: 8, have: self.buf.len() - self.pos }); }
        let v = i64::from_be_bytes(self.buf[self.pos..self.pos+8].try_into().unwrap());
        self.pos += 8; Ok(v)
    }
    pub fn f32(&mut self) -> Result<f32> {
        if self.pos + 4 > self.buf.len() { return Err(ProtoError::Underflow { need: 4, have: self.buf.len() - self.pos }); }
        let v = f32::from_be_bytes(self.buf[self.pos..self.pos+4].try_into().unwrap());
        self.pos += 4; Ok(v)
    }
    pub fn f64(&mut self) -> Result<f64> {
        if self.pos + 8 > self.buf.len() { return Err(ProtoError::Underflow { need: 8, have: self.buf.len() - self.pos }); }
        let v = f64::from_be_bytes(self.buf[self.pos..self.pos+8].try_into().unwrap());
        self.pos += 8; Ok(v)
    }
    pub fn string(&mut self) -> Result<String> {
        let len = self.varint()?;
        if len < 0 || len as usize > 32767 { return Err(ProtoError::TooLong(len.max(0) as usize)); }
        let len = len as usize;
        if self.pos + len > self.buf.len() { return Err(ProtoError::Underflow { need: len, have: self.buf.len() - self.pos }); }
        let s = String::from_utf8_lossy(&self.buf[self.pos..self.pos+len]).into_owned();
        self.pos += len; Ok(s)
    }
    pub fn remaining(&self) -> usize { self.buf.len().saturating_sub(self.pos) }
}

pub struct Writer { pub buf: Vec<u8> }
impl Writer {
    pub fn new() -> Self { Self { buf: Vec::new() } }
    pub fn varint(&mut self, v: i32) -> &mut Self { encode_varint(v, &mut self.buf); self }
    pub fn bool(&mut self, v: bool) -> &mut Self { self.buf.push(if v { 1 } else { 0 }); self }
    pub fn u8(&mut self, v: u8) -> &mut Self { self.buf.push(v); self }
    pub fn i8(&mut self, v: i8) -> &mut Self { self.buf.push(v as u8); self }
    pub fn u16(&mut self, v: u16) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i32(&mut self, v: i32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i64(&mut self, v: i64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn f32(&mut self, v: f32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn f64(&mut self, v: f64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn string(&mut self, s: &str) -> &mut Self {
        self.varint(s.len() as i32);
        self.buf.extend_from_slice(s.as_bytes()); self
    }
}

// ---------- пакеты ----------

#[derive(Debug, Clone, PartialEq)]
pub enum Packet {
    Handshake { protocol: i32, host: String, port: u16, next: i32 },
    StatusRequest,
    StatusResponse { json: String },
    Ping { payload: i64 },
    LoginStart { name: String },
    LoginSuccess { uuid: String, username: String },
    LoginDisconnect { reason: String },
    // play (clientbound)
    JoinGame { entity_id: i32, gamemode: u8, dimension: i32, difficulty: u8, max_players: u8, level_type: String, reduced_debug: bool },
    SpawnPosition { x: i32, y: i32, z: i32 },
    PlayerAbilities { flags: u8, fly_speed: f32, fov_modifier: f32 },
    PlayerPositionAndLook { x: f64, y: f64, z: f64, yaw: f32, pitch: f32, flags: u8, teleport_id: i32 },
    KeepAlive { id: i32 },
    Chat { message: String },
    TimeUpdate { world_age: i64, time_of_day: i64 },
    BlockChange { x: i32, y: i32, z: i32, block_state_id: i32 },
    Disconnect { reason: String },
    PluginMessage { channel: String, data: Vec<u8> },
    // play (serverbound, минимально)
    KeepAliveServerbound { id: i32 },
    ChatServerbound { message: String },
}

impl Packet {
    pub fn id(&self) -> i32 {
        match self {
            Packet::Handshake { .. } => 0x00,
            Packet::StatusRequest => 0x00,
            Packet::StatusResponse { .. } => 0x00,
            Packet::Ping { .. } => 0x01,
            Packet::LoginStart { .. } => 0x00,
            Packet::LoginSuccess { .. } => 0x02,
            Packet::LoginDisconnect { .. } => 0x00,
            Packet::JoinGame { .. } => 0x23,
            Packet::SpawnPosition { .. } => 0x46,
            Packet::PlayerAbilities { .. } => 0x2C,
            Packet::PlayerPositionAndLook { .. } => 0x2F,
            Packet::KeepAlive { .. } => 0x1F,
            Packet::Chat { .. } => 0x0F,
            Packet::TimeUpdate { .. } => 0x47,
            Packet::BlockChange { .. } => 0x0B,
            Packet::Disconnect { .. } => 0x1A,
            Packet::PluginMessage { .. } => 0x18,
            Packet::KeepAliveServerbound { .. } => 0x0B,
            Packet::ChatServerbound { .. } => 0x02,
        }
    }

    /// Кодирует тело пакета (без длины и ID).
    pub fn encode_body(&self) -> Vec<u8> {
        let mut w = Writer::new();
        match self {
            Packet::Handshake { protocol, host, port, next } => {
                w.varint(*protocol).string(host).u16(*port).varint(*next);
            }
            Packet::StatusRequest => {}
            Packet::StatusResponse { json } => { w.string(json); }
            Packet::Ping { payload } => { w.i64(*payload); }
            Packet::LoginStart { name } => { w.string(name); }
            Packet::LoginSuccess { uuid, username } => { w.string(uuid).string(username); }
            Packet::LoginDisconnect { reason } => { w.string(reason); }
            Packet::JoinGame { entity_id, gamemode, dimension, difficulty, max_players, level_type, reduced_debug } => {
                w.i32(*entity_id).u8(*gamemode).i32(*dimension).u8(*difficulty).u8(*max_players).string(level_type).bool(*reduced_debug);
            }
            Packet::SpawnPosition { x, y, z } => {
                // Position: ((x & 0x3FFFFFF) << 38) | ((y & 0xFFF) << 26) | (z & 0x3FFFFFF)
                let v: i64 = ((*x as i64 & 0x3FFFFFF) << 38) | ((*y as i64 & 0xFFF) << 26) | (*z as i64 & 0x3FFFFFF);
                w.i64(v);
            }
            Packet::PlayerAbilities { flags, fly_speed, fov_modifier } => {
                w.u8(*flags).f32(*fly_speed).f32(*fov_modifier);
            }
            Packet::PlayerPositionAndLook { x, y, z, yaw, pitch, flags, teleport_id } => {
                w.f64(*x).f64(*y).f64(*z).f32(*yaw).f32(*pitch).u8(*flags).varint(*teleport_id);
            }
            Packet::KeepAlive { id } => { w.varint(*id); }
            Packet::Chat { message } => { w.string(message); }
            Packet::TimeUpdate { world_age, time_of_day } => { w.i64(*world_age).i64(*time_of_day); }
            Packet::BlockChange { x, y, z, block_state_id } => {
                let v: i64 = ((*x as i64 & 0x3FFFFFF) << 38) | ((*y as i64 & 0xFFF) << 26) | (*z as i64 & 0x3FFFFFF);
                w.i64(v).varint(*block_state_id);
            }
            Packet::Disconnect { reason } => { w.string(reason); }
            Packet::PluginMessage { channel, data } => {
                w.string(channel);
                // payload is raw bytes (brand uses a String inside)
                w.buf.extend_from_slice(data);
            }
            Packet::KeepAliveServerbound { id } => { w.varint(*id); }
            Packet::ChatServerbound { message } => { w.string(message); }
        }
        w.buf
    }

    /// framed = VarInt(len) + VarInt(id) + body — как в сетевом потоке 1.12.2.
    pub fn encode_framed(&self) -> Vec<u8> {
        let body = self.encode_body();
        let id = self.id();
        let len = varint_len(id) + body.len();
        let mut out = Vec::with_capacity(varint_len(len as i32) + len);
        encode_varint(len as i32, &mut out);
        encode_varint(id, &mut out);
        out.extend_from_slice(&body);
        out
    }
}

/// Декодирует один framed-пакет. Возвращает (пакет, количество байт) —
/// состояние (`status`/`login`/`play`) передаёт вызывающий.
pub fn decode_framed(buf: &[u8], state: State) -> Result<(Packet, usize)> {
    let mut pos = 0;
    let len = decode_varint(buf, &mut pos)? as usize;
    if pos + len > buf.len() { return Err(ProtoError::Underflow { need: len, have: buf.len() - pos }); }
    let end = pos + len;
    let id = decode_varint(buf, &mut pos)?;
    let mut r = Reader { buf: &buf[pos..end], pos: 0 };
    let packet = match (state, id) {
        (State::Handshake, 0x00) => Packet::Handshake {
            protocol: r.varint()?, host: r.string()?, port: r.u16()?, next: r.varint()?,
        },
        (State::Status, 0x00) => Packet::StatusRequest,
        (State::Status, 0x01) => Packet::Ping { payload: r.i64()? },
        (State::Login, 0x00) => Packet::LoginStart { name: r.string()? },
        (State::Login, 0x02) => Packet::LoginSuccess { uuid: r.string()?, username: r.string()? },
        (State::Play, 0x0B) => Packet::KeepAliveServerbound { id: r.varint()? },
        (State::Play, 0x02) => Packet::ChatServerbound { message: r.string()? },
        // fallback: keepalive id встречается в старых местах как 0x0B
        (_, 0x0B) => Packet::KeepAliveServerbound { id: r.varint()? },
        _ => return Err(ProtoError::UnknownPacket(id)),
    };
    Ok((packet, end))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State { Handshake, Status, Login, Play }

// ---------- chunk data (1.12.2, global palette) ----------

/// Кодирует секцию чанка 16x16x16 в формат 1.12.2 (direct/global palette, bits_per_block=13).
/// `blocks`: 4096 значений (y*256 + z*16 + x) = blockId<<4 | meta.
/// Возвращает байты секции (без primary bit mask).
pub fn encode_chunk_section(blocks: &[u16; 4096]) -> Vec<u8> {
    let block_light = [0u8; 2048];
    let sky_light = [0xFFu8; 2048];
    encode_chunk_section_with_light(blocks, &block_light, &sky_light)
}

pub fn encode_chunk_section_with_light(blocks: &[u16; 4096], block_light: &[u8; 2048], sky_light: &[u8; 2048]) -> Vec<u8> {
    let mut out = Vec::new();
    let bits_per_block: u8 = 13;
    out.push(bits_per_block);
    // palette length = 0 (direct)
    encode_varint(0, &mut out);
    // data array: longs
    let entries_per_long = 64 / bits_per_block as usize; // 4
    let long_count = (4096 + entries_per_long - 1) / entries_per_long; // 1024
    encode_varint(long_count as i32, &mut out);
    let mask: u64 = (1u64 << bits_per_block) - 1;
    for i in 0..long_count {
        let mut v: u64 = 0;
        for j in 0..entries_per_long {
            let idx = i * entries_per_long + j;
            if idx >= 4096 { break; }
            let state = (blocks[idx] as u64) & mask;
            v |= state << (j * bits_per_block as usize);
        }
        out.extend_from_slice(&v.to_be_bytes());
    }
    // block light (4 bits per block) = 2048 bytes
    out.extend_from_slice(block_light);
    // sky light = 2048 bytes
    out.extend_from_slice(sky_light);
    out
}

/// Кодирует пакет ChunkData (play, clientbound, 0x20) для 1.12.2.
pub fn encode_chunk_data_packet(cx: i32, cz: i32, full: bool, sections: &[Option<[u16; 4096]>; 16], biomes: &[u8; 256]) -> Vec<u8> {
    let mut primary_mask: i32 = 0;
    let mut data: Vec<u8> = Vec::new();
    for (y, sec) in sections.iter().enumerate() {
        if let Some(blocks) = sec {
            primary_mask |= 1 << y;
            data.extend_from_slice(&encode_chunk_section(blocks));
        }
    }
    if full {
        data.extend_from_slice(biomes);
    }

    let mut body = Writer::new();
    body.i32(cx).i32(cz).bool(full);
    body.varint(primary_mask);
    body.varint(data.len() as i32);
    body.buf.extend_from_slice(&data);
    // number of block entities
    body.varint(0);
    // frame
    let id = 0x20i32;
    let len = varint_len(id) + body.buf.len();
    let mut out = Vec::with_capacity(varint_len(len as i32) + len);
    encode_varint(len as i32, &mut out);
    encode_varint(id, &mut out);
    out.extend_from_slice(&body.buf);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_bounds() {
        for v in [0, 1, 127, 128, 255, 300, i32::MAX, -1, i32::MIN] {
            let mut b = Vec::new(); encode_varint(v, &mut b);
            assert_eq!(b.len(), varint_len(v));
            let mut p = 0; assert_eq!(decode_varint(&b, &mut p).unwrap(), v);
            assert_eq!(p, b.len());
        }
    }

    #[test]
    fn handshake_roundtrip() {
        let p = Packet::Handshake { protocol: 340, host: "localhost".into(), port: 25565, next: 2 };
        let b = p.encode_framed();
        let (decoded, used) = decode_framed(&b, State::Handshake).unwrap();
        assert_eq!(decoded, p);
        assert_eq!(used, b.len());
    }

    #[test]
    fn chat_and_ping() {
        let p = Packet::ChatServerbound { message: "привет мир".into() };
        let b = p.encode_framed();
        assert_eq!(decode_framed(&b, State::Play).unwrap().0, p);
        let ping = Packet::Ping { payload: -12345 };
        let b = ping.encode_framed();
        assert_eq!(decode_framed(&b, State::Status).unwrap().0, ping);
    }

    #[test]
    fn chunk_data_packet_encodes() {
        let mut sections: [Option<[u16; 4096]>; 16] = std::array::from_fn(|_| None);
        let mut sec = [0u16; 4096];
        sec[0] = 1 << 4; // stone
        sections[0] = Some(sec);
        let pkt = encode_chunk_data_packet(3, -2, true, &sections, &[1u8; 256]);
        // проверим frame: id 0x20
        let mut pos = 0;
        let _len = decode_varint(&pkt, &mut pos).unwrap();
        let id = decode_varint(&pkt, &mut pos).unwrap();
        assert_eq!(id, 0x20);
        // chunkX, chunkZ
        let cx = i32::from_be_bytes(pkt[pos..pos+4].try_into().unwrap());
        let cz = i32::from_be_bytes(pkt[pos+4..pos+8].try_into().unwrap());
        assert_eq!(cx, 3);
        assert_eq!(cz, -2);
    }

    #[test]
    fn play_packets_encode() {
        // JoinGame
        let j = Packet::JoinGame {
            entity_id: 1, gamemode: 0, dimension: 0, difficulty: 1,
            max_players: 20, level_type: "default".into(), reduced_debug: false,
        };
        let b = j.encode_framed();
        // id должен быть 0x23
        let mut pos = 0; let _len = decode_varint(&b, &mut pos).unwrap();
        let id = decode_varint(&b, &mut pos).unwrap();
        assert_eq!(id, 0x23);

        // PlayerPositionAndLook
        let p = Packet::PlayerPositionAndLook {
            x: 0.0, y: 64.0, z: 0.0, yaw: 0.0, pitch: 0.0, flags: 0, teleport_id: 1,
        };
        let b = p.encode_framed();
        let mut pos = 0; let _len = decode_varint(&b, &mut pos).unwrap();
        let id = decode_varint(&b, &mut pos).unwrap();
        assert_eq!(id, 0x2F);

        // KeepAlive roundtrip
        let ka = Packet::KeepAliveServerbound { id: 42 };
        let b = ka.encode_framed();
        let (decoded, _) = decode_framed(&b, State::Play).unwrap();
        assert_eq!(decoded, ka);
    }
}
