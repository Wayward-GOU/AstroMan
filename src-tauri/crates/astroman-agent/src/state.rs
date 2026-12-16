//! 无界面轻量状态：只保留压测引擎与集群客户端需要的核心上下文。
//!
//! 桌面的 `AppState` 还包含抓包、Mock、文档站、窗口等 GUI 相关字段；
//! 通用包不需要它们，这里用最小状态实现 `EngineHost` / `ClusterState`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::RwLock;
use r2d2_sqlite::SqliteConnectionManager;

use astroman_cluster::client::ClusterSlave;
use astroman_cluster::host::{ClusterState, NodeMeta};
use astroman_cluster::relay::RelayClient;
use astroman_cluster::server::ClusterMaster;
use astroman_engine::config::{
    build_client_full, compute_budget, read_settings, AppSettings, ConcurrencyBudget, PolicyState,
    StressJobRegistry,
};
use astroman_proto::policy::Policy;
use astroman_proto::util::err;
use astroman_proto::DbPool;

pub struct AgentState {
    pub pool: DbPool,
    pub data_dir: PathBuf,
    settings: RwLock<AppSettings>,
    pub stress_jobs: Arc<StressJobRegistry>,
    pub cluster_slave: ClusterSlave,
    pub cluster: ClusterMaster,
    pub cluster_relay: RelayClient,
    policy: RwLock<PolicyState>,
}

impl AgentState {
    pub fn headless(data_dir: PathBuf, config_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(err)?;
        std::fs::create_dir_all(&config_dir).map_err(err)?;
        let db_path = data_dir.join("astroman.db");
        let manager = SqliteConnectionManager::file(&db_path)
            .with_init(|conn| conn.execute_batch(&astroman_proto::db::connection_pragmas()));
        let pool = r2d2::Pool::builder()
            .max_size(8)
            .build(manager)
            .map_err(err)?;
        astroman_proto::db::init(&pool)?;
        // 主密钥：与桌面端一致，环境变量密文才能正确解密
        let secrets = astroman_proto::secret::SecretStore::bootstrap(&data_dir, &pool)?;
        astroman_proto::secret::install(secrets);
        let settings_file = config_dir.join("settings.json");
        let mut settings = read_settings(&settings_file);
        // 通用包无设置页：允许用环境变量覆盖并发预算模式，便于无头节点按机器能力手动放宽
        if let Ok(mode) = std::env::var("ASTROMAN_STRESS_BUDGET_MODE") {
            match mode.trim().to_ascii_lowercase().as_str() {
                "manual" => settings.stress_budget_mode = "manual".to_string(),
                "auto" => settings.stress_budget_mode = "auto".to_string(),
                other => log::warn!("忽略未知的 ASTROMAN_STRESS_BUDGET_MODE：{other}"),
            }
        }
        if let Ok(raw) = std::env::var("ASTROMAN_STRESS_MAX_CONCURRENT") {
            match raw.trim().parse::<i64>() {
                Ok(value) if (1..=100_000).contains(&value) => {
                    settings.stress_max_concurrent = value;
                }
                _ => log::warn!("忽略非法的 ASTROMAN_STRESS_MAX_CONCURRENT：{raw}"),
            }
        }
        let loaded = astroman_proto::policy::load(&data_dir);
        if let Err(error) = astroman_cluster::server::recover_stale_jobs(&pool) {
            log::warn!("清理上次遗留的集群任务失败：{error}");
        }
        Ok(Self {
            pool,
            data_dir,
            settings: RwLock::new(settings),
            stress_jobs: Arc::new(StressJobRegistry::new()),
            cluster_slave: ClusterSlave::default(),
            cluster: ClusterMaster::default(),
            cluster_relay: RelayClient::default(),
            policy: RwLock::new(PolicyState {
                policy: loaded.policy,
                error: loaded.error,
            }),
        })
    }

    pub fn budget(&self) -> ConcurrencyBudget {
        compute_budget(&self.settings.read(), &self.pool, &self.stress_jobs)
    }

    pub fn policy(&self) -> Policy {
        self.policy.read().policy.clone()
    }
}

impl astroman_engine::host::EngineHost for AgentState {
    fn pool(&self) -> &DbPool {
        &self.pool
    }

    fn stress_os_env_allow(&self) -> String {
        self.settings.read().stress_os_env_allow.clone()
    }

    fn stress_jobs(&self) -> &StressJobRegistry {
        &self.stress_jobs
    }

    fn client_with_options(
        &self,
        insecure: bool,
        connect_timeout_ms: u64,
        follow_redirects: bool,
        pool_max_idle: Option<usize>,
        protocol: &str,
    ) -> Result<reqwest::Client, String> {
        build_client_full(
            &self.settings.read(),
            insecure,
            connect_timeout_ms,
            follow_redirects,
            pool_max_idle,
            None,
            protocol,
        )
    }

    fn stress_limits(&self) -> (usize, u32) {
        let budget = self.budget();
        (budget.max_jobs, budget.machine_limit)
    }

    fn capacity_running(&self) -> bool {
        false
    }
}

impl ClusterState for AgentState {
    fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn budget(&self) -> ConcurrencyBudget {
        AgentState::budget(self)
    }

    fn ensure_lan(&self, ip: Option<&str>) -> Result<(), String> {
        self.policy.read().policy.ensure_lan(ip)
    }

    fn cluster_discovery_enabled(&self) -> bool {
        self.settings.read().cluster_discovery_enabled
    }

    fn slave(&self) -> &ClusterSlave {
        &self.cluster_slave
    }

    fn master(&self) -> &ClusterMaster {
        &self.cluster
    }

    fn relay(&self) -> &RelayClient {
        &self.cluster_relay
    }

    fn as_engine(&self) -> &dyn astroman_engine::host::EngineHost {
        self
    }
}

/// 用 `NodeMeta` 默认值占位，避免未使用导入告警
#[allow(dead_code)]
fn _default_meta() -> NodeMeta {
    NodeMeta::default()
}
