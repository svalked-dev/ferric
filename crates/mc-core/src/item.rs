//! Предметы 1.12.2. В 1.12.2 предметы-блоки имеют ID = block_id + 256,
//! остальные предметы занимают DWORD 1..=255.

use crate::registry::Registry;
use crate::RegistryError;

#[derive(Debug, Clone)]
pub struct Item {
    pub id: u16,
    pub name: String,
    pub max_stack: u8,
    pub max_damage: u16,
    pub block_id: Option<u16>,
    pub tool: Option<String>,
}

impl Item {
    pub fn new(id: u16, name: impl Into<String>) -> Self {
        Self { id, name: name.into(), max_stack: 64, max_damage: 0, block_id: None, tool: None }
    }
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self { f(&mut self); self }
}

pub fn vanilla_items() -> Registry<Item> {
    let mut r = Registry::new();
    let defs: &[(u16, &str, u8, u16, Option<&str>)] = &[
        (1, "iron_shovel", 1, 250, Some("shovel")),
        (2, "iron_pickaxe", 1, 250, Some("pickaxe")),
        (3, "iron_axe", 1, 250, Some("axe")),
        (4, "flint_and_steel", 1, 64, None),
        (5, "apple", 64, 0, None),
        (6, "bow", 1, 384, None),
        (7, "arrow", 64, 0, None),
        (8, "coal", 64, 0, None),
        (9, "diamond", 64, 0, None),
        (10, "iron_ingot", 64, 0, None),
        (11, "gold_ingot", 64, 0, None),
        (12, "stick", 64, 0, None),
        (13, "bowl", 64, 0, None),
        (14, "mushroom_stew", 1, 0, None),
        (15, "flint", 64, 0, None),
        (16, "raw_beef", 64, 0, None),
        (17, "cooked_beef", 64, 0, None),
        (18, "raw_porkchop", 64, 0, None),
        (19, "cooked_porkchop", 64, 0, None),
        (20, "painting", 64, 0, None),
        (21, "golden_apple", 64, 0, None),
        (22, "sign", 16, 0, None),
        (23, "wooden_door", 64, 0, None),
        (24, "bucket", 16, 0, None),
        (25, "water_bucket", 1, 0, None),
        (26, "lava_bucket", 1, 0, None),
        (27, "minecart", 1, 0, None),
        (28, "saddle", 1, 0, None),
        (29, "iron_door", 64, 0, None),
        (30, "redstone", 64, 0, None),
        (31, "sugar", 64, 0, None),
        (32, "bread", 64, 0, None),
        (33, "armor_helmet_iron", 1, 165, None),
        (34, "armor_chestplate_iron", 1, 225, None),
        (35, "armor_leggings_iron", 1, 195, None),
        (36, "armor_boots_iron", 1, 165, None),
        (37, "armor_helmet_gold", 1, 165, None),
        (38, "armor_chestplate_gold", 1, 225, None),
        (39, "armor_leggings_gold", 1, 195, None),
        (40, "armor_boots_gold", 1, 165, None),
        (41, "armor_helmet_diamond", 1, 363, None),
        (42, "armor_chestplate_diamond", 1, 495, None),
        (43, "armor_leggings_diamond", 1, 429, None),
        (44, "armor_boots_diamond", 1, 363, None),
        (45, "flint", 64, 0, None),
        (46, "coal", 64, 0, None),
        (256, "air", 64, 0, None), // блок-предмет: air = 0 + 256
        (257, "stone", 64, 0, None),
        (258, "grass", 64, 0, None),
        (259, "dirt", 64, 0, None),
        (260, "cobblestone", 64, 0, None),
        (261, "planks", 64, 0, None),
        (278, "diamond_pickaxe", 1, 1561, Some("pickaxe")),
        (279, "diamond_shovel", 1, 1561, Some("shovel")),
        (280, "diamond_axe", 1, 1561, Some("axe")),
        (319, "raw_fish", 64, 0, None),
        (320, "cooked_fish", 64, 0, None),
        (322, "cake", 1, 0, None),
        (323, "shears", 1, 238, None),
        (326, "spawn_egg", 64, 0, None),
        (331, "emerald", 64, 0, None),
        (332, "end_pearl", 16, 0, None),
        (333, "fire_charge", 64, 0, None),
        (334, "book", 64, 0, None),
        (335, "writable_book", 1, 0, None),
        (336, "written_book", 1, 0, None),
        (339, "wheat_seeds", 64, 0, None),
        (340, "wheat", 64, 0, None),
        (344, "egg", 16, 0, None),
        (348, "string", 64, 0, None),
        (350, "feather", 64, 0, None),
        (351, "gunpowder", 64, 0, None),
        (352, "stone_hoe", 1, 59, Some("hoe")),
        (353, "iron_hoe", 1, 250, Some("hoe")),
        (354, "golden_hoe", 1, 32, Some("hoe")),
        (355, "diamond_hoe", 1, 1561, Some("hoe")),
        (358, "map", 1, 0, None),
        (359, "shears", 1, 238, None),
        (388, "emerald_block", 64, 0, None),
        (389, "beetroot_seeds", 64, 0, None),
        (390, "beetroot", 64, 0, None),
        (391, "beetroot_soup", 1, 0, None),
        (392, "chorus_fruit", 64, 0, None),
        (393, "popped_chorus_fruit", 64, 0, None),
        (399, "elytra", 1, 431, None),
        (400, "spruce_door", 64, 0, None),
        (401, "birch_door", 64, 0, None),
        (402, "jungle_door", 64, 0, None),
        (403, "acacia_door", 64, 0, None),
        (404, "dark_oak_door", 64, 0, None),
    ];
    for &(id, name, stack, damage, tool) in defs {
        if r.get(id).is_some() || r.id_of(name).is_some() { continue; }
        let block_id = if id >= 256 && matches!(name, "air" | "stone" | "grass" | "dirt" | "cobblestone" | "planks") {
            Some(id - 256)
        } else { None };
        r.register_at(id, name, Item::new(id, name).with(|it| {
            it.max_stack = stack; it.max_damage = damage; it.block_id = block_id;
            it.tool = tool.map(str::to_string);
        })).expect("vanilla item table");
    }
    r
}

pub fn register_mod_item(items: &mut Registry<Item>, id: u16, name: &str, stack: u8) -> std::result::Result<u16, RegistryError> {
    items.register_at(id, name, Item::new(id, name).with(|it| it.max_stack = stack))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids() {
        let items = vanilla_items();
        assert_eq!(items.id_of("diamond"), Some(9));
        assert_eq!(items.id_of("stone"), Some(257));
        assert_eq!(items.get(257).unwrap().block_id, Some(1));
    }
}
