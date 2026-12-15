//! 集群会话与宿主环境的解耦层
//!
//! 桌面端用 `TauriHost` 包装 `AppHandle` 发事件、读 `AppState`；验收 harness 用 mock
//! 运行时构造独立宿主；无界面通用包（`astroman-agent`）用轻量化无头状态实现同一宿主。
//! 会话只依赖这里的 trait，不直接绑定具体运行时。

use std::path::Path;

use astroman_engine::config::{ConcurrencyBudget, StressJobRegistry};
use astroman_engine::host::EngineHost;

use crate::client::ClusterSlave;
use crate::protocol::{ClusterMasterSnapshot, ClusterSampleFrame, ClusterSlaveSnapshot};
use crate::relay::RelayClient;
use crate::server::ClusterMaster;

/// 节点运行形态与接入策略（桌面端 / 无界面通用包上报到 NodeFacts）
#[derive(Debug, Clone)]
pub struct NodeMeta {
    pub runtime: String,
    pub trust_level: String,
    pub alias: String,
    pub labels: Vec<String>,
    pub max_concurrency: u32,
    pub auto_accept: bool,
    pub capabilities: Vec<String>,
}

impl Default for NodeMeta {
    fn default() -> Self {
        Self {
            runtime: "desktop".to_string(),
            trust_level: "owned".to_string(),
            alias: String::new(),
            labels: Vec::new(),
            max_concurrency: 0,
            auto_accept: false,
            capabilities: vec![
                "lan-presence".to_string(),
                "direct".to_string(),
                "relay".to_string(),
            ],
        }
    }
}

/// 集群会话需要的本机状态（桌面端 `AppState` 与无界面状态各自实现）
pub trait ClusterState: EngineHost + Send + Sync {
    fn data_dir(&self) -> &Path;
    fn budget(&self) -> ConcurrencyBudget;
    /// 局域网访问策略闸门
    fn ensure_lan(&self, ip: Option<&str>) -> Result<(), String>;
    fn cluster_discovery_enabled(&self) -> bool;
    fn slave(&self) -> &ClusterSlave;
    fn master(&self) -> &ClusterMaster;
    fn relay(&self) -> &RelayClient;
    /// 向上转型给引擎使用
    fn as_engine(&self) -> &dyn EngineHost;
}

/// 会话宿主：发事件 + 读取本机状态
///
/// 方法保持非泛型，才能作为 `dyn` 对象跨线程共享。
pub trait ClusterApp: Send + Sync + 'static {
    fn emit_master(&self, snapshot: ClusterMasterSnapshot);
    /// 采样帧：每秒一帧，替代逐条推送
    fn emit_sample_frame(&self, frame: ClusterSampleFrame);
    fn emit_slave(&self, snapshot: ClusterSlaveSnapshot);
    /// 读取本机状态；无界面宿主持有自己的状态，桌面端从 Tauri 托管状态借出
    fn try_state(&self) -> Option<&dyn ClusterState>;
    /// relay / 在场等事件；桌面端转发给前端，无界面宿主写日志/状态
    fn emit_relay_event(&self, event: &str, payload: serde_json::Value) {
        let _ = (event, payload);
    }

    /// 节点运行形态与接入策略；桌面端使用默认值，通用包按配置覆盖
    fn node_meta(&self) -> NodeMeta {
        NodeMeta::default()
    }
}

/// 草稿类型提示：保证 `StressJobRegistry` 在 trait 定义中可见
#[allow(dead_code)]
fn _assert_registry(_: &StressJobRegistry) {}
