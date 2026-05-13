# Changelog

## v0.1.0 (2026-05-13)

Initial scaffolding — extracted from downstream tools.

### Rust crate (`sol-feedback-tools`)

- `jira` module:
  - `error::JiraError` — unified error enum (InvalidInput / Storage / NoToken / Http / Network / Parse).
  - `token` — at-rest encrypted API token storage. AES-256-GCM + HKDF-SHA256
    over `machine-uid` with caller-supplied `hkdf_info` for context separation.
    File written atomically; chmod 0600 on Unix. Functions: `set_token` /
    `get_token` / `clear_token` / `token_status`.
  - `http` — `basic_auth_header`, minimal `urlencode` (no `url` crate
    dependency).
  - `adf` — Atlassian Document Format builder. `text_to_adf` (issue
    description, paragraph split on blank line, optional JSON code block for
    auto-context); `comment_text_to_adf_body` (issue comment, per-line
    paragraphs).
  - `issue` — `create_issue` / `attach_text_file` / `search_by_label` /
    `add_comment`. `JiraIssuePayload::extra_fields` (Vec<(field_id, value)>)
    is the generic custom-field mechanism — the crate hardcodes no
    `customfield_NNNNN` IDs.
  - `test_connection` — round-trip against `GET /rest/api/3/myself`.
- `panic_log` module:
  - `hook::install_hook(config_dir)` — chains a global `panic::set_hook` that
    dumps `<config_dir>/crash-logs/<id>.json` with message / location /
    thread / backtrace.
  - `store::read_pending` — reads + consumes pending logs (parses + deletes
    each `.json`, including corrupt ones); sorts newest first.
  - `store::consume(id)` — single-id explicit delete helper.

### Design constraints

- All organization-specific values (Atlassian host, parent issue keys, custom
  field IDs, label prefix, HKDF info string, tool name) are caller-supplied.
  The crate holds no defaults — safe to publish on a public registry without
  leaking organizational context.
- HTTP is blocking (`ureq`) to keep dependency surface small and avoid
  pulling a Tokio runtime into Tauri apps that don't already need one.
- Token storage is file + AES-256-GCM rather than OS keyring because the
  keyring crate is unreliable on unsigned dev binaries (macOS). Production
  binaries should migrate to keyring / Stronghold after code-signing.

### Tests

20 unit tests: token round-trip / nonce-uniqueness / HKDF info separation /
tamper detection / ADF body construction / issue body field merging /
crash-log read-and-consume / empty-dir handling.
