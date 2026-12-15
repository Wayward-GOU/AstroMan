//! 通用压测包本地配置、令牌与接入串解析。
//!
//! 配置文件与令牌分开保存（Unix 0600），日志与命令行输出不打印令牌明文。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use astroman_cluster::relay::RelayAgentConnectPayload;

/// relay 侧配置（与 `astroman://relay?...` 加入串字段对应）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RelaySettings {
    pub url: String,
    pub tunnel_port: u16,
    pub fingerprint: String,
    pub org_id: String,
    pub tls: bool,
}

impl Default for RelaySettings {
    fn default() -> Self {
        Self {
            url: String::new(),
            tunnel_port: 8443,
            fingerprint: String::new(),
            org_id: String::new(),
            tls: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceSettings {
    /// 节点展示名；空时取主机名
    pub name: String,
    pub labels: Vec<String>,
    /// owned / borrowed
    pub trust_level: String,
    /// 0 表示不额外限制（沿用本机预算）
    pub max_concurrency: u32,
}

impl DeviceSettings {
    pub fn trust_or_default(&self) -> &str {
        let value = self.trust_level.trim();
        if value.is_empty() {
            "owned"
        } else {
            value
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PolicySettings {
    /// 是否自动接受邀请；默认 true（自动加入）
    pub auto_accept: bool,
}

impl Default for PolicySettings {
    fn default() -> Self {
        Self { auto_accept: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentConfig {
    /// daemon / oneshot
    pub mode: String,
    /// lan / relay
    pub transport: String,
    pub relay: RelaySettings,
    pub device: DeviceSettings,
    pub policy: PolicySettings,
    /// 空时使用配置文件同目录的 agent.token
    pub token_file: String,
    /// 空时使用配置文件同目录的 data
    pub data_dir: String,
    pub log_level: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            mode: "daemon".to_string(),
            transport: "lan".to_string(),
            relay: RelaySettings::default(),
            device: DeviceSettings::default(),
            policy: PolicySettings::default(),
            token_file: String::new(),
            data_dir: String::new(),
            log_level: "info".to_string(),
        }
    }
}

/// 设备令牌记录（与配置文件分离，0600 保存）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceTokenRecord {
    pub device_id: String,
    pub device_token: String,
}

/// 解析后的实际使用路径
#[derive(Debug, Clone)]
pub struct AgentPaths {
    pub config_path: PathBuf,
    pub config_dir: PathBuf,
    pub token_path: PathBuf,
    pub data_dir: PathBuf,
}

fn home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile);
        }
    }
    if let (Ok(drive), Ok(path)) = (std::env::var("HOMEDRIVE"), std::env::var("HOMEPATH")) {
        let joined = format!("{drive}{path}");
        if !joined.trim().is_empty() {
            return PathBuf::from(joined);
        }
    }
    PathBuf::from(".")
}

/// 便携包模式：可执行文件同目录存在 `agent.json` 时优先使用
///
/// 下载解压即用的通用包把配置、令牌与数据都放在包目录内，
/// 这样 `./astroman-agent status` 等管理命令无需再手写 `--config`。
fn portable_config_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let candidate = dir.join("agent.json");
    candidate.exists().then_some(candidate)
}

pub fn default_config_path() -> PathBuf {
    for key in ["ASTROMAN_AGENT_CONFIG", "ASTROMAN_CONFIG"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return PathBuf::from(value);
            }
        }
    }
    if let Some(path) = portable_config_path() {
        return path;
    }
    #[cfg(target_os = "macos")]
    {
        home_dir()
            .join("Library/Application Support/AstroManAgent")
            .join("agent.json")
    }
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("APPDATA")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData/Roaming"));
        base.join("AstroMan/Agent").join("agent.json")
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        home_dir().join(".config/astroman-agent").join("agent.json")
    }
}

pub fn resolve_config_path(explicit: Option<&str>) -> PathBuf {
    explicit
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_config_path)
}

fn resolve_relative(base: &Path, value: &str) -> PathBuf {
    let path = PathBuf::from(value);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

impl AgentConfig {
    /// 读取配置；文件不存在时返回默认配置
    pub fn load_or_default(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("读取配置失败（{}）：{error}", path.display()))?;
        serde_json::from_str(&text)
            .map_err(|error| format!("配置文件不是合法 JSON（{}）：{error}", path.display()))
    }

    pub fn load_required(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err(format!(
                "找不到配置文件：{}（请先执行 enroll 或 join）",
                path.display()
            ));
        }
        Self::load_or_default(path)
    }

    /// 写配置文件并收紧权限（Unix 0600）
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建配置目录失败（{}）：{error}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("序列化配置失败：{error}"))?;
        write_secret_file(path, &text)
    }

    pub fn resolve_paths(&self, config_path: &Path, data_dir_override: Option<&str>) -> AgentPaths {
        let config_dir = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let token_path = if self.token_file.trim().is_empty() {
            config_dir.join("agent.token")
        } else {
            resolve_relative(&config_dir, self.token_file.trim())
        };
        let env_data_dir = std::env::var("ASTROMAN_DATA_DIR")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let data_dir = if let Some(override_dir) = data_dir_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            resolve_relative(&config_dir, override_dir)
        } else if let Some(dir) = env_data_dir {
            PathBuf::from(dir)
        } else if self.data_dir.trim().is_empty() {
            config_dir.join("data")
        } else {
            resolve_relative(&config_dir, self.data_dir.trim())
        };
        AgentPaths {
            config_path: config_path.to_path_buf(),
            config_dir,
            token_path,
            data_dir,
        }
    }

    pub fn effective_name(&self) -> String {
        let name = self.device.name.trim();
        if !name.is_empty() {
            return name.to_string();
        }
        let host = sysinfo::System::host_name()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "astroman-agent".to_string());
        host
    }

    pub fn effective_max_concurrency(&self, local_budget: u32) -> u32 {
        let cap = self.device.max_concurrency;
        if cap == 0 {
            local_budget
        } else {
            local_budget.min(cap)
        }
    }

    pub fn relay_payload(&self, ticket: &str) -> RelayAgentConnectPayload {
        RelayAgentConnectPayload {
            url: self.relay.url.clone(),
            org_id: self.relay.org_id.clone(),
            ticket: ticket.trim().to_string(),
            fingerprint: {
                let value = self.relay.fingerprint.trim();
                if value.is_empty() {
                    None
                } else {
                    Some(value.to_string())
                }
            },
            name: Some(self.effective_name()),
            tls: Some(self.relay.tls),
            tunnel_port: Some(self.relay.tunnel_port.max(1)),
        }
    }
}

/// 写敏感文件：临时文件 + 原子替换 + Unix 0600
pub fn write_secret_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("创建目录失败（{}）：{error}", parent.display()))?;
    }
    let temporary = path.with_extension(format!(
        "{}.tmp{}",
        path.extension()
            .and_then(|value| value.to_str())
            .unwrap_or(""),
        std::process::id()
    ));
    std::fs::write(&temporary, text)
        .map_err(|error| format!("写入文件失败（{}）：{error}", temporary.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("替换文件失败（{}）：{error}", path.display()))?;
    Ok(())
}

pub fn load_token(path: &Path) -> Result<Option<DeviceTokenRecord>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("读取设备令牌失败（{}）：{error}", path.display()))?;
    let record: DeviceTokenRecord = serde_json::from_str(&text)
        .map_err(|error| format!("设备令牌文件格式错误（{}）：{error}", path.display()))?;
    if record.device_token.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(record))
}

pub fn save_token(path: &Path, record: &DeviceTokenRecord) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record)
        .map_err(|error| format!("序列化设备令牌失败：{error}"))?;
    write_secret_file(path, &text)
}

/// 解析后的 `astroman://relay?...` 加入串
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayJoin {
    pub url: String,
    pub org_id: String,
    pub ticket: String,
    pub tunnel_port: u16,
    pub fingerprint: String,
}

/// 百分号解码（`astroman://relay` 加入串使用 encodeURIComponent 编码）
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = hex_value(bytes[index + 1]);
            let low = hex_value(bytes[index + 2]);
            if let (Some(high), Some(low)) = (high, low) {
                output.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).to_string()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// 解析 `astroman://relay?url=...&org=...&ticket=...&tunnel=...&fp=...`
pub fn parse_relay_join(raw: &str) -> Result<RelayJoin, String> {
    let text = raw.trim();
    let Some(query) = text.strip_prefix("astroman://relay") else {
        return Err("加入串应以 astroman://relay? 开头".to_string());
    };
    let query = query.strip_prefix('?').unwrap_or(query);
    if query.trim().is_empty() {
        return Err("加入串缺少参数".to_string());
    }
    let mut params: HashMap<String, String> = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        params.insert(key.to_string(), percent_decode(value));
    }
    let url = params
        .get("url")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    let org_id = params
        .get("org")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    let ticket = params
        .get("ticket")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    if url.is_empty() || org_id.is_empty() || ticket.is_empty() {
        return Err("加入串缺少中转地址、组织或票据".to_string());
    }
    let tunnel_port = params
        .get("tunnel")
        .and_then(|value| value.trim().parse::<u16>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(8443);
    let fingerprint = params
        .get("fp")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    Ok(RelayJoin {
        url,
        org_id,
        ticket,
        tunnel_port,
        fingerprint,
    })
}

/// 从主机名/系统信息拼出 relay 登记设备对象
pub fn relay_device(
    device_id: String,
    name: String,
    labels: Vec<String>,
    budget: u32,
    max_concurrency: u32,
    trust_level: &str,
) -> astroman_cluster::relay::AgentDevice {
    let effective_budget = if max_concurrency == 0 {
        budget
    } else {
        budget.min(max_concurrency)
    };
    let cores = std::thread::available_parallelism()
        .map(|value| value.get() as u32)
        .unwrap_or(4);
    let mem_gb = sysinfo::System::new().total_memory() as f64 / 1024.0 / 1024.0 / 1024.0;
    let hardware_id = astroman_cluster::identity::hardware_id();
    astroman_cluster::relay::AgentDevice {
        device_id,
        name,
        labels,
        os: sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.to_string()),
        arch: std::env::consts::ARCH.to_string(),
        cores,
        mem_gb,
        budget: effective_budget,
        version: env!("CARGO_PKG_VERSION").to_string(),
        caps: vec![
            "relay".to_string(),
            "consent".to_string(),
            "headless".to_string(),
        ],
        node_no: astroman_cluster::identity::node_no_from_hardware_id(&hardware_id),
        hardware_id,
        runtime: "headless".to_string(),
        trust_level: if trust_level.trim().is_empty() {
            "owned".to_string()
        } else {
            trust_level.trim().to_string()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_join_string_with_custom_tunnel_and_fingerprint() {
        let text = "astroman://relay?url=relay.example.com%3A18443&org=org-1&ticket=t%2Bk&tunnel=18444&fp=AB%3ACD";
        let join = parse_relay_join(text).unwrap();
        assert_eq!(join.url, "relay.example.com:18443");
        assert_eq!(join.org_id, "org-1");
        assert_eq!(join.ticket, "t+k");
        assert_eq!(join.tunnel_port, 18444);
        assert_eq!(join.fingerprint, "AB:CD");
    }

    #[test]
    fn join_string_defaults_tunnel_port_and_rejects_missing_fields() {
        let join = parse_relay_join("astroman://relay?url=127.0.0.1:443&org=o&ticket=t").unwrap();
        assert_eq!(join.tunnel_port, 8443);
        assert!(parse_relay_join("astroman://relay?url=127.0.0.1:443&org=o").is_err());
        assert!(parse_relay_join("https://example.com").is_err());
    }

    #[test]
    fn resolve_paths_uses_config_dir_and_overrides() {
        let config = AgentConfig {
            token_file: "custom.token".to_string(),
            ..Default::default()
        };
        let here = std::env::temp_dir().join("astroman-agent-test/agent.json");
        let paths = config.resolve_paths(&here, Some("alt-data"));
        assert!(paths.token_path.ends_with("custom.token"));
        assert!(paths.data_dir.ends_with("alt-data"));
        let defaults = AgentConfig::default().resolve_paths(&here, None);
        assert!(defaults.token_path.ends_with("agent.token"));
        assert!(defaults.data_dir.ends_with("data"));
    }
}
