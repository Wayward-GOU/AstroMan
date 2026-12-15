//! 节点身份：硬件指纹、节点编号（AST-XXXXXX）与容器/服务形态采集。
//!
//! - `hardware_id`：跨重装稳定的硬件指纹哈希，用于同机去重与编号派生；
//! - `node_no`：由 hardware_id 确定性派生的 6 位 Crockford Base32（`AST-XXXXXX`）；
//! - `device_id`（协议现有字段）保持既有语义：桌面端读数据目录，通用包首次启动写入 hardware_id。

use std::path::Path;

use sha2::{Digest, Sha256};

use super::protocol::{ContainerFacts, NetInterface};

/// Crockford Base32 字母表（去除易混字符 I / L / O / U）
const CROCKFORD: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// 采集原始硬件标识（非空字符串集合）
fn raw_hardware_tokens() -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut push = |value: String| {
        let value = value.trim().to_string();
        if !value.is_empty() && !tokens.iter().any(|item| item == &value) {
            tokens.push(value);
        }
    };

    if let Ok(value) = std::fs::read_to_string("/etc/machine-id") {
        push(value.lines().next().unwrap_or("").trim().to_string());
    }
    if let Ok(value) = std::fs::read_to_string("/sys/class/dmi/id/product_uuid") {
        push(value.lines().next().unwrap_or("").trim().to_string());
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("ioreg")
            .args(["-rd1", "-c", "IOPlatformExpertDevice"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("IOPlatformUUID") {
                    if let Some(start) = line.find("= \"") {
                        let rest = &line[start + 3..];
                        if let Some(end) = rest.find('"') {
                            push(rest[..end].to_string());
                        }
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        if let Ok(output) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.contains("MachineGuid") {
                    if let Some(value) = line.split_whitespace().last() {
                        push(value.to_string());
                    }
                }
            }
        }
    }

    // MAC 列表：排序后参与哈希，过滤全零/虚拟常见值
    let mut macs: Vec<String> = astroman_proto::netinfo::adapters()
        .into_iter()
        .map(|item| item.mac.trim().to_ascii_lowercase())
        .filter(|mac| !mac.is_empty() && mac != "00:00:00:00:00:00")
        .collect();
    macs.sort();
    macs.dedup();
    for mac in macs {
        push(format!("mac:{mac}"));
    }

    drop(push);
    if tokens.is_empty() {
        if let Some(host) = sysinfo::System::host_name() {
            tokens.push(format!("host:{host}"));
        }
    }
    tokens
}

/// 硬件指纹（SHA-256 前 32 位十六进制）
pub fn hardware_id() -> String {
    let tokens = raw_hardware_tokens();
    let mut hasher = Sha256::new();
    for token in tokens {
        hasher.update(token.as_bytes());
        hasher.update(b"|");
    }
    let digest = hasher.finalize();
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 由硬件指纹派生节点编号：AST- + 6 位 Crockford Base32
pub fn node_no_from_hardware_id(hardware_id: &str) -> String {
    let trimmed = hardware_id.trim();
    if trimmed.is_empty() {
        return "AST-000000".to_string();
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    // 取前 30 位有效 bit（6 个 5-bit 字符）
    let value = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    let mut out = String::with_capacity(6);
    for index in 0..6 {
        let shift = 25 - index * 5;
        let symbol = ((value >> shift) & 0x1f) as usize;
        out.push(CROCKFORD[symbol] as char);
    }
    format!("AST-{out}")
}

/// 通用包首次启动时把 hardware_id 写入数据目录作为协议 device_id（桌面端保持原值）
pub fn ensure_headless_device_id(data_dir: &Path) -> String {
    let file = data_dir.join("cluster_device_id");
    if let Ok(text) = std::fs::read_to_string(&file) {
        let value = text.trim().to_string();
        if !value.is_empty() {
            return value;
        }
    }
    let id = hardware_id();
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(&file, &id);
    id
}

pub fn container_facts() -> Option<ContainerFacts> {
    let mut engine = String::new();
    if Path::new("/.dockerenv").exists() {
        engine = "docker".to_string();
    }
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    if cgroup.contains("kubepods") || cgroup.contains("/kube") {
        engine = "kubernetes".to_string();
    }
    if engine.is_empty() {
        return None;
    }
    let container_id = cgroup
        .lines()
        .filter_map(|line| line.rsplit('/').next())
        .find(|part| part.len() >= 12 && part.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(|part| part.chars().take(12).collect::<String>())
        .unwrap_or_default();
    Some(ContainerFacts {
        engine,
        container_id,
    })
}

#[allow(unreachable_code)]
pub fn service_manager() -> String {
    if container_facts().is_some() {
        return "docker".to_string();
    }
    #[cfg(target_os = "linux")]
    {
        if Path::new("/run/systemd/system").exists() {
            return "systemd".to_string();
        }
    }
    #[cfg(target_os = "macos")]
    {
        return "launchd".to_string();
    }
    #[cfg(windows)]
    {
        return "windows-service".to_string();
    }
    "none".to_string()
}

/// 采集网卡明细（复用 netinfo 适配器列表，逐个 IP 展开）
pub fn collect_interfaces() -> (Vec<NetInterface>, String) {
    let mut interfaces = Vec::new();
    let mut gateway = String::new();
    for adapter in astroman_proto::netinfo::adapters() {
        if gateway.is_empty() {
            if let Some(first) = adapter.gateway.first() {
                gateway = first.clone();
            }
        }
        for ip in adapter.ipv4.iter().chain(adapter.ipv6.iter()) {
            interfaces.push(NetInterface {
                name: adapter.name.clone(),
                ip: ip.clone(),
                mac: adapter.mac.clone(),
                up: adapter.up,
            });
        }
    }
    (interfaces, gateway)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_no_is_stable_and_uses_crockford_alphabet() {
        let first = node_no_from_hardware_id("abc123");
        let second = node_no_from_hardware_id("abc123");
        assert_eq!(first, second);
        assert_eq!(first.len(), 10);
        assert!(first.starts_with("AST-"));
        for ch in first.trim_start_matches("AST-").chars() {
            assert!(CROCKFORD.contains(&(ch as u8)));
        }
        assert_ne!(first, node_no_from_hardware_id("abc124"));
    }

    #[test]
    fn hardware_id_is_stable_non_empty_hex() {
        let value = hardware_id();
        assert!(!value.is_empty());
        assert_eq!(value.len(), 32);
        assert!(value.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_eq!(value, hardware_id());
    }

    #[test]
    fn interfaces_have_ips() {
        let (interfaces, _) = collect_interfaces();
        // 测试机至少应有回环之外的网卡；没有网卡的环境不强制失败
        for item in &interfaces {
            assert!(!item.ip.is_empty());
        }
    }
}
