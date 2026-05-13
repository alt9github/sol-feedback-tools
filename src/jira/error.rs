//! Unified Jira error variants.

#[derive(Debug, thiserror::Error)]
pub enum JiraError {
    #[error("입력값이 비어있습니다: {0}")]
    InvalidInput(&'static str),
    #[error("토큰 저장소 접근 실패: {0}")]
    Storage(String),
    #[error("저장된 토큰 없음 — Settings 에서 입력하세요")]
    NoToken,
    #[error("HTTP 오류 ({status}): {body}")]
    Http { status: u16, body: String },
    #[error("네트워크 오류: {0}")]
    Network(String),
    #[error("응답 파싱 실패: {0}")]
    Parse(String),
}

impl From<JiraError> for String {
    fn from(e: JiraError) -> String {
        e.to_string()
    }
}
