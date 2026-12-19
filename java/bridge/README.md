# Java bridge (server side)

Минимальный мост Rust-сервер ↔ Java-процесс. Запускается как дочерний процесс
(`java -cp ... dev.ferric.bridge.Bridge`), общение — JSON-строки по stdin/stdout.

Использование:

```sh
# собрать
~/.local/opt/freesmlauncher/java/java-runtime-delta/bin/javac -d out $(find src -name '*.java')
# или через jar
jar --create --file bridge.jar -C out .

# запустить сервер с мостом
cargo run -p mc-server -- --world ./world --java-bridge ./java/bridge/out
```

Протокол см. в `Bridge.java`. Предназначен как точка расширения: сюда можно
подключить загрузку Java-модов/плагинов (Bukkit/Forge-совместимый слой) без JNI.
