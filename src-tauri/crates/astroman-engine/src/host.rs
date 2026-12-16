//! 压测引擎与宿主状态的解耦层。
//!
//! 桌面端由 `AppState` 实现，无界面通用包由轻量化无头状态实现；
//! 引擎只通过该 trait 读取数据库池、设置、任务注册表与 HTTP 客户端。

use reqwest::Client;

use astroman_proto::DbPool;

use crate::config::StressJobRegistry;

pub trait EngineHost: Send + Sync {
    /// 本机数据库连接池
    fn pool(&self) -> &DbPool;
    /// OS 环境变量白名单（`{{os:NAME}}`）
    fn stress_os_env_allow(&self) -> String;
    /// 压测任务注册表
    fn stress_jobs(&self) -> &StressJobRegistry;
    /// 压测专用 HTTP 客户端（沿用应用代理 / 客户端证书设置）
    fn client_with_options(
        &self,
        insecure: bool,
        connect_timeout_ms: u64,
        follow_redirects: bool,
        pool_max_idle: Option<usize>,
        protocol: &str,
    ) -> Result<Client, String>;
    /// (最多任务数, 本机并发预算)
    fn stress_limits(&self) -> (usize, u32);
    /// 本机能力检测是否正在运行
    fn capacity_running(&self) -> bool;
}
