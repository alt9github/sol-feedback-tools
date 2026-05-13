//! Atlassian Cloud REST v3 integration.
//!
//! Modules:
//! - [`error`] — unified `JiraError` enum
//! - [`token`] — at-rest encrypted API token storage
//! - [`http`] — basic auth header + URL encoding helpers
//! - [`adf`] — Atlassian Document Format body builder
//! - [`issue`] — create / attach_text_file / search_by_label / add_comment
//! - [`test_connection`] — `myself` endpoint round-trip
//!
//! Host (e.g. `https://example.atlassian.net`) is supplied per call; the crate
//! holds no organization defaults.

pub mod error;
pub mod token;
pub mod http;
pub mod adf;
pub mod issue;
pub mod test_connection;

pub use error::JiraError;
pub use token::{set_token, get_token, clear_token, token_status, JiraCredentialStatus};
pub use issue::{
    create_issue, attach_text_file, search_by_label, add_comment,
    JiraIssuePayload, CreatedIssue, JiraIssueSummary,
};
pub use test_connection::{test_connection, JiraUser};
