//! Issue create / attach / search / comment — Atlassian Cloud REST v3.
//!
//! All organization-specific custom field IDs (e.g. work-stream selectors)
//! are passed in via [`JiraIssuePayload::extra_fields`] — the crate hardcodes
//! none.

use serde::{Deserialize, Serialize};

use super::adf::{comment_text_to_adf_body, text_to_adf};
use super::error::JiraError;
use super::http::{basic_auth_header, urlencode};
use super::token::get_token;
use tauri::AppHandle;

#[derive(Deserialize, Debug)]
pub struct JiraIssuePayload {
    pub project_key: String,
    pub issue_type_name: String,
    pub summary: String,
    pub description: String,
    pub parent_key: Option<String>,
    pub labels: Vec<String>,
    /// 도구별 custom field 값 — `(field_id, value)` 쌍을 그대로 `fields` 에 merge.
    /// 예: `vec![("customfield_NNNNN".into(), json!({"value": "..."}))]`.
    /// crate 는 organization specific ID 를 모르므로 caller 가 채움.
    #[serde(default)]
    pub extra_fields: Vec<(String, serde_json::Value)>,
    /// description 끝에 fenced JSON code block 으로 추가될 자동 컨텍스트.
    pub auto_context: Option<String>,
}

#[derive(Serialize)]
pub struct CreatedIssue {
    pub key: String,
    pub id: String,
    pub url: String,
}

#[derive(Serialize)]
pub struct JiraIssueSummary {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub url: String,
}

/// `POST /rest/api/3/issue`. token 은 저장된 file 에서 read.
pub fn create_issue(
    app: &AppHandle,
    hkdf_info: &[u8],
    base_url: &str,
    email: &str,
    payload: &JiraIssuePayload,
) -> Result<CreatedIssue, JiraError> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(JiraError::InvalidInput("base_url"));
    }
    if email.trim().is_empty() {
        return Err(JiraError::InvalidInput("email"));
    }
    if payload.summary.trim().is_empty() {
        return Err(JiraError::InvalidInput("summary"));
    }
    let token = get_token(app, hkdf_info)?;
    let body = build_issue_body(payload);
    let url = format!("{}/rest/api/3/issue", base);
    let auth = basic_auth_header(email, &token);
    let response = ureq::post(&url)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .set("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(15))
        .send_json(body);
    match response {
        Ok(resp) => {
            let v: serde_json::Value = resp
                .into_json()
                .map_err(|e| JiraError::Parse(e.to_string()))?;
            let key = v
                .get("key")
                .and_then(|k| k.as_str())
                .ok_or_else(|| JiraError::Parse("응답에 key 없음".into()))?
                .to_string();
            let id = v.get("id").and_then(|i| i.as_str()).unwrap_or("").to_string();
            Ok(CreatedIssue { url: format!("{}/browse/{}", base, key), key, id })
        }
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(JiraError::Http { status, body })
        }
        Err(e) => Err(JiraError::Network(e.to_string())),
    }
}

/// `POST /rest/api/3/issue/{key}/attachments` — multipart/form-data + 필수
/// `X-Atlassian-Token: no-check` 헤더 (XSRF 보호 우회 공식 가이드).
pub fn attach_text_file(
    app: &AppHandle,
    hkdf_info: &[u8],
    base_url: &str,
    email: &str,
    issue_key: &str,
    filename: &str,
    content: &str,
    content_type: Option<&str>,
) -> Result<(), JiraError> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(JiraError::InvalidInput("base_url"));
    }
    if email.trim().is_empty() {
        return Err(JiraError::InvalidInput("email"));
    }
    if issue_key.trim().is_empty() {
        return Err(JiraError::InvalidInput("issue_key"));
    }
    let token = get_token(app, hkdf_info)?;
    let boundary = format!("--sol-feedback-tools-{}", uniq_suffix());
    let ctype = content_type.unwrap_or("application/json");
    let mut body: Vec<u8> = Vec::new();
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n",
            sanitize_filename(filename),
        )
        .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {}\r\n\r\n", ctype).as_bytes());
    body.extend_from_slice(content.as_bytes());
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let auth = basic_auth_header(email, &token);
    let url = format!("{}/rest/api/3/issue/{}/attachments", base, issue_key);
    let response = ureq::post(&url)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .set("Content-Type", &format!("multipart/form-data; boundary={}", boundary))
        .set("X-Atlassian-Token", "no-check")
        .timeout(std::time::Duration::from_secs(20))
        .send_bytes(&body);
    match response {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(JiraError::Http { status, body })
        }
        Err(e) => Err(JiraError::Network(e.to_string())),
    }
}

/// `labels = "<safe_label>" ORDER BY created DESC` 로 최근 5건 조회 — dedup hint /
/// fingerprint 같은 시나리오에서 사용.
pub fn search_by_label(
    app: &AppHandle,
    hkdf_info: &[u8],
    base_url: &str,
    email: &str,
    label: &str,
) -> Result<Vec<JiraIssueSummary>, JiraError> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(JiraError::InvalidInput("base_url"));
    }
    if email.trim().is_empty() {
        return Err(JiraError::InvalidInput("email"));
    }
    let safe_label: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
        .collect();
    if safe_label.is_empty() {
        return Err(JiraError::InvalidInput("label"));
    }
    let token = get_token(app, hkdf_info)?;
    let auth = basic_auth_header(email, &token);
    let jql = format!("labels = \"{}\" ORDER BY created DESC", safe_label);
    let url = format!(
        "{}/rest/api/3/search?maxResults=5&fields=summary,status&jql={}",
        base,
        urlencode(&jql),
    );
    let response = ureq::get(&url)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .call();
    match response {
        Ok(resp) => {
            let v: serde_json::Value = resp
                .into_json()
                .map_err(|e| JiraError::Parse(e.to_string()))?;
            let issues = v.get("issues").and_then(|x| x.as_array());
            let mut out = Vec::new();
            if let Some(arr) = issues {
                for item in arr.iter().take(5) {
                    let key = item.get("key").and_then(|k| k.as_str()).unwrap_or("").to_string();
                    if key.is_empty() {
                        continue;
                    }
                    let fields = item.get("fields");
                    let summary = fields
                        .and_then(|f| f.get("summary"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    let status = fields
                        .and_then(|f| f.get("status"))
                        .and_then(|s| s.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string();
                    out.push(JiraIssueSummary {
                        url: format!("{}/browse/{}", base, key),
                        key,
                        summary,
                        status,
                    });
                }
            }
            Ok(out)
        }
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(JiraError::Http { status, body })
        }
        Err(e) => Err(JiraError::Network(e.to_string())),
    }
}

/// `POST /rest/api/3/issue/{key}/comment` — body 는 ADF (각 `\n` 이 paragraph).
pub fn add_comment(
    app: &AppHandle,
    hkdf_info: &[u8],
    base_url: &str,
    email: &str,
    issue_key: &str,
    body: &str,
) -> Result<(), JiraError> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        return Err(JiraError::InvalidInput("base_url"));
    }
    if email.trim().is_empty() {
        return Err(JiraError::InvalidInput("email"));
    }
    if issue_key.trim().is_empty() {
        return Err(JiraError::InvalidInput("issue_key"));
    }
    if body.trim().is_empty() {
        return Err(JiraError::InvalidInput("body"));
    }
    let token = get_token(app, hkdf_info)?;
    let auth = basic_auth_header(email, &token);
    let adf = comment_text_to_adf_body(body);
    let url = format!("{}/rest/api/3/issue/{}/comment", base, issue_key);
    let response = ureq::post(&url)
        .set("Authorization", &auth)
        .set("Accept", "application/json")
        .set("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(15))
        .send_json(adf);
    match response {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(JiraError::Http { status, body })
        }
        Err(e) => Err(JiraError::Network(e.to_string())),
    }
}

/// `JiraIssuePayload` → `POST /rest/api/3/issue` body. description 은 ADF.
fn build_issue_body(p: &JiraIssuePayload) -> serde_json::Value {
    let mut fields = serde_json::Map::new();
    fields.insert("project".into(), serde_json::json!({ "key": p.project_key }));
    fields.insert("issuetype".into(), serde_json::json!({ "name": p.issue_type_name }));
    fields.insert("summary".into(), serde_json::Value::String(p.summary.clone()));
    fields.insert("description".into(), text_to_adf(&p.description, p.auto_context.as_deref()));
    if let Some(parent) = &p.parent_key {
        fields.insert("parent".into(), serde_json::json!({ "key": parent }));
    }
    if !p.labels.is_empty() {
        fields.insert("labels".into(), serde_json::json!(p.labels));
    }
    for (field_id, value) in &p.extra_fields {
        fields.insert(field_id.clone(), value.clone());
    }
    serde_json::json!({ "fields": fields })
}

fn uniq_suffix() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:08x}", now.as_secs(), now.subsec_nanos())
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n' | '\\'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_issue_body_includes_required_fields() {
        let payload = JiraIssuePayload {
            project_key: "PROJ".into(),
            issue_type_name: "Task".into(),
            summary: "test".into(),
            description: "body".into(),
            parent_key: Some("PROJ-100".into()),
            labels: vec!["tool-name".into(), "kind:bug".into()],
            extra_fields: vec![(
                "customfield_NNNNN".into(),
                serde_json::json!({ "value": "Stream A" }),
            )],
            auto_context: Some("ctx".into()),
        };
        let body = build_issue_body(&payload);
        let fields = &body["fields"];
        assert_eq!(fields["project"]["key"], "PROJ");
        assert_eq!(fields["issuetype"]["name"], "Task");
        assert_eq!(fields["summary"], "test");
        assert_eq!(fields["parent"]["key"], "PROJ-100");
        assert_eq!(fields["labels"][0], "tool-name");
        assert_eq!(fields["customfield_NNNNN"]["value"], "Stream A");
        assert_eq!(fields["description"]["type"], "doc");
    }

    #[test]
    fn build_issue_body_omits_optional_fields() {
        let payload = JiraIssuePayload {
            project_key: "PROJ".into(),
            issue_type_name: "Task".into(),
            summary: "test".into(),
            description: "body".into(),
            parent_key: None,
            labels: vec![],
            extra_fields: vec![],
            auto_context: None,
        };
        let body = build_issue_body(&payload);
        let fields = &body["fields"];
        assert!(fields.get("parent").is_none());
        assert!(fields.get("labels").is_none());
    }

    #[test]
    fn sanitize_filename_strips_quotes_and_breaks() {
        assert_eq!(sanitize_filename("a\"b\nc\\d"), "abcd");
    }
}
