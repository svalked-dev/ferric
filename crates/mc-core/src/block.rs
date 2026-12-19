//! Блоки и состояния блоков 1.12.2.
//!
//! В 1.12.2 состояние блока = ID блока (0..=4095, в чанке 12 бит) + 4 бита metadata.
//! `BlockState` хранит именно это; конвертация в flat states 1.13+ — задача портера.

use crate::registry::Registry;
use crate::RegistryError;

#[derive(Debug, Clone)]
pub struct Block {
    pub id: u16,
    pub name: String,
    pub hardness: f32,
    pub resistance: f32,
    pub light: u8,
    pub opaque: bool,
    pub solid: bool,
    pub liquid: bool,
    pub flammable: bool,
}

impl Block {
    pub fn new(id: u16, name: impl Into<String>) -> Self {
        Self {
            id, name: name.into(), hardness: 1.0, resistance: 1.0, light: 0,
            opaque: true, solid: true, liquid: false, flammable: false,
        }
    }
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self { f(&mut self); self }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct BlockState {
    pub block: u16,
    pub meta: u8,
}

impl BlockState {
    pub const AIR: Self = Self { block: 0, meta: 0 };
    pub fn new(block: u16, meta: u8) -> Self { Self { block, meta: meta & 0xF } }
    pub fn of(block: u16) -> Self { Self::new(block, 0) }
    pub fn with_meta(self, meta: u8) -> Self { Self::new(self.block, meta) }
    pub fn is_air(self) -> bool { self.block == 0 }
}

/// Ванильные IDs блоков 1.12.2 (базовый набор). Моды регистрируют свои IDs,
/// начиная с 256+ или через `register_block` загрузчика.
pub fn vanilla_blocks() -> Registry<Block> {
    let mut r = Registry::new();
    type BlockDef = (u16, &'static str, f32, f32, u8, bool, bool, bool);
    let defs: &[BlockDef] = &[
        (0, "air", 0.0, 0.0, 0, false, false, false),
        (1, "stone", 1.5, 6.0, 0, true, true, false),
        (2, "grass", 0.6, 0.6, 0, true, true, false),
        (3, "dirt", 0.5, 0.5, 0, true, true, false),
        (4, "cobblestone", 2.0, 6.0, 0, true, true, false),
        (5, "planks", 2.0, 5.0, 0, true, true, true),
        (6, "sapling", 0.0, 0.0, 0, false, false, true),
        (7, "bedrock", -1.0, 1_200_000.0, 0, true, true, false),
        (8, "flowing_water", 0.0, 0.0, 0, false, false, false),
        (9, "water", 0.0, 0.0, 0, false, false, false),
        (10, "flowing_lava", 0.0, 0.0, 15, false, false, false),
        (11, "lava", 0.0, 0.0, 15, false, false, false),
        (12, "sand", 0.5, 0.5, 0, true, true, false),
        (13, "gravel", 0.6, 0.6, 0, true, true, false),
        (14, "gold_ore", 3.0, 3.0, 0, true, true, false),
        (15, "iron_ore", 3.0, 3.0, 0, true, true, false),
        (16, "coal_ore", 3.0, 3.0, 0, true, true, false),
        (17, "log", 2.0, 2.0, 0, true, true, true),
        (18, "leaves", 0.2, 0.2, 0, false, false, true),
        (19, "sponge", 0.6, 0.6, 0, true, true, false),
        (20, "glass", 0.3, 0.3, 0, false, true, false),
        (21, "lapis_ore", 3.0, 3.0, 0, true, true, false),
        (22, "lapis_block", 3.0, 6.0, 0, true, true, false),
        (23, "dispenser", 3.5, 3.5, 0, true, true, false),
        (24, "sandstone", 0.8, 0.8, 0, true, true, false),
        (25, "noteblock", 0.8, 4.5, 0, true, true, true),
        (26, "bed", 0.2, 0.2, 0, false, false, true),
        (27, "golden_rail", 0.0, 3.0, 0, false, false, false),
        (28, "detector_rail", 0.0, 3.0, 0, false, false, false),
        (29, "sticky_piston", 0.5, 0.5, 0, true, true, false),
        (30, "web", 0.4, 0.4, 0, false, false, false),
        (31, "tallgrass", 0.0, 0.0, 0, false, false, true),
        (32, "deadbush", 0.0, 0.0, 0, false, false, true),
        (33, "piston", 0.5, 0.5, 0, true, true, false),
        (34, "piston_head", 0.5, 0.5, 0, false, false, false),
        (35, "wool", 0.8, 0.8, 0, true, true, true),
        (36, "piston_extension", -1.0, -1.0, 0, false, false, false),
        (37, "yellow_flower", 0.0, 0.0, 0, false, false, true),
        (38, "red_flower", 0.0, 0.0, 0, false, false, true),
        (39, "brown_mushroom", 0.0, 0.0, 0, false, false, false),
        (40, "red_mushroom", 0.0, 0.0, 0, false, false, false),
        (41, "gold_block", 3.0, 6.0, 0, true, true, false),
        (42, "iron_block", 5.0, 6.0, 0, true, true, false),
        (43, "double_stone_slab", 2.0, 6.0, 0, true, true, false),
        (44, "stone_slab", 0.5, 6.0, 0, false, true, false),
        (45, "brick_block", 2.0, 5.0, 0, true, true, false),
        (46, "tnt", 0.0, 0.0, 0, true, true, true),
        (47, "bookshelf", 1.5, 2.0, 0, true, true, true),
        (48, "mossy_cobblestone", 2.0, 6.0, 0, true, true, false),
        (49, "obsidian", 50.0, 1200.0, 0, true, true, false),
        (50, "torch", 0.0, 0.0, 14, false, false, false),
        (51, "wall_torch", 0.0, 0.0, 14, false, false, false),
        (52, "fire", 0.0, 0.0, 15, false, false, false),
        (53, "mob_spawner", 5.0, 5.0, 0, false, true, false),
        (54, "oak_stairs", 2.0, 5.0, 0, false, true, true),
        (55, "chest", 2.5, 2.5, 0, false, true, true),
        (56, "redstone_wire", 0.0, 0.0, 0, false, false, false),
        (57, "diamond_ore", 3.0, 3.0, 0, true, true, false),
        (58, "diamond_block", 5.0, 6.0, 0, true, true, false),
        (59, "crafting_table", 2.5, 2.5, 0, true, true, true),
        (60, "wheat", 0.0, 0.0, 0, false, false, true),
        (61, "farmland", 0.6, 0.6, 0, true, true, false),
        (62, "furnace", 3.5, 3.5, 0, true, true, false),
        (63, "double_wooden_slab", 2.0, 5.0, 0, true, true, true),
        (64, "wooden_slab", 0.5, 5.0, 0, false, true, true),
        (65, "stone_button", 0.5, 6.0, 0, false, false, false),
        (65, "wooden_button", 0.5, 5.0, 0, false, false, true),
        (66, "stone_pressure_plate", 0.5, 6.0, 0, false, false, false),
        (67, "wooden_pressure_plate", 0.5, 5.0, 0, false, false, true),
        (68, "iron_door", 3.0, 5.0, 0, false, true, false),
        (69, "wooden_door", 3.0, 5.0, 0, false, true, true),
        (70, "standing_sign", 1.0, 1.0, 0, false, false, true),
        (71, "wall_sign", 1.0, 1.0, 0, false, false, true),
        (72, "ladder", 0.4, 0.4, 0, false, false, true),
        (73, "rail", 0.0, 3.0, 0, false, false, false),
        (74, "cobblestone_stairs", 2.0, 6.0, 0, false, true, false),
        (75, "wall_lever", 0.5, 2.0, 0, false, false, false),
        (76, "lever", 0.5, 2.0, 0, false, false, false),
        (78, "snow", 0.2, 0.2, 0, false, true, false),
        (79, "ice", 0.5, 0.5, 0, false, true, false),
        (80, "snow_block", 0.2, 0.2, 0, true, true, false),
        (81, "cactus", 0.4, 0.4, 0, false, true, false),
        (82, "clay", 0.6, 0.6, 0, true, true, false),
        (83, "reeds", 0.0, 0.0, 0, false, false, false),
        (84, "jukebox", 2.0, 10.0, 0, true, true, true),
        (85, "fence", 2.0, 5.0, 0, false, true, true),
        (86, "pumpkin", 1.0, 1.0, 0, true, true, true),
        (87, "netherrack", 0.4, 0.4, 0, true, true, false),
        (88, "soul_sand", 0.5, 0.5, 0, true, true, false),
        (89, "glowstone", 0.3, 0.3, 15, false, true, false),
        (90, "portal", -1.0, 0.0, 0, false, false, false),
        (91, "lit_pumpkin", 1.0, 1.0, 15, true, true, true),
        (92, "cake", 0.5, 0.5, 0, false, false, false),
        (96, "trapdoor", 3.0, 5.0, 0, false, true, true),
        (98, "stone_bricks", 1.5, 6.0, 0, true, true, false),
        (99, "brown_mushroom_block", 0.6, 0.6, 0, true, true, true),
        (100, "red_mushroom_block", 0.6, 0.6, 0, true, true, true),
        (101, "iron_fence", 5.0, 6.0, 0, false, true, false),
        (102, "melon_block", 1.0, 1.0, 0, true, true, true),
        (103, "pumpkin_stem", 0.0, 0.0, 0, false, false, true),
        (104, "melon_stem", 0.0, 0.0, 0, false, false, true),
        (105, "vine", 0.2, 0.2, 0, false, false, true),
        (106, "oak_fence_gate", 2.0, 5.0, 0, false, true, true),
        (107, "brick_stairs", 2.0, 5.0, 0, false, true, false),
        (108, "stone_brick_stairs", 1.5, 6.0, 0, false, true, false),
        (110, "nether_brick", 2.0, 6.0, 0, true, true, false),
        (111, "nether_brick_fence", 2.0, 6.0, 0, false, true, false),
        (112, "nether_brick_stairs", 2.0, 6.0, 0, false, true, false),
        (113, "nether_wart", 0.0, 0.0, 0, false, false, false),
        (114, "enchanting_table", 5.0, 5.0, 0, true, true, false),
        (115, "brewing_stand", 0.5, 0.5, 0, false, true, false),
        (116, "cauldron", 2.0, 2.0, 0, false, true, false),
        (117, "end_portal", -1.0, 0.0, 15, false, false, false),
        (118, "end_portal_frame", -1.0, 1_200_000.0, 0, false, true, false),
        (119, "end_stone", 3.0, 9.0, 0, true, true, false),
        (120, "dragon_egg", 0.0, 0.0, 0, false, true, false),
        (121, "redstone_lamp", 0.0, 0.0, 0, false, true, false),
        (122, "lit_redstone_lamp", 0.0, 0.0, 15, false, true, false),
        (123, "double_wooden_slab", 2.0, 5.0, 0, true, true, true),
        (124, "quartz_ore", 3.0, 3.0, 0, true, true, false),
        (125, "hopper", 3.0, 4.5, 0, false, true, false),
        (126, "quartz_block", 0.8, 0.8, 0, true, true, false),
        (127, "quartz_stairs", 0.8, 0.8, 0, false, true, false),
        (128, "activator_rail", 0.0, 3.0, 0, false, false, false),
        (129, "dropper", 3.5, 3.5, 0, true, true, false),
        (133, "command_block", -1.0, 1_200_000.0, 0, true, true, false),
        (135, "brown_stained_glass", 0.3, 0.3, 0, false, true, false),
        (152, "redstone_block", 3.0, 6.0, 0, true, true, false),
        (155, "quartz_pillar", 0.8, 0.8, 0, true, true, false),
        (156, "quartz_slab", 0.5, 0.8, 0, false, true, false),
        (157, "stone_andesite", 1.5, 6.0, 0, true, true, false),
        (159, "hardened_clay", 1.25, 7.0, 0, true, true, false),
        (161, "hay_block", 0.5, 0.5, 0, true, true, true),
        (162, "carpet", 0.1, 0.1, 0, false, false, true),
        (163, "coal_block", 5.0, 6.0, 0, true, true, false),
        (166, "packed_ice", 0.5, 0.5, 0, true, true, false),
        (167, "sunflower", 0.0, 0.0, 0, false, false, true),
        (168, "grass_path", 0.6, 0.6, 0, true, true, false),
        (169, "end_rod", 0.0, 0.0, 0, false, false, false),
        (170, "chorus_plant", 2.0, 2.0, 0, true, true, false),
        (171, "chorus_flower", 0.2, 0.2, 0, false, false, false),
        (172, "purpur_block", 1.5, 7.5, 0, true, true, false),
        (173, "purpur_pillar", 1.5, 7.5, 0, true, true, false),
        (174, "purpur_stairs", 1.5, 7.5, 0, false, true, false),
        (175, "purpur_slab", 0.5, 7.5, 0, false, true, false),
        (176, "end_stone_bricks", 1.5, 7.5, 0, true, true, false),
        (177, "beetroot", 0.0, 0.0, 0, false, false, true),
        (178, "dirt_podzol", 0.5, 0.5, 0, true, true, false),
        (179, "red_sandstone", 0.8, 0.8, 0, true, true, false),
        (180, "red_sandstone_stairs", 0.8, 0.8, 0, false, true, false),
        (181, "double_red_sandstone_slab", 0.8, 0.8, 0, true, true, false),
        (182, "red_sandstone_slab", 0.4, 0.8, 0, false, true, false),
        (183, "spruce_fence_gate", 2.0, 5.0, 0, false, true, true),
        (184, "spruce_fence", 2.0, 5.0, 0, false, true, true),
        (185, "spruce_stairs", 2.0, 5.0, 0, false, true, true),
        (198, "command_block_repeating", -1.0, 1_200_000.0, 0, true, true, false),
        (199, "command_block_chain", -1.0, 1_200_000.0, 0, true, true, false),
        (202, "observer", 3.5, 3.5, 0, true, true, false),
        (255, "structure_block", -1.0, 1_200_000.0, 0, true, true, false),
    ];
    for &(id, name, hardness, resistance, light, opaque, solid, flammable) in defs {
        // дубли в таблице выше пропускаем (несколько имён на один ID в 1.12)
        if r.get(id).is_some() || r.id_of(name).is_some() { continue; }
        let b = Block::new(id, name)
            .with(|b| { b.hardness = hardness; b.resistance = resistance; b.light = light;
                        b.opaque = opaque; b.solid = solid; b.liquid = id == 8 || id == 9 || id == 10 || id == 11;
                        b.flammable = flammable; });
        r.register_at(id, name, b).expect("vanilla block table");
    }
    r
}

/// Регистрация блока, добавленного модом.
pub fn register_mod_block(blocks: &mut Registry<Block>, id: u16, name: &str, hardness: f32) -> std::result::Result<u16, RegistryError> {
    let b = Block::new(id, name).with(|b| b.hardness = hardness);
    blocks.register_at(id, name, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vanilla_ids() {
        let blocks = vanilla_blocks();
        assert_eq!(blocks.id_of("stone"), Some(1));
        assert_eq!(blocks.id_of("grass"), Some(2));
        assert_eq!(blocks.id_of("diamond_ore"), Some(57));
        assert_eq!(blocks.id_of("air"), Some(0));
        assert!(blocks.len() > 100);
    }
}
