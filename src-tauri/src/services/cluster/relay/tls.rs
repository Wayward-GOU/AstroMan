//! relay TLS 连接与证书指纹固定。
//!
//! relay 默认自签证书，因此先用 native-tls 完成握手（接受自签），
//! 再对端证书 DER 做 SHA-256 比对。指纹格式与 relay 输出一致：
//! 大写十六进制、冒号分隔，例如 `AB:CD:...`。

use std::time::Duration;

use native_tls::TlsConnector;
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_native_tls::TlsStream;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// 建立 TLS 连接并校验指纹；非回环地址必须提供指纹。
pub async fn connect(
    host: &str,
    port: u16,
    expected_fingerprint: Option<&str>,
) -> Result<TlsStream<TcpStream>, String> {
    let connector = TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|error| format!("初始化 TLS 失败：{error}"))?;
    let connector = tokio_native_tls::TlsConnector::from(connector);

    let tcp = tokio::time::timeout(HANDSHAKE_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| format!("连接 relay {host}:{port} 超时"))?
        .map_err(|error| format!("连接 relay {host}:{port} 失败：{error}"))?;

    let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, connector.connect(host, tcp))
        .await
        .map_err(|_| "TLS 握手超时".to_string())?
        .map_err(|error| format!("TLS 握手失败：{error}"))?;

    let certificate = stream
        .get_ref()
        .peer_certificate()
        .map_err(|error| format!("读取 relay 证书失败：{error}"))?
        .ok_or_else(|| "relay 未提供证书".to_string())?;
    let der = certificate
        .to_der()
        .map_err(|error| format!("解析 relay 证书失败：{error}"))?;
    let actual = der_fingerprint(&der);

    match expected_fingerprint
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(expected) => {
            if normalize_fingerprint(expected) != normalize_fingerprint(&actual) {
                return Err(format!(
                    "relay 证书指纹不匹配：期望 {}，实际 {}",
                    normalize_fingerprint(expected),
                    normalize_fingerprint(&actual)
                ));
            }
        }
        None if !is_loopback(host) => {
            return Err("relay 使用自签证书时必须提供证书指纹".to_string());
        }
        None => {}
    }
    Ok(stream)
}

/// 证书 DER 的 SHA-256，输出大写、冒号分隔。
pub fn der_fingerprint(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    digest
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn normalize_fingerprint(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_hexdigit())
        .map(|ch| ch.to_ascii_uppercase())
        .collect()
}

fn is_loopback(host: &str) -> bool {
    host == "127.0.0.1" || host == "::1" || host.eq_ignore_ascii_case("localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_uppercase_and_colon_separated() {
        let value = der_fingerprint(b"hello");
        assert!(value.contains(':'));
        assert_eq!(value.split(':').count(), 32);
        assert_eq!(value, value.to_ascii_uppercase());
    }
}
