//! HTTP helpers — basic auth header + minimal URL encoder.

use base64::Engine;

/// `Authorization: Basic <base64(email:token)>` (RFC 7617).
pub fn basic_auth_header(email: &str, token: &str) -> String {
    let raw = format!("{}:{}", email, token);
    let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
    format!("Basic {}", encoded)
}

/// 최소 URL-encode — alphanumeric / `-` `_` `.` `~` 외엔 %hex. `url` 크레이트 의존 회피.
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).as_bytes() {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_auth_header_format() {
        let h = basic_auth_header("user@example.com", "secret123");
        assert!(h.starts_with("Basic "));
        let encoded = h.strip_prefix("Basic ").unwrap();
        let decoded = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap();
        assert_eq!(String::from_utf8(decoded).unwrap(), "user@example.com:secret123");
    }

    #[test]
    fn urlencode_alphanumeric_pass_through() {
        assert_eq!(urlencode("AaZz09-_.~"), "AaZz09-_.~");
    }

    #[test]
    fn urlencode_special_chars_escaped() {
        assert_eq!(urlencode("a b\"c"), "a%20b%22c");
        assert_eq!(urlencode("="), "%3D");
    }
}
