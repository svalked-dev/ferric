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

## CURRENT TASK:
Implement Protocol 340 packet compression (SetCompression, zlib) and basic multiplayer player sync (PlayerListItem add/remove, SpawnPlayer, movement/teleport/head look, DestroyEntities on disconnect). Vulkan is the chosen graphics API for future client work.
