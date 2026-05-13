//! Crash log entry shape + read/consume of pending logs on app start.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const DIR_NAME: &str = "crash-logs";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CrashLogEntry {
    /// 파일 식별자 (panic 발생 시각의 ns hex). consume 후엔 의미 없음.
    pub id: String,
    /// RFC3339 UTC 시각.
    pub captured_at: String,
    /// panic 의 첫 줄.
    pub message: String,
    /// panic location (`PanicInfo::location()`).
    pub location: Option<String>,
    /// thread 이름 또는 "unnamed".
    pub thread: String,
    /// `std::backtrace::Backtrace::capture()` 결과 — `RUST_BACKTRACE` 환경변수
    /// 에 따라 빈 문자열 / disabled 메시지 / full stack.
    pub backtrace: String,
}

/// `<config_dir>/crash-logs/*.json` 을 read + parse 한 뒤 즉시 삭제 (consume).
/// 손상된 file 도 삭제 (무한 노출 방지). 최신 `captured_at` 우선 정렬.
pub fn read_pending(config_dir: &Path) -> Vec<CrashLogEntry> {
    let dir = config_dir.join(DIR_NAME);
    if !dir.exists() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        match serde_json::from_slice::<CrashLogEntry>(&bytes) {
            Ok(parsed) => {
                out.push(parsed);
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    out.sort_by(|a, b| b.captured_at.cmp(&a.captured_at));
    out
}

/// Read + delete 가 분리된 흐름이 필요한 caller 를 위한 helper — 단일 id 의
/// .json 파일을 명시적으로 삭제. 보통은 [`read_pending`] 가 자동 consume 하므로
/// 호출 필요 없음.
pub fn consume(config_dir: &Path, id: &str) -> Result<(), String> {
    let path = config_dir.join(DIR_NAME).join(format!("{id}.json"));
    if !path.exists() {
        return Ok(());
    }
    std::fs::remove_file(&path).map_err(|e| format!("consume {id} 실패: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_serializes_round_trip() {
        let e = CrashLogEntry {
            id: "1700000000_a1b2c3d4".into(),
            captured_at: "2026-05-11T00:00:00Z".into(),
            message: "boom".into(),
            location: Some("src/foo.rs:10:5".into()),
            thread: "main".into(),
            backtrace: "disabled".into(),
        };
        let s = serde_json::to_string(&e).unwrap();
        let parsed: CrashLogEntry = serde_json::from_str(&s).unwrap();
        assert_eq!(parsed.id, e.id);
        assert_eq!(parsed.message, "boom");
    }

    #[test]
    fn read_pending_empty_dir_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        // crash-logs subdir 없음 — early return.
        assert!(read_pending(tmp.path()).is_empty());
    }

    #[test]
    fn read_pending_consumes_files_and_sorts_desc() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        std::fs::create_dir_all(&dir).unwrap();
        for (id, captured_at) in [("a", "2026-05-01T00:00:00Z"), ("b", "2026-05-02T00:00:00Z")] {
            let e = CrashLogEntry {
                id: id.into(),
                captured_at: captured_at.into(),
                message: "x".into(),
                location: None,
                thread: "main".into(),
                backtrace: "".into(),
            };
            std::fs::write(dir.join(format!("{id}.json")), serde_json::to_string(&e).unwrap()).unwrap();
        }
        let out = read_pending(tmp.path());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "b"); // 최신 우선
        // consume 됐는지 확인.
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    }

    #[test]
    fn read_pending_skips_and_deletes_corrupt_files() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(DIR_NAME);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bad.json"), "not json").unwrap();
        let out = read_pending(tmp.path());
        assert!(out.is_empty());
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
    }
}
