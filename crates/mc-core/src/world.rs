//! Мир 1.12.2: чанки, сущности, время, процедурная генерация.

use std::collections::HashMap;
use crate::block::BlockState;
use crate::chunk::Chunk;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64, pub y: f64, pub z: f64,
}
impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }
    pub fn distance_sq(self, other: Self) -> f64 {
        let dx = self.x - other.x; let dy = self.y - other.y; let dz = self.z - other.z;
        dx * dx + dy * dy + dz * dz
    }
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub id: i32,
    pub kind: String,
    pub pos: Vec3,
    pub motion: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub health: f32,
    pub dead: bool,
}
impl Entity {
    pub fn new(id: i32, kind: impl Into<String>, pos: Vec3) -> Self {
        Self { id, kind: kind.into(), pos, motion: Vec3::new(0.0, 0.0, 0.0), yaw: 0.0, pitch: 0.0,
               on_ground: false, health: 20.0, dead: false }
    }
    pub fn tick(&mut self) {
        if !self.on_ground { self.motion.y -= 0.08; }
        self.pos.x += self.motion.x;
        self.pos.y += self.motion.y;
        self.pos.z += self.motion.z;
        if self.pos.y < 0.0 { self.pos.y = 0.0; self.motion.y = 0.0; self.on_ground = true; }
    }
}

#[derive(Debug, Clone)]
pub struct World {
    pub name: String,
    pub seed: u64,
    pub dimension: i32,
    pub chunks: HashMap<(i32, i32), Chunk>,
    pub entities: Vec<Entity>,
    pub time: u64,
    pub total_time: u64,
    pub tick_count: u64,
    pub raining: bool,
    pub flat: bool,
    next_entity_id: i32,
}

struct OreVein {
    lx: i32,
    y: i32,
    lz: i32,
    ore: u16,
    size: usize,
    seed: u64,
}

/// Аналог `MathHelper.floor` — корректный для отрицательных координат.
#[inline]
pub fn floor_div(v: i32, d: i32) -> i32 {
    let q = v / d; let r = v % d;
    if r != 0 && (r < 0) != (d < 0) { q - 1 } else { q }
}
#[inline]
pub fn floor_mod(v: i32, d: i32) -> i32 { v - floor_div(v, d) * d }

impl World {
    pub fn new(name: impl Into<String>, seed: u64, dimension: i32) -> Self {
        Self {
            name: name.into(), seed, dimension, chunks: HashMap::new(), entities: Vec::new(),
            time: 0, total_time: 0, tick_count: 0, raining: false, flat: false, next_entity_id: 1,
        }
    }

    pub fn new_flat(name: impl Into<String>, seed: u64, dimension: i32) -> Self {
        let mut w = Self::new(name, seed, dimension);
        w.flat = true;
        w
    }

    pub fn chunk(&self, cx: i32, cz: i32) -> Option<&Chunk> { self.chunks.get(&(cx, cz)) }
    pub fn chunk_mut(&mut self, cx: i32, cz: i32) -> Option<&mut Chunk> { self.chunks.get_mut(&(cx, cz)) }
    pub fn put_chunk(&mut self, chunk: Chunk) { self.chunks.insert((chunk.x, chunk.z), chunk); }

    pub fn chunk_for_block(&self, x: i32, z: i32) -> Option<&Chunk> {
        self.chunk(floor_div(x, 16), floor_div(z, 16))
    }
    pub fn chunk_for_block_mut(&mut self, x: i32, z: i32) -> Option<&mut Chunk> {
        self.chunk_mut(floor_div(x, 16), floor_div(z, 16))
    }

    pub fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        let (cx, cz) = (floor_div(x, 16), floor_div(z, 16));
        self.chunk(cx, cz).map(|c| c.get_state(floor_mod(x, 16), y, floor_mod(z, 16)))
            .unwrap_or(BlockState::AIR)
    }
    pub fn set_block_state(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        let (cx, cz) = (floor_div(x, 16), floor_div(z, 16));
        if let Some(c) = self.chunk_mut(cx, cz) {
            c.set_state(floor_mod(x, 16), y, floor_mod(z, 16), state);
        }
    }
    pub fn block(&self, x: i32, y: i32, z: i32) -> u16 { self.block_state(x, y, z).block }

    pub fn spawn_entity(&mut self, kind: impl Into<String>, pos: Vec3) -> i32 {
        let id = self.next_entity_id;
        self.next_entity_id += 1;
        self.entities.push(Entity::new(id, kind, pos));
        id
    }
    pub fn entity(&self, id: i32) -> Option<&Entity> { self.entities.iter().find(|e| e.id == id) }
    pub fn entity_mut(&mut self, id: i32) -> Option<&mut Entity> { self.entities.iter_mut().find(|e| e.id == id) }

    /// Один тик мира (1/20 секунды). День = 24000 тиков, как в 1.12.2.
    pub fn tick(&mut self) {
        self.time = (self.time + 1) % 24000;
        self.total_time += 1;
        self.tick_count += 1;
        for e in &mut self.entities { e.tick(); }
        self.entities.retain(|e| !e.dead);
        self.apply_physics();
    }

    /// Падающие блоки (песок id 12, гравий 13, вода 9, лава 11) падают,
    /// пока под ними нет земли.
    fn apply_physics(&mut self) {
        for chunk in self.chunks.values_mut() {
            for lx in 0..16usize {
                for lz in 0..16usize {
                    // поверхность: первый воздух в колонке
                    let mut y = 0usize;
                    while y < 256 && chunk.get_block(lx as i32, y as i32, lz as i32) != 0 {
                        y += 1;
                    }
                    while y < 256 {
                        if chunk.get_block(lx as i32, y as i32, lz as i32) != 0 { break; }
                        if y + 1 < 256
                            && is_falling(chunk.get_block(lx as i32, (y + 1) as i32, lz as i32)) {
                            let block = chunk.get_block(lx as i32, (y + 1) as i32, lz as i32);
                            chunk.set_block(lx as i32, y as i32, lz as i32, block);
                            // источник высоты становится пустым
                            chunk.set_block(lx as i32, (y + 1) as i32, lz as i32, 0);
                            y += 1;
                        } else { break; }
                    }
                }
            }
        }
    }

    /// Простая детерминированная генерация: камень/земля/трава, уровень воды 63.
    pub fn generate_chunk(&mut self, cx: i32, cz: i32) {
        let mut chunk = Chunk::new(cx, cz);
        if self.flat {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    chunk.set_state(lx, 0, lz, BlockState::of(7)); // bedrock
                    chunk.set_state(lx, 1, lz, BlockState::of(3)); // dirt
                    chunk.set_state(lx, 2, lz, BlockState::of(3)); // dirt
                    chunk.set_state(lx, 3, lz, BlockState::of(2)); // grass
                    chunk.biomes[((lz as usize) * 16) + lx as usize] = 1;
                }
            }
            chunk.terrain_populated = true;
            self.put_chunk(chunk);
            return;
        }
        for lx in 0..16usize {
            for lz in 0..16usize {
                let wx = cx * 16 + lx as i32;
                let wz = cz * 16 + lz as i32;
                let h = self.terrain_height(wx, wz);
                for y in 0..=h {
                    let state = if y == 0 {
                        BlockState::of(7)
                    } else if y <= 4 {
                        // ванильный стиль: bedrock плотный на дне, редеет к y=4
                        let r = (tree_hash(wx, wz, self.seed ^ (y as u64)) % 5) as i32;
                        if y <= r { BlockState::of(7) } else { BlockState::of(1) }
                    } else if y == h {
                        BlockState::of(2)
                    } else if y > h - 4 {
                        BlockState::of(3)
                    } else {
                        BlockState::of(1)
                    };
                    chunk.set_state(lx as i32, y, lz as i32, state);
                }
                // Простая декорация: высокая трава на части блоков травы.
                if h >= 64 {
                    let deco = tree_hash(wx, wz, self.seed ^ 0xDEC0);
                    if deco.is_multiple_of(5) {
                        // tallgrass (id 31, meta 1) — ставим как блок над травой
                        chunk.set_state(lx as i32, h + 1, lz as i32, BlockState::new(31, 1));
                    } else if deco.is_multiple_of(17) {
                        // yellow flower (id 37)
                        chunk.set_state(lx as i32, h + 1, lz as i32, BlockState::of(37));
                    }
                }
                for y in (h + 1)..=63 {
                    // в нижнем мире вода, в небе в лаву
                    let block = if self.dimension == 1 { 11 } else { 9 };
                    chunk.set_state(lx as i32, y, lz as i32, BlockState::of(block));
                }
                // Biome assignment using downsampled Perlin noise.
                // Roughly 50% ocean (0), 50% plains (1), matching vanilla distribution.
                let bn = self.noise2(wx >> 4, wz >> 4);
                let biome = if bn < 0.0 { 0 } else { 1 };
                chunk.biomes[(lz * 16) + lx] = biome;
                if self.has_tree(wx, wz) && h > 4 {
                    // ствол: log с y = h-1 вниз до h-4 (4 блока)
                    for dy in 0..4 {
                        chunk.set_state(lx as i32, h - 1 - dy, lz as i32, BlockState::of(17));
                    }
                    // листья: квадрат 3x3 минус центр на высоте h-1
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            if dx == 0 && dz == 0 { continue; }
                            let bx = lx as i32 + dx;
                            let bz = lz as i32 + dz;
                            if (0..16).contains(&bx) && (0..16).contains(&bz) && h - 1 > 0 {
                                chunk.set_state(bx, h - 1, bz, BlockState::of(18));
                            }
                        }
                    }
                }
            }
        }
        // Пещеры (упрощённая карвинг-проходка), затем руды.
        self.generate_caves(&mut chunk, cx, cz);
        self.generate_ores(&mut chunk, cx, cz);
        chunk.terrain_populated = true;
        chunk.recalc_heightmap();
        self.put_chunk(chunk);
    }

    /// Простая генерация руд в камне (1.12.2-подобные ID и высоты).
    fn generate_ores(&self, chunk: &mut Chunk, cx: i32, cz: i32) {
        // Vanilla 1.12.2 ore distributions:
        // Coal: 0-192 triangular (more common mid-range)
        // Iron: -64 to 72 uniform
        // Gold: 0-32 triangular
        // Diamond: -64 to 16 triangular
        // Redstone: -64 to 15 uniform
        // Lapis: 0-32 uniform
        let ores: &[(u16, u32, i32, i32, f64, bool)] = &[
            (16, 20, 0, 192, 1.0/192.0, true),   // coal - triangular
            (15, 20, -64, 72, 1.0/136.0, false), // iron - uniform
            (14, 4, 0, 32, 1.0/32.0, true),      // gold - triangular
            (56, 1, -64, 16, 1.0/72.0, true),    // diamond - triangular
            (73, 8, -64, 15, 1.0/72.0, false),   // redstone - uniform
            (21, 1, 0, 32, 1.0/32.0, false),     // lapis - uniform
        ];
        for (ore, attempts, min_y, max_y, dist, triangular) in ores.iter().copied() {
            for i in 0..attempts {
                let h = ore_hash(cx, cz, self.seed, ore as u64, i as u64);
                let lx = (h & 0xF) as i32;
                let lz = ((h >> 4) & 0xF) as i32;
                let y: i32 = if triangular {
                    // Triangular distribution: more common in middle of range
                    let range = (max_y - min_y) as f64;
                    let u = (h as f64) / ((1u64 << 32) as f64);
                    // Prefer middle values using (3u - 2u^2) formula
                    // Clamp to [0,1] then scale to [min_y, max_y]
                    let t = (3.0 * u - 2.0 * u * u).max(0.0).min(1.0);
                    (min_y as f64 + t * (max_y as f64 - min_y as f64)) as i32
                } else {
                    // Uniform distribution
                    min_y + ((h >> 8) % ((max_y - min_y) as u64)) as i32
                };
                let vein_size: usize = match ore {
                    16 => 16, // coal
                    15 => 8,  // iron
                    14 => 8,  // gold
                    56 => 7,  // diamond
                    73 => 7,  // redstone
                    21 => 6,  // lapis
                    _ => 8,
                };
                self.place_vein(chunk, OreVein { lx, y, lz, ore, size: vein_size, seed: h >> 16 });
            }
        }
    }

    fn place_vein(&self, chunk: &mut Chunk, vein: OreVein) {
        for n in 0..vein.size {
            let h = mix64(vein.seed ^ (n as u64).wrapping_mul(0x9E3779B97F4A7C15));
            let dx = ((h & 3) as i32) - 1;
            let dy = (((h >> 2) & 3) as i32) - 1;
            let dz = (((h >> 4) & 3) as i32) - 1;
            let (x, yy, z) = (vein.lx + dx, vein.y + dy, vein.lz + dz);
            if !(0..16).contains(&x) || !(0..16).contains(&z) || !(1..256).contains(&yy) { continue; }
            if chunk.get_block(x, yy, z) == 1 { // stone only
                chunk.set_block(x, yy, z, vein.ore);
            }
        }
    }

    /// Упрощённые пещеры: несколько случайных "червей" вырезают воздух в камне/земле.
    fn generate_caves(&self, chunk: &mut Chunk, cx: i32, cz: i32) {
        // More caves per chunk to match vanilla 1.12.2 frequency
        let worms = 6 + (mix64(self.seed ^ ((cx as u64).wrapping_mul(341873128712)) ^ ((cz as u64).wrapping_mul(132897987541))) % 5) as i32;
        for w in 0..worms {
            let mut h = mix64(self.seed ^ ((cx as u64).wrapping_mul(0x9E3779B97F4A7C15)) ^ ((cz as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)) ^ (w as u64));
            let mut x = (h & 0xF) as i32;
            let mut z = ((h >> 4) & 0xF) as i32;
            let mut y = 8 + ((h >> 8) % 50) as i32;
            // longer caves: 30-70 blocks
            let len = 30 + ((h >> 16) % 41) as i32;
            for _ in 0..len {
                h = mix64(h ^ 0xBF58476D1CE4E5B9);
                let r = 1 + ((h >> 20) % 2) as i32; // радиус 1..2
                for dx in -r..=r { for dy in -r..=r { for dz in -r..=r {
                    if dx*dx + dy*dy + dz*dz > r*r + 1 { continue; }
                    let (bx, by, bz) = (x + dx, y + dy, z + dz);
                    if !(0..16).contains(&bx) || !(0..16).contains(&bz) || !(1..128).contains(&by) { continue; }
                    let id = chunk.get_block(bx, by, bz);
                    if matches!(id, 1 | 2 | 3 | 13 | 16 | 15 | 14 | 56 | 73 | 21) {
                        chunk.set_block(bx, by, bz, 0);
                    }
                }}}
                // шаг червя
                x += ((h & 3) as i32) - 1;
                y += (((h >> 2) & 3) as i32) - 1;
                z += (((h >> 4) & 3) as i32) - 1;
                x = x.clamp(1, 14);
                y = y.clamp(6, 60);
                z = z.clamp(1, 14);
            }
        }
    }

    /// Ванильные деревья (oak): вероятность ~16% (детерминировано по seed).
    fn has_tree(&self, x: i32, z: i32) -> bool {
        let n = tree_hash(x, z, self.seed);
        (n % 100) < 16
    }

    /// Высота поверхности для координат (value-noise, детерминировано по seed).
    /// Sea level is 63 (vanilla 1.12.2 overworld).
    fn terrain_height(&self, x: i32, z: i32) -> i32 {
        let n = self.noise2(x, z);
        // Vanilla 1.12.2: surface height = 63 + noise * 4 (roughly)
        // - Where noise pushes terrain < 63 → water (ocean, depth ~17-20 blocks)
        // - Where noise pushes terrain >= 63 → land (above water)
        // Clamp so terrain is roughly 2-128, with sea level at y=63
        let h = 63 + (n * 16.0).round() as i32;
        h.clamp(2, 128)
    }

    /// Классический 2D Perlin noise (deterministic по seed).
    fn noise2(&self, x: i32, z: i32) -> f64 {
        perlin_noise(x as i64, z as i64, self.seed)
    }
}

/// Падающие блоки: песок(12), гравий(13), вода(9), лава(11).
fn is_falling(id: u16) -> bool {
    matches!(id, 9 | 11 | 12 | 13)
}

fn fade(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// Классический Perlin (2D, гексагональный), возвращает [-1,1).
fn perlin_noise(x: i64, z: i64, seed: u64) -> f64 {
    let xi = x >> 8;
    let zi = z >> 8;
    let xf = (x & 0xFF) as f64 / 255.0;
    let zf = (z & 0xFF) as f64 / 255.0;
    let u = fade(xf);
    let v = fade(zf);
    let a = grid(xi, zi, seed);
    let b = grid(xi + 1, zi, seed);
    let c = grid(xi, zi + 1, seed);
    let d = grid(xi + 1, zi + 1, seed);
    let ab = lerp(a, b, u);
    let cd = lerp(c, d, u);
    lerp(ab, cd, v) * 2.0 - 1.0
}

fn ore_hash(cx: i32, cz: i32, seed: u64, ore: u64, i: u64) -> u64 {
    let mut h = (cx as u64).wrapping_mul(0x9E3779B97F4A7C15)
        ^ (cz as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
        ^ seed ^ ore.wrapping_mul(0xBF58476D1CE4E5B9) ^ i;
    h ^= h >> 33; h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^= h >> 33; h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
    h ^= h >> 33; h
}

fn mix64(mut v: u64) -> u64 {
    v ^= v >> 33; v = v.wrapping_mul(0xff51afd7ed558ccd);
    v ^= v >> 33; v = v.wrapping_mul(0xc4ceb9fe1a85ec53);
    v ^= v >> 33; v
}

fn tree_hash(x: i32, z: i32, seed: u64) -> u64 {
    let hx = (x as u64).wrapping_mul(0x9E3779B97F4A7C15);
    let hz = (z as u64).wrapping_mul(0xC2B2AE3D27D4EB4F);
    let mut h = hx ^ hz ^ seed;
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
    h ^= h >> 33;
    h
}

fn grid(x: i64, z: i64, seed: u64) -> f64 {
    // детерминированный хеш латераль
    let hx = (x as u64).wrapping_mul(0x9E3779B97F4A7C15);
    let hz = (z as u64).wrapping_mul(0xC2B2AE3D27D4EB4F);
    let mut h = hx ^ hz ^ seed;
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
    h ^= h >> 33;
    ((h >> 32) as f64 / (1u64 << 32) as f64) * 2.0 - 1.0
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floor_div_negative() {
        assert_eq!(floor_div(-1, 16), -1);
        assert_eq!(floor_mod(-1, 16), 15);
        assert_eq!(floor_div(-16, 16), -1);
        assert_eq!(floor_mod(-16, 16), 0);
    }
    #[test]
    fn generation_and_block_access() {
        let mut w = World::new("test", 42, 0);
        w.generate_chunk(0, 0);
        assert_eq!(w.block(0, 0, 0), 7);
        // поверхность из value-noise: высота должна быть разной, но в пределах clamp
        for lx in 0..16 { for lz in 0..16 {
            let top = w.chunk(0, 0).unwrap().get_state(lx, 70, lz);
            assert!(top.is_air() || top.block == 9 || top.block == 2 || top.block == 3 || top.block == 1);
        }}
        // bedrock всегда на y=0, под топ слоёв — камень/земля/руда
        let c = w.chunk(0, 0).unwrap();
        for lx in 0..16 { for lz in 0..16 {
            let st = c.get_state(lx, 1, lz);
            assert!(matches!(st.block, 1 | 3 | 7 | 14 | 15 | 16 | 21 | 56 | 73), "unexpected block {} at {},1,{}", st.block, lx, lz);
        }}
        // под поверхностью (если поверхность ниже 63) вода
        assert!(w.block(0, 70, 0) == 9 || w.block(0, 70, 0) == 0);
        w.set_block_state(5, 70, 5, BlockState::of(1));
        assert_eq!(w.block(5, 70, 5), 1);
        assert_eq!(w.chunk(0, 0).unwrap().x, 0);
    }

    #[test]
    fn trees_generated() {
        let mut w = World::new("test", 42, 0);
        w.generate_chunk(0, 0);
        let c = w.chunk(0, 0).unwrap();
        let mut logs = 0;
        let mut leaves = 0;
        for lx in 0..16 { for lz in 0..16 {
            for y in 0..256usize {
                let st = c.get_state(lx, y as i32, lz);
                if st.block == 17 { logs += 1; }
                if st.block == 18 { leaves += 1; }
            }
        }}
        assert!(logs > 0, "ожидаются oak logs");
        assert!(leaves > 0, "ожидаются листья");
    }

    #[test]
    fn falling_blocks() {
        let mut w = World::new("test", 42, 0);
        w.generate_chunk(0, 0);
        // на колонке x=0,z=0 поверхность известна: нашли первую воздухную ячейку
        let c = w.chunk(0, 0).unwrap();
        let mut top = 0usize;
        while top < 256 && c.get_block(0, top as i32, 0) != 0 { top += 1; }
        // ставим песок выше поверхности (падает один блок)
        w.set_block_state(0, (top + 1) as i32, 0, BlockState::of(12));
        // один тик: песок должен упасть на y=top
        w.tick();
        assert_eq!(w.block(0, top as i32, 0), 12, "песок должен упасть");
        assert_eq!(w.block(0, (top + 1) as i32, 0), 0, "сверху должно быть пусто");
    }

    #[test]
    fn caves_carved() {
        let mut w = World::new("test", 42, 0);
        w.generate_chunk(0, 0);
        let c = w.chunk(0, 0).unwrap();
        let mut air_below_50 = 0u32;
        for lx in 0..16 { for lz in 0..16 { for y in 1..50 {
            if c.get_block(lx, y, lz) == 0 { air_below_50 += 1; }
        }}}
        // Пещеры должны вырезать хоть немного воздуха под землёй.
        assert!(air_below_50 > 20, "expected carved caves, got {air_below_50}");
    }

    #[test]
    fn ores_generated() {
        let mut w = World::new("test", 42, 0);
        w.generate_chunk(0, 0);
        let c = w.chunk(0, 0).unwrap();
        let mut counts = [0u32; 256];
        for lx in 0..16 { for lz in 0..16 { for y in 0..128 {
            let id = c.get_block(lx, y, lz);
            if (id as usize) < counts.len() { counts[id as usize] += 1; }
        }}}
        // Должны появиться хотя бы уголь и железо
        assert!(counts[16] > 0, "coal ore expected");
        assert!(counts[15] > 0, "iron ore expected");
    }

    #[test]
    fn terrain_is_varied() {
        let w = World::new("test", 42, 0);
        let mut heights = std::collections::HashSet::new();
        for x in 0..600 { for z in 0..600 {
            heights.insert(w.terrain_height(x, z));
        }}
        assert!(heights.len() > 5, "высоты должны варьироваться, получилось: {heights:?}");
    }
    #[test]
    fn negative_coords() {
        let mut w = World::new("test", 1, 0);
        w.generate_chunk(-1, -1);
        w.set_block_state(-1, 70, -1, BlockState::of(57));
        assert_eq!(w.block(-1, 70, -1), 57);
    }
}
