//! NBT (Named Binary Tag) — бинарный формат Minecraft, big-endian.
//!
//! Поддерживаются все теги, используемые в 1.12.2 (0..=11) и LongArray (12),
//! а также обёртки gzip/zlib, которыми кодируются чанки и файлы уровня.

use std::io::{Read, Write};

pub mod compound;
pub use compound::Compound;

#[derive(Debug, thiserror::Error)]
pub enum NbtError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("неизвестный тип тега: {0}")]
    UnknownTag(u8),
    #[error("неверный тип списка: ожидался {expected}, получен {got}")]
    WrongListType { expected: u8, got: u8 },
    #[error("неверный формат строки (длина {0})")]
    BadStringLength(u16),
    #[error("слишком длинная строка/массив: {0}")]
    TooLarge(i32),
    #[error("корневой тег должен быть Compound, получен {0}")]
    RootNotCompound(u8),
}

pub type Result<T> = std::result::Result<T, NbtError>;

/// Идентификаторы тегов NBT (совпадают с 1.12.2).
pub mod tag {
    pub const END: u8 = 0;
    pub const BYTE: u8 = 1;
    pub const SHORT: u8 = 2;
    pub const INT: u8 = 3;
    pub const LONG: u8 = 4;
    pub const FLOAT: u8 = 5;
    pub const DOUBLE: u8 = 6;
    pub const BYTE_ARRAY: u8 = 7;
    pub const STRING: u8 = 8;
    pub const LIST: u8 = 9;
    pub const COMPOUND: u8 = 10;
    pub const INT_ARRAY: u8 = 11;
    pub const LONG_ARRAY: u8 = 12;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Nbt {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<Nbt>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn tag_id(&self) -> u8 {
        match self {
            Nbt::End => tag::END,
            Nbt::Byte(_) => tag::BYTE,
            Nbt::Short(_) => tag::SHORT,
            Nbt::Int(_) => tag::INT,
            Nbt::Long(_) => tag::LONG,
            Nbt::Float(_) => tag::FLOAT,
            Nbt::Double(_) => tag::DOUBLE,
            Nbt::ByteArray(_) => tag::BYTE_ARRAY,
            Nbt::String(_) => tag::STRING,
            Nbt::List(_) => tag::LIST,
            Nbt::Compound(_) => tag::COMPOUND,
            Nbt::IntArray(_) => tag::INT_ARRAY,
            Nbt::LongArray(_) => tag::LONG_ARRAY,
        }
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        match self { Nbt::Compound(c) => Some(c), _ => None }
    }
    pub fn as_compound_mut(&mut self) -> Option<&mut Compound> {
        match self { Nbt::Compound(c) => Some(c), _ => None }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self { Nbt::String(s) => Some(s), _ => None }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self { Nbt::Int(v) => Some(*v), _ => None }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self { Nbt::Long(v) => Some(*v), _ => None }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self { Nbt::Double(v) => Some(*v), Nbt::Float(v) => Some(*v as f64), _ => None }
    }
    pub fn as_list(&self) -> Option<&[Nbt]> {
        match self { Nbt::List(v) => Some(v), _ => None }
    }
    pub fn as_byte_array(&self) -> Option<&[i8]> {
        match self { Nbt::ByteArray(v) => Some(v), _ => None }
    }
    pub fn as_int_array(&self) -> Option<&[i32]> {
        match self { Nbt::IntArray(v) => Some(v), _ => None }
    }

    /// Читает полезную нагрузку тега (без байта типа).
    pub fn read_payload(tag: u8, r: &mut impl Read) -> Result<Nbt> {
        Ok(match tag {
            tag::END => Nbt::End,
            tag::BYTE => Nbt::Byte(read_i8(r)?),
            tag::SHORT => Nbt::Short(read_i16(r)?),
            tag::INT => Nbt::Int(read_i32(r)?),
            tag::LONG => Nbt::Long(read_i64(r)?),
            tag::FLOAT => Nbt::Float(f32::from_bits(read_u32(r)?)),
            tag::DOUBLE => Nbt::Double(f64::from_bits(read_u64(r)?)),
            tag::BYTE_ARRAY => {
                let len = checked_len(read_i32(r)?)?;
                let mut buf = vec![0i8; len];
                for b in &mut buf { *b = read_i8(r)?; }
                Nbt::ByteArray(buf)
            }
            tag::STRING => Nbt::String(read_string(r)?),
            tag::LIST => {
                let elem_tag = read_u8(r)?;
                let len = checked_len(read_i32(r)?)?;
                let mut items = Vec::with_capacity(len);
                for _ in 0..len { items.push(Nbt::read_payload(elem_tag, r)?); }
                Nbt::List(items)
            }
            tag::COMPOUND => {
                let mut entries = Vec::new();
                loop {
                    let child_tag = read_u8(r)?;
                    if child_tag == tag::END { break; }
                    let name = read_string(r)?;
                    let value = Nbt::read_payload(child_tag, r)?;
                    entries.push((name, value));
                }
                Nbt::Compound(Compound::from_entries(entries))
            }
            tag::INT_ARRAY => {
                let len = checked_len(read_i32(r)?)?;
                let mut buf = Vec::with_capacity(len);
                for _ in 0..len { buf.push(read_i32(r)?); }
                Nbt::IntArray(buf)
            }
            tag::LONG_ARRAY => {
                let len = checked_len(read_i32(r)?)?;
                let mut buf = Vec::with_capacity(len);
                for _ in 0..len { buf.push(read_i64(r)?); }
                Nbt::LongArray(buf)
            }
            other => return Err(NbtError::UnknownTag(other)),
        })
    }

    /// Пишет полезную нагрузку (без байта типа; для End ничего).
    pub fn write_payload(&self, w: &mut impl Write) -> Result<()> {
        match self {
            Nbt::End => {}
            Nbt::Byte(v) => w.write_all(&v.to_be_bytes())?,
            Nbt::Short(v) => w.write_all(&v.to_be_bytes())?,
            Nbt::Int(v) => w.write_all(&v.to_be_bytes())?,
            Nbt::Long(v) => w.write_all(&v.to_be_bytes())?,
            Nbt::Float(v) => w.write_all(&v.to_bits().to_be_bytes())?,
            Nbt::Double(v) => w.write_all(&v.to_bits().to_be_bytes())?,
            Nbt::ByteArray(v) => {
                write_i32(w, v.len() as i32)?;
                for b in v { w.write_all(&b.to_be_bytes())?; }
            }
            Nbt::String(s) => write_string(w, s)?,
            Nbt::List(items) => {
                let elem_tag = items.first().map(|v| v.tag_id()).unwrap_or(tag::END);
                w.write_all(&[elem_tag])?;
                write_i32(w, items.len() as i32)?;
                for item in items {
                    if item.tag_id() != elem_tag {
                        return Err(NbtError::WrongListType { expected: elem_tag, got: item.tag_id() });
                    }
                    item.write_payload(w)?;
                }
            }
            Nbt::Compound(c) => {
                for (name, value) in c.iter() {
                    w.write_all(&[value.tag_id()])?;
                    write_string(w, name)?;
                    value.write_payload(w)?;
                }
                w.write_all(&[tag::END])?;
            }
            Nbt::IntArray(v) => {
                write_i32(w, v.len() as i32)?;
                for x in v { w.write_all(&x.to_be_bytes())?; }
            }
            Nbt::LongArray(v) => {
                write_i32(w, v.len() as i32)?;
                for x in v { w.write_all(&x.to_be_bytes())?; }
            }
        }
        Ok(())
    }
}

/// Читает корневой тег: байт типа, имя, полезная нагрузка.
pub fn read_root(r: &mut impl Read) -> Result<(String, Nbt)> {
    let tag = read_u8(r)?;
    if tag != tag::COMPOUND { return Err(NbtError::RootNotCompound(tag)); }
    let name = read_string(r)?;
    let root = Nbt::read_payload(tag, r)?;
    Ok((name, root))
}

/// Пишет корневой тег с именем (обычно "" у чанков).
pub fn write_root(name: &str, root: &Nbt, w: &mut impl Write) -> Result<()> {
    w.write_all(&[root.tag_id()])?;
    write_string(w, name)?;
    root.write_payload(w)
}

// --- обёртки сжатия ---

pub fn read_gzip(data: &[u8]) -> Result<(String, Nbt)> {
    let mut dec = flate2::read::GzDecoder::new(data);
    read_root(&mut dec)
}
pub fn read_zlib(data: &[u8]) -> Result<(String, Nbt)> {
    let mut dec = flate2::read::ZlibDecoder::new(data);
    read_root(&mut dec)
}
/// Авто-определение gzip / zlib / raw по первым байтам.
pub fn read_compressed(data: &[u8]) -> Result<(String, Nbt)> {
    if data.starts_with(&[0x1f, 0x8b]) { read_gzip(data) }
    else if data.starts_with(&[0x78]) { read_zlib(data) }
    else { read_root(&mut &data[..]) }
}
pub fn write_gzip(name: &str, root: &Nbt) -> Result<Vec<u8>> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    write_root(name, root, &mut enc)?;
    Ok(enc.finish()?)
}
pub fn write_zlib(name: &str, root: &Nbt) -> Result<Vec<u8>> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    write_root(name, root, &mut enc)?;
    Ok(enc.finish()?)
}

// --- примитивы ---

fn read_u8(r: &mut impl Read) -> Result<u8> {
    let mut b = [0u8; 1]; r.read_exact(&mut b)?; Ok(b[0])
}
fn read_i8(r: &mut impl Read) -> Result<i8> { Ok(read_u8(r)? as i8) }
fn read_i16(r: &mut impl Read) -> Result<i16> {
    let mut b = [0u8; 2]; r.read_exact(&mut b)?; Ok(i16::from_be_bytes(b))
}
fn read_u32(r: &mut impl Read) -> Result<u32> {
    let mut b = [0u8; 4]; r.read_exact(&mut b)?; Ok(u32::from_be_bytes(b))
}
fn read_i32(r: &mut impl Read) -> Result<i32> { Ok(read_u32(r)? as i32) }
fn read_u64(r: &mut impl Read) -> Result<u64> {
    let mut b = [0u8; 8]; r.read_exact(&mut b)?; Ok(u64::from_be_bytes(b))
}
fn read_i64(r: &mut impl Read) -> Result<i64> { Ok(read_u64(r)? as i64) }
fn write_i32(w: &mut impl Write, v: i32) -> Result<()> { Ok(w.write_all(&v.to_be_bytes())?) }

fn read_string(r: &mut impl Read) -> Result<String> {
    let len = read_u16(r)?;
    if len == 0 { return Ok(String::new()); }
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    // modified UTF-8 в NBT на практике совпадает с UTF-8 для ASCII/обычного текста.
    Ok(String::from_utf8_lossy(&buf).into_owned())
}
fn read_u16(r: &mut impl Read) -> Result<u16> {
    let mut b = [0u8; 2]; r.read_exact(&mut b)?; Ok(u16::from_be_bytes(b))
}
fn write_string(w: &mut impl Write, s: &str) -> Result<()> {
    let bytes = s.as_bytes();
    if bytes.len() > u16::MAX as usize { return Err(NbtError::TooLarge(bytes.len() as i32)); }
    w.write_all(&(bytes.len() as u16).to_be_bytes())?;
    w.write_all(bytes)?;
    Ok(())
}
fn checked_len(len: i32) -> Result<usize> {
    if len < 0 { return Err(NbtError::TooLarge(len)); }
    Ok(len as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Nbt {
        let mut c = Compound::new();
        c.insert("byte", Nbt::Byte(-7));
        c.insert("int", Nbt::Int(123456));
        c.insert("long", Nbt::Long(9_000_000_000));
        c.insert("float", Nbt::Float(1.5));
        c.insert("double", Nbt::Double(-2.25));
        c.insert("str", Nbt::String("привет".into()));
        c.insert("bytes", Nbt::ByteArray(vec![1, -2, 3]));
        c.insert("ints", Nbt::IntArray(vec![10, 20, 30]));
        c.insert("list", Nbt::List(vec![Nbt::String("a".into()), Nbt::String("b".into())]));
        let mut inner = Compound::new();
        inner.insert("x", Nbt::Int(4));
        c.insert("inner", Nbt::Compound(inner));
        Nbt::Compound(c)
    }

    #[test]
    fn roundtrip_raw() {
        let root = sample();
        let mut buf = Vec::new();
        write_root("", &root, &mut buf).unwrap();
        let (name, decoded) = read_root(&mut &buf[..]).unwrap();
        assert_eq!(name, "");
        assert_eq!(decoded, root);
    }

    #[test]
    fn roundtrip_gzip_zlib() {
        let root = sample();
        let gz = write_gzip("root", &root).unwrap();
        assert_eq!(read_gzip(&gz).unwrap().1, root);
        assert_eq!(read_compressed(&gz).unwrap().1, root);
        let zl = write_zlib("root", &root).unwrap();
        assert_eq!(read_zlib(&zl).unwrap().1, root);
        assert_eq!(read_compressed(&zl).unwrap().1, root);
    }

    #[test]
    fn compound_lookup() {
        let root = sample();
        let c = root.as_compound().unwrap();
        assert_eq!(c.get("int").unwrap().as_i32(), Some(123456));
        assert_eq!(c.get("str").unwrap().as_str(), Some("привет"));
        assert!(c.get("нет").is_none());
    }
}
