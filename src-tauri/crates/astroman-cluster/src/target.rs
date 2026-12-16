//! 公网压测目标白名单
//!
//! 设计口径（见 docs/design/distributed-relay-enterprise-plan.md §7.3）：
//! - 默认拒绝：白名单为空时，不允许创建公网任务；
//! - 只做主机与端口匹配，不解析路径；
//! - 支持精确域名、`*.` 后缀、IPv4/IPv6、IPv4 CIDR、可选端口。
//!
//! 白名单只在主控侧生效：relay 只记录目标，不做拦截，
//! 这样企业可以按组织自行收紧，不需要改 relay 配置。

use std::net::{Ipv4Addr, Ipv6Addr};

/// 主机匹配规则
#[derive(Debug, Clone, PartialEq, Eq)]
enum HostRule {
    /// `*`：显式放开全部目标
    Any,
    /// 精确主机（域名小写、去掉末尾点；IP 用标准文本）
    Exact(String),
    /// `*.example.com`：匹配任意子域，不匹配根域
    Suffix(String),
    /// IPv4 CIDR
    V4 { net: u32, prefix: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TargetRule {
    host: HostRule,
    /// None 表示任意端口
    port: Option<u16>,
}

impl TargetRule {
    fn matches(&self, host: &str, port: Option<u16>) -> bool {
        if let Some(expected) = self.port {
            // 目标没写端口时用协议默认端口（http 80 / https 443），规则写了端口就按默认值比
            if port != Some(expected) {
                return false;
            }
        }
        match &self.host {
            HostRule::Any => true,
            HostRule::Exact(value) => value == host,
            HostRule::Suffix(suffix) => {
                host.len() > suffix.len()
                    && host.ends_with(suffix)
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            }
            HostRule::V4 { net, prefix } => match host.parse::<Ipv4Addr>() {
                Ok(ip) => {
                    let mask = if *prefix == 0 {
                        0
                    } else {
                        u32::MAX << (32 - *prefix)
                    };
                    (u32::from(ip) & mask) == (*net & mask)
                }
                Err(_) => false,
            },
        }
    }
}

/// 把 URL 或 `host[:port]` 拆成主机与端口；主机统一小写、去掉末尾点
pub fn split_target(raw: &str) -> (String, Option<u16>) {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    let scheme = lower
        .find("://")
        .map(|index| lower[..index].to_string())
        .unwrap_or_default();
    let rest = lower
        .find("://")
        .map(|index| &raw[index + 3..])
        .unwrap_or(raw);
    // 去掉 userinfo / 路径 / 查询串
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        // IPv6：[::1]:8443
        match stripped.split_once(']') {
            Some((host, tail)) => (
                host.to_string(),
                tail.strip_prefix(':').and_then(|value| value.parse().ok()),
            ),
            None => (stripped.trim_end_matches(']').to_string(), None),
        }
    } else {
        // 不带方括号的 IPv6（多个冒号）整体当主机，避免把最后一段当端口
        if authority.matches(':').count() > 1 {
            (authority.to_string(), None)
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) if port.chars().all(|ch| ch.is_ascii_digit()) => {
                    (host.to_string(), port.parse::<u16>().ok())
                }
                _ => (authority.to_string(), None),
            }
        }
    };
    let host = host.trim_end_matches('.').to_string();
    let default_port = match scheme.as_str() {
        "https" | "wss" => Some(443),
        "http" | "ws" => Some(80),
        _ => None,
    };
    (host, port.or(default_port))
}

/// 解析一条白名单规则；返回错误说明用于在设置页直接提示
fn parse_rule(entry: &str) -> Result<TargetRule, String> {
    let raw = entry.trim();
    if raw.is_empty() {
        return Err("空规则".to_string());
    }
    if raw == "*" {
        return Ok(TargetRule {
            host: HostRule::Any,
            port: None,
        });
    }
    // CIDR 先单独判断：split_target 会把 `/8` 当成 URL 路径截掉
    if let Some((net, prefix)) = raw.split_once('/') {
        if net.parse::<Ipv4Addr>().is_ok() {
            let prefix: u8 = prefix
                .parse()
                .map_err(|_| format!("「{raw}」的 CIDR 前缀不合法"))?;
            if prefix > 32 {
                return Err(format!("「{raw}」的 CIDR 前缀不能超过 32"));
            }
            let ip: Ipv4Addr = net
                .parse()
                .map_err(|_| format!("「{raw}」只支持 IPv4 CIDR"))?;
            return Ok(TargetRule {
                host: HostRule::V4 {
                    net: u32::from(ip),
                    prefix,
                },
                port: None,
            });
        }
    }
    let (host, port) = split_target(raw);
    if host.is_empty() {
        return Err(format!("「{raw}」缺少主机名"));
    }
    if let Some((net, prefix)) = host.split_once('/') {
        let prefix: u8 = prefix
            .parse()
            .map_err(|_| format!("「{raw}」的 CIDR 前缀不合法"))?;
        if prefix > 32 {
            return Err(format!("「{raw}」的 CIDR 前缀不能超过 32"));
        }
        let ip: Ipv4Addr = net
            .parse()
            .map_err(|_| format!("「{raw}」只支持 IPv4 CIDR"))?;
        return Ok(TargetRule {
            host: HostRule::V4 {
                net: u32::from(ip),
                prefix,
            },
            port,
        });
    }
    if let Some(suffix) = host.strip_prefix("*.") {
        if suffix.is_empty() || suffix.contains('*') {
            return Err(format!("「{raw}」的通配符只能写成 *.example.com"));
        }
        return Ok(TargetRule {
            host: HostRule::Suffix(suffix.to_string()),
            port,
        });
    }
    if host.contains('*') {
        return Err(format!("「{raw}」不支持中间通配，请用 *.example.com"));
    }
    // IPv6 用标准文本比较，避免写成压缩/展开两种形式对不上
    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        return Ok(TargetRule {
            host: HostRule::Exact(ip.to_string()),
            port,
        });
    }
    Ok(TargetRule {
        host: HostRule::Exact(host),
        port,
    })
}

/// 校验并归一化白名单：去空行、去重、保留原始书写顺序
pub fn normalize_entries(entries: &[String]) -> Result<Vec<String>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for entry in entries {
        let text = entry.trim();
        if text.is_empty() {
            continue;
        }
        parse_rule(text)?;
        let key = text.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(text.to_string());
        }
    }
    Ok(out)
}

/// 判断目标是否被白名单允许；白名单为空时一律拒绝
pub fn allows(entries: &[String], target: &str) -> bool {
    let rules: Vec<TargetRule> = entries
        .iter()
        .filter(|entry| !entry.trim().is_empty())
        .filter_map(|entry| parse_rule(entry).ok())
        .collect();
    if rules.is_empty() {
        return false;
    }
    let (host, port) = split_target(target);
    rules.iter().any(|rule| rule.matches(&host, port))
}

/// 给界面用的一句话说明
pub fn summary(entries: &[String]) -> String {
    let count = entries
        .iter()
        .filter(|entry| !entry.trim().is_empty())
        .count();
    if count == 0 {
        "未配置：公网任务默认拒绝，请先登记允许压测的目标".to_string()
    } else {
        format!("已登记 {count} 条规则，未命中的目标会被拒绝")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn empty_allowlist_denies_everything() {
        assert!(!allows(&[], "https://example.com"));
        assert!(summary(&[]).contains("默认拒绝"));
    }

    #[test]
    fn exact_domain_and_wildcard_suffix() {
        let list = rules(&["example.com", "*.api.example.com"]);
        assert!(allows(&list, "https://example.com/checkout"));
        assert!(allows(&list, "http://example.com:8080/x"));
        assert!(allows(&list, "https://v1.api.example.com"));
        assert!(!allows(&list, "https://api.example.com"), "*. 不匹配根域");
        assert!(!allows(&list, "https://example.com.evil.com"));
        assert!(!allows(&list, "https://notexample.com"));
    }

    #[test]
    fn port_rule_is_enforced() {
        let list = rules(&["example.com:8443"]);
        assert!(allows(&list, "https://example.com:8443/x"));
        assert!(!allows(&list, "https://example.com/x"));
        assert!(!allows(&list, "https://example.com:9443/x"));
    }

    #[test]
    fn ip_and_cidr_rules() {
        let list = rules(&["203.0.113.10", "10.0.0.0/8", "::1"]);
        assert!(allows(&list, "http://203.0.113.10:80/"));
        assert!(allows(&list, "http://10.20.30.40/"));
        assert!(!allows(&list, "http://11.0.0.1/"));
        assert!(allows(&list, "http://[::1]:8080/"));
    }

    #[test]
    fn invalid_rules_are_reported() {
        assert!(normalize_entries(&rules(&["*.api.*.example.com"])).is_err());
        assert!(normalize_entries(&rules(&["10.0.0.0/33"])).is_err());
        assert!(normalize_entries(&rules(&["a*b.com"])).is_err());
    }

    #[test]
    fn normalize_dedupes_and_drops_blank() {
        let list =
            normalize_entries(&rules(&["Example.com", " example.com ", "", "*.a.com"])).unwrap();
        assert_eq!(list, vec!["Example.com".to_string(), "*.a.com".to_string()]);
    }
}
