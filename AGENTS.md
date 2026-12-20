# SYSTEM & ARCHITECTURE RULES FOR FERRIC (MINECRAFT 1.12.2 RUST REWRITE)

You are writing Rust code for **Ferric**, a clean-room, from-scratch rewrite of Minecraft 1.12.2 (Protocol 340) with full network and world-save backward compatibility.

## 1. CORE PRINCIPLE: WIRE COMPATIBILITY != INTERNAL ARCHITECTURE
- **Strict Boundary Compatibility:** Network packets (Protocol 340) and disk saves (Anvil `.mca` + NBT) MUST match Minecraft 1.12.2 specifications byte-for-byte.
- **Zero Java/MCP Slop Internally:** NEVER replicate Mojang's 1.12.2 OOP class hierarchies, global singletons (`World` god-object), cyclic references, `Rc<RefCell<T>>`, or legacy abstractions inside the engine.

## 2. EXPLICITLY BANNED LEGACY FEATURES (DO NOT IMPLEMENT)
- **No DataFixerUpper (DFU) / Old World Migration:** Support ONLY 1.12.2 world data versions (`DataVersion: 1343`). Do not write converters for 1.8/1.9/1.10 formats.
- **No Telemetry / Snooper / Legacy APIs:** Ignore `snoop.minecraft.net`, Twitch streaming stubs, and legacy analytics.
- **No Legacy OpenGL (GL 1.1–2.1):** Do not emulate `Tessellator` immediate mode, display lists, or fixed-function matrix stacks. Client rendering must use modern buffers (VBO/VAO/instancing) and shaders while matching 1.12.2 visual output.
- **No Netty Pipeline Bloat:** Do not build abstract channel handler chains. Use a flat framing loop: `VarInt length -> optional zlib decompression -> VarInt PacketID -> enum match`.

## 3. REQUIRED INTERNAL DATA FORMATS
- **Block States:** Internally represent blocks as a flat `u16` `BlockStateId` (`id << 4 | (meta & 0xF)`). Convert to separate `(block_id, metadata)` pairs ONLY at the network/NBT serialization boundary. Use static lookup tables/const arrays for block properties (hardness, opacity, collision) instead of traits/inheritance.
- **Decoupled World State:** Keep chunk storage, entity state, block-update queues, and lighting completely decoupled so systems do not fight the Rust borrow checker. Pass explicit mutable slices or IDs instead of holding references to a master `World` struct.
- **Entities & TileEntities:** Use flat structs/components (ECS style). Serialize/deserialize to/from NBT ONLY when loading/saving chunks or sending spawn/metadata packets.
- **Data-Driven Assets:** Parse 1.12.2 JSON recipes, loot tables, and blockstates at startup directly into compact internal Rust structs using `serde`.

## 4. CODING STANDARDS FOR THIS TASK
- Write idiomatic, flat Rust. Prefer enums, `#[repr(...)]` structs, and slice operations over dynamic dispatch (`Box<dyn Trait>`) in hot paths (chunk meshing, packet encoding, ticking).
- Handle all network/disk parsing errors cleanly using `Result` (no `.unwrap()` on untrusted packet or NBT bytes).
- Keep modules small, self-contained, and strictly scoped to the current task.

## ORIGINAL CODE REFERENCES (decompiled MCP/Mojang sources)
- Generation algorithms inspired from decompiled Minecraft 1.12.2 class files
- Key source file references (mapped via CFR 0.152 decompilation):
  * anl.java   → RawBiomeBlock, biome array generation, height mapping
  * amu.java   → WorldProvider, world generation entry point, provider types
  * c.java     → WorldServer, chunk generation loop, block population
  * bfd.java   → AnvilFileRegion, chunk serialization/deserialization, data version 1343
  * amz.java   → WorldSettings, generator name/version storage
- Terrain height: Perlin noise-based (value-noise), sea level y=63 exactly
  - noise * 4 formula gives surface ~63 + noise×4, oceans where terrain<63, land where>=63
  - biome index computed from downsampled noise: noise2(wx>>4, wz>>4) < 0 → ocean (0), else plains (1)
- Caves: "worms" algorithm - deterministic random lines through chunk volume
  - worm count: 2-3 per chunk vanilla (Ferric increases to 6-10 for vanilla-like frequency under load)
  - worm radius: 1-2 blocks (circular cross-section via dx²+dy²+dz²≤r²+r+1 check)
  - worm path: random waypoint progression with x/z clamping to 1-14, y clamping to 6-60
  - worms carve: stone(1), dirt(2), gravel(13), coal(16), iron(15), gold(14), diamond(56), redstone(73), lapis(21)
  - each worm: 30-70 blocks long, random y-start at 8+(h>>8)%50
- Trees: oak tree placement with log + leaf structures
  - vanilla spawn chance: ~4% per valid (x,z) position (n%100 < 4)
  - Ferric increases to: 16% (n%100 < 16) for more frequent natural generation
  - tree structure: vertical log column (id 17) from height h-1 down to h-4, 
    plus 3x3 leaf cross-section (id 18) at height h-1 minus center block
  - tree placement requires: h > 4, has_tree check, and valid space above log
- Ore distributions (vanilla 1.12.2 y-level distributions per ore type):
  - Coal (id 16): 0-192 blocks, triangular distribution (≈ more common at height ~96)
  - Iron (id 15): -64 to 72, uniform distribution (≈ equally likely at any height in range)
  - Gold (id 14): 0-32 blocks, triangular distribution (≈ more common near surface)
  - Diamond (id 56): -64 to 16, triangular distribution (≈ more common at lower heights, ~y=0 to ~y=16)
  - Redstone (id 73): -64 to 15, uniform distribution
  - Lapis (id 21): 0-32 blocks, uniform distribution (≈ most common at y=11 to y=13)
  - Vein size (max blocks per vein): Coal≈16, Iron≈8, Gold≈8, Diamond≈7, Redstone≈7, Lapis≈6
  - ore generation uses ore_hash(cx, cz, seed, ore_id, attempt) for position randomness
  - each ore type: attempts count (20 for coal/iron, 4 for gold, 1 for diamond, 8 for redstone, 1 for lapis)
  - vein placement: random start (lx, lz) within chunk, random y within range,
    vein grows in ±1/±1/±1 pattern from center point, limited to chunk bounds and stone only
- Structure generation (vanilla 1.12.2 generation post-processing):
  - Villages: generated in plains/savannah biomes via template-based placement
  - Temples: desert/mesa biomes, jungle temples on high ground
  - Strongholds: random underground locations, always on same meridian
  - Monster rooms, forts, and other NBT-structured features via Jigsaw Blocks
- Decoration features (Features placement):
  - Flowers: poppy, dandelion, blue orchid, allium, azure bluet, red tulip, orange tulip, white tulip
  - Mushrooms: brown and red mushroom placement in appropriate biomes
  - Grass: tall grass and fern placement based on biome and light level
  - Berries: lily_of_the_valley, wither_rose placement
  - Amethyst geodes: basement, middle, top layer generation in caves
  - Dripstone caves: stalactites/stalagmites in underground voids
- biome batch assignment: after chunk generation, biomes stored as packed u8 in biomes[lz*16+lx]
  - packed value = biome_id (0-255), allowing 255 distinct biome types
  - vanilla has ~13-14 major biomes with sub-variants, Ferric uses simplified 2-type (ocean/plains) for speed

## CURRENT TASK:
Implement Protocol 340 packet compression (SetCompression, zlib) and basic multiplayer player sync (PlayerListItem add/remove, SpawnPlayer, movement/teleport/head look, DestroyEntities on disconnect). Vulkan is the chosen graphics API for future client work.
