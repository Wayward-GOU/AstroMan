//! 本机管理通道：守护进程写状态文件，CLI 通过控制命令文件提交操作。
//!
//! 采用数据目录下的状态/命令文件（无平台套接字差异，Windows / macOS / Linux 通用）：
//! - `status.json`：当前状态、待处理邀请、从节点状态；
//! - `control/cmd-*.txt`：CLI 提交 `accept <id>` / `reject <id>` / `pause` / `resume`。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::config::AgentPaths;

pub const STATUS_STALE_MS: i64 = 10_000;

/// 运行中进程的并发预算快照：用于 status 解释「为什么并发上限是这个数」
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeBudget {
    pub mode: String,
    /// 本机预算（应用进程自己的上限）
    pub machine_limit: u32,
    /// 实际生效上限（再叠加 config.device.maxConcurrency）
    pub effective_limit: u32,
    /// 受限项：cpu / mem / fd / probe / manual / config
    pub limited_by: String,
    pub cores: u32,
    pub mem_gb: f64,
    pub fd_limit: u64,
    pub by_cpu: u32,
    pub by_fd: u32,
    pub by_mem: u32,
}

pub fn budget_snapshot(
    budget: &astroman_engine::config::ConcurrencyBudget,
    max_concurrency: u32,
) -> RuntimeBudget {
    let capped = max_concurrency > 0 && max_concurrency < budget.machine_limit;
    RuntimeBudget {
        mode: budget.mode.clone(),
        machine_limit: budget.machine_limit,
        effective_limit: if capped {
            max_concurrency
        } else {
            budget.machine_limit
        },
        limited_by: if capped {
            "config".to_string()
        } else {
            budget.sources.limited_by.clone()
        },
        cores: budget.sources.cores,
        mem_gb: budget.sources.mem_gb,
        fd_limit: budget.sources.fd_limit,
        by_cpu: budget.sources.by_cpu,
        by_fd: budget.sources.by_fd,
        by_mem: budget.sources.by_mem,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeStatus {
    pub state: String,
    pub transport: String,
    pub node_name: String,
    pub device_id: String,
    pub updated_at: i64,
    pub invites: Vec<serde_json::Value>,
    pub slave_status: Option<String>,
    pub active_job_id: Option<String>,
    pub allow_invite: bool,
    pub last_error: Option<String>,
    /// 本机并发预算与受限项
    pub budget: Option<RuntimeBudget>,
}

pub fn status_path(paths: &AgentPaths) -> PathBuf {
    paths.data_dir.join("status.json")
}

pub fn control_dir(paths: &AgentPaths) -> PathBuf {
    paths.data_dir.join("control")
}

pub fn write_status(paths: &AgentPaths, status: &RuntimeStatus) {
    let path = status_path(paths);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(status) {
        let _ = super::config::write_secret_file(&path, &text);
    }
}

pub fn read_status(paths: &AgentPaths) -> Option<RuntimeStatus> {
    let path = status_path(paths);
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn is_fresh(status: &RuntimeStatus) -> bool {
    status.updated_at > 0 && astroman_proto::util::now_ms() - status.updated_at <= STATUS_STALE_MS
}

pub fn submit_command(paths: &AgentPaths, command: &str) -> Result<(), String> {
    let status = read_status(paths);
    let fresh = status.as_ref().map(is_fresh).unwrap_or(false);
    if !fresh {
        return Err(
            "本机守护进程未运行，无法提交管理命令；请先执行 astroman-agent start 或 astroman-agent run"
                .to_string(),
        );
    }
    let dir = control_dir(paths);
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("创建控制目录失败（{}）：{error}", dir.display()))?;
    let name = format!(
        "cmd-{}-{}.txt",
        astroman_proto::util::now_ms(),
        std::process::id()
    );
    let path = dir.join(name);
    super::config::write_secret_file(&path, command.trim())
        .map_err(|error| format!("写入管理命令失败：{error}"))
}

pub fn drain_commands(paths: &AgentPaths) -> Vec<String> {
    let dir = control_dir(paths);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|item| item.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .and_then(|value| value.to_str())
                .map(|value| value == "txt")
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    let mut commands = Vec::new();
    for path in files {
        if let Ok(text) = std::fs::read_to_string(&path) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                commands.push(trimmed.to_string());
            }
        }
        let _ = std::fs::remove_file(&path);
    }
    commands
}

/// 清理残留的控制命令文件（启动时调用）
pub fn clear_commands(paths: &AgentPaths) {
    let dir = control_dir(paths);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let _ = std::fs::remove_file(status_path(paths));
}

/// 把命令与路径拼在一起供测试使用
#[allow(dead_code)]
pub fn command_dir_for(paths: &AgentPaths) -> &Path {
    &paths.data_dir
}
