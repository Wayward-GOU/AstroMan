//! 公网 relay 控制客户端（P3）
//!
//! 与 `relay/`（Python 标准库实现）通过 TLS + NDJSON 通信：
//! - 控制面：hello / org.register / 票据 / agents.list
//! - 只维护连接、设备池与票据；不参与压测数据面（隧道在 P4 接入）
//!
//! 安全口径：relay 使用自签证书时，必须提供证书 DER 的 SHA-256 指纹；
//! 传输层先允许自签握手，再对端证书做指纹比对（等价于证书固定）。

mod agent;
mod auth;
mod control;
mod tls;

pub use agent::{AgentDevice, RelayAgentClient, RelayAgentConnectPayload, RelayAgentStatus};
pub use control::{
    PoolDevice, RelayClient, RelayConnectPayload, RelayInviteOutcome, RelayJobInfo, RelayStatus,
    RelayTaskCode, RelayTicket,
};

/// 共享协议向量测试：与 Python `relay/tests/test_vectors.py` 读取同一份文件，
/// 任一侧改字段名 / 错误码 / 握手格式而没同步时，两侧测试都会失败。
#[cfg(test)]
mod vector_tests {
    use super::control::tunnel_header;
    use serde_json::Value;

    fn load() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../protocol/vectors/control.json");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("读取协议向量 {} 失败：{error}", path.display()));
        serde_json::from_str(&text).expect("协议向量不是合法 JSON")
    }

    #[test]
    fn control_vectors_keep_required_fields() {
        let vectors = load();
        let items = vectors["control"].as_array().expect("control 必须是数组");
        assert!(!items.is_empty(), "协议向量不能为空");
        for item in items {
            let name = item["name"].as_str().unwrap_or("?");
            let message = &item["message"];
            assert!(message.is_object(), "{name} 的 message 必须是对象");
            for key in item["required"].as_array().expect("required 必须是数组") {
                let key = key.as_str().unwrap();
                assert!(
                    message.get(key).is_some(),
                    "{name} 缺少字段 {key}，与 Python 侧向量不一致"
                );
            }
        }
    }

    #[test]
    fn error_codes_are_well_formed() {
        let vectors = load();
        for item in vectors["errors"].as_array().expect("errors 必须是数组") {
            let code = item["code"].as_str().expect("错误码必须是字符串");
            assert!(code.starts_with("E_"), "{code} 不符合 E_ 前缀约定");
            assert!(item["retryable"].is_boolean(), "{code} 缺少 retryable");
        }
    }

    #[test]
    fn tunnel_handshake_matches_shared_vector() {
        let vectors = load();
        let handshake = &vectors["tunnelHandshake"];
        assert_eq!(handshake["protocol"].as_str(), Some("ASTROMAN-RELAY/1"));
        for sample in handshake["samples"].as_array().expect("samples 必须是数组") {
            let role = sample["role"].as_str().unwrap();
            let tunnel = sample["tunnelId"].as_str().unwrap();
            let ticket = sample["ticket"].as_str().unwrap();
            let expected = format!(
                "{}\r\nrole: {role}\r\ntunnel: {tunnel}\r\nticket: {ticket}\r\n",
                handshake["protocol"].as_str().unwrap()
            );
            assert_eq!(
                tunnel_header(role, tunnel, ticket),
                expected,
                "Rust 隧道握手头与共享向量不一致"
            );
        }
    }
}
