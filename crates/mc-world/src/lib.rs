//! Anvil (`*.mca`) и `level.dat` для 1.12.2.
//!
//! Формат:区域文件时 4096 байт таблицы расположений + 4096 байт таймстемпов,
//! дальше секторы по 4096 байт. Чанк = 4-байтовая длина + байт сжатия + NBT.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use mc_core::{Chunk, Section, World};
use mc_nbt::{Compound, Nbt, NbtError};

const SECTOR: usize = 4096;
const HEADER: usize = SECTOR * 2;
const REGION_SIZE: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("nbt: {0}")]
    Nbt(#[from] NbtError),
    #[error("повреждённый чанк: {0}")]
    Corrupt(String),
    #[error("region-файл слишком мал: {0} байт")]
    ShortRegion(usize),
}

pub type Result<T> = std::result::Result<T, WorldError>;

// ----------转换 чанк ↔ NBT ----------

/// Собирает NBT-структуру чанка 1.12.2 из `Chunk`.
pub fn chunk_to_nbt(chunk: &Chunk) -> Nbt {
    let mut level = Compound::new();
    level.insert("xPos", Nbt::Int(chunk.x));
    level.insert("zPos", Nbt::Int(chunk.z));
    level.insert("LastUpdate", Nbt::Long(0));
    level.insert("InhabitedTime", Nbt::Long(chunk.inhabited_time as i64));
    level.insert("TerrainPopulated", Nbt::Byte(chunk.terrain_populated as i8));
    level.insert("LightPopulated", Nbt::Byte(0));
    level.insert("V", Nbt::Byte(1));

    let mut sections = Vec::new();
    for (y, section) in chunk.sections.iter().enumerate() {
        let Some(s) = section else { continue };
        let mut sec = Compound::new();
        sec.insert("Y", Nbt::Byte(y as i8));
        sec.insert("Blocks", Nbt::ByteArray(s.blocks.iter().map(|&b| b as i8).collect()));
        sec.insert("Data", Nbt::ByteArray(s.metadata.iter().map(|&b| b as i8).collect()));
        sec.insert("BlockLight", Nbt::ByteArray(s.block_light.iter().map(|&b| b as i8).collect()));
        if !s.add.iter().all(|&b| b == 0) {
            sec.insert("Add", Nbt::ByteArray(s.add.iter().map(|&b| b as i8).collect()));
        }
        if !s.sky_light.iter().all(|&b| b == 0) {
            sec.insert("SkyLight", Nbt::ByteArray(s.sky_light.iter().map(|&b| b as i8).collect()));
        }
        sections.push(Nbt::Compound(sec));
    }
    level.insert("Sections", Nbt::List(sections));
    level.insert("Biomes", Nbt::ByteArray(chunk.biomes.iter().map(|&b| b as i8).collect()));
    level.insert("HeightMap", Nbt::IntArray(chunk.heightmap.iter().map(|&h| h as i32).collect()));
    level.insert("Entities", Nbt::List(Vec::new()));
    level.insert("TileEntities", Nbt::List(Vec::new()));

    let mut root = Compound::new();
    root.insert("Level", Nbt::Compound(level));
    Nbt::Compound(root)
}

fn byte_array(v: Option<&Nbt>, len: usize, name: &str) -> Result<Vec<u8>> {
    match v {
        None => Ok(vec![0; len]),
        Some(Nbt::ByteArray(b)) if b.len() == len => Ok(b.iter().map(|&x| x as u8).collect()),
        Some(Nbt::IntArray(i)) if i.len() == len => Ok(i.iter().map(|&x| x as u8).collect()),
        Some(other) => Err(WorldError::Corrupt(format!("{name}: неверный массив ({:?})", other.tag_id()))),
    }
}

/// Разбирает NBT чанка 1.12.2.
pub fn nbt_to_chunk(root: &Nbt) -> Result<Chunk> {
    let level = root.as_compound().and_then(|c| c.get("Level")).and_then(Nbt::as_compound)
        .ok_or_else(|| WorldError::Corrupt("нет Level".into()))?;
    let x = level.get("xPos").and_then(Nbt::as_i32).unwrap_or(0);
    let z = level.get("zPos").and_then(Nbt::as_i32).unwrap_or(0);
    let mut chunk = Chunk::new(x, z);
    chunk.inhabited_time = level.get("InhabitedTime").and_then(Nbt::as_i64).unwrap_or(0) as u64;
    chunk.terrain_populated = level.get("TerrainPopulated").and_then(|_| {
        match level.get("TerrainPopulated") { Some(Nbt::Byte(b)) => Some(*b != 0), _ => None }
    }).unwrap_or(false);

    if let Some(sections) = level.get("Sections").and_then(Nbt::as_list) {
        for sec in sections {
            let Some(sec) = sec.as_compound() else { continue };
            let y = match sec.get("Y") { Some(Nbt::Byte(v)) => *v as i32, _ => continue };
            if !(0..16).contains(&y) { continue; }
            let mut s = Section::default();
            s.blocks.copy_from_slice(&byte_array(sec.get("Blocks"), 4096, "Blocks")?);
            s.metadata.copy_from_slice(&byte_array(sec.get("Data"), 2048, "Data")?);
            s.block_light.copy_from_slice(&byte_array(sec.get("BlockLight"), 2048, "BlockLight")?);
            s.add.copy_from_slice(&byte_array(sec.get("Add"), 2048, "Add")?);
            s.sky_light.copy_from_slice(&byte_array(sec.get("SkyLight"), 2048, "SkyLight")?);
            chunk.sections[y as usize] = Some(s);
        }
    }
    let biomes = byte_array(level.get("Biomes"), 256, "Biomes")?;
    chunk.biomes.copy_from_slice(&biomes);
    if let Some(Nbt::IntArray(hm)) = level.get("HeightMap") {
        if hm.len() == 256 {
            for (i, &h) in hm.iter().enumerate() { chunk.heightmap[i] = h as u8; }
        }
    } else { chunk.recalc_heightmap(); }
    Ok(chunk)
}

// ---------- RegionFile ----------

/// Один `r.x.z.mca`. Данные держатся в памяти и перезаписываются целиком —
/// просто и надёжно для серверного MVP.
pub struct RegionFile {
    path: PathBuf,
    pub rx: i32,
    pub rz: i32,
    data: Vec<u8>,
}

impl RegionFile {
    pub fn create(path: impl AsRef<Path>, rx: i32, rz: i32) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let data = if path.exists() {
            let mut buf = Vec::new();
            File::open(&path)?.read_to_end(&mut buf)?;
            if buf.len() < HEADER { return Err(WorldError::ShortRegion(buf.len())); }
            buf
        } else { vec![0u8; HEADER] };
        Ok(Self { path, rx, rz, data })
    }

    #[inline]
    fn index(cx: i32, cz: i32) -> usize {
        ((cx & 31) as usize) + ((cz & 31) as usize) * REGION_SIZE
    }

    fn location(&self, cx: i32, cz: i32) -> (usize, usize) {
        let i = Self::index(cx, cz) * 4;
        let v = u32::from_be_bytes([self.data[i], self.data[i+1], self.data[i+2], self.data[i+3]]);
        ((v >> 8) as usize, (v & 0xFF) as usize)
    }

    pub fn has_chunk(&self, cx: i32, cz: i32) -> bool { self.location(cx, cz).1 > 0 }

    pub fn read_chunk(&self, cx: i32, cz: i32) -> Result<Option<Nbt>> {
        let (sector, count) = self.location(cx, cz);
        if count == 0 || sector == 0 { return Ok(None); }
        let start = sector * SECTOR;
        if start + 4 > self.data.len() { return Err(WorldError::Corrupt("сектор вне файла".into())); }
        let len = u32::from_be_bytes(self.data[start..start+4].try_into().unwrap()) as usize;
        if len < 1 || start + 4 + len > self.data.len() {
            return Err(WorldError::Corrupt(format!("неверная длина чанка {len}")));
        }
        let compression = self.data[start + 4];
        let payload = &self.data[start + 5 .. start + 4 + len];
        let (_, root) = match compression {
            1 => mc_nbt::read_gzip(payload)?,
            2 => mc_nbt::read_zlib(payload)?,
            3 => mc_nbt::read_root(&mut &payload[..])?,
            other => return Err(WorldError::Corrupt(format!("тип сжатия {other}"))),
        };
        Ok(Some(root))
    }

    pub fn write_chunk(&mut self, cx: i32, cz: i32, root: &Nbt) -> Result<()> {
        let mut payload = mc_nbt::write_zlib("", root)?;
        let mut body = Vec::with_capacity(payload.len() + 5);
        let total = payload.len() + 1;
        body.extend_from_slice(&(total as u32).to_be_bytes());
        body.push(2); // zlib
        body.append(&mut payload);
        let needed = body.len().div_ceil(SECTOR);

        let (old_sector, old_count) = self.location(cx, cz);
        let mut target_sector;
        if old_count >= needed && old_sector > 0 {
            target_sector = old_sector;
        } else {
            // битая карта занятых секторов
            let mut used = vec![false; self.data.len().div_ceil(SECTOR).max(2)];
            used[0] = true; used[1] = true;
            for i in 0..1024 {
                let (s, c) = self.location_from(i);
                if s == 0 { continue; }
                for k in s..(s + c).min(used.len()) { used[k] = true; }
            }
            target_sector = 2;
            while target_sector + needed <= used.len() {
                if (target_sector..target_sector + needed).all(|k| !used[k]) { break; }
                target_sector += 1;
            }
            if target_sector + needed > used.len() {
                self.data.resize(HEADER + target_sector * SECTOR + needed * SECTOR, 0);
            }
        }
        let start = target_sector * SECTOR;
        if self.data.len() < start + needed * SECTOR {
            self.data.resize(start + needed * SECTOR, 0);
        }
        self.data[start..start + body.len()].copy_from_slice(&body);
        // если новое место короче старого — за нулить хвост
        if needed < old_count {
            for i in start + needed * SECTOR .. start + old_count * SECTOR {
                if i < self.data.len() { self.data[i] = 0; }
            }
        }
        let idx = Self::index(cx, cz) * 4;
        let loc = ((target_sector as u32) << 8) | (needed as u32);
        self.data[idx..idx+4].copy_from_slice(&loc.to_be_bytes());
        let ts = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default().as_secs() & 0xFFFF_FFFF) as u32;
        self.data[SECTOR + idx .. SECTOR + idx + 4].copy_from_slice(&ts.to_be_bytes());
        Ok(())
    }

    fn location_from(&self, i: usize) -> (usize, usize) {
        let i = i * 4;
        let v = u32::from_be_bytes([self.data[i], self.data[i+1], self.data[i+2], self.data[i+3]]);
        ((v >> 8) as usize, (v & 0xFF) as usize)
    }

    pub fn flush(&self) -> Result<()> {
        if let Some(parent) = self.path.parent() { fs::create_dir_all(parent)?; }
        let mut f = OpenOptions::new().create(true).write(true).truncate(true).open(&self.path)?;
        f.write_all(&self.data)?;
        f.sync_all()?;
        Ok(())
    }
}

// ---------- AnvilWorld ----------

/// Каталог мира: `region/r.x.z.mca`, `level.dat`.
pub struct AnvilWorld {
    pub dir: PathBuf,
    regions: HashMap<(i32, i32), RegionFile>,
}

impl AnvilWorld {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(dir.join("region"))?;
        Ok(Self { dir, regions: HashMap::new() })
    }

    fn region_path(&self, rx: i32, rz: i32) -> PathBuf {
        self.dir.join("region").join(format!("r.{rx}.{rz}.mca"))
    }

    fn region(&mut self, cx: i32, cz: i32) -> Result<&mut RegionFile> {
        let key = (cx >> 5, cz >> 5);
        if !self.regions.contains_key(&key) {
            let path = self.region_path(key.0, key.1);
            let r = RegionFile::create(path, key.0, key.1)?;
            self.regions.insert(key, r);
        }
        Ok(self.regions.get_mut(&key).unwrap())
    }

    pub fn load_chunk(&mut self, cx: i32, cz: i32) -> Result<Option<Chunk>> {
        match self.region(cx, cz)?.read_chunk(cx, cz)? {
            Some(root) => Ok(Some(nbt_to_chunk(&root)?)),
            None => Ok(None),
        }
    }

    pub fn save_chunk(&mut self, chunk: &Chunk) -> Result<()> {
        let root = chunk_to_nbt(chunk);
        self.region(chunk.x, chunk.z)?.write_chunk(chunk.x, chunk.z, &root)
    }

    pub fn save_world(&mut self, world: &World) -> Result<usize> {
        let count = world.chunks.len();
        for chunk in world.chunks.values() { self.save_chunk(chunk)?; }
        self.write_level_dat(world)?;
        self.flush()?;
        Ok(count)
    }

    pub fn load_into(&mut self, world: &mut World, radius: i32) -> Result<usize> {
        let mut n = 0;
        for cx in -radius..=radius {
            for cz in -radius..=radius {
                if let Some(chunk) = self.load_chunk(cx, cz)? { world.put_chunk(chunk); n += 1; }
            }
        }
        Ok(n)
    }

    pub fn write_level_dat(&mut self, world: &World) -> Result<()> {
        let mut data = Compound::new();
        data.insert("LevelName", Nbt::String(world.name.clone()));
        data.insert("Seed", Nbt::Long(world.seed as i64));
        data.insert("Time", Nbt::Long(world.time as i64));
        data.insert("LastPlayed", Nbt::Long(0));
        data.insert("Version", Nbt::Int(19133)); // 1.12.2 data version
        data.insert("initialized", Nbt::Byte(1));
        let mut root = Compound::new();
        root.insert("Data", Nbt::Compound(data));
        let bytes = mc_nbt::write_gzip("", &Nbt::Compound(root))?;
        fs::write(self.dir.join("level.dat"), bytes)?;
        Ok(())
    }

    pub fn read_level_dat(&self) -> Result<(String, u64, u64)> {
        let bytes = fs::read(self.dir.join("level.dat"))?;
        let (_, root) = mc_nbt::read_gzip(&bytes)?;
        let data = root.as_compound().and_then(|c| c.get("Data")).and_then(Nbt::as_compound)
            .ok_or_else(|| WorldError::Corrupt("нет Data в level.dat".into()))?;
        let name = data.get("LevelName").and_then(Nbt::as_str).unwrap_or("world").to_string();
        let seed = data.get("Seed").and_then(Nbt::as_i64).unwrap_or(0) as u64;
        let time = data.get("Time").and_then(Nbt::as_i64).unwrap_or(0) as u64;
        Ok((name, seed, time))
    }

    pub fn flush(&mut self) -> Result<()> {
        for r in self.regions.values() { r.flush()?; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::BlockState;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ferric-{name}-{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn chunk_nbt_roundtrip() {
        let mut c = Chunk::new(3, -2);
        c.set_state(1, 70, 2, BlockState::new(300, 7));
        c.set_state(2, 5, 3, BlockState::of(1));
        c.terrain_populated = true;
        c.inhabited_time = 1234;
        c.biomes[0] = 4;
        let nbt = chunk_to_nbt(&c);
        let back = nbt_to_chunk(&nbt).unwrap();
        assert_eq!(back.x, 3);
        assert_eq!(back.z, -2);
        assert_eq!(back.get_state(1, 70, 2), BlockState::new(300, 7));
        assert_eq!(back.get_state(2, 5, 3), BlockState::of(1));
        assert_eq!(back.biomes[0], 4);
        assert!(back.terrain_populated);
        assert_eq!(back.inhabited_time, 1234);
    }

    #[test]
    fn region_roundtrip() {
        let dir = temp_dir("region");
        let mut rf = RegionFile::create(dir.join("r.0.0.mca"), 0, 0).unwrap();
        let mut c = Chunk::new(0, 0);
        c.set_block(0, 64, 0, 57);
        rf.write_chunk(0, 0, &chunk_to_nbt(&c)).unwrap();
        // второй чанк, чтобы проверить таблицу секторов
        let mut c2 = Chunk::new(1, 1);
        c2.set_block(3, 12, 4, 2);
        rf.write_chunk(1, 1, &chunk_to_nbt(&c2)).unwrap();
        rf.flush().unwrap();

        let rf2 = RegionFile::create(dir.join("r.0.0.mca"), 0, 0).unwrap();
        assert!(rf2.has_chunk(0, 0));
        assert!(rf2.has_chunk(1, 1));
        assert_eq!(nbt_to_chunk(&rf2.read_chunk(0, 0).unwrap().unwrap()).unwrap().get_block(0, 64, 0), 57);
        assert_eq!(nbt_to_chunk(&rf2.read_chunk(1, 1).unwrap().unwrap()).unwrap().get_block(3, 12, 4), 2);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn anvil_world_roundtrip() {
        let dir = temp_dir("world");
        let mut w = World::new("тест", 777, 0);
        w.generate_chunk(0, 0);
        w.generate_chunk(-1, 0);
        let mut aw = AnvilWorld::open(&dir).unwrap();
        assert_eq!(aw.save_world(&w).unwrap(), 2);
        assert_eq!(aw.read_level_dat().unwrap().0, "тест");

        let mut w2 = World::new("new", 0, 0);
        let mut aw2 = AnvilWorld::open(&dir).unwrap();
        assert_eq!(aw2.load_into(&mut w2, 1).unwrap(), 2);
        assert_eq!(w2.block(0, 0, 0), 7);
        assert_ne!(w2.block(-1, 60, 1), 0);
        fs::remove_dir_all(dir).ok();
    }
}
