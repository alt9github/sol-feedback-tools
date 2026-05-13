//! Feedback / Jira / panic capture toolkit for Tauri v2 apps.
//!
//! Two top-level modules:
//!
//! - [`jira`] — Atlassian Cloud REST v3 integration. Token at-rest encryption
//!   (AES-256-GCM + machine-uid-derived key), issue create / attach / search /
//!   add_comment, REST connection test. All HTTP is blocking (ureq).
//! - [`panic_log`] — Process-level panic capture. Installs a global panic hook
//!   that dumps the panic site + backtrace to `<config>/crash-logs/<id>.json`,
//!   to be consumed on next app start.
//!
//! All organization-specific values (Atlassian host, parent issue keys, label
//! prefix, tool name) are caller-supplied. This crate is a plain wrapper.

pub mod jira;
pub mod panic_log;
