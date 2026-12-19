//! Ядро Ferric 1.12.2: реестры, блоки, предметы, чанки, мир.
//!
//! Это не «обёртка над Java», а нативная ре-имплементация форматов и правил
//! Minecraft 1.12.2, в которую встроен загрузчик нативных модов (см. `mc-loader`).

pub mod block;
pub mod chunk;
pub mod item;
pub mod registry;
pub mod world;

pub use block::{register_mod_block, vanilla_blocks, Block, BlockState};
pub use chunk::{Chunk, Section, CHUNK_H, CHUNK_W};
pub use item::{register_mod_item, vanilla_items, Item};
pub use registry::{Registry, RegistryError};
pub use world::{floor_div, floor_mod, Entity, Vec3, World};
