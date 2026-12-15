//! 无界面宿主：用轻量 `AgentState` 持有本机运行上下文，替代桌面端 Tauri 宿主。
//!
//! 复用从节点（`ClusterSlave`）、relay agent（`RelayAgentClient`）与压测引擎；
//! 事件通过日志与状态快照输出，不依赖 WebView。

use std::path::Path;

use parking_lot::RwLock;
use serde_json::Value;

use astroman_cluster::host::{ClusterApp, ClusterState, NodeMeta};
use astroman_cluster::protocol::{ClusterMasterSnapshot, ClusterSampleFrame, ClusterSlaveSnapshot};

use super::config::AgentConfig;
use super::state::AgentState;

pub struct HeadlessHost {
    state: AgentState,
    meta: RwLock<NodeMeta>,
}

impl HeadlessHost {
    pub fn new(data_dir: &Path, config_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|error| format!("创建数据目录失败（{}）：{error}", data_dir.display()))?;
        std::fs::create_dir_all(config_dir)
            .map_err(|error| format!("创建配置目录失败（{}）：{error}", config_dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700));
            let _ = std::fs::set_permissions(config_dir, std::fs::Permissions::from_mode(0o700));
        }
        // 通用包设备号首次启动固化为硬件指纹，保证重启/重装稳定
        astroman_cluster::identity::ensure_headless_device_id(data_dir);
        let state = AgentState::headless(data_dir.to_path_buf(), config_dir.to_path_buf())?;
        let meta = NodeMeta {
            runtime: "headless".to_string(),
            trust_level: "owned".to_string(),
            ..Default::default()
        };
        Ok(Self {
            state,
            meta: RwLock::new(meta),
        })
    }

    pub fn set_meta(&self, meta: NodeMeta) {
        *self.meta.write() = meta;
    }

    pub fn apply_config(&self, config: &AgentConfig, auto_accept_override: Option<bool>) {
        let mut meta = self.meta.write();
        meta.runtime = "headless".to_string();
        meta.trust_level = config.device.trust_or_default().to_string();
        meta.labels = config.device.labels.clone();
        meta.alias = config.device.name.clone();
        meta.max_concurrency = config.device.max_concurrency;
        meta.auto_accept = auto_accept_override.unwrap_or(config.policy.auto_accept);
    }

    pub fn state(&self) -> &AgentState {
        &self.state
    }
}

impl ClusterApp for HeadlessHost {
    fn emit_master(&self, _snapshot: ClusterMasterSnapshot) {}

    fn emit_sample_frame(&self, _frame: ClusterSampleFrame) {}

    fn emit_slave(&self, snapshot: ClusterSlaveSnapshot) {
        log::debug!(
            "从节点状态：{}（并发 {}，QPS {:.1}）",
            snapshot.status,
            snapshot.concurrent,
            snapshot.qps
        );
    }

    fn try_state(&self) -> Option<&dyn ClusterState> {
        Some(&self.state)
    }

    fn node_meta(&self) -> NodeMeta {
        self.meta.read().clone()
    }

    fn emit_relay_event(&self, event: &str, payload: Value) {
        log::info!("relay 事件 {event}：{payload}");
    }
}
