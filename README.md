# ferric

- wip
- minecraft 1.12.2 server rewrite in rust
- protocol 340
- native mod loader (cdylib, c abi)
- world gen, anvil/nbt, basic networking

## status

- wip
- not playable yet

## build

```sh
cargo build --release --workspace
```

## run

```sh
cargo run -p mc-server -- --world ./world --ticks 0 --bind 0.0.0.0:25565 --max-players 20
```
