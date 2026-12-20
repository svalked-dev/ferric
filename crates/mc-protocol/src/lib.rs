//! Минимальный протокол Minecraft 1.12.2 (protocol version 340).
//! VarInt, примитивы и часто используемые пакеты; телеметрия/шифрование — вне MVP.

#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("incomplete packet: need {need}, have {have}")]
    Underflow { need: usize, have: usize },
    #[error("varint too long")]
    VarIntTooLong,
    #[error("unknown packet id: {0}")]
    UnknownPacket(i32),
    #[error("string too long: {0}")]
    TooLong(usize),
    #[error("bad compression: {0}")]
    Compression(String),
}

pub type Result<T> = std::result::Result<T, ProtoError>;

use std::io::{Read, Write as IoWrite};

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
    pub fn i16(&mut self, v: i16) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i32(&mut self, v: i32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn i64(&mut self, v: i64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn f32(&mut self, v: f32) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn f64(&mut self, v: f64) -> &mut Self { self.buf.extend_from_slice(&v.to_be_bytes()); self }
    pub fn string(&mut self, s: &str) -> &mut Self {
        self.varint(s.len() as i32);
        self.buf.extend_from_slice(s.as_bytes()); self
    }
    pub fn uuid(&mut self, uuid: &str) -> &mut Self {
        let (msb, lsb) = uuid_to_longs(uuid);
        self.i64(msb).i64(lsb);
        self
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx" into (mostSigBits, leastSigBits).
pub fn uuid_to_longs(uuid: &str) -> (i64, i64) {
    let hex: String = uuid.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return (0, 0);
    }
    let msb = u64::from_str_radix(&hex[0..16], 16).unwrap_or(0) as i64;
    let lsb = u64::from_str_radix(&hex[16..32], 16).unwrap_or(0) as i64;
    (msb, lsb)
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
    ChangeGameState { reason: u8, value: f32 },
    PlayerPositionAndLook { x: f64, y: f64, z: f64, yaw: f32, pitch: f32, flags: u8, teleport_id: i32 },
    KeepAlive { id: i64 },
    Chat { message: String, position: u8 },
    TimeUpdate { world_age: i64, time_of_day: i64 },
    BlockChange { x: i32, y: i32, z: i32, block_state_id: i32 },
    Disconnect { reason: String },
    PluginMessage { channel: String, data: Vec<u8> },
    // play (serverbound, minimal)
    KeepAliveServerbound { id: i64 },
    ChatServerbound { message: String },
    // play (clientbound, multiplayer sync)
    SetCompression { threshold: i32 },
    PlayerListItemAdd { uuid: String, name: String, gamemode: i32, ping: i32 },
    PlayerListItemRemove { uuid: String },
    SpawnPlayer { entity_id: i32, uuid: String, x: f64, y: f64, z: f64, yaw: u8, pitch: u8 },
    EntityRelativeMove { entity_id: i32, dx: i16, dy: i16, dz: i16, on_ground: bool },
    EntityLookAndRelativeMove { entity_id: i32, dx: i16, dy: i16, dz: i16, yaw: u8, pitch: u8, on_ground: bool },
    EntityTeleport { entity_id: i32, x: f64, y: f64, z: f64, yaw: u8, pitch: u8, on_ground: bool },
    EntityLook { entity_id: i32, yaw: u8, pitch: u8, on_ground: bool },
    EntityHeadLook { entity_id: i32, yaw: u8 },
    DestroyEntities { entity_ids: Vec<i32> },
    UnloadChunk { chunk_x: i32, chunk_z: i32 },
    UpdateHealth { health: f32, food: i32, saturation: f32 },
    HeldItemChange { slot: u8 },
    SetSlot { window_id: u8, slot: i16, item_id: i16, count: u8, damage: i16 },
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
            Packet::ChangeGameState { .. } => 0x1E,
            Packet::PlayerPositionAndLook { .. } => 0x2F,
            Packet::KeepAlive { .. } => 0x1F,
            Packet::Chat { .. } => 0x0F,
            Packet::TimeUpdate { .. } => 0x47,
            Packet::BlockChange { .. } => 0x0B,
            Packet::Disconnect { .. } => 0x1A,
            Packet::PluginMessage { .. } => 0x18,
            Packet::KeepAliveServerbound { .. } => 0x0B,
            Packet::ChatServerbound { .. } => 0x02,
            Packet::SetCompression { .. } => 0x03,
            Packet::PlayerListItemAdd { .. } => 0x2E,
            Packet::PlayerListItemRemove { .. } => 0x2E,
            Packet::SpawnPlayer { .. } => 0x05,
            Packet::EntityRelativeMove { .. } => 0x26,
            Packet::EntityLookAndRelativeMove { .. } => 0x27,
            Packet::EntityTeleport { .. } => 0x4C,
            Packet::EntityLook { .. } => 0x28,
            Packet::EntityHeadLook { .. } => 0x36,
            Packet::DestroyEntities { .. } => 0x32,
            Packet::UnloadChunk { .. } => 0x1D,
            Packet::UpdateHealth { .. } => 0x41,
            Packet::HeldItemChange { .. } => 0x3A,
            Packet::SetSlot { .. } => 0x16,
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
            Packet::ChangeGameState { reason, value } => {
                w.u8(*reason).f32(*value);
            }
            Packet::PlayerPositionAndLook { x, y, z, yaw, pitch, flags, teleport_id } => {
                w.f64(*x).f64(*y).f64(*z).f32(*yaw).f32(*pitch).u8(*flags).varint(*teleport_id);
            }
            Packet::KeepAlive { id } => { w.i64(*id); }
            Packet::Chat { message, position } => { w.string(message).u8(*position); }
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
            Packet::KeepAliveServerbound { id } => { w.i64(*id); }
            Packet::ChatServerbound { message } => { w.string(message); }
            Packet::SetCompression { threshold } => { w.varint(*threshold); }
            Packet::PlayerListItemAdd { uuid, name, gamemode, ping } => {
                w.varint(0); // action: add player
                w.varint(1); // count
                w.uuid(uuid);
                w.string(name);
                w.varint(0); // properties count
                w.varint(*gamemode);
                w.varint(*ping);
                w.bool(false); // no display name
            }
            Packet::PlayerListItemRemove { uuid } => {
                w.varint(4); // action: remove player
                w.varint(1);
                w.uuid(uuid);
            }
            Packet::SpawnPlayer { entity_id, uuid, x, y, z, yaw, pitch } => {
                w.varint(*entity_id);
                w.uuid(uuid);
                w.f64(*x).f64(*y).f64(*z);
                w.u8(*yaw).u8(*pitch);
                // entity metadata terminator (1.12.2)
                w.u8(0xFF);
            }
            Packet::EntityRelativeMove { entity_id, dx, dy, dz, on_ground } => {
                w.varint(*entity_id);
                w.i16(*dx).i16(*dy).i16(*dz);
                w.bool(*on_ground);
            }
            Packet::EntityLookAndRelativeMove { entity_id, dx, dy, dz, yaw, pitch, on_ground } => {
                w.varint(*entity_id);
                w.i16(*dx).i16(*dy).i16(*dz);
                w.u8(*yaw).u8(*pitch);
                w.bool(*on_ground);
            }
            Packet::EntityTeleport { entity_id, x, y, z, yaw, pitch, on_ground } => {
                w.varint(*entity_id);
                w.f64(*x).f64(*y).f64(*z);
                w.u8(*yaw).u8(*pitch);
                w.bool(*on_ground);
            }
            Packet::EntityLook { entity_id, yaw, pitch, on_ground } => {
                w.varint(*entity_id);
                w.u8(*yaw).u8(*pitch);
                w.bool(*on_ground);
            }
            Packet::EntityHeadLook { entity_id, yaw } => {
                w.varint(*entity_id);
                w.u8(*yaw);
            }
            Packet::DestroyEntities { entity_ids } => {
                w.varint(entity_ids.len() as i32);
                for id in entity_ids { w.varint(*id); }
            }
            Packet::UnloadChunk { chunk_x, chunk_z } => {
                w.i32(*chunk_x).i32(*chunk_z);
            }
            Packet::UpdateHealth { health, food, saturation } => {
                w.f32(*health).varint(*food).f32(*saturation);
            }
            Packet::HeldItemChange { slot } => {
                w.u8(*slot);
            }
            Packet::SetSlot { window_id, slot, item_id, count, damage } => {
                w.u8(*window_id);
                w.i16(*slot);
                w.i16(*item_id);
                if *item_id >= 0 {
                    w.u8(*count);
                    w.i16(*damage);
                    // no NBT
                    w.u8(0);
                }
            }
        }
        w.buf
    }

    /// framed = VarInt(len) + VarInt(id) + body (no compression).
    pub fn encode_framed(&self) -> Vec<u8> {
        let body = self.encode_body();
        let id = self.id();
        encode_frame_uncompressed(id, &body)
    }

    /// framed with 1.12.2 compression framing.
    pub fn encode_framed_compressed(&self, threshold: i32) -> Vec<u8> {
        let body = self.encode_body();
        let id = self.id();
        encode_frame_compressed(id, &body, threshold)
    }
}

fn encode_frame_uncompressed(id: i32, body: &[u8]) -> Vec<u8> {
    let len = varint_len(id) + body.len();
    let mut out = Vec::with_capacity(varint_len(len as i32) + len);
    encode_varint(len as i32, &mut out);
    encode_varint(id, &mut out);
    out.extend_from_slice(body);
    out
}

/// 1.12.2 compressed frame:
/// [VarInt PacketLength] [VarInt DataLength] [Data]
/// DataLength == 0 => Data is uncompressed (id+body), used when uncompressed size < threshold.
/// DataLength > 0  => uncompressed size (>= threshold), Data is zlib-compressed (id+body).
fn encode_frame_compressed(id: i32, body: &[u8], threshold: i32) -> Vec<u8> {
    let mut inner = Vec::with_capacity(varint_len(id) + body.len());
    encode_varint(id, &mut inner);
    inner.extend_from_slice(body);

    let (data_length, data) = if inner.len() >= threshold as usize {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        // zlib compress; on failure fall back to uncompressed (should not happen)
        if enc.write_all(&inner).is_ok() {
            let compressed = enc.finish().unwrap_or_else(|_| inner.clone());
            (inner.len() as i32, compressed)
        } else {
            (0i32, inner)
        }
    } else {
        (0i32, inner)
    };

    let payload_len = varint_len(data_length) + data.len();
    let mut out = Vec::with_capacity(varint_len(payload_len as i32) + payload_len);
    encode_varint(payload_len as i32, &mut out);
    encode_varint(data_length, &mut out);
    out.extend_from_slice(&data);
    out
}

/// Decodes one framed packet (no compression). Returns (packet, bytes_consumed).
pub fn decode_framed(buf: &[u8], state: State) -> Result<(Packet, usize)> {
    decode_framed_with_compression(buf, state, None)
}

/// Decodes one framed packet. `threshold` is Some when compression is enabled.
pub fn decode_framed_with_compression(buf: &[u8], state: State, threshold: Option<i32>) -> Result<(Packet, usize)> {
    let (id, body, consumed) = decode_frame_parts(buf, threshold)?;
    let mut r = Reader { buf: &body, pos: 0 };
    let packet = match (state, id) {
        (State::Handshake, 0x00) => Packet::Handshake {
            protocol: r.varint()?, host: r.string()?, port: r.u16()?, next: r.varint()?,
        },
        (State::Status, 0x00) => Packet::StatusRequest,
        (State::Status, 0x01) => Packet::Ping { payload: r.i64()? },
        (State::Login, 0x00) => Packet::LoginStart { name: r.string()? },
        (State::Login, 0x02) => Packet::LoginSuccess { uuid: r.string()?, username: r.string()? },
        (State::Play, 0x0B) => Packet::KeepAliveServerbound { id: r.i64()? },
        (State::Play, 0x02) => Packet::ChatServerbound { message: r.string()? },
        (_, 0x0B) => Packet::KeepAliveServerbound { id: r.i64()? },
        _ => return Err(ProtoError::UnknownPacket(id)),
    };
    let _ = r; // body may have extra fields for known packets we don't fully parse
    Ok((packet, consumed))
}

/// Extracts (packet_id, body_bytes, total_frame_bytes_consumed) from a framed packet.
pub fn decode_frame_parts(buf: &[u8], threshold: Option<i32>) -> Result<(i32, Vec<u8>, usize)> {
    let mut pos = 0;
    let len = decode_varint(buf, &mut pos)? as usize;
    if pos + len > buf.len() { return Err(ProtoError::Underflow { need: len, have: buf.len() - pos }); }
    let end = pos + len;

    let (id, body) = if let Some(th) = threshold {
        let data_length = decode_varint(buf, &mut pos)? as usize;
        if data_length == 0 {
            // uncompressed: remaining bytes are (id + body)
            let id = decode_varint(buf, &mut pos)?;
            let body = buf[pos..end].to_vec();
            (id, body)
        } else {
            if (data_length as i32) < th {
                return Err(ProtoError::Compression(format!(
                    "compressed packet below threshold: {data_length} < {th}"
                )));
            }
            if data_length > 0x20_0000 {
                return Err(ProtoError::Compression(format!("compressed packet too large: {data_length}")));
            }
            let mut dec = flate2::read::ZlibDecoder::new(&buf[pos..end]);
            let mut decompressed = Vec::with_capacity(data_length);
            dec.read_to_end(&mut decompressed).map_err(|e| ProtoError::Compression(e.to_string()))?;
            if decompressed.len() != data_length {
                return Err(ProtoError::Compression(format!(
                    "decompressed size mismatch: got {}, expected {}",
                    decompressed.len(), data_length
                )));
            }
            let mut p = 0usize;
            let id = decode_varint(&decompressed, &mut p)?;
            (id, decompressed[p..].to_vec())
        }
    } else {
        let id = decode_varint(buf, &mut pos)?;
        (id, buf[pos..end].to_vec())
    };
    Ok((id, body, end))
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
    let bits_per_block: usize = 13;
    out.push(bits_per_block as u8);
    // palette length = 0 (direct/global palette)
    encode_varint(0, &mut out);

    // 1.12.2 BitArray: dense packing, values may cross long boundaries.
    let total_bits = 4096 * bits_per_block;
    let long_count = total_bits.div_ceil(64);
    encode_varint(long_count as i32, &mut out);
    let mut data = vec![0u64; long_count];
    let mask: u64 = (1u64 << bits_per_block) - 1;
    for (idx, &block) in blocks.iter().enumerate().take(4096) {
        let value = (block as u64) & mask;
        let bit_index = idx * bits_per_block;
        let start_long = bit_index / 64;
        let end_long = ((idx + 1) * bits_per_block - 1) / 64;
        let bit_offset = bit_index % 64;
        data[start_long] |= value << bit_offset;
        if start_long != end_long {
            let written = 64 - bit_offset;
            data[end_long] |= value >> written;
        }
    }
    for v in data {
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
    fn compression_frame_roundtrip_uncompressed_below_threshold() {
        // small payload: len(id+body) < threshold => DataLength = 0
        let pkt = Packet::ChatServerbound { message: "hi".into() };
        let threshold = 256;
        let framed = pkt.encode_framed_compressed(threshold);
        let (id, _body, consumed) = decode_frame_parts(&framed, Some(threshold)).unwrap();
        assert_eq!(consumed, framed.len());
        assert_eq!(id, pkt.id());
        let (decoded, _) = decode_framed_with_compression(&framed, State::Play, Some(threshold)).unwrap();
        assert_eq!(decoded, pkt);
        // verify DataLength was 0 (uncompressed path)
        let mut pos = 0;
        let _packet_len = decode_varint(&framed, &mut pos).unwrap();
        let data_len = decode_varint(&framed, &mut pos).unwrap();
        assert_eq!(data_len, 0);
    }

    #[test]
    fn compression_frame_roundtrip_compressed_at_threshold() {
        // payload >= threshold => DataLength = uncompressed size, data is zlib-compressed
        let threshold = 8;
        let msg = "x".repeat(64);
        let pkt = Packet::ChatServerbound { message: msg.clone() };
        let framed = pkt.encode_framed_compressed(threshold);
        let (id, _body, consumed) = decode_frame_parts(&framed, Some(threshold)).unwrap();
        assert_eq!(consumed, framed.len());
        assert_eq!(id, pkt.id());
        let (decoded, _) = decode_framed_with_compression(&framed, State::Play, Some(threshold)).unwrap();
        assert_eq!(decoded, pkt);

        let mut pos = 0;
        let _packet_len = decode_varint(&framed, &mut pos).unwrap();
        let data_len = decode_varint(&framed, &mut pos).unwrap();
        let inner_len = varint_len(pkt.id()) + pkt.encode_body().len();
        assert_eq!(data_len as usize, inner_len);
        assert!(inner_len >= threshold as usize);
    }

    #[test]
    fn compression_threshold_boundary() {
        // Build a packet whose (id+body) is exactly threshold-1 and threshold.
        let threshold = 16;
        // Find a message length that gives exact inner size.
        // inner = varint(id=0x02) + varint(string_len) + string_bytes
        // id varint is 1 byte. For small strings, string_len varint is 1 byte.
        // inner = 1 + 1 + n
        let below_n = (threshold as usize) - 1 - 1 - 1; // threshold-1
        let at_n = below_n + 1; // threshold
        let pkt_below = Packet::ChatServerbound { message: "a".repeat(below_n) };
        let pkt_at = Packet::ChatServerbound { message: "a".repeat(at_n) };

        let inner_below = varint_len(pkt_below.id()) + pkt_below.encode_body().len();
        let inner_at = varint_len(pkt_at.id()) + pkt_at.encode_body().len();
        assert_eq!(inner_below, (threshold as usize) - 1);
        assert_eq!(inner_at, threshold as usize);

        let framed_below = pkt_below.encode_framed_compressed(threshold);
        let mut pos = 0;
        let _pl = decode_varint(&framed_below, &mut pos).unwrap();
        let dl = decode_varint(&framed_below, &mut pos).unwrap();
        assert_eq!(dl, 0, "below threshold must not be compressed");

        let framed_at = pkt_at.encode_framed_compressed(threshold);
        let mut pos = 0;
        let _pl = decode_varint(&framed_at, &mut pos).unwrap();
        let dl = decode_varint(&framed_at, &mut pos).unwrap();
        assert_eq!(dl as usize, inner_at, "at threshold must be compressed");

        // both must decode
        let (d1, _) = decode_framed_with_compression(&framed_below, State::Play, Some(threshold)).unwrap();
        let (d2, _) = decode_framed_with_compression(&framed_at, State::Play, Some(threshold)).unwrap();
        assert_eq!(d1, pkt_below);
        assert_eq!(d2, pkt_at);
    }

    #[test]
    fn set_compression_packet_encodes() {
        let pkt = Packet::SetCompression { threshold: 256 };
        let framed = pkt.encode_framed();
        let mut pos = 0;
        let _len = decode_varint(&framed, &mut pos).unwrap();
        let id = decode_varint(&framed, &mut pos).unwrap();
        assert_eq!(id, 0x03);
        let threshold = decode_varint(&framed, &mut pos).unwrap();
        assert_eq!(threshold, 256);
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
