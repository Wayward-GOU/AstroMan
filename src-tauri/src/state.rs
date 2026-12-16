use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::Manager;

pub use astroman_proto::DbPool;

#[allow(unused_imports)]
pub use astroman_engine::config::{
    auto_budget, build_client_full, build_clients, fd_limit, raise_fd_limit, read_settings,
    AppSettings, BudgetMode, BudgetSources, ConcurrencyBudget, HttpClients, JobBrief, PolicyState,
    ReserveError, ReserveErrorKind, StorageConfig, StressJob, StressJobDraft, StressJobRegistry,
    StressJobSummary, BUDGET_FD_RATIO,
};

/// 数据库文件名
pub const DB_FILE: &str = "astroman.db";
/// 旧数据库文件名（FbinHttp 时期与更早的 FinkMeter 时期），按新→旧顺序尝试
const LEGACY_DB_FILES: [&str; 2] = ["fbinhttp.db", "finkmeter.db"];
/// 旧默认数据目录名，按新→旧顺序尝试
const LEGACY_DIR_NAMES: [&str; 2] = ["FbinHttp", "FinkMeter"];
/// 旧 Tauri identifier，对应旧的配置文件目录，按新→旧顺序尝试
const LEGACY_IDENTIFIERS: [&str; 2] = ["com.fbinhttp.app", "com.finkmeter.app"];

pub struct AppState {
    pub pool: DbPool,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    /// 未自定义时的默认数据目录
    pub default_data_dir: PathBuf,
    /// 自定义数据目录的配置文件
    pub config_file: PathBuf,
    /// 当前是否使用了自定义目录
    pub is_custom: bool,
    settings_file: PathBuf,
    settings: parking_lot::RwLock<AppSettings>,
    clients: parking_lot::RwLock<HttpClients>,
    /// 压测任务注册表（多任务并行；空即空闲）
    pub stress_jobs: Arc<StressJobRegistry>,
    /// 分布式压测主节点会话（多任务；空闲时不占资源）
    pub cluster: crate::services::cluster::server::ClusterMaster,
    /// 分布式压测从节点会话（同一进程只允许一个）
    pub cluster_slave: crate::services::cluster::client::ClusterSlave,
    /// 公网 relay 控制客户端（设备池 / 票据 / 连接状态）
    pub cluster_relay: crate::services::cluster::relay::RelayClient,
    /// 公网 relay agent 客户端（被邀请端：登记 / 同意 / 隧道）
    pub cluster_relay_agent: crate::services::cluster::relay::RelayAgentClient,
    /// 本机施压能力检测（全局单例，与压测互斥）
    pub capacity: crate::commands::capacity::CapacityState,
    /// AI 在途请求的取消标记：requestId → 取消位
    pub ai_cancels: Arc<parking_lot::Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// 套件运行的取消标记：runId → 取消位（按运行隔离，不用全局单例）
    pub test_cancels: Arc<parking_lot::Mutex<HashMap<i64, Arc<AtomicBool>>>>,
    /// 在途 HTTP 请求的取消标记：requestId → 取消位（4.6 取消能力）
    pub http_cancels: Arc<parking_lot::Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// 重任务互斥锁：备份 / VACUUM / integrity_check 与压测互斥（4.0.2）
    pub heavy_ops: Arc<parking_lot::Mutex<()>>,
    /// 抓包代理管理器：独立 runtime，空闲时不占资源
    pub capture: crate::capture::CaptureManager,
    /// 接口文档草稿缓存：draft_id → IR（TTL / LRU）
    pub docs_cache: crate::docs::cache::DocsCache,
    /// 只读文档站：进程内最多一个实例，空闲时不占资源
    pub docs_site: crate::services::docs_site::DocsSite,
    /// 本地 Mock Server：最多 3 个项目实例，空闲时不占资源
    pub mock: crate::services::mock::server::MockServer,
    /// SSE / WebSocket 实时会话（G-09）
    pub realtime: crate::services::realtime::RealtimeManager,
    /// 启动时固定的性能档位（P-05），运行中不随内存变化
    pub profile: parking_lot::RwLock<crate::services::profile::ActiveProfile>,
    /// 企业策略（policy.json），管理员改文件后可热加载
    pub policy: parking_lot::RwLock<PolicyState>,
}

impl AppState {
    pub fn new(app: &tauri::AppHandle) -> Result<Self, String> {
        // 产品已更名为 AstroMan，默认数据目录改为 AstroMan；
        // 依次尝试 FbinHttp / FinkMeter 旧目录，老数据继续可用
        let base_data_dir = app.path().data_dir().map_err(crate::util::err)?;
        let default_data_dir = base_data_dir.join("AstroMan");
        for (index, legacy_name) in LEGACY_DIR_NAMES.iter().enumerate() {
            let legacy_dir = base_data_dir.join(legacy_name);
            migrate_legacy_dir(&legacy_dir, &default_data_dir, LEGACY_DB_FILES[index]);
        }
        let config_dir = app.path().app_config_dir().map_err(crate::util::err)?;
        // identifier 已改为 com.astroman.app，先把旧配置目录里的 json
        //（storage.json / settings.json / 窗口状态）复制过来，升级后配置不丢
        if let Ok(base_config_dir) = app.path().config_dir() {
            for legacy_id in LEGACY_IDENTIFIERS {
                migrate_legacy_config(&base_config_dir.join(legacy_id), &config_dir);
            }
        }
        std::fs::create_dir_all(&config_dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
        let config_file = config_dir.join("storage.json");

        let custom_dir = read_storage_config(&config_file);
        // 上次排队中的恢复：必须在任何连接建立之前完成文件替换
        let restore_target = custom_dir
            .clone()
            .unwrap_or_else(|| default_data_dir.clone());
        if crate::backup::has_pending_restore(&config_file) {
            match crate::backup::apply_pending_restore(&config_file, &restore_target) {
                Ok(Some(path)) => log::info!("启动时完成备份恢复：{path}"),
                Ok(None) => {}
                Err(error) => log::error!("恢复备份失败：{error}"),
            }
        }
        let (data_dir, pool, is_custom) = match custom_dir {
            Some(dir) if dir != default_data_dir => match open_pool(&dir) {
                Ok(pool) => (dir, pool, true),
                Err(error) => {
                    // 自定义目录不可用时回退到默认目录，避免应用无法启动；
                    // 保留 storage.json，目录恢复后下次启动仍会使用原位置
                    log::warn!(
                        "自定义数据目录不可用（{error}），本次回退到默认目录：{}",
                        default_data_dir.display()
                    );
                    (
                        default_data_dir.clone(),
                        open_pool(&default_data_dir)?,
                        false,
                    )
                }
            },
            _ => (
                default_data_dir.clone(),
                open_pool(&default_data_dir)?,
                false,
            ),
        };

        // 清理上次崩溃残留的无主报告 / 工作目录（文档 7.6）
        if let Ok(conn) = pool.get() {
            crate::report_builder::cleanup_orphans(&conn, &data_dir);
        }

        // 主密钥：钥匙串 / 口令 / 文件，并顺手把历史明文加密（4.2）
        let secrets = crate::secret::SecretStore::bootstrap(&data_dir, &pool)?;
        crate::secret::install(secrets);

        let db_path = data_dir.join(DB_FILE);
        let settings_file = config_dir.join("settings.json");
        let settings = read_settings(&settings_file);
        let clients = build_clients(&settings)?;
        let profile = crate::services::profile::active(&settings.performance_mode);
        let policy = crate::services::policy::load(&data_dir);
        if let Err(error) = crate::services::cluster::server::recover_stale_jobs(&pool) {
            log::warn!("清理上次遗留的集群任务失败：{error}");
        }

        let capture =
            crate::capture::CaptureManager::new_with_limits(data_dir.clone(), profile.limits);
        Ok(Self {
            pool,
            data_dir,
            db_path,
            default_data_dir,
            config_file,
            is_custom,
            settings_file,
            settings: parking_lot::RwLock::new(settings),
            clients: parking_lot::RwLock::new(clients),
            stress_jobs: Arc::new(StressJobRegistry::new()),
            cluster: crate::services::cluster::server::ClusterMaster::default(),
            cluster_slave: crate::services::cluster::client::ClusterSlave::default(),
            cluster_relay: crate::services::cluster::relay::RelayClient::default(),
            cluster_relay_agent: crate::services::cluster::relay::RelayAgentClient::default(),
            capacity: crate::commands::capacity::CapacityState::default(),
            ai_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            test_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            http_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            heavy_ops: Arc::new(parking_lot::Mutex::new(())),
            capture,
            docs_cache: crate::docs::cache::DocsCache::new(),
            docs_site: crate::services::docs_site::DocsSite::default(),
            mock: crate::services::mock::server::MockServer::default(),
            realtime: crate::services::realtime::RealtimeManager::default(),
            profile: parking_lot::RwLock::new(profile),
            policy: parking_lot::RwLock::new(PolicyState {
                policy: policy.policy,
                error: policy.error,
            }),
        })
    }

    /// 无窗口初始化：CLI 与测试用，数据目录 / 配置目录由调用方给出
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn headless(
        data_dir: std::path::PathBuf,
        config_dir: std::path::PathBuf,
    ) -> Result<Self, String> {
        let db_path = data_dir.join(DB_FILE);
        Self::headless_at(data_dir, config_dir, db_path)
    }

    /// 无窗口初始化并指定数据库文件路径（CLI `--db`）
    pub fn headless_at(
        data_dir: std::path::PathBuf,
        config_dir: std::path::PathBuf,
        db_path: std::path::PathBuf,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&config_dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
        let pool = open_pool_path(&db_path)?;
        let settings_file = config_dir.join("settings.json");
        let settings = read_settings(&settings_file);
        let clients = build_clients(&settings)?;
        let profile = crate::services::profile::active(&settings.performance_mode);
        let secrets = crate::secret::SecretStore::bootstrap(&data_dir, &pool)?;
        crate::secret::install(secrets);
        let policy = crate::services::policy::load(&data_dir);
        if let Err(error) = crate::services::cluster::server::recover_stale_jobs(&pool) {
            log::warn!("清理上次遗留的集群任务失败：{error}");
        }
        let capture =
            crate::capture::CaptureManager::new_with_limits(data_dir.clone(), profile.limits);
        Ok(Self {
            pool,
            db_path,
            default_data_dir: data_dir.clone(),
            data_dir,
            config_file: config_dir.join("storage.json"),
            is_custom: false,
            settings_file,
            settings: parking_lot::RwLock::new(settings),
            clients: parking_lot::RwLock::new(clients),
            stress_jobs: Arc::new(StressJobRegistry::new()),
            cluster: crate::services::cluster::server::ClusterMaster::default(),
            cluster_slave: crate::services::cluster::client::ClusterSlave::default(),
            cluster_relay: crate::services::cluster::relay::RelayClient::default(),
            cluster_relay_agent: crate::services::cluster::relay::RelayAgentClient::default(),
            capacity: crate::commands::capacity::CapacityState::default(),
            ai_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            test_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            http_cancels: Arc::new(parking_lot::Mutex::new(HashMap::new())),
            heavy_ops: Arc::new(parking_lot::Mutex::new(())),
            capture,
            docs_cache: crate::docs::cache::DocsCache::new(),
            docs_site: crate::services::docs_site::DocsSite::default(),
            mock: crate::services::mock::server::MockServer::default(),
            realtime: crate::services::realtime::RealtimeManager::default(),
            profile: parking_lot::RwLock::new(profile),
            policy: parking_lot::RwLock::new(PolicyState {
                policy: policy.policy,
                error: policy.error,
            }),
        })
    }

    /// 返回客户端句柄（内部为 Arc，克隆开销很小）
    pub fn client(&self, insecure: bool) -> reqwest::Client {
        let clients = self.clients.read();
        if insecure {
            clients.insecure.clone()
        } else {
            clients.normal.clone()
        }
    }

    /// 手工发送用客户端：不自动跟随重定向，跟随与否完全由 send_chain 决定
    pub fn manual_client(&self, insecure: bool) -> reqwest::Client {
        let clients = self.clients.read();
        if insecure {
            clients.manual_insecure.clone()
        } else {
            clients.manual.clone()
        }
    }

    /// 建连探针（普通请求计时用）
    pub fn connector_probe(&self) -> std::sync::Arc<crate::net_probe::ConnectorProbe> {
        self.clients.read().probe.clone()
    }

    /// 按请求覆盖生成一次性客户端：协议偏好、连接超时、是否跟随重定向
    ///
    /// 只在用户显式改了协议或超时时调用——一次性客户端会丢掉连接池，
    /// 换来的好处是「改动只影响这次请求」，符合 4.6「按请求网络覆盖」的语义。
    pub fn client_for_request(
        &self,
        insecure: bool,
        http1_only: bool,
        connect_timeout_ms: Option<u64>,
        follow_redirects: bool,
    ) -> Result<
        (
            reqwest::Client,
            std::sync::Arc<crate::net_probe::ConnectorProbe>,
        ),
        String,
    > {
        let probe = crate::net_probe::ConnectorProbe::new();
        let client = build_client_full(
            &self.settings.read(),
            insecure,
            connect_timeout_ms.unwrap_or(10_000),
            follow_redirects,
            None,
            Some(probe.clone()),
            if http1_only { "http1" } else { "auto" },
        )?;
        Ok((client, probe))
    }

    pub fn settings(&self) -> AppSettings {
        self.settings.read().clone()
    }

    /// 当前性能档位（启动时固定，切换设置后立即重算）
    pub fn profile(&self) -> crate::services::profile::ActiveProfile {
        *self.profile.read()
    }

    /// 当前生效的企业策略（克隆，避免长期持锁）
    pub fn policy(&self) -> crate::services::policy::Policy {
        self.policy.read().policy.clone()
    }

    /// 压测并行限制：(最多任务数, 本机并发预算)
    ///
    /// v1.1.2 起不再有固定 3 个任务、2000 并发的硬编码：任务数 0 = 不限，
    /// 并发按 CPU / 内存 / 文件句柄 / 能力检测自动计算，或由用户手动指定。
    pub fn stress_limits(&self) -> (usize, u32) {
        let budget = self.budget();
        (budget.max_jobs, budget.machine_limit)
    }

    /// 计算当前生效的并发预算（自动或手动）
    pub fn budget(&self) -> ConcurrencyBudget {
        astroman_engine::config::compute_budget(
            &self.settings.read(),
            &self.pool,
            &self.stress_jobs,
        )
    }

    /// 更新预算模式并落盘；返回更新后的预算
    pub fn set_budget(
        &self,
        mode: &str,
        manual_limit: Option<i64>,
    ) -> Result<ConcurrencyBudget, String> {
        let mut next = self.settings();
        next.stress_budget_mode = BudgetMode::normalize(mode).as_str().to_string();
        if let Some(limit) = manual_limit {
            next.stress_max_concurrent = limit.clamp(1, 100_000);
        }
        self.update_settings(next)?;
        Ok(self.budget())
    }

    /// 策略文件解析错误（没有错误时为 None）
    pub fn policy_error(&self) -> Option<String> {
        self.policy.read().error.clone()
    }

    /// 策略文件位置
    pub fn policy_path(&self) -> PathBuf {
        crate::services::policy::policy_path(&self.data_dir)
    }

    /// 重新读取 policy.json（管理员改完文件后无需重启）
    pub fn reload_policy(&self) {
        let loaded = crate::services::policy::load(&self.data_dir);
        *self.policy.write() = PolicyState {
            policy: loaded.policy,
            error: loaded.error,
        };
    }

    /// 构建带自定义连接参数的客户端（压测等场景），代理与证书配置沿用应用设置
    ///
    /// `pool_max_idle` 为空时沿用默认的空闲连接上限；压测需按峰值并发放开，
    /// 普通请求保持默认值，避免无谓的 fd 与内存占用。
    pub fn client_with_options(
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

    /// 应用新的网络设置：先重建客户端，成功后再落盘，避免配置与运行态不一致
    pub fn update_settings(&self, next: AppSettings) -> Result<AppSettings, String> {
        let mut next = next;
        next.performance_mode =
            crate::services::profile::normalize_mode(&next.performance_mode).to_string();
        next.ai_permission_mode =
            crate::services::ai_policy::normalize_mode(&next.ai_permission_mode).to_string();
        // 预算与回退链归一化：负数 / NaN 归零，回退链只保留数字 id 并去重
        if !next.monthly_budget.is_finite() || next.monthly_budget < 0.0 {
            next.monthly_budget = 0.0;
        }
        next.summary_provider_id = next.summary_provider_id.max(0);
        // 并发预算：模式归一化，手动值允许 1..=100000，不再有 2000 硬上限
        next.stress_budget_mode = BudgetMode::normalize(&next.stress_budget_mode)
            .as_str()
            .to_string();
        if next.stress_max_concurrent <= 0 {
            next.stress_max_concurrent = 1000;
        }
        next.stress_max_concurrent = next.stress_max_concurrent.clamp(1, 100_000);
        next.stress_max_jobs = next.stress_max_jobs.max(0);
        next.cluster_invite_policy =
            crate::services::cluster::presence::normalize_policy(&next.cluster_invite_policy);
        let mut seen = std::collections::HashSet::new();
        next.ai_fallback_ids = next
            .ai_fallback_ids
            .split(',')
            .filter_map(|item| item.trim().parse::<i64>().ok())
            .filter(|id| *id > 0 && seen.insert(*id))
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let clients = build_clients(&next)?;
        let profile = crate::services::profile::active(&next.performance_mode);
        let text = serde_json::to_string_pretty(&next).map_err(crate::util::err)?;
        std::fs::write(&self.settings_file, text).map_err(|e| format!("保存网络设置失败：{e}"))?;
        *self.clients.write() = clients;
        // 档位切换立即生效：抓包预算与单响应上限同步更新
        self.capture.set_limits(profile.limits);
        *self.profile.write() = profile;
        *self.settings.write() = next.clone();
        Ok(next)
    }

    /// AI-12：失败回退链（已归一化，空 = 关闭）
    pub fn ai_fallback_ids(&self) -> Vec<i64> {
        self.settings
            .read()
            .ai_fallback_ids
            .split(',')
            .filter_map(|item| item.trim().parse::<i64>().ok())
            .filter(|id| *id > 0)
            .collect()
    }

    /// 登记一个在途 AI 请求，返回它的取消标记
    pub fn ai_register(&self, id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.ai_cancels.lock().insert(id.to_string(), flag.clone());
        flag
    }

    /// 请求停止：找到在途请求并置位，返回是否命中
    pub fn ai_request_cancel(&self, id: &str) -> bool {
        if let Some(flag) = self.ai_cancels.lock().get(id) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// 请求结束后释放登记，避免长期占用
    pub fn ai_release(&self, id: &str) {
        self.ai_cancels.lock().remove(id);
    }

    /// 登记一个在途 HTTP 请求，返回取消位（4.6）
    pub fn http_register(&self, id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.http_cancels
            .lock()
            .insert(id.to_string(), flag.clone());
        flag
    }

    /// 请求停止某个在途 HTTP 请求，返回是否命中
    pub fn http_cancel(&self, id: &str) -> bool {
        match self.http_cancels.lock().get(id) {
            Some(flag) => {
                flag.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    pub fn http_release(&self, id: &str) {
        self.http_cancels.lock().remove(id);
    }

    /// 登记一次套件运行的取消标记
    pub fn test_register(&self, run_id: i64) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.test_cancels.lock().insert(run_id, flag.clone());
        flag
    }

    /// 请求停止某次套件运行，返回是否命中
    pub fn test_cancel_run(&self, run_id: i64) -> bool {
        match self.test_cancels.lock().get(&run_id) {
            Some(flag) => {
                flag.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    pub fn test_release(&self, run_id: i64) {
        self.test_cancels.lock().remove(&run_id);
    }
}

/// 把旧版默认目录的数据库文件复制到新目录（只在目标还没有数据库时执行，不覆盖任何数据）
fn migrate_legacy_dir(legacy_dir: &Path, target_dir: &Path, legacy_db_file: &str) {
    let target_db = target_dir.join(DB_FILE);
    if target_db.exists() {
        return;
    }
    let legacy_db = legacy_dir.join(legacy_db_file);
    if !legacy_db.exists() {
        return;
    }
    if let Err(error) = std::fs::create_dir_all(target_dir) {
        log::warn!("创建新的数据目录失败：{error}");
        return;
    }
    if let Err(error) = std::fs::copy(&legacy_db, &target_db) {
        log::warn!("迁移旧数据库失败：{error}");
        return;
    }
    // WAL / SHM 一起带上，避免丢失尚未合并的事务
    for suffix in ["-wal", "-shm"] {
        let from = legacy_dir.join(format!("{legacy_db_file}{suffix}"));
        if from.exists() {
            let _ = std::fs::copy(&from, target_dir.join(format!("{DB_FILE}{suffix}")));
        }
    }
    log::info!(
        "已把旧数据目录 {:?} 中的 {legacy_db_file} 迁移到 {:?}，原目录保留可自行删除",
        legacy_dir,
        target_dir
    );
}

/// 把旧 identifier 配置目录里的 json（storage / settings / 窗口状态）复制到新目录
/// 只在目标文件不存在时复制，不覆盖任何已有配置
fn migrate_legacy_config(legacy_dir: &Path, target_dir: &Path) {
    if !legacy_dir.is_dir() {
        return;
    }
    if let Err(error) = std::fs::create_dir_all(target_dir) {
        log::warn!("创建新的配置目录失败：{error}");
        return;
    }
    let entries = match std::fs::read_dir(legacy_dir) {
        Ok(entries) => entries,
        Err(error) => {
            log::warn!("读取旧配置目录失败：{error}");
            return;
        }
    };
    let mut copied = 0;
    for entry in entries.flatten() {
        let from = entry.path();
        if !from.is_file() || from.extension().and_then(|v| v.to_str()) != Some("json") {
            continue;
        }
        let Some(name) = from.file_name() else {
            continue;
        };
        let to = target_dir.join(name);
        if to.exists() {
            continue;
        }
        match std::fs::copy(&from, &to) {
            Ok(_) => copied += 1,
            Err(error) => log::warn!("迁移旧配置 {:?} 失败：{error}", from),
        }
    }
    if copied > 0 {
        log::info!(
            "已从旧配置目录 {:?} 迁移 {copied} 个配置文件到 {:?}",
            legacy_dir,
            target_dir
        );
    }
}

fn open_pool(data_dir: &Path) -> Result<DbPool, String> {
    std::fs::create_dir_all(data_dir).map_err(crate::util::err)?;
    let db_path = data_dir.join(DB_FILE);
    // 若该目录下只有旧数据库（fbinhttp.db / finkmeter.db），重命名为新文件名
    if !db_path.exists() {
        for legacy_name in LEGACY_DB_FILES {
            let legacy = data_dir.join(legacy_name);
            if legacy.exists() {
                log::info!("检测到旧数据库 {legacy_name}，重命名为 {DB_FILE}");
                match std::fs::rename(&legacy, &db_path) {
                    Ok(()) => {
                        // WAL / SHM 跟着主库一起改名，否则最近未 checkpoint 的事务会丢
                        for suffix in ["-wal", "-shm"] {
                            let from = data_dir.join(format!("{legacy_name}{suffix}"));
                            if from.exists() {
                                let to = data_dir.join(format!("{DB_FILE}{suffix}"));
                                if to.exists() {
                                    let _ = std::fs::remove_file(&to);
                                }
                                if let Err(error) = std::fs::rename(&from, &to) {
                                    log::warn!("旧数据库附属文件 {suffix} 改名失败：{error}");
                                }
                            }
                        }
                    }
                    Err(error) => log::warn!("旧数据库重命名失败：{error}"),
                }
                break;
            }
        }
    }
    let manager = SqliteConnectionManager::file(&db_path)
        .with_init(|conn| conn.execute_batch(&crate::db::connection_pragmas()));
    let pool = Pool::builder()
        .max_size(8)
        .build(manager)
        .map_err(crate::util::err)?;
    // 结构升级前先留一份快照（失败即中止，避免升级到一半无法回退）
    let db_dir = db_path
        .parent()
        .map(|dir| dir.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    crate::backup::snapshot_before_migrate(&pool, &db_dir)?;
    crate::db::init(&pool)?;
    Ok(pool)
}

/// 直接按数据库文件路径建池（CLI `--db` 可能与数据目录内的默认文件名不同）
fn open_pool_path(db_path: &Path) -> Result<DbPool, String> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).map_err(crate::util::err)?;
    }
    let manager = SqliteConnectionManager::file(db_path)
        .with_init(|conn| conn.execute_batch(&crate::db::connection_pragmas()));
    let pool = Pool::builder()
        .max_size(8)
        .build(manager)
        .map_err(crate::util::err)?;
    let db_dir = db_path
        .parent()
        .map(|dir| dir.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    crate::backup::snapshot_before_migrate(&pool, &db_dir)?;
    crate::db::init(&pool)?;
    Ok(pool)
}

/// 解析本次启动会使用的数据目录（日志初始化需要它，早于 AppState 构建）
pub fn resolve_data_dir(app: &tauri::AppHandle) -> PathBuf {
    let base = app.path().data_dir().unwrap_or_else(|_| PathBuf::from("."));
    let default_dir = base.join("AstroMan");
    let config_dir = app
        .path()
        .app_config_dir()
        .unwrap_or_else(|_| default_dir.clone());
    match read_storage_config(&config_dir.join("storage.json")) {
        Some(dir) if dir != default_dir && dir.exists() => dir,
        _ => default_dir,
    }
}

/// 读取已保存的自定义数据目录
pub fn read_storage_config(config_file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_file).ok()?;
    let config: StorageConfig = serde_json::from_str(&text).ok()?;
    if config.data_dir.trim().is_empty() {
        return None;
    }
    Some(PathBuf::from(config.data_dir))
}

impl astroman_engine::host::EngineHost for AppState {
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
        AppState::client_with_options(
            self,
            insecure,
            connect_timeout_ms,
            follow_redirects,
            pool_max_idle,
            protocol,
        )
    }

    fn stress_limits(&self) -> (usize, u32) {
        AppState::stress_limits(self)
    }

    fn capacity_running(&self) -> bool {
        self.capacity.is_running()
    }
}

impl astroman_cluster::host::ClusterState for AppState {
    fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn budget(&self) -> ConcurrencyBudget {
        AppState::budget(self)
    }

    fn ensure_lan(&self, ip: Option<&str>) -> Result<(), String> {
        self.policy().ensure_lan(ip)
    }

    fn cluster_discovery_enabled(&self) -> bool {
        self.settings().cluster_discovery_enabled
    }

    fn slave(&self) -> &astroman_cluster::client::ClusterSlave {
        &self.cluster_slave
    }

    fn master(&self) -> &astroman_cluster::server::ClusterMaster {
        &self.cluster
    }

    fn relay(&self) -> &astroman_cluster::relay::RelayClient {
        &self.cluster_relay
    }

    fn as_engine(&self) -> &dyn astroman_engine::host::EngineHost {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("astroman-{tag}-{}-{stamp}", std::process::id()))
    }

    #[test]
    fn migrates_legacy_db_with_wal_and_shm() {
        let root = temp_root("db");
        let legacy = root.join("FbinHttp");
        let target = root.join("AstroMan");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("fbinhttp.db"), b"main").unwrap();
        std::fs::write(legacy.join("fbinhttp.db-wal"), b"wal").unwrap();
        std::fs::write(legacy.join("fbinhttp.db-shm"), b"shm").unwrap();

        migrate_legacy_dir(&legacy, &target, "fbinhttp.db");

        assert_eq!(std::fs::read(target.join("astroman.db")).unwrap(), b"main");
        assert_eq!(
            std::fs::read(target.join("astroman.db-wal")).unwrap(),
            b"wal"
        );
        assert_eq!(
            std::fs::read(target.join("astroman.db-shm")).unwrap(),
            b"shm"
        );
        // 目标已存在时不覆盖
        std::fs::write(legacy.join("fbinhttp.db"), b"new").unwrap();
        migrate_legacy_dir(&legacy, &target, "fbinhttp.db");
        assert_eq!(std::fs::read(target.join("astroman.db")).unwrap(), b"main");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_config_json_without_overwrite() {
        let root = temp_root("cfg");
        let legacy = root.join("com.fbinhttp.app");
        let target = root.join("com.astroman.app");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("storage.json"), "old").unwrap();
        std::fs::write(legacy.join("settings.json"), "old-settings").unwrap();
        migrate_legacy_config(&legacy, &target);
        assert_eq!(
            std::fs::read_to_string(target.join("storage.json")).unwrap(),
            "old"
        );
        assert_eq!(
            std::fs::read_to_string(target.join("settings.json")).unwrap(),
            "old-settings"
        );
        // 已有值不被旧配置覆盖
        std::fs::write(legacy.join("storage.json"), "older").unwrap();
        std::fs::write(target.join("storage.json"), "newer").unwrap();
        migrate_legacy_config(&legacy, &target);
        assert_eq!(
            std::fs::read_to_string(target.join("storage.json")).unwrap(),
            "newer"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn draft(name: &str, target_key: &str, concurrent: u32) -> StressJobDraft {
        StressJobDraft {
            name: name.to_string(),
            target: "http://127.0.0.1/api".to_string(),
            target_key: target_key.to_string(),
            target_keys: vec![target_key.to_string()],
            request_ids: Vec::new(),
            plan_id: None,
            request_id: None,
            concurrent,
        }
    }

    #[test]
    fn registry_rejects_overlap_on_any_interface() {
        let registry = StressJobRegistry::new();
        let mut multi = draft("multi", "GET http://h:80/a", 10);
        multi.target_keys = vec![
            "GET http://h:80/a".to_string(),
            "POST http://h:80/b".to_string(),
        ];
        let (_, multi_cancel, _) = registry.try_reserve(multi, 0, 1000, false).unwrap();
        // 与多接口任务的第二个接口相同：同样判定为同目标冲突
        let conflict = draft("second", "POST http://h:80/b", 10);
        assert!(registry.try_reserve(conflict, 0, 1000, false).is_err());
        multi_cancel.store(true, Ordering::SeqCst);
    }

    #[test]
    fn registry_enforces_job_limit_and_total_concurrency() {
        let registry = StressJobRegistry::new();
        let (first, _, _) = registry
            .try_reserve(draft("a", "GET http://h:80/a", 400), 2, 1000, false)
            .unwrap();
        let (second, _, _) = registry
            .try_reserve(draft("b", "GET http://h:80/b", 400), 2, 1000, false)
            .unwrap();
        // 任务数上限
        let error = registry
            .try_reserve(draft("c", "GET http://h:80/c", 100), 2, 1000, false)
            .unwrap_err();
        assert!(error.message.contains("最多同时运行"));
        // 跨任务并发之和上限
        registry.finish(first);
        let error = registry
            .try_reserve(draft("c", "GET http://h:80/c", 700), 2, 1000, false)
            .unwrap_err();
        assert!(error.message.contains("超过本机预算"));
        registry.finish(second);
        assert!(registry.is_empty());
    }

    #[test]
    fn registry_rejects_same_target_and_ignore_keeps_trace() {
        let registry = StressJobRegistry::new();
        let (_, _, overlaps) = registry
            .try_reserve(draft("a", "GET http://h:80/api", 100), 3, 1000, false)
            .unwrap();
        assert!(overlaps.is_empty());
        let error = registry
            .try_reserve(draft("b", "GET http://h:80/api", 100), 3, 1000, false)
            .unwrap_err();
        assert!(error.message.contains("目标接口正在被任务"));
        // 忽略同目标时允许启动，并把冲突任务 id 交给调用方留痕
        let (id, cancel, overlaps) = registry
            .try_reserve(draft("b", "GET http://h:80/api", 100), 3, 1000, true)
            .unwrap();
        assert_eq!(overlaps.len(), 1);
        assert!(!cancel.load(std::sync::atomic::Ordering::SeqCst));
        // 同 host 不同 path 不冲突
        let (other, _, overlaps) = registry
            .try_reserve(draft("c", "GET http://h:80/users", 100), 3, 1000, false)
            .unwrap();
        assert!(overlaps.is_empty());
        // 按任务取消不影响其他任务
        assert!(registry.cancel(id));
        registry.finish(id);
        assert_eq!(registry.snapshot().len(), 2);
        registry.finish(other);
    }

    #[test]
    fn registry_warns_same_host_without_blocking() {
        let registry = StressJobRegistry::new();
        let (a, _, _) = registry
            .try_reserve(
                draft("a", "GET https://api.example.com:8443/users", 100),
                3,
                1000,
                false,
            )
            .unwrap();
        let (b, _, _) = registry
            .try_reserve(
                draft("b", "POST https://api.example.com:8443/orders", 100),
                3,
                1000,
                false,
            )
            .unwrap();
        let (c, _, _) = registry
            .try_reserve(
                draft("c", "GET https://other.example.com/users", 100),
                3,
                1000,
                false,
            )
            .unwrap();
        // 同 scheme/host/port 不同 path 或方法只警告：列出对方任务
        let others = registry.same_host_others("GET https://api.example.com:8443/orders");
        assert_eq!(
            others.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![a, b]
        );
        // 完全相同的目标由 try_reserve 拦截，不重复出现在警告里
        assert!(registry
            .same_host_others("GET https://api.example.com:8443/users")
            .iter()
            .all(|(id, _)| *id != a));
        // 不同主机不告警
        assert!(registry
            .same_host_others("GET https://third.example.com/users")
            .is_empty());
        registry.finish(a);
        registry.finish(b);
        registry.finish(c);
    }

    #[test]
    fn registry_tracks_qps_and_window_label() {
        let registry = StressJobRegistry::new();
        let (id, _, _) = registry
            .try_reserve(draft("a", "GET http://h:80/a", 100), 3, 1000, false)
            .unwrap();
        registry.set_qps(id, 1234.6);
        registry.set_window_label(id, "stress-1");
        let snapshot = registry.snapshot();
        assert_eq!(snapshot[0].qps, 1235);
        assert_eq!(registry.window_label(id).as_deref(), Some("stress-1"));
        registry.finish(id);
    }

    #[test]
    fn auto_budget_is_capped_by_fd_ratio() {
        // 10 核 / 32GB / 句柄 10240：CPU 5120、句柄 7680、内存 12288 → CPU 先到顶，
        // 但句柄项必须算对，否则低配机器上会误判瓶颈归属
        let budget = auto_budget(10, 32.0, 10240, None);
        assert_eq!(budget.by_cpu, 5120);
        assert_eq!(budget.by_fd, 7680);
        assert_eq!(budget.by_mem, 12288);
        assert_eq!(budget.limit, 5120);
        assert_eq!(budget.limited_by, "cpu");
    }

    #[test]
    fn auto_budget_flags_small_fd_limit_instead_of_silently_shrinking() {
        // macOS GUI 进程若继承到 256 的软上限：预算只能是 192，且必须报 fd，
        // 用户才看得出「为什么这台机器只能跑一百多并发」
        let budget = auto_budget(10, 32.0, 256, None);
        assert_eq!(budget.by_fd, 192);
        assert_eq!(budget.limit, 192);
        assert_eq!(budget.limited_by, "fd");
    }

    #[test]
    fn auto_budget_prefers_memory_when_fd_is_plentiful() {
        // 句柄抬到 10 万后，64 核 / 32GB 机器的瓶颈回到内存（12288）
        let budget = auto_budget(64, 32.0, 100_000, None);
        assert_eq!(budget.by_mem, 12288);
        assert_eq!(budget.limit, 12288);
        assert_eq!(budget.limited_by, "mem");
    }

    #[test]
    fn auto_budget_can_be_lifted_by_probe_saturation() {
        // 能力检测测出更高饱和并发时，允许超过 CPU 估算，但不越过内存上限
        let budget = auto_budget(8, 64.0, 65_536, Some(9000));
        assert_eq!(budget.by_cpu, 4096);
        assert_eq!(budget.limit, 9000);
        assert_eq!(budget.limited_by, "probe");
    }

    #[test]
    fn auto_budget_never_exceeds_hard_cap() {
        // 256 核 / 512GB / 句柄 100 万：三项都远超 10 万，仍要卡在 10 万
        let budget = auto_budget(256, 512.0, 1_000_000, None);
        assert_eq!(budget.limit, 100_000);
    }

    #[cfg(unix)]
    #[test]
    fn raise_fd_limit_is_idempotent_and_never_lowers() {
        let before = fd_limit();
        raise_fd_limit();
        let raised = fd_limit();
        assert!(raised >= before, "软上限被调低了：{before} -> {raised}");
        raise_fd_limit();
        assert_eq!(fd_limit(), raised, "重复调用应保持幂等");
        // 抬高后预算的 fd 项必须跟着变大或持平，不能在 256 上原地不动
        let budget = auto_budget(10, 32.0, raised, None);
        assert!(budget.by_fd >= (before as f64 * BUDGET_FD_RATIO) as u32);
    }

    /// 复现 macOS GUI 的真实处境：软上限 256、硬上限更高
    ///
    /// 必须放到子进程里做：拉低本进程软上限会让并行跑的其他用例偶发 EMFILE。
    #[cfg(unix)]
    #[test]
    fn raise_fd_limit_lifts_a_lowered_soft_limit() {
        const CHILD_ENV: &str = "ASTROMAN_FD_CHILD";
        const CHILD_TEST: &str = "state::tests::raise_fd_limit_lifts_a_lowered_soft_limit";

        if std::env::var(CHILD_ENV).is_ok() {
            // SAFETY: 只改本进程 rlimit
            let hard = unsafe {
                let mut limit: libc::rlimit = std::mem::zeroed();
                libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit);
                limit.rlim_max
            };
            if hard > 256 {
                // SAFETY: hard 已确认大于 256，压低软上限一定合法
                unsafe {
                    let next = libc::rlimit {
                        rlim_cur: 256,
                        rlim_max: hard,
                    };
                    assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &next), 0);
                }
            }
            raise_fd_limit();
            let soft = fd_limit();
            if hard > 256 {
                assert!(
                    soft >= 2560,
                    "软上限没有被抬起，仍是 {soft}；压测预算会被压到 {}",
                    auto_budget(10, 32.0, soft, None).limit
                );
            }
            return;
        }

        let exe = std::env::current_exe().expect("current_exe");
        let status = std::process::Command::new(exe)
            .args(["--exact", CHILD_TEST, "--nocapture"])
            .env(CHILD_ENV, "1")
            .status()
            .expect("spawn child");
        assert!(status.success(), "子进程未能把软上限抬起来");
    }
}
