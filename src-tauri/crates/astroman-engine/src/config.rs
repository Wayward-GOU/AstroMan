//! 配置、并发预算、任务注册表与 HTTP 客户端构建。
//!
//! 桌面端与无界面通用包共用；不依赖 Tauri。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use astroman_proto::util::{err, now_ms};
use astroman_proto::DbPool;

/// 数据目录指向文件（保存在固定的系统配置目录，不随数据目录移动）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageConfig {
    pub data_dir: String,
}

/// 全局网络与安全设置（保存在系统配置目录，不随数据目录移动）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub proxy_enabled: bool,
    pub proxy_url: String,
    /// 客户端证书（PKCS#12 格式，.pfx / .p12）
    pub cert_path: String,
    pub cert_password: String,
    /// Python 解释器路径，空表示自动探测
    pub python_path: String,
    /// 是否允许执行本地 Python 脚本（首次使用需显式授权）
    pub python_enabled: bool,
    /// 性能模式：auto / low / standard（P-05），空串按 auto 处理
    pub performance_mode: String,
    /// AI 权限模式：readonly / confirm_write / trusted（AI-01），空串按 confirm_write 处理
    pub ai_permission_mode: String,
    /// 摘要专用 provider id；0 = 沿用主 provider（AI-07）
    pub summary_provider_id: i64,
    /// 月度预算（美元）；0 = 不限制（AI-06）
    pub monthly_budget: f64,
    /// 预算达到 80% 时提醒；默认开启
    pub budget_alert: bool,
    /// 预算用尽后硬停止（默认只提醒，不阻断）
    pub budget_hard_stop: bool,
    /// 失败回退链：逗号分隔的 provider id，按顺序尝试；空 = 关闭（AI-12）
    pub ai_fallback_ids: String,
    /// 压测跨任务并发之和上限（v1.1.2 起仅手动模式使用；自动模式由预算计算）
    pub stress_max_concurrent: i64,
    /// 并发预算模式：auto（按 CPU/内存/fd 自动计算）/ manual（用户指定）
    pub stress_budget_mode: String,
    /// 同时运行的压测任务数上限；0 = 不限制
    pub stress_max_jobs: i64,
    /// OS 环境变量白名单（逗号分隔），供 `{{os:NAME}}` 使用；空 = 全部禁止
    pub stress_os_env_allow: String,
    /// 是否允许局域网自动发现（UDP 17802）
    pub cluster_discovery_enabled: bool,
    /// 本机在局域网中的显示名（空 = 计算机名）
    pub cluster_device_name: String,
    /// 是否广播在场信息并接受设备邀请（UDP/TCP 17803）
    pub cluster_presence_enabled: bool,
    /// 收到邀请时的处理策略：ask（弹窗确认）/ auto（自动接受）/ off（拒绝邀请）
    pub cluster_invite_policy: String,
    /// 公网 relay 主控：地址（host:port）
    pub relay_url: String,
    /// 公网 relay 主控：证书指纹（大写冒号分隔）
    pub relay_fingerprint: String,
    /// 公网 relay 主控：隧道端口
    pub relay_tunnel_port: u16,
    /// 公网 relay 主控：是否启用 TLS
    pub relay_tls: bool,
    /// 组织密钥密文（AES-256-GCM，空 = 未保存）
    pub relay_org_key_enc: String,
    /// 进入公网设备池时自动连接
    pub relay_auto_connect: bool,
    /// 从机接入参数与设备令牌密文
    pub relay_agent_url: String,
    pub relay_agent_org_id: String,
    pub relay_agent_tunnel_port: u16,
    pub relay_agent_fingerprint: String,
    pub relay_agent_tls: bool,
    pub relay_agent_token_enc: String,
    /// 收到公网邀请后自动接受并加入
    pub relay_agent_auto_accept: bool,
    /// 从机控制连接断开后自动重连
    pub relay_agent_auto_reconnect: bool,
    /// 公网压测目标白名单：默认空 = 拒绝，只有命中的目标才允许创建公网任务
    pub cluster_target_allowlist: Vec<String>,
    /// 公网任务断线宽限（秒）：期间节点进入 reconnecting，超时才判失联；局域网固定 0
    pub cluster_wan_reconnect_grace_sec: i64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            proxy_enabled: false,
            proxy_url: String::new(),
            cert_path: String::new(),
            cert_password: String::new(),
            python_path: String::new(),
            python_enabled: false,
            performance_mode: String::new(),
            ai_permission_mode: String::new(),
            summary_provider_id: 0,
            monthly_budget: 0.0,
            // 预算提醒默认开启：旧版设置文件没有该字段时也按开启处理
            budget_alert: true,
            budget_hard_stop: false,
            ai_fallback_ids: String::new(),
            stress_max_concurrent: 1000,
            stress_budget_mode: "auto".to_string(),
            stress_max_jobs: 0,
            stress_os_env_allow: String::new(),
            cluster_discovery_enabled: true,
            cluster_device_name: String::new(),
            cluster_presence_enabled: true,
            cluster_invite_policy: "ask".to_string(),
            relay_url: String::new(),
            relay_fingerprint: String::new(),
            relay_tunnel_port: 8443,
            relay_tls: true,
            relay_org_key_enc: String::new(),
            relay_auto_connect: true,
            relay_agent_url: String::new(),
            relay_agent_org_id: String::new(),
            relay_agent_tunnel_port: 8443,
            relay_agent_fingerprint: String::new(),
            relay_agent_tls: true,
            relay_agent_token_enc: String::new(),
            // 邀请仍需本机确认；需要无人值守时在「公网接入」页显式打开
            relay_agent_auto_accept: false,
            relay_agent_auto_reconnect: true,
            cluster_target_allowlist: Vec::new(),
            cluster_wan_reconnect_grace_sec: 15,
        }
    }
}

/* ---------- v1.1.2 并发预算 ---------- */

/// 并发预算模式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BudgetMode {
    /// 按 CPU / 内存 / 文件句柄 / 最近能力检测自动计算
    Auto,
    /// 用户在设置页手动指定
    Manual,
}

impl BudgetMode {
    pub fn normalize(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("manual") {
            BudgetMode::Manual
        } else {
            BudgetMode::Auto
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            BudgetMode::Auto => "auto",
            BudgetMode::Manual => "manual",
        }
    }
}

/// 预算来源：把「为什么是这个数」完整暴露给设置页
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetSources {
    pub cores: u32,
    pub mem_gb: f64,
    pub fd_limit: u64,
    pub probe_saturation: Option<u32>,
    pub by_cpu: u32,
    pub by_fd: u32,
    pub by_mem: u32,
    /// 本次预算实际被哪一项压住：cpu / fd / mem / probe / manual
    pub limited_by: String,
    pub computed_at: i64,
}

/// 本机并发预算快照
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConcurrencyBudget {
    /// auto / manual
    pub mode: String,
    /// 本机所有压测任务并发之和的上限
    pub machine_limit: u32,
    /// 单任务上限（正常等于 machine_limit）
    pub per_job_limit: u32,
    /// 当前活跃任务数
    pub active_jobs: usize,
    /// 任务数上限；0 = 不限
    pub max_jobs: usize,
    pub sources: BudgetSources,
}

/// 任务登记失败的类别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReserveErrorKind {
    JobsFull,
    BudgetExceeded,
    SameTarget,
}

impl ReserveErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ReserveErrorKind::JobsFull => "jobsFull",
            ReserveErrorKind::BudgetExceeded => "budgetExceeded",
            ReserveErrorKind::SameTarget => "sameTarget",
        }
    }
}

/// 结构化登记错误：前端可原样展示「当前总并发 + 本次 > 预算」
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReserveError {
    pub kind: String,
    pub requested: u32,
    pub current_total: u32,
    pub budget: u32,
    pub active_jobs: Vec<JobBrief>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobBrief {
    pub id: u64,
    pub name: String,
    pub concurrent: u32,
}

impl std::fmt::Display for ReserveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl From<ReserveError> for String {
    fn from(value: ReserveError) -> Self {
        value.message
    }
}

pub struct HttpClients {
    pub normal: reqwest::Client,
    pub insecure: reqwest::Client,
    /// 手工请求专用：不自动跟随重定向，由 send_chain 逐跳处理
    pub manual: reqwest::Client,
    pub manual_insecure: reqwest::Client,
    /// 建连探针：用来判断本次请求是「新建连接」还是「复用连接」
    pub probe: std::sync::Arc<crate::net_probe::ConnectorProbe>,
}

/// 企业策略运行态：解析失败时保留错误信息，设置页 / 诊断包可展示
#[derive(Debug, Clone)]
pub struct PolicyState {
    pub policy: astroman_proto::policy::Policy,
    pub error: Option<String>,
}

/// 运行中的一个压测任务
///
/// 任务归注册表所有：窗口关闭不影响任务，重新打开窗口按 `jobId` 恢复展示。
pub struct StressJob {
    pub id: u64,
    pub name: String,
    /// 展示用目标（渲染后的 URL）
    pub target: String,
    /// 归一化目标键 method + scheme://host:port/path，用于同目标判定
    pub target_key: String,
    /// 多接口任务的全部目标键：任一接口与运行中任务重合即视为同目标
    pub target_keys: Vec<String>,
    /// 本次任务的接口清单（多接口计划恢复编辑用）
    pub request_ids: Vec<i64>,
    pub plan_id: Option<i64>,
    pub request_id: Option<i64>,
    /// 本次运行峰值并发（跨任务求和用）
    pub concurrent: u32,
    pub started_at: i64,
    /// running / stopping
    pub status: String,
    /// 最新一次进度事件里的 QPS，主窗口面板展示用
    pub qps: AtomicU32,
    pub window_label: Option<String>,
    pub cancel: Arc<AtomicBool>,
}

/// 注册表对外快照：主窗口面板与窗口恢复共用
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressJobSummary {
    pub id: u64,
    pub name: String,
    pub target: String,
    pub plan_id: Option<i64>,
    pub request_id: Option<i64>,
    /// 本次任务的接口清单（刷新后恢复多接口编辑用）
    pub request_ids: Vec<i64>,
    pub concurrent: u32,
    pub started_at: i64,
    pub elapsed_sec: u64,
    pub status: String,
    pub qps: u32,
    pub window_label: Option<String>,
}

/// 新任务登记参数
pub struct StressJobDraft {
    pub name: String,
    pub target: String,
    pub target_key: String,
    /// 多接口任务的全部目标键；单接口时与 target_key 相同
    pub target_keys: Vec<String>,
    pub request_ids: Vec<i64>,
    pub plan_id: Option<i64>,
    pub request_id: Option<i64>,
    pub concurrent: u32,
}

/// 压测任务注册表：取代原先全局唯一的 `stress_running` / `stress_cancel`
pub struct StressJobRegistry {
    next_id: AtomicU64,
    jobs: parking_lot::Mutex<HashMap<u64, StressJob>>,
}

impl Default for StressJobRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl StressJobRegistry {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            jobs: parking_lot::Mutex::new(HashMap::new()),
        }
    }

    /// 登记新任务：任务数、跨任务并发之和、同目标三项校验在同一把锁内完成，
    /// 避免多个窗口同时通过校验后一起启动。
    ///
    /// `max_jobs = 0` 表示不限制任务数；`max_total` 为本机并发预算。
    /// 返回 (jobId, 取消位, 被忽略的冲突任务 id)；同目标冲突且未声明忽略时返回错误。
    pub fn try_reserve(
        &self,
        draft: StressJobDraft,
        max_jobs: usize,
        max_total: u32,
        ignore_overlap: bool,
    ) -> Result<(u64, Arc<AtomicBool>, Vec<u64>), ReserveError> {
        let mut jobs = self.jobs.lock();
        let active: Vec<JobBrief> = {
            let mut items: Vec<JobBrief> = jobs
                .values()
                .map(|job| JobBrief {
                    id: job.id,
                    name: job.name.clone(),
                    concurrent: job.concurrent,
                })
                .collect();
            items.sort_by_key(|item| item.id);
            items
        };
        if max_jobs > 0 && active.len() >= max_jobs {
            return Err(ReserveError {
                kind: ReserveErrorKind::JobsFull.as_str().to_string(),
                requested: draft.concurrent,
                current_total: active.iter().map(|job| job.concurrent).sum(),
                budget: max_total,
                active_jobs: active,
                message: format!("最多同时运行 {max_jobs} 个压测任务，请先停止其中一个"),
            });
        }
        let total: u32 = active.iter().map(|job| job.concurrent).sum();
        if total.saturating_add(draft.concurrent) > max_total {
            return Err(ReserveError {
                kind: ReserveErrorKind::BudgetExceeded.as_str().to_string(),
                requested: draft.concurrent,
                current_total: total,
                budget: max_total,
                active_jobs: active,
                message: format!(
                    "当前总并发 {total} + 本次 {} 超过本机预算 {max_total}，请调低并发或先停止其他任务",
                    draft.concurrent
                ),
            });
        }
        let overlaps: Vec<u64> = jobs
            .values()
            .filter(|job| {
                job.target_keys
                    .iter()
                    .any(|key| draft.target_keys.iter().any(|item| item == key))
            })
            .map(|job| job.id)
            .collect();
        if !overlaps.is_empty() && !ignore_overlap {
            return Err(ReserveError {
                kind: ReserveErrorKind::SameTarget.as_str().to_string(),
                requested: draft.concurrent,
                current_total: total,
                budget: max_total,
                active_jobs: active,
                message: format!(
                    "目标接口正在被任务 #{} 压测，同时施压会互相干扰；如确认继续请在配置中勾选「忽略同目标检查」",
                    overlaps[0]
                ),
            });
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let cancel = Arc::new(AtomicBool::new(false));
        jobs.insert(
            id,
            StressJob {
                id,
                name: draft.name,
                target: draft.target,
                target_key: draft.target_key,
                target_keys: draft.target_keys,
                request_ids: draft.request_ids,
                plan_id: draft.plan_id,
                request_id: draft.request_id,
                concurrent: draft.concurrent,
                started_at: now_ms(),
                status: "running".to_string(),
                qps: AtomicU32::new(0),
                window_label: None,
                cancel: cancel.clone(),
            },
        );
        Ok((id, cancel, overlaps))
    }

    /// 任务结束（完成 / 取消 / 失败）后释放登记
    pub fn finish(&self, id: u64) {
        self.jobs.lock().remove(&id);
    }

    /// 按任务停止，返回是否命中
    pub fn cancel(&self, id: u64) -> bool {
        let mut jobs = self.jobs.lock();
        match jobs.get_mut(&id) {
            Some(job) => {
                job.status = "stopping".to_string();
                job.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// 全部停止（退出确认后使用），返回被取消的任务数
    pub fn cancel_all(&self) -> usize {
        let jobs = self.jobs.lock();
        for job in jobs.values() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        jobs.len()
    }

    /// 绑定窗口 label（重复打开时聚焦已有窗口）
    pub fn set_window_label(&self, id: u64, label: &str) {
        if let Some(job) = self.jobs.lock().get_mut(&id) {
            job.window_label = Some(label.to_string());
        }
    }

    /// 把每秒进度里的 QPS 写回注册表：主窗口面板不订阅事件也能看到实时速率
    pub fn set_qps(&self, id: u64, qps: f64) {
        if let Some(job) = self.jobs.lock().get_mut(&id) {
            job.qps.store(qps.max(0.0).round() as u32, Ordering::SeqCst);
        }
    }

    pub fn window_label(&self, id: u64) -> Option<String> {
        self.jobs
            .lock()
            .get(&id)
            .and_then(|job| job.window_label.clone())
    }

    /// 同主机不同目标的运行中任务：只警告不拦截（1.3.2）
    ///
    /// 判定口径为 `scheme://host:port` 相同而完整目标键不同；同机同时施压会互相争抢
    /// 连接与带宽，报告里需要留痕，但用户确认后允许继续。
    pub fn same_host_others(&self, target_key: &str) -> Vec<(u64, String)> {
        let host = host_prefix_of(target_key);
        let mut items: Vec<(u64, String)> = self
            .jobs
            .lock()
            .values()
            .filter(|job| job.target_key != target_key && host_prefix_of(&job.target_key) == host)
            .map(|job| (job.id, job.name.clone()))
            .collect();
        items.sort_by_key(|(id, _)| *id);
        items
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.lock().is_empty()
    }

    pub fn len(&self) -> usize {
        self.jobs.lock().len()
    }

    /// 运行中任务快照，按任务号升序
    pub fn snapshot(&self) -> Vec<StressJobSummary> {
        let now = now_ms();
        let jobs = self.jobs.lock();
        let mut items: Vec<StressJobSummary> = jobs
            .values()
            .map(|job| StressJobSummary {
                id: job.id,
                name: job.name.clone(),
                target: job.target.clone(),
                plan_id: job.plan_id,
                request_id: job.request_id,
                request_ids: job.request_ids.clone(),
                concurrent: job.concurrent,
                started_at: job.started_at,
                elapsed_sec: (now - job.started_at).max(0) as u64 / 1000,
                status: job.status.clone(),
                qps: job.qps.load(Ordering::SeqCst),
                window_label: job.window_label.clone(),
            })
            .collect();
        items.sort_by_key(|item| item.id);
        items
    }
}

/// 从 `METHOD scheme://host:port/path` 中取出 `scheme://host:port`
///
/// 同主机判定忽略方法与路径：任何方法、任何路径落到同一主机端口都算同机施压。
fn host_prefix_of(target_key: &str) -> String {
    let rest = target_key
        .split_once(' ')
        .map(|(_, tail)| tail)
        .unwrap_or(target_key);
    let scheme_end = rest.find("://").map(|idx| idx + 3).unwrap_or(0);
    match rest[scheme_end..].find('/') {
        Some(idx) => rest[..scheme_end + idx].to_string(),
        None => rest.to_string(),
    }
}

/// auto 模式并发预算的推导结果（三项上界一并返回，设置页要逐项展示）
#[derive(Debug, Clone, Copy)]
pub struct AutoBudget {
    pub by_cpu: u32,
    pub by_fd: u32,
    pub by_mem: u32,
    pub limit: u32,
    pub limited_by: &'static str,
}

/// 每个 CPU 核折算的并发预算
const BUDGET_PER_CORE: u32 = 512;
/// 每 GB 内存折算的并发预算
const BUDGET_PER_GB: f64 = 384.0;
/// 文件句柄上限折算成并发预算的比例
pub const BUDGET_FD_RATIO: f64 = 0.75;
/// Windows 没有 rlimit：按每个进程可用的句柄/端口资源给一个保守上限
#[cfg(not(unix))]
const WINDOWS_FD_BUDGET: u64 = 16_384;

/// 按 CPU / 句柄 / 内存推导本机并发预算
///
/// 抽成纯函数是为了能覆盖「句柄软上限只有 256」这类本机复现不了的组合。
pub fn auto_budget(
    cores: u32,
    mem_gb: f64,
    fd_limit: u64,
    probe_saturation: Option<u32>,
) -> AutoBudget {
    let by_cpu = cores.saturating_mul(BUDGET_PER_CORE);
    // 每个在途连接占 1 个 fd，另要给 SQLite / 日志 / WebView / 抓包留余量，
    // 所以只把句柄上限的 75% 折算成并发预算（100% 会让并发几乎吃满句柄，
    // 60% 则把 macOS 抬高上限后的收益又还了回去）
    let by_fd = (fd_limit as f64 * BUDGET_FD_RATIO) as u32;
    // 每个并发连接约 1MB 内存（TLS 缓冲 + 请求/响应），另给应用本体留足空间；
    // 32GB 机器约 12.3k 并发，与 12 线程 CPU 项 6.1k 相比不会成为瓶颈
    let by_mem = (mem_gb * BUDGET_PER_GB) as u32;
    let candidate = by_cpu.max(probe_saturation.unwrap_or(0));
    let upper = by_fd.min(by_mem).min(100_000);
    let limit = candidate.max(1000).min(upper.max(1));
    let limited_by = if limit == by_fd {
        "fd"
    } else if limit == by_mem {
        "mem"
    } else if probe_saturation.is_some_and(|value| value >= limit && value > by_cpu) {
        "probe"
    } else {
        "cpu"
    };
    AutoBudget {
        by_cpu,
        by_fd,
        by_mem,
        limit,
        limited_by,
    }
}

pub fn read_settings(path: &Path) -> AppSettings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn build_clients(settings: &AppSettings) -> Result<HttpClients, String> {
    let probe = crate::net_probe::ConnectorProbe::new();
    Ok(HttpClients {
        normal: build_client_full(
            settings,
            false,
            10_000,
            true,
            None,
            Some(probe.clone()),
            "auto",
        )?,
        insecure: build_client_full(
            settings,
            true,
            10_000,
            true,
            None,
            Some(probe.clone()),
            "auto",
        )?,
        manual: build_client_full(
            settings,
            false,
            10_000,
            false,
            None,
            Some(probe.clone()),
            "auto",
        )?,
        manual_insecure: build_client_full(
            settings,
            true,
            10_000,
            false,
            None,
            Some(probe.clone()),
            "auto",
        )?,
        probe,
    })
}

/// 归一协议偏好：http1 / http2 / auto
pub fn normalize_request_protocol(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "http1" | "http1.1" | "http/1.1" | "h1" => "http1",
        "http2" | "http2.0" | "http/2" | "http/2.0" | "h2" => "http2",
        _ => "auto",
    }
}

/// 按自定义连接参数构建客户端
///
/// 压测等场景需要单独覆盖连接超时与重定向策略，但仍沿用应用的代理与客户端
/// 证书配置，保证与手工请求走同一条网络链路。
#[allow(clippy::too_many_arguments)]
pub fn build_client_full(
    settings: &AppSettings,
    insecure: bool,
    connect_timeout_ms: u64,
    follow_redirects: bool,
    pool_max_idle: Option<usize>,
    probe: Option<std::sync::Arc<crate::net_probe::ConnectorProbe>>,
    protocol: &str,
) -> Result<reqwest::Client, String> {
    /// 默认空闲连接上限，与历史行为保持一致
    const DEFAULT_POOL_MAX_IDLE: usize = 32;
    // 压测客户端（传了 pool_max_idle）按峰值并发放开空闲连接；普通客户端保持默认。
    // 上限从 4096 提到 10 万：12 线程机器预算 6144，4096 会把连接池变成新瓶颈。
    let stress_client = pool_max_idle.is_some();
    let idle_limit = pool_max_idle
        .unwrap_or(DEFAULT_POOL_MAX_IDLE)
        .clamp(1, 100_000);
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("AstroMan/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_millis(
            connect_timeout_ms.clamp(500, 120_000),
        ))
        .pool_max_idle_per_host(idle_limit)
        .danger_accept_invalid_certs(insecure)
        .redirect(if follow_redirects {
            reqwest::redirect::Policy::limited(10)
        } else {
            reqwest::redirect::Policy::none()
        });

    if stress_client {
        // 压测的并发请求都是小包，Nagle 会把多个请求攒成 40ms 的延迟：
        // 高并发下这直接表现为 QPS 上不去、P99 抖动。仅压测客户端开启。
        builder = builder.tcp_nodelay(true);
    }

    match normalize_request_protocol(protocol) {
        "http1" => builder = builder.http1_only(),
        "http2" => builder = builder.http2_prior_knowledge(),
        _ => {}
    }
    if let Some(probe) = probe {
        builder = builder.connector_layer(crate::net_probe::ProbeLayer::new(probe));
    }

    if settings.proxy_enabled {
        let proxy_url = settings.proxy_url.trim();
        if proxy_url.is_empty() {
            return Err("已开启代理，但代理地址为空".to_string());
        }
        let proxy = reqwest::Proxy::all(proxy_url).map_err(|e| {
            format!(
                "代理地址无法解析（示例：http://127.0.0.1:7890 或 socks5h://127.0.0.1:1080）：{e}"
            )
        })?;
        builder = builder.proxy(proxy);
    }

    let cert_path = settings.cert_path.trim();
    if !cert_path.is_empty() {
        let der = std::fs::read(cert_path)
            .map_err(|e| format!("读取客户端证书失败（{cert_path}）：{e}"))?;
        let identity = reqwest::Identity::from_pkcs12_der(&der, &settings.cert_password)
            .map_err(|e| format!("客户端证书解析失败，仅支持 PKCS#12 格式（.pfx / .p12）：{e}"))?;
        builder = builder.identity(identity);
    }

    builder.build().map_err(err)
}

/// 压测并发需要的句柄目标值
///
/// 与 `budget()` 里 10 万的预算上限同口径，同时避免把 `rlim_cur` 顶成
/// `RLIM_INFINITY`（部分老接口遇到无穷值会直接失败）。
#[cfg(unix)]
const FD_TARGET: u64 = 100_000;

/// 启动时把 `RLIMIT_NOFILE` 软上限抬到硬上限（不超过 `FD_TARGET`）
///
/// 压测每个 keep-alive 连接占 1 个 fd，而 macOS 上从 Finder / launchd 启动的
/// 进程软上限可能只有 256：`budget()` 的 `by_fd` 直接由它算出，不抬就会把整机
/// 并发预算压到 204，用户只会在设置页看到「受 fd 限制」却查不出原因。
///
/// 只升不降；失败（沙箱 / 容器禁止 setrlimit）时保留原值并记一条 warn。
#[cfg(unix)]
pub fn raise_fd_limit() {
    // SAFETY: 只读写本进程的 rlimit，结构体由本函数初始化后传给内核
    unsafe {
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            log::warn!("读取 RLIMIT_NOFILE 失败，沿用当前软上限");
            return;
        }
        let hard = limit.rlim_max;
        let soft = limit.rlim_cur;
        let target = FD_TARGET as libc::rlim_t;
        let want = if hard == libc::RLIM_INFINITY {
            target
        } else {
            hard.min(target)
        };
        if soft >= want {
            // 硬上限本身就很低（部分沙箱/容器）时无解，但必须留下可查的线索：
            // 否则用户只会看到「受 fd 限制 153 并发」却不知道为什么
            if soft < FD_TARGET {
                log::warn!(
                    "RLIMIT_NOFILE 软上限 {soft} 已达硬上限（{hard}），无法提升；\
                     压测并发预算将被限制在约 {} 并发",
                    (soft as f64 * BUDGET_FD_RATIO) as u32
                );
            }
            return;
        }
        let next = libc::rlimit {
            rlim_cur: want,
            rlim_max: hard,
        };
        if libc::setrlimit(libc::RLIMIT_NOFILE, &next) != 0 {
            let error = std::io::Error::last_os_error();
            log::warn!(
                "提升 RLIMIT_NOFILE 失败（{error}），压测并发预算将被 fd 软上限 {soft} 限制"
            );
            return;
        }
        log::info!("RLIMIT_NOFILE 软上限已从 {soft} 提升到 {want}");
    }
}

/// Windows 没有 fd 概念，无需处理
#[cfg(not(unix))]
pub fn raise_fd_limit() {}

/// 进程可打开文件数上限；Windows 没有 fd 概念，按 16384 兜底
pub fn fd_limit() -> u64 {
    #[cfg(unix)]
    {
        // SAFETY: getrlimit 只写入调用方提供的结构体，参数合法
        unsafe {
            let mut limit: libc::rlimit = std::mem::zeroed();
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 {
                let value = limit.rlim_cur as u64;
                // RLIM_INFINITY 在部分平台是极大值，按 100 万兜底，避免预算失真
                if value > 0 && value < 1_000_000 {
                    return value;
                }
                if value >= 1_000_000 {
                    return 1_000_000;
                }
            }
        }
        2560
    }
    #[cfg(not(unix))]
    {
        // Windows 没有 RLIMIT_NOFILE：按每个进程可用的句柄预算兜底。
        // 之前用 8192 会让 12 线程机器只剩 4915 并发，白白浪费 CPU 预算。
        WINDOWS_FD_BUDGET
    }
}

/// 最近一次能力检测的饱和并发（没有结果时为 None）
fn latest_probe_saturation(pool: &DbPool) -> Option<u32> {
    let conn = pool.get().ok()?;
    crate::capacity::latest_result(&conn)
        .ok()
        .flatten()
        .map(|result| result.saturation_concurrent)
        .filter(|value| *value > 0)
}

/// 读取设置文件；不存在或损坏时用默认值
pub fn read_settings_file(path: &Path) -> AppSettings {
    read_settings(path)
}

/// 按当前设置与任务注册表计算并发预算（桌面端 AppState::budget 与通用包共用）
pub fn compute_budget(
    settings: &AppSettings,
    pool: &DbPool,
    stress_jobs: &StressJobRegistry,
) -> ConcurrencyBudget {
    let cores = std::thread::available_parallelism()
        .map(|value| value.get() as u32)
        .unwrap_or(4);
    let mem_gb = astroman_proto::util::total_memory_bytes() as f64 / (1024.0 * 1024.0 * 1024.0);
    let fd_limit = fd_limit();
    let probe_saturation = latest_probe_saturation(pool);
    let auto = auto_budget(cores, mem_gb, fd_limit, probe_saturation);
    let mode = BudgetMode::normalize(&settings.stress_budget_mode);
    let (machine_limit, limited_by) = match mode {
        BudgetMode::Manual => {
            let manual = settings.stress_max_concurrent.clamp(1, 100_000) as u32;
            (manual, "manual".to_string())
        }
        BudgetMode::Auto => (auto.limit, auto.limited_by.to_string()),
    };
    ConcurrencyBudget {
        mode: mode.as_str().to_string(),
        machine_limit,
        per_job_limit: machine_limit,
        active_jobs: stress_jobs.len(),
        max_jobs: settings.stress_max_jobs.max(0) as usize,
        sources: BudgetSources {
            cores,
            mem_gb,
            fd_limit,
            probe_saturation,
            by_cpu: auto.by_cpu,
            by_fd: auto.by_fd,
            by_mem: auto.by_mem,
            limited_by,
            computed_at: now_ms(),
        },
    }
}
