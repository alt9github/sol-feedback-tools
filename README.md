# sol-feedback-tools

User feedback / Jira / panic capture toolkit for [Tauri v2](https://tauri.app/) apps.

Two top-level modules:

- **`jira`** — Atlassian Cloud REST v3. Token at-rest encryption (AES-256-GCM
  + HKDF-SHA256 over `machine-uid`), issue create / attach / search / comment,
  REST connection test. All HTTP is blocking (`ureq`).
- **`panic_log`** — Process-level panic hook → JSON dump in
  `<config>/crash-logs/<id>.json`, consumed on next app start.

The crate is a **plain wrapper** — every organization-specific value (Atlassian
host, parent issue keys, custom field IDs, label prefix, HKDF info string) is
supplied by the caller. The crate hardcodes none.

## Install

```toml
[dependencies]
sol-feedback-tools = { git = "https://github.com/alt9github/sol-feedback-tools.git", tag = "v0.1.0" }
```

## Usage

### Jira

```rust
use sol_feedback_tools::jira;

// Caller-supplied. v1 prefix lets you rotate keys without breaking older tokens.
const HKDF_INFO: &[u8] = b"mytool:jira-token:v1";

// Save a user-provided API token (encrypted at rest, 0600 on Unix).
jira::token::set_token(&app, HKDF_INFO, "user-token")?;

// Verify credentials against `/rest/api/3/myself`.
let me = jira::test_connection::test_connection(
    &app, HKDF_INFO,
    "https://example.atlassian.net",
    "user@example.com",
    None, // None → use stored token
)?;

// Create an issue. customfield_NNNNN values are caller-supplied.
let payload = jira::issue::JiraIssuePayload {
    project_key: "PROJ".into(),
    issue_type_name: "Task".into(),
    summary: "Crash on save".into(),
    description: "Steps to repro: ...".into(),
    parent_key: Some("PROJ-100".into()),
    labels: vec!["mytool".into(), "kind:bug".into()],
    extra_fields: vec![(
        "customfield_NNNNN".into(),
        serde_json::json!({ "value": "Stream A" }),
    )],
    auto_context: Some(r#"{"app_version":"1.0.0"}"#.into()),
};
let created = jira::issue::create_issue(
    &app, HKDF_INFO,
    "https://example.atlassian.net",
    "user@example.com",
    &payload,
)?;
println!("filed {}", created.url);
```

### Panic capture

```rust
use sol_feedback_tools::panic_log;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let cfg = app.path().app_config_dir().expect("config dir");
            panic_log::install_hook(cfg);
            Ok(())
        })
        .run(...);
}

// On next start — usually from a Tauri command:
let pending = panic_log::read_pending(&config_dir); // also consumes the files
```

## Storage model

- **Token** at-rest: AES-256-GCM authenticated encryption. Key is
  HKDF-SHA256(`machine-uid`, caller-supplied `info`), so a file leaked
  off-machine cannot be decrypted. Nonce is 12 random bytes per save; tampering
  fails the auth tag.
- **Trust boundary**: a single PC user account. A co-located process that
  knows the binary's `hkdf_info` can still decrypt — that's the gap OS keyring
  would close. For unsigned dev binaries OS keyring is not stable, hence
  file + AES.

## License

MIT.
