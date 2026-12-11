//! relay 组织身份派生：与 `relay/auth.py` 保持完全一致。
//!
//! 标准库没有 HKDF，双方统一用 HMAC-SHA256 + 固定域分隔：
//! - `org_id = hmac_sha256(b"astroman-org-id", org_key)[:16]` → 小写 hex
//! - `org_auth = hmac_sha256(b"astroman-org-auth", org_key)` → 小写 hex

use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use sha2::Sha256;

const ORG_ID_DOMAIN: &[u8] = b"astroman-org-id";
const ORG_AUTH_DOMAIN: &[u8] = b"astroman-org-auth";

fn hmac_sha256(domain: &[u8], key: &[u8]) -> [u8; 32] {
    let mut mac = Hmac::<Sha256>::new_from_slice(domain).expect("HMAC 支持任意 key 长度");
    mac.update(key);
    let out = mac.finalize().into_bytes();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&out);
    bytes
}

/// 由 32 字节组织密钥派生 (org_id, org_auth)，两者均为小写 hex。
pub fn derive_org(org_key: &[u8]) -> (String, String) {
    let id = hmac_sha256(ORG_ID_DOMAIN, org_key);
    let auth = hmac_sha256(ORG_AUTH_DOMAIN, org_key);
    (hex_lower(&id[..16]), hex_lower(&auth))
}

/// 解析用户输入的组织密钥：优先 hex，其次 base64（urlsafe / 标准），最后按 32 字节文本。
pub fn parse_org_key(text: &str) -> Result<Vec<u8>, String> {
    let value = text.trim();
    if value.is_empty() {
        return Err("组织密钥不能为空".to_string());
    }
    let compact: String = value
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '-' | '_'))
        .collect();
    if compact.len() >= 2
        && compact.len().is_multiple_of(2)
        && compact.chars().all(|c| c.is_ascii_hexdigit())
    {
        if let Ok(bytes) = decode_hex(&compact) {
            if bytes.len() == 32 {
                return Ok(bytes);
            }
        }
    }
    if let Ok(bytes) = URL_SAFE_NO_PAD.decode(value) {
        if bytes.len() == 32 {
            return Ok(bytes);
        }
    }
    if let Ok(bytes) = URL_SAFE.decode(value) {
        if bytes.len() == 32 {
            return Ok(bytes);
        }
    }
    if let Ok(bytes) = STANDARD_NO_PAD.decode(value) {
        if bytes.len() == 32 {
            return Ok(bytes);
        }
    }
    if let Ok(bytes) = STANDARD.decode(value) {
        if bytes.len() == 32 {
            return Ok(bytes);
        }
    }
    let plain = value.as_bytes();
    if plain.len() == 32 {
        return Ok(plain.to_vec());
    }
    Err("组织密钥必须是 32 字节（64 位 hex 或 base64）".to_string())
}

pub fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(text: &str) -> Result<Vec<u8>, String> {
    if !text.len().is_multiple_of(2) {
        return Err("hex 长度必须为偶数".to_string());
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let high = hex_value(bytes[index])?;
        let low = hex_value(bytes[index + 1])?;
        out.push((high << 4) | low);
        index += 2;
    }
    Ok(out)
}

fn hex_value(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("非法 hex 字符".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_matches_python_relay() {
        // 向量由 relay/auth.py::derive_org 生成，Rust 侧必须逐字一致
        let key =
            decode_hex("00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff").unwrap();
        let (org_id, org_auth) = derive_org(&key);
        assert_eq!(org_id, "b2a03efc2bedc9dabadf885495813673");
        assert_eq!(
            org_auth,
            "d838f8207e03f0d3fd4235e3b1f50b05795f52b31e1988809510f7941f3c56c4"
        );
    }

    #[test]
    fn parse_org_key_accepts_hex_and_base64() {
        let hex = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let from_hex = parse_org_key(hex).unwrap();
        assert_eq!(from_hex.len(), 32);
        let b64 = URL_SAFE_NO_PAD.encode(&from_hex);
        assert_eq!(parse_org_key(&b64).unwrap(), from_hex);
        assert!(parse_org_key("too-short").is_err());
    }
}
