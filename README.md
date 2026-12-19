# ferric

- wip
- clean room rewrite of minecraft 1.12.2 in rust
- goal: compatible server and later client without jvm

## status

- wip
- not playable yet
- server prototype runs and accepts vanilla 1.12.2 clients (protocol 340)

## what works now

- protocol 340 framing (varint, packet encode/decode)
- packet compression (zlib, set compression threshold)
- status ping
- login (offline uuid), join game, spawn position, keepalive, chat
- chunk data sending (1.12.2 format, correct bit packing)
- basic world generation and anvil world load/save
- flat world mode (`--flat`)
- block dig/place sync (block change broadcast)
- basic multiplayer player sync (player list add/remove, spawn player, movement/teleport/look, destroy entities)
- basic chunk streaming around player
- survival/creative mode setup
- starter items on join
- server time set to ulyanovsk (utc+4)
- native mod loader (cdylib, c abi) with example mod
- java bridge process (experimental)

## planned

- full gameplay (inventory, entities, mobs, combat, crafting, redstone)
- proper lighting, biomes, structures
- full protocol coverage
- auth/encryption
- vulkan client (modern renderer, no legacy opengl fixed function)
- low end target: intel hd 505 / pentium n4200 class, small render distance, simple shaders
- shader support target (custom pipeline, complementary reimagined style as long term port goal)

## build

```sh
cargo build --release --workspace
```

## run server

```sh
cargo run -p mc-server -- --world ./world --ticks 0 --bind 0.0.0.0:25565 --max-players 20 --seed 1 --flat
```

## layout

- `crates/mc-protocol` protocol 340 packets and framing
- `crates/mc-core` world/chunk/block/item core types
- `crates/mc-world` anvil and world io
- `crates/mc-server` server loop and networking
- `crates/mc-loader` native mod loader
- `crates/mc-api` mod api (c abi)
- `mods/example-mod` example native mod
- `java/bridge` experimental java bridge
