//! At-rest encrypted Jira API token storage.
//!
//! Storage strategy: a single file under the Tauri app's config dir, encrypted
//! with AES-256-GCM. Encryption key is HKDF-SHA256 derived from `machine-uid`
//! with caller-supplied `hkdf_info` for context separation. File is written
//! atomically and chmod'd 0600 on Unix.
//!
//! Why file (not OS keyring): in unsigned dev binaries on macOS, the keyring
//! crate's `set` round-trips successfully in the same process but `NoEntry`
//! after relaunch — known issue with code-signing requirements. file + AES
//! gives consistent behavior across dev/release. Migrate to keyring once
//! production binaries are code-signed.
//!
//! Trust boundary: PC user account. A different process on the same user
//! account that knows the binary's `hkdf_info` can decrypt — that's what OS
//! keyring would mitigate. File leaked off-machine (backup, sync folder) is
//! safe because the key depends on machine-uid.

use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Key, Nonce,
};
use base64::Engine;
use hkdf::Hkdf;
use serde::Serialize;
use sha2::Sha256;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use super::error::JiraError;

const TOKEN_FILE_NAME: &str = "jira-token";

#[derive(Serialize)]
pub struct JiraCredentialStatus {
    pub has_token: bool,
}

fn token_file_path(app: &AppHandle) -> Result<PathBuf, JiraError> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| JiraError::Storage(format!("config dir 해석 실패: {e}")))?;
    if !dir.exists() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| JiraError::Storage(format!("config dir 생성 실패: {e}")))?;
    }
    Ok(dir.join(TOKEN_FILE_NAME))
}

/// 토큰 저장 + 즉시 round-trip 검증 (decrypt 가 같은 값을 돌려주는지 확인).
///
/// `hkdf_info`: 같은 머신의 다른 도구 / 다른 버전과 key 분리용 라벨. 예:
/// `b"mytool:jira-token:v1"`. 변경 시 기존 token 복호화 불가 — 사용자 재입력 필요.
pub fn set_token(app: &AppHandle, hkdf_info: &[u8], token: &str) -> Result<(), JiraError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(JiraError::InvalidInput("token"));
    }
    let path = token_file_path(app)?;
    let blob = encrypt_token(hkdf_info, trimmed)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&blob);
    write_atomic(&path, encoded.as_bytes())?;
    set_owner_only_perm(&path)?;
    let readback = read_token(hkdf_info, &path)?;
    if readback != trimmed {
        return Err(JiraError::Storage("저장 후 round-trip 검증 실패".into()));
    }
    Ok(())
}

/// 저장된 토큰을 복호화해 반환. file 이 없으면 `Err(JiraError::NoToken)`.
pub fn get_token(app: &AppHandle, hkdf_info: &[u8]) -> Result<String, JiraError> {
    let path = token_file_path(app)?;
    if !path.exists() {
        return Err(JiraError::NoToken);
    }
    read_token(hkdf_info, &path)
}

/// 저장된 토큰 file 삭제. 없으면 no-op.
pub fn clear_token(app: &AppHandle) -> Result<(), JiraError> {
    let path = token_file_path(app)?;
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| JiraError::Storage(e.to_string()))?;
    }
    Ok(())
}

/// 토큰 존재 여부 (값은 반환 안 함 — 보안). 읽기 실패 시 에러 surface — caller 가
/// silent `false` 와 구분 가능.
pub fn token_status(app: &AppHandle, hkdf_info: &[u8]) -> Result<JiraCredentialStatus, JiraError> {
    let path = token_file_path(app)?;
    if !path.exists() {
        return Ok(JiraCredentialStatus { has_token: false });
    }
    let token = read_token(hkdf_info, &path)?;
    Ok(JiraCredentialStatus { has_token: !token.is_empty() })
}

fn read_token(hkdf_info: &[u8], path: &Path) -> Result<String, JiraError> {
    let bytes = std::fs::read(path).map_err(|e| JiraError::Storage(e.to_string()))?;
    let trimmed = bytes.trim_ascii_end();
    let blob = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .map_err(|e| JiraError::Storage(format!("base64 decode: {e}")))?;
    decrypt_token(hkdf_info, &blob)
}

fn derive_key(hkdf_info: &[u8]) -> Result<[u8; 32], JiraError> {
    let machine_id = machine_uid::get()
        .map_err(|e| JiraError::Storage(format!("machine id 조회 실패: {e}")))?;
    let hk = Hkdf::<Sha256>::new(None, machine_id.as_bytes());
    let mut okm = [0u8; 32];
    hk.expand(hkdf_info, &mut okm)
        .map_err(|e| JiraError::Storage(format!("HKDF expand: {e}")))?;
    Ok(okm)
}

fn encrypt_token(hkdf_info: &[u8], plaintext: &str) -> Result<Vec<u8>, JiraError> {
    let key_bytes = derive_key(hkdf_info)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|e| JiraError::Storage(format!("암호화 실패: {e}")))?;
    let mut out = Vec::with_capacity(nonce.len() + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt_token(hkdf_info: &[u8], blob: &[u8]) -> Result<String, JiraError> {
    if blob.len() < 12 + 16 {
        return Err(JiraError::Storage(
            "토큰 파일 손상 — 길이 부족. 저장된 토큰을 다시 입력하세요".into(),
        ));
    }
    let key_bytes = derive_key(hkdf_info)?;
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key_bytes));
    let (nonce_bytes, ciphertext) = blob.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);
    let plaintext = cipher.decrypt(nonce, ciphertext).map_err(|_| {
        JiraError::Storage(
            "토큰 복호화 실패 — file 이 다른 PC 에서 만들어졌거나 손상. 재입력 필요".into(),
        )
    })?;
    String::from_utf8(plaintext).map_err(|e| JiraError::Storage(format!("utf8: {e}")))
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<(), JiraError> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, content).map_err(|e| JiraError::Storage(e.to_string()))?;
    std::fs::rename(&tmp, path).map_err(|e| JiraError::Storage(e.to_string()))?;
    Ok(())
}

#[cfg(unix)]
fn set_owner_only_perm(path: &Path) -> Result<(), JiraError> {
    use std::os::unix::fs::PermissionsExt;
    let perm = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, perm).map_err(|e| JiraError::Storage(e.to_string()))
}

#[cfg(not(unix))]
fn set_owner_only_perm(_path: &Path) -> Result<(), JiraError> {
    // Windows: NTFS 기본 ACL — 사용자 home 안의 파일은 본인만 access. 추가 설정 불필요.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_HKDF_INFO: &[u8] = b"sol-feedback-tools:test:v1";

    #[test]
    fn aes_encrypt_decrypt_round_trip() {
        let token = "AbCdEf0123==:secret\nwith\rcrlf";
        let blob = encrypt_token(TEST_HKDF_INFO, token).expect("encrypt");
        assert!(blob.len() >= 12 + token.len() + 16);
        let back = decrypt_token(TEST_HKDF_INFO, &blob).expect("decrypt");
        assert_eq!(back, token);
    }

    #[test]
    fn aes_nonce_differs_between_encryptions() {
        let token = "x";
        let a = encrypt_token(TEST_HKDF_INFO, token).unwrap();
        let b = encrypt_token(TEST_HKDF_INFO, token).unwrap();
        assert_ne!(a, b);
        assert_eq!(decrypt_token(TEST_HKDF_INFO, &a).unwrap(), token);
        assert_eq!(decrypt_token(TEST_HKDF_INFO, &b).unwrap(), token);
    }

    #[test]
    fn aes_tampered_blob_decrypt_fails() {
        let mut blob = encrypt_token(TEST_HKDF_INFO, "real-token").unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0x01;
        assert!(decrypt_token(TEST_HKDF_INFO, &blob).is_err());
    }

    #[test]
    fn different_hkdf_info_yields_different_key() {
        let blob = encrypt_token(b"app1:v1", "secret").unwrap();
        // 다른 hkdf_info 로 decrypt 시도 → GCM 인증 실패.
        assert!(decrypt_token(b"app2:v1", &blob).is_err());
    }

    #[test]
    fn round_trip_via_temp_file() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("sft-jira-token-test-{}", std::process::id()));
        let token = "round-trip-via-disk";
        let blob = encrypt_token(TEST_HKDF_INFO, token).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(&blob);
        write_atomic(&path, encoded.as_bytes()).unwrap();
        let back = read_token(TEST_HKDF_INFO, &path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(back, token);
    }
}
