//! Process-level panic capture.
//!
//! [`install_hook`] registers a `std::panic::set_hook` that writes
//! `<config_dir>/crash-logs/<id>.json` per panic, including message / location
//! / thread / backtrace. [`read_pending`] enumerates pending logs on next
//! start (intended UX: prompt user → submit to issue tracker → [`consume`]
//! deletes the consumed entry).

pub mod hook;
pub mod store;

pub use hook::install_hook;
pub use store::{read_pending, consume, CrashLogEntry};
