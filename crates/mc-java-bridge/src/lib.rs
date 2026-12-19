//! Серверная «обратка» с Java: Rust-сервер запускает Java-процесс-мост и
//! обменивается с ним JSON-строками по stdin/stdout.
//!
//! Это не JNI: мост изолирован как дочерний процесс. Его можно расширить до
//! загрузки Java-модов/плагинов (Bukkit/Forge-совместимый слой) на стороне Java.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

pub struct JavaBridge {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<String>,
}

impl JavaBridge {
    /// Запустить мост: `java -cp <classpath> dev.ferric.bridge.Bridge`.
    /// `java_bin` — путь к java (или "java").
    pub fn start(java_bin: &str, classpath: &str) -> std::io::Result<Self> {
        let mut child = Command::new(java_bin)
            .args(["-cp", classpath, "dev.ferric.bridge.Bridge"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "no stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "no stdout"))?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = BufReader::new(stdout);
            for line in r.lines() {
                match line {
                    Ok(l) => { if tx.send(l).is_err() { break; } }
                    Err(_) => break,
                }
            }
        });
        let bridge = Self { child, stdin, rx };
        // ждём ready
        match bridge.recv_timeout(std::time::Duration::from_secs(5)) {
            Some(line) if line.contains("\"ready\"") => {
                println!("[java-bridge] готов: {line}");
            }
            Some(line) => {
                println!("[java-bridge] неожиданный ответ при старте: {line}");
            }
            None => {
                println!("[java-bridge] нет ответа ready (продолжаю)");
            }
        }
        Ok(bridge)
    }

    pub fn send_event(&mut self, name: &str, tick: u64) -> std::io::Result<()> {
        let msg = format!("{{\"type\":\"event\",\"name\":\"{}\",\"tick\":{}}}\n", escape(name), tick);
        self.stdin.write_all(msg.as_bytes())?;
        self.stdin.flush()
    }

    pub fn send_raw(&mut self, json_line: &str) -> std::io::Result<()> {
        self.stdin.write_all(json_line.as_bytes())?;
        if !json_line.ends_with('\n') { self.stdin.write_all(b"\n")?; }
        self.stdin.flush()
    }

    pub fn recv_timeout(&self, dur: std::time::Duration) -> Option<String> {
        self.rx.recv_timeout(dur).ok()
    }

    pub fn try_recv(&self) -> Option<String> {
        self.rx.try_recv().ok()
    }

    pub fn shutdown(&mut self) {
        let _ = self.send_raw("{\"type\":\"shutdown\"}");
        let _ = self.child.wait();
    }
}

impl Drop for JavaBridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_quotes() {
        assert_eq!(escape("a\"b"), "a\\\"b");
    }
}
