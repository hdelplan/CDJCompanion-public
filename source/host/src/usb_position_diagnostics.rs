//! Bounded local transport history; never writes on the polling/UI thread.
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::Path,
    sync::{LazyLock, Mutex, OnceLock, mpsc},
};
#[derive(Default)]
struct History {
    events: VecDeque<Value>,
    dropped: u64,
    write_error: Option<String>,
    write_failures: u64,
    last_write_error: Option<String>,
}
impl History {
    fn record_write_result(&mut self, result: Result<(), String>) {
        self.write_error = result.err();
        if let Some(error) = self.write_error.as_ref() {
            self.write_failures = self.write_failures.saturating_add(1);
            self.last_write_error = Some(error.clone());
        }
    }
}
static HISTORY: LazyLock<Mutex<History>> = LazyLock::new(|| Mutex::new(History::default()));
static WRITER: OnceLock<mpsc::SyncSender<Value>> = OnceLock::new();
pub(super) fn init(dir: &Path) {
    if WRITER.get().is_some() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<Value>(64);
    if WRITER.set(tx).is_err() {
        return;
    }
    let path = dir.join("usb-position-events.jsonl");
    std::thread::spawn(move || {
        use std::io::Write;
        for event in rx {
            let result = (|| -> Result<(), String> {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let result = event["result"].as_str().unwrap_or("");
                if event["event"].as_str().is_some_and(|e| {
                    matches!(
                        e,
                        "usb-discovery-state"
                            | "usb-identification-error"
                            | "usb-identification-match"
                            | "recovery"
                            | "usb-handle-close"
                    )
                }) || event["event"] == "ram-control"
                    || event["event"] == "usb-timing-test"
                    || event["event"] == "usb-handle-open"
                    || event["event"] == "ram-loop-mode-switch"
                    || result.contains("transport-error")
                    || result.contains("malformed-ram")
                    || result == "unsupported-firmware"
                {
                    let critical = path.with_file_name("usb-ram-recovery-events.jsonl");
                    if std::fs::metadata(&critical).is_ok_and(|m| m.len() >= 256 * 1024) {
                        std::fs::rename(&critical, critical.with_extension("previous.jsonl"))
                            .map_err(|e| e.to_string())?;
                    }
                    let mut options = std::fs::OpenOptions::new();
                    options.create(true).append(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    writeln!(
                        options.open(critical).map_err(|e| e.to_string())?,
                        "{event}"
                    )
                    .map_err(|e| e.to_string())?;
                }
                // Full-rate raw replies stay in the HTTP capture history; avoid
                // flooding the SD card or rotating recovery evidence away.
                if event["event"] == "ram-read"
                    && (result == "loop-scan-pending"
                        || (result == "position-accepted"
                            && event["sequence"].as_u64().unwrap_or(0) % 10 != 0))
                {
                    return Ok(());
                }
                if std::fs::metadata(&path).is_ok_and(|m| m.len() >= 256 * 1024) {
                    std::fs::rename(&path, path.with_extension("previous.jsonl"))
                        .map_err(|e| e.to_string())?;
                }
                let mut opts = std::fs::OpenOptions::new();
                opts.create(true).append(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    opts.mode(0o600);
                }
                let mut file = opts.open(&path).map_err(|e| e.to_string())?;
                writeln!(file, "{event}").map_err(|e| e.to_string())
            })();
            HISTORY.lock().unwrap().record_write_result(result);
        }
    });
}
pub(super) fn elapsed_us(at: std::time::Instant) -> u64 {
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(std::time::Instant::now);
    at.saturating_duration_since(epoch).as_micros() as u64
}
pub(super) fn event(mut value: Value) {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    value["sequence"] = json!(SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1);
    value["monoUs"] = json!(elapsed_us(std::time::Instant::now()));
    value["unixMs"] = json!(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    );
    let mut h = HISTORY.lock().unwrap();
    h.events.push_back(value.clone());
    while h.events.len() > 128 {
        h.events.pop_front();
    }
    if WRITER.get().is_some_and(|tx| tx.try_send(value).is_err()) {
        h.dropped += 1;
    }
}
pub(super) fn report() -> Value {
    let h = HISTORY.lock().unwrap();
    json!({"recentEvents":h.events,"droppedWrites":h.dropped,"writeError":h.write_error,"writeFailures":h.write_failures,"lastWriteError":h.last_write_error,"logFile":"usb-position-events.jsonl","rotationBytes":262144,"retainedFiles":2,"ramRecoveryLog":"usb-ram-recovery-events.jsonl"})
}

#[cfg(test)]
mod tests {
    use super::History;

    #[test]
    fn write_failures_remain_visible_after_the_writer_recovers() {
        let mut history = History::default();
        history.record_write_result(Err("disk full".into()));
        history.record_write_result(Ok(()));
        assert_eq!(history.write_error, None);
        assert_eq!(history.write_failures, 1);
        assert_eq!(history.last_write_error.as_deref(), Some("disk full"));
    }
}
