//! `GET /rest/api/3/myself` — credential round-trip 검증.
//!
//! Token 인자가 `Some` 이면 그대로 사용 (저장 전 검증 시나리오), `None` 이면 file
//! 에서 read. 5상태 banner 같은 UX 가 결과 / 에러 분기로 구성됨.

use serde::{Deserialize, Serialize};

use super::error::JiraError;
use super::http::basic_auth_header;
use super::token::get_token;
use tauri::AppHandle;

#[derive(Serialize, Deserialize)]
pub struct JiraUser {
    /// Jira 내부 식별자 (`accountId`).
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "emailAddress", default)]
    pub email_address: Option<String>,
}

pub fn test_connection(
    app: &AppHandle,
    hkdf_info: &[u8],
    base_url: &str,
    email: &str,
    token: Option<&str>,
) -> Result<JiraUser, JiraError> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(JiraError::InvalidInput("base_url"));
    }
    if email.trim().is_empty() {
        return Err(JiraError::InvalidInput("email"));
    }
    let token = match token {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        _ => get_token(app, hkdf_info)?,
    };
    let auth = basic_auth_header(email, &token);
    let url = format!("{}/rest/api/3/myself", base);
    let response = ureq::get(&url)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .call();
    match response {
        Ok(resp) => resp.into_json::<JiraUser>().map_err(|e| JiraError::Parse(e.to_string())),
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(JiraError::Http { status, body })
        }
        Err(e) => Err(JiraError::Network(e.to_string())),
    }
}
