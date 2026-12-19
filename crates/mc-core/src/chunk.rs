//! Чанк 1.12.2: 16×256×16 блоков, 16 секций по 16³.
//! Хранилище побайтовое: ID (8 бит) + Add (4 бита), Metadata (4 бита),
//! SkyLight/BlockLight (по 4 бита).

use crate::block::BlockState;

pub const CHUNK_W: usize = 16;
pub const CHUNK_H: usize = 256;
pub const SECTION_H: usize = 16;
pub const SECTIONS: usize = CHUNK_H / SECTION_H;
pub const BLOCKS_PER_SECTION: usize = 4096;
pub const NIBBLES_PER_SECTION: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub blocks: [u8; BLOCKS_PER_SECTION],
    /// старшие 4 бита ID блока (для ID >= 256)
    pub add: [u8; NIBBLES_PER_SECTION],
    pub metadata: [u8; NIBBLES_PER_SECTION],
    pub block_light: [u8; NIBBLES_PER_SECTION],
    pub sky_light: [u8; NIBBLES_PER_SECTION],
}

impl Default for Section {
    fn default() -> Self {
        Self {
            blocks: [0; BLOCKS_PER_SECTION], add: [0; NIBBLES_PER_SECTION],
            metadata: [0; NIBBLES_PER_SECTION], block_light: [0; NIBBLES_PER_SECTION],
            sky_light: [0; NIBBLES_PER_SECTION],
        }
    }
}

impl Section {
    #[inline]
    pub fn index(x: u8, y: u8, z: u8) -> usize {
        ((y as usize & 15) << 8) | ((z as usize & 15) << 4) | (x as usize & 15)
    }
    #[inline]
    pub fn get_nibble(array: &[u8], index: usize) -> u8 {
        (array[index >> 1] >> ((index & 1) << 2)) & 0xF
    }
    #[inline]
    pub fn set_nibble(array: &mut [u8], index: usize, value: u8) {
        let shift = (index & 1) << 2;
        array[index >> 1] = (array[index >> 1] & !(0xF << shift)) | ((value & 0xF) << shift);
    }
    pub fn get_state(&self, x: u8, y: u8, z: u8) -> BlockState {
        let i = Self::index(x, y, z);
        let id = self.blocks[i] as u16 | ((Self::get_nibble(&self.add, i) as u16) << 8);
        BlockState { block: id, meta: Self::get_nibble(&self.metadata, i) }
    }
    pub fn set_state(&mut self, x: u8, y: u8, z: u8, state: BlockState) {
        let i = Self::index(x, y, z);
        self.blocks[i] = state.block as u8;
        Self::set_nibble(&mut self.add, i, (state.block >> 8) as u8);
        Self::set_nibble(&mut self.metadata, i, state.meta);
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|&b| b == 0)
            && self.add.iter().all(|&b| b == 0)
            && self.metadata.iter().all(|&b| b == 0)
    }
}

#[derive(Debug, Clone)]
pub struct Chunk {
    pub x: i32,
    pub z: i32,
    pub sections: Vec<Option<Section>>,
    pub biomes: [u8; 256],
    /// высота самой верхней непрозрачной кнопки по x,z
    pub heightmap: [u8; 256],
    pub terrain_populated: bool,
    pub inhabited_time: u64,
}

impl Chunk {
    pub fn new(x: i32, z: i32) -> Self {
        Self {
            x, z, sections: vec![None; SECTIONS], biomes: [1; 256], heightmap: [0; 256],
            terrain_populated: false, inhabited_time: 0,
        }
    }

    pub fn in_bounds(x: i32, y: i32, z: i32) -> bool {
        (0..CHUNK_W as i32).contains(&x) && (0..CHUNK_H as i32).contains(&y) && (0..CHUNK_W as i32).contains(&z)
    }

    pub fn section(&self, y: i32) -> Option<&Section> {
        self.sections.get((y >> 4) as usize)?.as_ref()
    }
    pub fn section_mut(&mut self, y: i32) -> &mut Section {
        let idx = (y >> 4) as usize;
        self.sections[idx].get_or_insert_with(Section::default)
    }
    pub fn section_or_default(&self, y: i32) -> Section {
        self.section(y).cloned().unwrap_or_default()
    }

    pub fn get_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        if !Self::in_bounds(x, y, z) { return BlockState::AIR; }
        self.section(y).map(|s| s.get_state(x as u8, y as u8, z as u8)).unwrap_or(BlockState::AIR)
    }
    pub fn set_state(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        if !Self::in_bounds(x, y, z) { return; }
        self.section_mut(y).set_state(x as u8, y as u8, z as u8, state);
        let h = self.heightmap[(z as usize * 16) + x as usize] as i32;
        if y > h && state.block != 0 { self.heightmap[(z as usize * 16) + x as usize] = y as u8; }
    }
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> u16 { self.get_state(x, y, z).block }
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, block: u16) {
        self.set_state(x, y, z, BlockState::of(block));
    }

    pub fn packed_sky_light(&self, y: i32) -> Option<&[u8]> {
        self.section(y).map(|s| s.sky_light.as_slice())
    }
    pub fn packed_block_light(&self, y: i32) -> Option<&[u8]> {
        self.section(y).map(|s| s.block_light.as_slice())
    }

    pub fn recalc_heightmap(&mut self) {
        for z in 0..16 {
            for x in 0..16 {
                let mut top = 0;
                for y in (0..256).rev() {
                    if self.get_block(x, y, z) != 0 { top = y as u8; break; }
                }
                self.heightmap[(z as usize * 16) + x as usize] = top;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nibble_roundtrip() {
        let mut a = [0u8; 4];
        for i in 0..8 { Section::set_nibble(&mut a, i, (i as u8 * 2 + 1) % 16); }
        for i in 0..8 { assert_eq!(Section::get_nibble(&a, i), (i as u8 * 2 + 1) % 16); }
    }

    #[test]
    fn section_state() {
        let mut s = Section::default();
        let st = BlockState::new(300, 7);
        s.set_state(3, 5, 9, st);
        assert_eq!(s.get_state(3, 5, 9), st);
        assert_eq!(s.blocks[Section::index(3, 5, 9)], 44);
        assert_eq!(Section::get_nibble(&s.add, Section::index(3, 5, 9)), 1);
    }

    #[test]
    fn chunk_sections_lazy() {
        let mut c = Chunk::new(0, 0);
        assert!(c.sections.iter().all(Option::is_none));
        c.set_block(4, 70, 4, 1);
        assert!(c.sections[4].is_some());
        assert_eq!(c.get_block(4, 70, 4), 1);
        assert_eq!(c.get_block(4, 10, 4), 0);
        assert_eq!(c.heightmap[4 * 16 + 4], 70);
    }
}
