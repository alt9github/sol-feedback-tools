//! Global panic hook — chain on top of existing hooks, write crash log to disk.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use super::store::{CrashLogEntry, DIR_NAME};

static CRASH_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Register a `std::panic::set_hook` that writes
/// `<config_dir>/crash-logs/<id>.json` per panic. Chains on top of the
/// previous hook (preserves stderr / abort default behavior).
///
/// Idempotent — calling more than once installs additional hooks (don't);
/// call exactly once near app startup.
pub fn install_hook(config_dir: PathBuf) {
    let dir = config_dir.join(DIR_NAME);
    let _ = std::fs::create_dir_all(&dir);
    let _ = CRASH_DIR.set(dir);

    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_crash_log(info);
        prev(info);
    }));
}

fn write_crash_log(info: &std::panic::PanicHookInfo<'_>) {
    let Some(dir) = CRASH_DIR.get() else { return };
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("[panic_log] dir create failed: {e}");
        return;
    }

    let message = panic_message(info);
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()));
    let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
    let backtrace = std::backtrace::Backtrace::capture().to_string();

    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let id = format!("{}_{:08x}", now.as_secs(), now.subsec_nanos());
    let captured_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);

    let entry = CrashLogEntry {
        id: id.clone(),
        captured_at,
        message,
        location,
        thread,
        backtrace,
    };
    let body = match serde_json::to_string_pretty(&entry) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[panic_log] serialize failed: {e}");
            return;
        }
    };
    let path = dir.join(format!("{}.json", id));
    if let Err(e) = std::fs::write(&path, body) {
        eprintln!("[panic_log] write failed: {e}");
    }
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(s) = payload.downcast_ref::<&str>() {
        return s.to_string();
    }
    if let Some(s) = payload.downcast_ref::<String>() {
        return s.clone();
    }
    "(non-string panic payload)".to_string()
}
