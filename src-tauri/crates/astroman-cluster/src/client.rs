//! 从节点客户端（一期）
//!
//! 反向连接主节点：配对码换节点身份 → 5 轮时钟探测 → 按名字在本地解析环境变量
//! → 用本机引擎预检目标并等待统一起跑时刻 → 每秒外送采样、结束时回传 `done`。
//!
//! 与主节点一致，传输是内网明文 WebSocket + JSON；变量值只在本机解析，
//! 主节点下发的配置里只有变量名与引用。断线重连、跨网段不在本期。

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use rusqlite::{params, OptionalExtension};
use sysinfo::{Networks, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use super::host::{ClusterApp, ClusterState};
use super::protocol;
use super::protocol::take_error_samples;
use super::protocol::{
    AbortPayload, ClusterMessage, ClusterSlaveSnapshot, DonePayload, EngineStats, EnvBundle,
    ErrorPayload, HelloAckPayload, HelloPayload, HelloPendingPayload, HelloRejectedPayload,
    HostSample, NodeCapacity, NodeFacts, PingPayload, PongPayload, PoolRefreshRequestPayload,
    PoolRefreshResultPayload, PreflightPayload, PrepareAckPayload, PreparePayload, SamplePayload,
    SlaveRequestInfo, StartPayload, TimeAckPayload, TimeProbePayload, DEFAULT_PORT,
    ENV_BUNDLE_VERSION, HEARTBEAT_MISSES, HEARTBEAT_SEC, MAX_LIGHT_MESSAGE_BYTES,
    MAX_MESSAGE_BYTES, PROTOCOL_VERSION,
};
use super::protocol::{PrepareChunkPayload, MAX_PREPARE_TOTAL_BYTES, PREPARE_CHUNK_BLOB};
use super::server::local_node_name;
use astroman_engine::config::{ConcurrencyBudget, StressJobDraft};
use astroman_engine::stress::{
    prepare_stress_with_relay, run_engine, EngineOptions, EngineOutcome, EngineSampleSink,
    PoolRefreshRelay, PreparedStress,
};
use astroman_proto::models::StressConfig;
use astroman_proto::util::now_ms;
use astroman_proto::DbPool;

/// 从节点会话快照事件：前端订阅后不用轮询
pub const EVENT_SLAVE: &str = "cluster:slave";
/// 主节点连续无消息的判定阈值：与主节点看从节点一致（2s × 3）
const MASTER_SILENCE: Duration = Duration::from_secs(HEARTBEAT_SEC * HEARTBEAT_MISSES as u64);
/// 断线重连窗口：覆盖主控侧默认 15 秒宽限，留一点网络往返余量
const RESUME_WINDOW: Duration = Duration::from_secs(20);
/// 重连重试间隔
const RESUME_RETRY: Duration = Duration::from_millis(800);
/// 断线期间本地采样缓冲上限（约 15 分钟，1 秒 1 条）
const SAMPLE_BUS_CAP: usize = 900;
/// 准备进度推送间隔：上百个分块不能逐块推事件，按 250ms 合并
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(250);
/// 整机资源采样间隔：sysinfo 遍历与网卡刷新有成本，2 秒一次足够用于展示与峰值
const HOST_SAMPLE_INTERVAL: Duration = Duration::from_secs(2);

/// 从节点 WebSocket 读半部：初始连接与重连连接类型一致
type WsRead = futures_util::stream::SplitStream<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
>;
/// 连接握手与 hello 回执的超时
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// 目标预检的总预算：必须小于主节点的失联阈值，避免误判
const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(10);
/// 发往主节点的消息队列上限：主节点偶发卡顿时，采样在这里堆积而不是无限吃内存
const SLAVE_QUEUE: usize = 1024;
/// 给控制消息预留的空位：队列占用超过该水位时，采样主动丢弃
const SLAVE_QUEUE_RESERVED: usize = 16;

/// 从节点连接参数
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterSlaveConnectPayload {
    /// 主节点地址：`192.168.1.10:17801`，端口可省略
    pub master_addr: String,
    /// 6 位单次配对码：审批模式可留空
    #[serde(default)]
    pub pair_code: String,
    /// 加入方式：code（配对码）/ request（发现后申请，需主节点审批）/ invite（接受主节点邀请）
    #[serde(default)]
    pub join_mode: Option<String>,
    /// 邀请令牌：joinMode=invite 时必填
    #[serde(default)]
    pub invite_token: Option<String>,
    /// 节点名：缺省取本机计算机名
    #[serde(default)]
    pub node_name: Option<String>,
}

/// 解析后的主节点地址
#[derive(Debug, Clone)]
pub struct MasterAddr {
    pub host: String,
    /// 展示与快照用：`host:port`
    pub addr: String,
    pub ws_url: String,
}

/// 解析 `IP[:端口]`，拒绝公网地址与 wss
pub fn parse_master_addr(input: &str) -> Result<MasterAddr, String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err("请输入主节点地址（IP:端口）".to_string());
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("wss://") {
        return Err("一期只支持内网明文 ws://，请填写主节点的 IP:端口".to_string());
    }
    let rest = if lower.starts_with("ws://") {
        raw[5..].trim()
    } else {
        raw
    };
    let rest = rest.trim_end_matches('/');
    if rest.is_empty() {
        return Err("主节点地址为空".to_string());
    }
    if rest.contains('/') {
        return Err("地址只需 IP:端口，不要包含路径".to_string());
    }
    let (host, port) = split_host_port(rest)?;
    if host.is_empty() {
        return Err("主节点地址缺少主机".to_string());
    }
    if host
        .parse::<std::net::IpAddr>()
        .ok()
        .is_some_and(|ip| !super::is_private(ip))
    {
        return Err("集群只允许局域网地址，请填写主节点的内网 IP".to_string());
    }
    let addr = format!("{host}:{port}");
    Ok(MasterAddr {
        host,
        ws_url: format!("ws://{addr}/"),
        addr,
    })
}

fn split_host_port(input: &str) -> Result<(String, u16), String> {
    if let Some(stripped) = input.strip_prefix('[') {
        let Some(end) = stripped.find(']') else {
            return Err("IPv6 地址缺少右括号".to_string());
        };
        let host = &stripped[..end];
        let tail = &stripped[end + 1..];
        let port = if tail.is_empty() {
            DEFAULT_PORT
        } else if let Some(port) = tail.strip_prefix(':') {
            parse_port(port)?
        } else {
            return Err("地址格式不正确".to_string());
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, port)) = input.rsplit_once(':') {
        if !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit()) {
            return Ok((host.to_string(), parse_port(port)?));
        }
        return Err("地址格式不正确；IPv6 请使用 [地址]:端口".to_string());
    }
    Ok((input.to_string(), DEFAULT_PORT))
}

fn parse_port(text: &str) -> Result<u16, String> {
    text.parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| format!("端口不合法：{text}"))
}

/* ---------- 会话状态 ---------- */

struct SlaveState {
    status: String,
    master_addr: String,
    /// 主节点展示名：进入会话后由 HelloAck 下发
    master_name: Option<String>,
    /// 主节点身份与配置：进入会话后由 HelloAck 下发
    master_facts: Option<NodeFacts>,
    node_name: String,
    /// 真实设备指纹：与发现 / 邀请使用的设备号一致
    device_id: String,
    /// 本机身份与配置：加入时上报给主节点
    facts: Option<NodeFacts>,
    node_id: Option<String>,
    plan_name: Option<String>,
    target: Option<String>,
    method: Option<String>,
    /// 本次任务的全部接口摘要，供从节点页面展示完整压测计划
    requests: Vec<SlaveRequestInfo>,
    concurrent: u32,
    start_at_ms: Option<i64>,
    elapsed_sec: u64,
    qps: f64,
    /// 本机时钟相对主节点的偏移：done 时间戳回传前按它换算到主节点时钟
    clock_offset_ms: f64,
    error: Option<String>,
    missing_vars: Vec<String>,
    joined_at: Option<i64>,
    /// 最近一次回传主节点的引擎累计计数
    engine_stats: Option<EngineStats>,
    /// 准备阶段池数据分块：已接收块数
    pool_chunks_received: u32,
    /// 准备阶段池数据分块：总块数，0 表示本次没有分块数据
    pool_chunks_total: u32,
    /// 历史记录主键与本机库：状态变化时同步写 cluster_slave_history
    history_id: Option<i64>,
    history_pool: Option<DbPool>,
    /// 上次落库的状态；相同则跳过，避免重复写
    history_status: String,
    master_job_id: Option<i64>,
    total_concurrent: u32,
    /// 运行期峰值 QPS：终态会把 qps 清零，历史要用峰值
    peak_qps: f64,
    /// 运行期资源峰值：本地采样时顺手记下，历史不必等报告回传
    peak_host: HostPeaks,
    ended_at: Option<i64>,
}

/// 一次施压过程中的资源峰值
#[derive(Debug, Clone, Copy, Default)]
struct HostPeaks {
    /// 施压进程占用核数
    cpu: f64,
    /// 施压进程 RSS（MB）
    mem_mb: u64,
    /// 整机 CPU 使用率（%）
    host_cpu_percent: f64,
    /// 整机内存使用率（%）
    host_mem_percent: f64,
    /// 网卡收发合计（KB/s）
    net_kbps: f64,
}

impl HostPeaks {
    fn absorb(&mut self, host: &HostSample) {
        self.cpu = self.cpu.max(host.cpu);
        self.mem_mb = self.mem_mb.max(host.mem_mb);
        self.host_cpu_percent = self.host_cpu_percent.max(host.host_cpu_percent);
        self.host_mem_percent = self.host_mem_percent.max(host.host_mem_percent);
        self.net_kbps = self.net_kbps.max(host.net_rx_kbps + host.net_tx_kbps);
    }
}

impl SlaveState {
    fn new(master_addr: String, node_name: String) -> Self {
        Self {
            status: "connecting".to_string(),
            master_addr,
            master_name: None,
            master_facts: None,
            node_name,
            device_id: String::new(),
            facts: None,
            node_id: None,
            plan_name: None,
            target: None,
            method: None,
            requests: Vec::new(),
            concurrent: 0,
            start_at_ms: None,
            elapsed_sec: 0,
            qps: 0.0,
            clock_offset_ms: 0.0,
            error: None,
            missing_vars: Vec::new(),
            joined_at: None,
            engine_stats: None,
            pool_chunks_received: 0,
            pool_chunks_total: 0,
            history_id: None,
            history_pool: None,
            history_status: String::new(),
            master_job_id: None,
            total_concurrent: 0,
            peak_qps: 0.0,
            peak_host: HostPeaks::default(),
            ended_at: None,
        }
    }

    /// 状态变化时返回一次落库快照；同一状态重复 emit 不重复写
    fn take_history_sync(&mut self) -> Option<(DbPool, super::history::SlaveHistorySync)> {
        let id = self.history_id?;
        let pool = self.history_pool.clone()?;
        if self.history_status == self.status {
            return None;
        }
        self.history_status = self.status.clone();
        Some((
            pool,
            super::history::SlaveHistorySync {
                id,
                master_node: String::new(),
                master_job_id: self.master_job_id,
                node_name: self.node_name.clone(),
                plan_name: self.plan_name.clone().unwrap_or_default(),
                concurrent: self.concurrent,
                total_concurrent: self.total_concurrent,
                status: self.status.clone(),
                qps_avg: self.peak_qps,
                // 峰值取自本机每秒采样，终态也保留（不需要等报告回传）
                cpu_peak: self.peak_host.cpu,
                mem_peak_mb: self.peak_host.mem_mb,
                host_cpu_peak: self.peak_host.host_cpu_percent,
                net_peak_kbps: self.peak_host.net_kbps,
                started_at: self.start_at_ms,
                ended_at: self.ended_at,
                message: self.error.clone(),
            },
        ))
    }

    fn idle() -> Self {
        let mut state = Self::new(String::new(), String::new());
        state.status = "idle".to_string();
        state
    }

    fn snapshot(&self) -> ClusterSlaveSnapshot {
        // 重连中本机引擎仍在跑，耗时继续走，避免从节点界面看起来卡住
        let elapsed_sec = if matches!(self.status.as_str(), "running" | "reconnecting") {
            self.start_at_ms
                .map(|at| (now_ms() - at).max(0) as u64 / 1000)
                .unwrap_or(self.elapsed_sec)
        } else {
            self.elapsed_sec
        };
        ClusterSlaveSnapshot {
            status: self.status.clone(),
            master_addr: self.master_addr.clone(),
            master_name: self.master_name.clone(),
            master_facts: self.master_facts.clone(),
            node_name: self.node_name.clone(),
            node_id: self.node_id.clone(),
            plan_name: self.plan_name.clone(),
            target: self.target.clone(),
            method: self.method.clone(),
            requests: self.requests.clone(),
            concurrent: self.concurrent,
            total_concurrent: self.total_concurrent,
            start_at_ms: self.start_at_ms,
            elapsed_sec,
            qps: self.qps,
            error: self.error.clone(),
            missing_vars: self.missing_vars.clone(),
            joined_at: self.joined_at,
            engine_stats: self.engine_stats.clone(),
            pool_chunks_received: self.pool_chunks_received,
            pool_chunks_total: self.pool_chunks_total,
        }
    }
}

struct RunningSlave {
    abort: Arc<AtomicBool>,
    notify: Arc<Notify>,
    state: Arc<Mutex<SlaveState>>,
    /// 后台会话任务：测试里用 `kill` 模拟进程被杀
    #[cfg_attr(not(test), allow(dead_code))]
    task: tokio::task::JoinHandle<()>,
}

/* ---------- Token 刷新中继（8.10.5） ---------- */

/// 待返回的刷新结果：oneshot 派发器
type RefreshWaiter = tokio::sync::oneshot::Sender<Result<(String, i64, Option<String>), String>>;

/// 从节点的刷新中继：把请求发给主节点并等待加密结果
///
/// 主节点按条目单飞，节点的 401/过期刷新因此不会互相踢掉 `refreshToken`。
struct WsPoolRefreshRelay {
    /// 可替换的发送通道：公网任务重连后必须切到新连接，否则刷新请求会发往旧连接
    tx: Mutex<Option<mpsc::Sender<ClusterMessage>>>,
    pending: Mutex<HashMap<String, RefreshWaiter>>,
    secret: x25519_dalek::StaticSecret,
    master_public: [u8; 32],
    counter: AtomicU64,
}

impl WsPoolRefreshRelay {
    fn new(
        tx: mpsc::Sender<ClusterMessage>,
        secret: x25519_dalek::StaticSecret,
        master_public: [u8; 32],
    ) -> Self {
        Self {
            tx: Mutex::new(Some(tx)),
            pending: Mutex::new(HashMap::new()),
            secret,
            master_public,
            counter: AtomicU64::new(0),
        }
    }

    /// 重连成功后切换发送通道，避免刷新请求继续发往已关闭的旧连接
    fn rebind(&self, tx: mpsc::Sender<ClusterMessage>) {
        *self.tx.lock() = Some(tx);
    }

    /// 主节点回传结果：解密后派发给等待的 VU
    fn complete(&self, payload: PoolRefreshResultPayload) {
        let Some(sender) = self.pending.lock().remove(&payload.request_id) else {
            return;
        };
        let result = if payload.ok {
            self.decrypt(&payload)
                .map_err(|error| format!("刷新结果解密失败：{error}"))
        } else {
            Err(payload
                .error
                .unwrap_or_else(|| "主节点刷新失败".to_string()))
        };
        let _ = sender.send(result);
    }

    /// 解密 `{"value":..,"expiresAt":..}`，并返回本次写入的列名
    fn decrypt(
        &self,
        payload: &PoolRefreshResultPayload,
    ) -> Result<(String, i64, Option<String>), String> {
        let bundle = EnvBundle {
            version: ENV_BUNDLE_VERSION,
            env_name: None,
            nonce: payload.nonce.clone(),
            payload: payload.payload.clone(),
            digest: payload.digest.clone(),
            secret_names: Vec::new(),
        };
        let plaintext =
            super::env_bundle::decrypt_bundle(&self.secret, &self.master_public, &bundle)?;
        let value: serde_json::Value = serde_json::from_slice(&plaintext)
            .map_err(|error| format!("刷新结果格式错误：{error}"))?;
        let token = value
            .get("value")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .ok_or_else(|| "刷新结果缺少 token".to_string())?
            .to_string();
        let expires_at = value
            .get("expiresAt")
            .and_then(|item| item.as_i64())
            .unwrap_or(0);
        // 列名优先取明文里的 column，其次取协议字段（兼容旧主节点）
        let column = value
            .get("column")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .or_else(|| {
                payload
                    .column
                    .as_deref()
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
            });
        Ok((token, expires_at, column))
    }

    /// 会话结束时清空等待队列：drop sender 让等待方立即失败
    fn fail_all(&self) {
        self.pending.lock().clear();
    }
}

impl PoolRefreshRelay for WsPoolRefreshRelay {
    fn refresh<'a>(
        &'a self,
        pool: &'a str,
        item_id: i64,
        item_index: usize,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<(String, i64, Option<String>), String>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let request_id = format!("pr-{}", self.counter.fetch_add(1, Ordering::Relaxed));
            let (sender, receiver) = tokio::sync::oneshot::channel();
            self.pending.lock().insert(request_id.clone(), sender);
            let request = ClusterMessage::PoolRefreshRequest(PoolRefreshRequestPayload {
                request_id: request_id.clone(),
                pool: pool.to_string(),
                item_id,
                item_index,
            });
            let tx = self.tx.lock().clone();
            let Some(tx) = tx else {
                self.pending.lock().remove(&request_id);
                return Err("与主节点的连接已断开".to_string());
            };
            if tx.try_send(request).is_err() {
                self.pending.lock().remove(&request_id);
                return Err("与主节点的连接已断开".to_string());
            }
            match tokio::time::timeout(Duration::from_secs(5), receiver).await {
                Ok(Ok(result)) => result,
                Ok(Err(_)) => Err("主节点未回传刷新结果".to_string()),
                Err(_) => {
                    self.pending.lock().remove(&request_id);
                    Err("主节点刷新超时（5 秒）".to_string())
                }
            }
        })
    }
}

/// 从节点会话管理器：同一进程只允许一个从节点会话。
///
/// `Arc` 让 relay agent 隧道任务在结束时能主动断开本机从节点会话。
#[derive(Clone, Default)]
pub struct ClusterSlave {
    inner: Arc<Mutex<Option<RunningSlave>>>,
}

impl ClusterSlave {
    /// 反向连接主节点；连接与配对在后台进行，返回值只反映初始快照
    pub fn connect(
        &self,
        pool: DbPool,
        app: Arc<dyn ClusterApp>,
        payload: ClusterSlaveConnectPayload,
    ) -> Result<ClusterSlaveSnapshot, String> {
        self.connect_with(pool, app, payload)
    }

    /// 与 `connect` 相同，接受解耦后的宿主接口
    pub fn connect_with(
        &self,
        pool: DbPool,
        app: Arc<dyn ClusterApp>,
        payload: ClusterSlaveConnectPayload,
    ) -> Result<ClusterSlaveSnapshot, String> {
        let master = parse_master_addr(&payload.master_addr)?;
        let join_mode = payload
            .join_mode
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| matches!(value.as_str(), "request" | "invite" | "relay"))
            .unwrap_or_else(|| "code".to_string());
        let pair_code = payload.pair_code.trim().to_string();
        let invite_token = payload
            .invite_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("")
            .to_string();
        if join_mode == "code" && pair_code.is_empty() {
            return Err("请输入主节点显示的配对码".to_string());
        }
        if join_mode == "invite" && invite_token.is_empty() {
            return Err("邀请令牌缺失，请让主节点重新邀请".to_string());
        }
        let node_name = payload
            .node_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| local_node_name("node"));
        if node_name.chars().count() > 64 {
            return Err("节点名不能超过 64 个字符".to_string());
        }

        let state = Arc::new(Mutex::new(SlaveState::new(
            master.addr.clone(),
            node_name.clone(),
        )));
        // 本机身份与配置：设备号必须与发现 / 邀请使用的设备号一致，
        // 否则主节点校验邀请令牌时会判为「设备不匹配」。
        {
            let meta = app.node_meta();
            let facts = app
                .try_state()
                .map(|state| super::presence::local_facts_with(Some(state), &meta));
            let mut guard = state.lock();
            guard.device_id = facts
                .as_ref()
                .map(|item| item.machine_id.clone())
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| node_name.clone());
            guard.facts = facts;
        }
        let abort = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let snapshot = state.lock().snapshot();
        {
            let mut guard = self.inner.lock();
            if let Some(current) = guard.as_ref() {
                let status = current.state.lock().status.clone();
                if !matches!(status.as_str(), "done" | "lost" | "left" | "rejected") {
                    return Err("已有从节点会话在进行中，请先断开".to_string());
                }
            }
            let app_for_task = Arc::clone(&app);
            let state_for_task = state.clone();
            let task_abort = abort.clone();
            let task_notify = notify.clone();
            let task = crate::spawn_task(async move {
                run_slave(
                    app_for_task,
                    pool,
                    master,
                    node_name,
                    pair_code,
                    join_mode,
                    invite_token,
                    task_abort,
                    task_notify,
                    state_for_task,
                )
                .await;
            });
            *guard = Some(RunningSlave {
                abort,
                notify,
                state,
                task,
            });
        }
        Ok(snapshot)
    }

    /// 模拟进程被杀：直接中止后台任务，不发送 abort（验收测试用）
    #[allow(dead_code)]
    pub fn kill(&self) -> bool {
        let guard = self.inner.lock();
        let Some(running) = guard.as_ref() else {
            return false;
        };
        running.task.abort();
        true
    }

    pub fn snapshot(&self) -> ClusterSlaveSnapshot {
        match self.inner.lock().as_ref() {
            Some(running) => running.state.lock().snapshot(),
            None => SlaveState::idle().snapshot(),
        }
    }

    /// 主动断开：通知后台任务中止引擎并向主节点发 abort
    pub fn disconnect(&self) -> Result<(), String> {
        let guard = self.inner.lock();
        let Some(running) = guard.as_ref() else {
            return Err("当前没有从节点会话".to_string());
        };
        running.abort.store(true, Ordering::SeqCst);
        {
            let mut state = running.state.lock();
            if !matches!(state.status.as_str(), "done" | "lost" | "rejected" | "left") {
                state.status = "left".to_string();
            }
            state.qps = 0.0;
        }
        running.notify.notify_one();
        Ok(())
    }
}

/* ---------- 后台会话 ---------- */

enum RunEnd {
    Done,
    Aborted(String),
    Lost(String),
}

struct LocalPrepare {
    prepared: PreparedStress,
    job_id: u64,
    watch: Arc<AtomicBool>,
    accepted: u32,
    target: String,
    method: String,
}

struct PrepareFailure {
    error: String,
    missing: Vec<String>,
}

fn prepare_failure(error: impl Into<String>) -> PrepareFailure {
    PrepareFailure {
        error: error.into(),
        missing: Vec::new(),
    }
}

/* ---------- prepare 分块重组 ---------- */

/// 正在接收的池数据分块
struct PoolReassembly {
    /// prepare 元信息：收齐后回填密文即为完整 payload
    payload: PreparePayload,
    /// 元信息声明的块数
    expected: u32,
    /// 下一块应有的序号
    next: u32,
    /// 已收到的密文片段
    data: String,
}

/// 一块池数据的处理结果
enum ChunkOutcome {
    /// 还没收齐
    Pending,
    /// 已收齐：回填密文后的完整 prepare
    Ready(Box<PreparePayload>),
    /// 协议违规：调用方应断开连接
    Invalid(String),
}

/// 追加一块池数据
///
/// 只接受「序号连续、任务一致、总量受上限约束」的块：
/// 断线重连不会重放分块（resume 不走 prepare），因此任何乱序都说明对端异常。
fn append_prepare_chunk(
    slot: &mut Option<PoolReassembly>,
    chunk: PrepareChunkPayload,
) -> ChunkOutcome {
    let Some(state) = slot.as_mut() else {
        return ChunkOutcome::Invalid("收到未预期的池数据分块".to_string());
    };
    if chunk.blob != PREPARE_CHUNK_BLOB {
        return ChunkOutcome::Invalid(format!("未知的池数据流：{}", chunk.blob));
    }
    if chunk.job_id != state.payload.job_id {
        return ChunkOutcome::Invalid("池数据分块不属于当前任务".to_string());
    }
    if chunk.seq != state.next {
        return ChunkOutcome::Invalid(format!(
            "池数据分块乱序：期望序号 {}，收到 {}",
            state.next, chunk.seq
        ));
    }
    if state.data.len().saturating_add(chunk.data.len()) > MAX_PREPARE_TOTAL_BYTES {
        return ChunkOutcome::Invalid("池数据超过允许的总量".to_string());
    }
    state.data.push_str(&chunk.data);
    state.next += 1;
    if !chunk.last {
        return ChunkOutcome::Pending;
    }
    let Some(mut done) = slot.take() else {
        return ChunkOutcome::Invalid("池数据分块状态丢失".to_string());
    };
    if done.next != done.expected {
        return ChunkOutcome::Invalid(format!(
            "池数据分块不完整：应有 {} 块，实际收到 {} 块",
            done.expected, done.next
        ));
    }
    if let Some(bundle) = done.payload.pool_bundle.as_mut() {
        bundle.payload = std::mem::take(&mut done.data);
    }
    done.payload.pool_chunks = 0;
    ChunkOutcome::Ready(Box::new(done.payload))
}

/// 广告给主节点的节点能力：本机预算再叠加节点的 maxConcurrency 硬上限
///
/// `--max-concurrency` 只能从配置中心读到，不能只影响 presence / relay 设备池展示；
/// 主节点分配并发用的是 hello 里的 machineLimit，所以这里必须同样封顶，
/// 否则会出现「配置了上限但仍被分配更多并发」。
fn advertised_node_capacity(
    budget: Option<ConcurrencyBudget>,
    max_concurrency: u32,
) -> NodeCapacity {
    match budget {
        Some(budget) => {
            let mut limited_by = budget.sources.limited_by.clone();
            let machine_limit = if max_concurrency > 0 && max_concurrency < budget.machine_limit {
                limited_by = "config".to_string();
                max_concurrency
            } else {
                budget.machine_limit
            };
            NodeCapacity {
                cores: budget.sources.cores,
                mem_gb: budget.sources.mem_gb,
                machine_limit,
                limited_by,
            }
        }
        None => {
            let base = 1000u32;
            let capped = max_concurrency > 0 && max_concurrency < base;
            NodeCapacity {
                cores: std::thread::available_parallelism()
                    .map(|value| value.get() as u32)
                    .unwrap_or(4),
                mem_gb: 8.0,
                machine_limit: if capped { max_concurrency } else { base },
                limited_by: if capped {
                    "config".to_string()
                } else {
                    String::new()
                },
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_slave(
    app: Arc<dyn ClusterApp>,
    pool: DbPool,
    master: MasterAddr,
    node_name: String,
    pair_code: String,
    join_mode: String,
    invite_token: String,
    abort: Arc<AtomicBool>,
    notify: Arc<Notify>,
    state: Arc<Mutex<SlaveState>>,
) {
    // 配对历史：连接还没建立就先落一条，失败也能在历史里看到
    let history_id = super::history::insert_slave_history(&pool, &master.addr, &join_mode);
    {
        let mut guard = state.lock();
        guard.history_id = history_id;
        guard.history_pool = Some(pool.clone());
    }
    let mut config = WebSocketConfig::default();
    // 池数据已分块下发，prepare 本身只剩配置与元信息；单帧按协议总上限预留即可
    config.max_message_size = Some(MAX_MESSAGE_BYTES);
    config.max_frame_size = Some(MAX_MESSAGE_BYTES);
    let ws = match tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(master.ws_url.as_str(), Some(config), false),
    )
    .await
    {
        Ok(Ok(pair)) => pair.0,
        Ok(Err(error)) => {
            finish_with_error(
                app.as_ref(),
                &state,
                "lost",
                format!("连接主节点失败：{error}"),
            );
            return;
        }
        Err(_) => {
            finish_with_error(
                app.as_ref(),
                &state,
                "lost",
                format!("连接主节点超时（{} 秒）", CONNECT_TIMEOUT.as_secs()),
            );
            return;
        }
    };

    let (mut sink, mut read) = ws.split();
    let (tx, mut rx) = mpsc::channel::<ClusterMessage>(SLAVE_QUEUE);
    // 写通道断开与「用户主动断开」共用一个通知：靠 link_down 区分，避免误报成 left
    let link_down = Arc::new(AtomicBool::new(false));
    let writer_abort = abort.clone();
    let writer_notify = notify.clone();
    let writer_link = link_down.clone();
    let mut writer = crate::spawn_task(async move {
        while let Some(message) = rx.recv().await {
            let text = match serde_json::to_string(&message) {
                Ok(text) => text,
                Err(error) => {
                    log::warn!("集群从节点消息序列化失败：{error}");
                    continue;
                }
            };
            if sink.send(Message::Text(text.into())).await.is_err() || sink.flush().await.is_err() {
                // 写通道已断：主循环必须立刻收尾，否则引擎会继续跑满时长，
                // 采样与 done 全部落进已关闭的队列，报告里这个节点直接消失
                writer_link.store(true, Ordering::SeqCst);
                writer_abort.store(true, Ordering::SeqCst);
                writer_notify.notify_waiters();
                break;
            }
        }
        let _ = sink.close().await;
    });

    let capacity = pool
        .get()
        .ok()
        .and_then(|conn| {
            astroman_engine::capacity::latest_result(&conn)
                .ok()
                .flatten()
        })
        .map(|item| item.saturation_concurrent)
        .filter(|value| *value > 0);
    // EnvBundle 会话密钥：私钥只存在本次会话内存
    let (slave_secret, slave_public) = super::env_bundle::generate_keypair();
    let mut master_public: Option<[u8; 32]> = None;
    let node_capacity = Some(advertised_node_capacity(
        app.try_state().map(|state| state.budget()),
        app.node_meta().max_concurrency,
    ));
    let (device_id, node_facts) = {
        let guard = state.lock();
        (guard.device_id.clone(), guard.facts.clone())
    };
    let _ = tx.try_send(ClusterMessage::Hello(HelloPayload {
        version: PROTOCOL_VERSION,
        pair_code,
        node_name: node_name.clone(),
        join_mode: Some(join_mode.clone()),
        invite_token: (!invite_token.is_empty()).then_some(invite_token),
        device_id: (!device_id.trim().is_empty()).then_some(device_id),
        capacity_concurrent: capacity,
        node_capacity,
        facts: node_facts,
        node_facts: true,
        public_key: Some(slave_public),
        pool_columns: true,
        pool_crypto: true,
        clock_recheck: true,
        url_stats: true,
        // 首次接入没有重连令牌；断线后由重连流程带上
        resume_token: String::new(),
        last_elapsed_sec: 0,
    }));

    let mut prepared: Option<PreparedStress> = None;
    let mut local_job: Option<u64> = None;
    let mut watch: Option<Arc<AtomicBool>> = None;
    let mut greeted = false;
    // prepare 只允许下发一次：重复下发会让从节点重复准备并放大内存占用
    let mut prepare_seen = false;
    // 池数据分块重组状态：收齐最后一块前不进入准备流程
    let mut reassembly: Option<PoolReassembly> = None;
    // 进度推送的节流时刻：初始置为「已过期」，第一块就推一次
    let mut last_progress_at = Instant::now() - PROGRESS_EMIT_INTERVAL;
    let mut last_rx = Instant::now();
    // 公网任务的重连令牌：HelloAck 下发，断线重连时原样带回
    let mut resume_token = String::new();
    // 主节点是否支持统一刷新 token：旧主节点为 false，退回本地单飞
    let mut relay_supported = false;
    let mut relay_handle: Option<Arc<WsPoolRefreshRelay>> = None;
    let request_mode = matches!(join_mode.as_str(), "request" | "relay");
    // 审批模式要等主节点用户操作，放宽到 120 秒；配对码模式仍为 10 秒
    let mut hello_deadline = Instant::now()
        + if request_mode {
            Duration::from_secs(super::server::JOIN_WAIT_SEC)
        } else {
            HELLO_TIMEOUT
        };

    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;

    loop {
        tokio::select! {
            _ = notify.notified() => {
                abort.store(true, Ordering::SeqCst);
                if link_down.load(Ordering::SeqCst) {
                    set_status(
                        &state,
                        "lost",
                        Some("与主节点的发送通道已断开".to_string()),
                    );
                } else {
                    let _ = tx.try_send(ClusterMessage::Abort(AbortPayload {
                        reason: Some("从节点主动断开".to_string()),
                    }));
                    set_status(&state, "left", Some("已断开与主节点的会话".to_string()));
                }
                break;
            }
            _ = ticker.tick() => {
                // 审批等待期主节点不会发消息，此时不能按心跳判失联
                if greeted && last_rx.elapsed() >= MASTER_SILENCE {
                    abort.store(true, Ordering::SeqCst);
                    set_status(&state, "lost", Some("与主节点失联超过 6 秒".to_string()));
                    break;
                }
                if !greeted && Instant::now() >= hello_deadline {
                    abort.store(true, Ordering::SeqCst);
                    let message = if request_mode {
                        "等待主机接受超时（120 秒），请重新申请".to_string()
                    } else {
                        "主节点未回执 hello（超时 10 秒）".to_string()
                    };
                    set_status(&state, "rejected", Some(message));
                    break;
                }
            }
            frame = read.next() => {
                let Some(frame) = frame else {
                    if !matches!(state.lock().status.as_str(), "done" | "left" | "rejected") {
                        abort.store(true, Ordering::SeqCst);
                        set_status(&state, "lost", Some("主节点关闭了连接".to_string()));
                    }
                    break;
                };
                last_rx = Instant::now();
                let text = match frame {
                    Ok(Message::Text(text)) => text,
                    Ok(Message::Close(_)) => {
                        abort.store(true, Ordering::SeqCst);
                        set_status(&state, "lost", Some("主节点关闭了连接".to_string()));
                        break;
                    }
                    Ok(Message::Binary(_)) => {
                        let _ = tx.try_send(ClusterMessage::Error(ErrorPayload {
                            message: "集群协议只接受 JSON 文本消息".to_string(),
                        }));
                        continue;
                    }
                    Ok(Message::Ping(_)) | Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => continue,
                    Err(error) => {
                        abort.store(true, Ordering::SeqCst);
                        set_status(&state, "lost", Some(format!("读取主节点消息失败：{error}")));
                        break;
                    }
                };
                // 池数据已分块下发，prepare 只剩配置与元信息，但仍允许到协议总上限
                // （接口极多的计划配置本身可能有数 MB）；其余超大帧属于协议违规，
                // 直接断开，避免伪造的主节点用大帧反复顶高从节点内存
                if !protocol::frame_within_budget(&text, &["prepare"]) {
                    abort.store(true, Ordering::SeqCst);
                    set_status(
                        &state,
                        "lost",
                        Some(format!(
                            "主节点下发超限帧（{} 字节，上限 {}），已断开",
                            text.len(),
                            protocol::MAX_LIGHT_MESSAGE_BYTES
                        )),
                    );
                    break;
                }
                if protocol::peek_message_type(&text) == Some("prepare") {
                    if prepare_seen {
                        abort.store(true, Ordering::SeqCst);
                        set_status(
                            &state,
                            "lost",
                            Some("主节点重复下发了 prepare，已断开".to_string()),
                        );
                        break;
                    }
                    prepare_seen = true;
                }
                let message: ClusterMessage = match serde_json::from_str(&text) {
                    Ok(message) => message,
                    Err(error) => {
                        log::warn!("集群从节点收到无法解析的消息：{error}");
                        continue;
                    }
                };
                // 池数据分块：收齐后拼回一条完整的 prepare，再走原来的准备流程
                let message = match message {
                    ClusterMessage::PrepareChunk(chunk) => {
                        match append_prepare_chunk(&mut reassembly, chunk) {
                            ChunkOutcome::Pending => {
                                // 进度按 250ms 节流：上百块不能逐块推事件
                                if last_progress_at.elapsed() >= PROGRESS_EMIT_INTERVAL {
                                    last_progress_at = Instant::now();
                                    if let Some(slot) = reassembly.as_ref() {
                                        let received = slot.next;
                                        state.lock().pool_chunks_received = received;
                                        emit_state(app.as_ref(), &state);
                                    }
                                }
                                continue;
                            }
                            ChunkOutcome::Ready(payload) => {
                                let mut guard = state.lock();
                                guard.pool_chunks_received = guard.pool_chunks_total;
                                drop(guard);
                                ClusterMessage::Prepare(*payload)
                            }
                            ChunkOutcome::Invalid(reason) => {
                                abort.store(true, Ordering::SeqCst);
                                set_status(&state, "lost", Some(reason));
                                break;
                            }
                        }
                    }
                    other => other,
                };
                match message {
                    ClusterMessage::HelloAck(HelloAckPayload {
                        version,
                        node_id,
                        job_id,
                        public_key,
                        pool_refresh_relay,
                        resume_token: ack_token,
                        master_name,
                        master_facts,
                        ..
                    }) => {
                        if version != PROTOCOL_VERSION {
                            abort.store(true, Ordering::SeqCst);
                            set_status(
                                &state,
                                "rejected",
                                Some(format!(
                                    "协议版本不一致：主节点 v{version}，本机 v{PROTOCOL_VERSION}，请升级后重试"
                                )),
                            );
                            break;
                        }
                        greeted = true;
                        relay_supported = pool_refresh_relay;
                        if let Some(token) = ack_token.filter(|value| !value.is_empty()) {
                            resume_token = token;
                        }
                        if let Some(raw) = public_key {
                            match super::env_bundle::decode_public(&raw) {
                                Ok(key) => master_public = Some(key),
                                Err(error) => {
                                    log::warn!("主节点公钥解析失败：{error}");
                                }
                            }
                        }
                        {
                            let mut guard = state.lock();
                            guard.node_id = Some(node_id);
                            guard.master_job_id = Some(job_id);
                            guard.joined_at = Some(now_ms());
                            guard.master_name = master_name;
                            guard.master_facts = master_facts;
                        }
                        emit_state(app.as_ref(), &state);
                    }
                    ClusterMessage::HelloPending(HelloPendingPayload {
                        message,
                        timeout_sec,
                        ..
                    }) => {
                        let mut guard = state.lock();
                        guard.status = "pending".to_string();
                        guard.error = message.clone().or(Some("等待主机接受".to_string()));
                        drop(guard);
                        let wait = if timeout_sec > 0 {
                            Duration::from_secs(timeout_sec)
                        } else {
                            Duration::from_secs(super::server::JOIN_WAIT_SEC)
                        };
                        hello_deadline = Instant::now() + wait;
                        emit_state(app.as_ref(), &state);
                    }
                    ClusterMessage::HelloRejected(HelloRejectedPayload { reason }) => {
                        abort.store(true, Ordering::SeqCst);
                        set_status(&state, "rejected", Some(reason));
                        break;
                    }
                    ClusterMessage::TimeProbe(TimeProbePayload { seq, t0 }) => {
                        let _ = tx.try_send(ClusterMessage::TimeAck(TimeAckPayload {
                            seq,
                            t0,
                            t1: now_ms(),
                        }));
                    }
                    // 池数据分块：先只登记元信息，收齐后由上面的重组逻辑重新投递为 Prepare
                    ClusterMessage::Prepare(payload) if payload.pool_chunks > 0 => {
                        if reassembly.is_some() {
                            abort.store(true, Ordering::SeqCst);
                            set_status(
                                &state,
                                "lost",
                                Some("主节点重复下发了 prepare".to_string()),
                            );
                            break;
                        }
                        {
                            let mut guard = state.lock();
                            guard.status = "preparing".to_string();
                            guard.plan_name = Some(payload.plan_name.clone());
                            guard.concurrent = payload.concurrent;
                            guard.total_concurrent = payload.total_concurrent;
                            guard.error = None;
                            guard.pool_chunks_received = 0;
                            guard.pool_chunks_total = payload.pool_chunks;
                        }
                        emit_state(app.as_ref(), &state);
                        log::info!(
                            "准备阶段：等待池数据分块 {} 块",
                            payload.pool_chunks
                        );
                        reassembly = Some(PoolReassembly {
                            expected: payload.pool_chunks,
                            payload,
                            next: 0,
                            data: String::new(),
                        });
                        continue;
                    }
                    ClusterMessage::Prepare(payload) => {
                        {
                            let mut guard = state.lock();
                            guard.status = "preparing".to_string();
                            guard.plan_name = Some(payload.plan_name.clone());
                            guard.concurrent = payload.concurrent;
                            guard.total_concurrent = payload.total_concurrent;
                            guard.error = None;
                            guard.missing_vars.clear();
                            // 没有分块数据的任务：清掉上一次的准备进度
                            guard.pool_chunks_received = 0;
                            guard.pool_chunks_total = 0;
                            // 多接口：把完整接口清单带到从节点页面，避免只看到第一个接口
                            let raw_requests = payload
                                .config
                                .get("requests")
                                .and_then(|value| value.as_array())
                                .cloned()
                                .unwrap_or_default();
                            guard.requests = raw_requests
                                .iter()
                                .map(|item| {
                                    let url = item
                                        .get("url")
                                        .and_then(|value| value.as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    let name = item
                                        .get("name")
                                        .and_then(|value| value.as_str())
                                        .unwrap_or("")
                                        .trim()
                                        .to_string();
                                    SlaveRequestInfo {
                                        name: if name.is_empty() { url.clone() } else { name },
                                        method: item
                                            .get("method")
                                            .and_then(|value| value.as_str())
                                            .unwrap_or("GET")
                                            .to_string(),
                                        url,
                                        weight: item
                                            .get("weight")
                                            .and_then(|value| value.as_f64())
                                            .unwrap_or(0.0),
                                    }
                                })
                                .collect();
                            if guard.requests.is_empty() {
                                let url = payload
                                    .config
                                    .get("url")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let name = payload
                                    .config
                                    .get("name")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                guard.requests.push(SlaveRequestInfo {
                                    name: if name.is_empty() { url.clone() } else { name },
                                    method: payload
                                        .config
                                        .get("method")
                                        .and_then(|value| value.as_str())
                                        .unwrap_or("GET")
                                        .to_string(),
                                    url,
                                    weight: 1.0,
                                });
                            }
                        }
                        emit_state(app.as_ref(), &state);
                        // 主节点支持时建立刷新中继：token 刷新统一走主节点单飞
                        if relay_supported {
                            if let Some(peer) = master_public {
                                relay_handle = Some(Arc::new(WsPoolRefreshRelay::new(
                                    tx.clone(),
                                    slave_secret.clone(),
                                    peer,
                                )));
                            }
                        }
                        let relay: Option<Arc<dyn PoolRefreshRelay>> = relay_handle
                            .clone()
                            .map(|relay| relay as Arc<dyn PoolRefreshRelay>);
                        // 预检与压测走同一条网络链路：沿用应用代理 / 证书设置
                        let preflight_client = app.try_state().map(|app_state| {
                            let insecure = payload
                                .config
                                .get("insecure")
                                .and_then(|value| value.as_bool())
                                .unwrap_or(false);
                            let protocol = payload
                                .config
                                .get("protocol")
                                .and_then(|value| value.as_str())
                                .unwrap_or("auto");
                            app_state.client_with_options(insecure, 5_000, false, None, protocol)
                        });
                        let result = match app.try_state() {
                            Some(app_state) => prepare_local(
                                app_state,
                                &pool,
                                payload,
                                &abort,
                                master_public,
                                &slave_secret,
                                relay,
                            ),
                            None => Err(prepare_failure("应用状态不可用")),
                        };
                        match result {
                            Ok(local) => {
                                // 重复下发配置时先释放上一次预留的任务槽：
                                // 否则注册表里那条永远不收尾，下一次 try_reserve 会被自己的旧预留拒绝
                                if let Some(previous) = local_job.take() {
                                    finish_local(app.as_ref(), previous);
                                }
                                {
                                    let mut guard = state.lock();
                                    guard.target = Some(local.target.clone());
                                    guard.method = Some(local.method.clone());
                                    guard.concurrent = local.accepted;
                                }
                                prepared = Some(local.prepared);
                                local_job = Some(local.job_id);
                                watch = Some(local.watch);
                                let _ = tx.try_send(ClusterMessage::PrepareAck(PrepareAckPayload {
                                    ok: true,
                                    error: None,
                                    missing_vars: Vec::new(),
                                    accepted_concurrent: local.accepted,
                                }));
                                // 预检用渲染后的真实接口地址：多接口的 url_text 是展示文案，
                                // 直接探测会打到一个被百分号编码的畸形路径
                                let targets = prepared
                                    .as_ref()
                                    .map(|item| item.preflight_targets())
                                    .unwrap_or_default();
                                let preflight =
                                    preflight_target(&targets, preflight_client.as_ref()).await;
                                // 预检期间没有读连接，缓冲的 Ping 尚未消费；
                                // 以预检结束时刻为准，避免紧接着的 tick 误判失联
                                last_rx = Instant::now();
                                if abort.load(Ordering::SeqCst) {
                                    // 预检期间被断开：主动告诉主节点，避免它等到超时
                                    let _ = tx.try_send(ClusterMessage::Abort(AbortPayload {
                                        reason: Some("从节点在准备阶段中止".to_string()),
                                    }));
                                    break;
                                }
                                if preflight.ok {
                                    set_status(&state, "ready", None);
                                    let _ = tx.try_send(ClusterMessage::Preflight(PreflightPayload {
                                        ok: true,
                                        error: None,
                                    }));
                                } else {
                                    if let Some(job) = local_job.take() {
                                        finish_local(app.as_ref(), job);
                                    }
                                    set_status(
                                        &state,
                                        "rejected",
                                        preflight.error.clone(),
                                    );
                                    let _ = tx.try_send(ClusterMessage::Preflight(PreflightPayload {
                                        ok: false,
                                        error: preflight.error,
                                    }));
                                    break;
                                }
                            }
                            Err(failure) => {
                                {
                                    let mut guard = state.lock();
                                    guard.missing_vars = failure.missing.clone();
                                }
                                set_status(&state, "rejected", Some(failure.error.clone()));
                                let _ = tx.try_send(ClusterMessage::PrepareAck(PrepareAckPayload {
                                    ok: false,
                                    error: Some(failure.error),
                                    missing_vars: failure.missing,
                                    accepted_concurrent: 0,
                                }));
                                break;
                            }
                        }
                    }
                    ClusterMessage::Start(StartPayload { at_ms, offset_ms }) => {
                        let (Some(item), Some(job), Some(run_watch)) =
                            (prepared.take(), local_job.take(), watch.take())
                        else {
                            let _ = tx.try_send(ClusterMessage::Error(ErrorPayload {
                                message: "尚未收到可执行的配置".to_string(),
                            }));
                            break;
                        };
                        // 主节点时钟 → 本机时钟：偏移由时钟探测得到，正值表示本机更快
                        let local_at_ms = at_ms.saturating_add(offset_ms.round() as i64);
                        {
                            let mut guard = state.lock();
                            guard.status = "running".to_string();
                            guard.start_at_ms = Some(local_at_ms);
                            guard.elapsed_sec = 0;
                            guard.qps = 0.0;
                            guard.clock_offset_ms = offset_ms;
                        }
                        emit_state(app.as_ref(), &state);
                        // 公网任务走可重连版本：断线期间引擎继续跑，采样进本地缓冲后补发；
                        // 局域网/旧主节点仍走原实现，断线即失联
                        let end = if resume_token.is_empty() {
                            run_session(
                                app.as_ref(),
                                &tx,
                                &state,
                                &abort,
                                &notify,
                                &mut read,
                                relay_handle.clone(),
                                item,
                                job,
                                run_watch,
                                local_at_ms,
                            )
                            .await
                        } else {
                            run_session_resumable(
                                app.as_ref(),
                                &master,
                                &node_name,
                                &resume_token,
                                &tx,
                                &state,
                                &abort,
                                &notify,
                                &mut read,
                                relay_handle.clone(),
                                item,
                                job,
                                run_watch,
                                local_at_ms,
                            )
                            .await
                        };
                        match end {
                            RunEnd::Done => set_status(&state, "done", None),
                            RunEnd::Aborted(reason) => set_status(&state, "left", Some(reason)),
                            RunEnd::Lost(reason) => set_status(&state, "lost", Some(reason)),
                        }
                        emit_state(app.as_ref(), &state);
                        break;
                    }
                    ClusterMessage::Abort(AbortPayload { reason }) => {
                        abort.store(true, Ordering::SeqCst);
                        set_status(
                            &state,
                            "left",
                            Some(
                                reason
                                    .filter(|text| !text.trim().is_empty())
                                    .unwrap_or_else(|| "主节点中止了任务".to_string()),
                            ),
                        );
                        break;
                    }
                    ClusterMessage::Ping(PingPayload { at_ms, .. }) => {
                        let _ = tx.try_send(ClusterMessage::Pong(PongPayload {
                            at_ms,
                            stats: None,
                        }));
                    }
                    ClusterMessage::Pong(payload) => {
                        if payload.stats.is_some() {
                            state.lock().engine_stats = payload.stats;
                        }
                    }
                    ClusterMessage::Error(ErrorPayload { message }) => {
                        abort.store(true, Ordering::SeqCst);
                        set_status(&state, "rejected", Some(message));
                        break;
                    }
                    ClusterMessage::PoolRefreshResult(payload) => {
                        if let Some(relay) = &relay_handle {
                            relay.complete(payload);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if let Some(job) = local_job {
        finish_local(app.as_ref(), job);
    }
    // 会话结束：让仍在等待刷新结果的 VU 立即失败，而不是等超时
    // 这里要真正释放 relay（它持有一份 tx 克隆），否则 writer 永远等不到通道关闭，
    // 最后的 done 只能排队，慢链路下会被随后的 abort 截断
    if let Some(relay) = relay_handle.take() {
        relay.fail_all();
    }
    // 拒绝 / 失联前的最后一条消息不能被随后的 close 抢掉：留出发送窗口
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(tx);
    if tokio::time::timeout(Duration::from_secs(2), &mut writer)
        .await
        .is_err()
    {
        writer.abort();
    }
}

/// 合并主节点下发的环境变量包
///
/// - `master_wins`（默认）：主节点值覆盖本机同名变量；
/// - `local_wins`：本机已有值保持不变，只用主节点值补缺失项。
fn merge_bundle_vars(vars: &mut HashMap<String, String>, bundle: &serde_json::Value, policy: &str) {
    let local_wins = policy.eq_ignore_ascii_case("local_wins");
    for field in ["vars", "secrets"] {
        if let Some(map) = bundle.get(field).and_then(|item| item.as_object()) {
            for (key, item) in map {
                if let Some(text) = item.as_str() {
                    if local_wins && vars.contains_key(key) {
                        continue;
                    }
                    vars.insert(key.clone(), text.to_string());
                }
            }
        }
    }
}

/// 从环境包读取主节点下发的每接口 Cookie 头
///
/// 旧主节点没有该字段时返回空表，从节点继续读本机 Cookie 库。
fn cookies_from_bundle(bundle: &serde_json::Value) -> Vec<String> {
    bundle
        .get("cookies")
        .and_then(|item| item.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// 本地准备：解密主节点环境包 → 核对变量 → 用本机引擎准备 → 登记本地任务
fn prepare_local(
    state: &dyn ClusterState,
    pool: &DbPool,
    payload: PreparePayload,
    abort: &Arc<AtomicBool>,
    master_public: Option<[u8; 32]>,
    slave_secret: &x25519_dalek::StaticSecret,
    relay: Option<Arc<dyn PoolRefreshRelay>>,
) -> Result<LocalPrepare, PrepareFailure> {
    if state.capacity_running() {
        return Err(prepare_failure(
            "本机能力检测正在运行，检测期间不能加入分布式压测",
        ));
    }
    let raw_config = payload.config.clone();
    let classified = astroman_proto::util::required_vars_in_json(&raw_config);
    let config: StressConfig = serde_json::from_value(payload.config)
        .map_err(|error| prepare_failure(format!("节点无法解析下发的配置：{error}")))?;
    let env_name = payload
        .env_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    // 本地同名环境只作为兜底：主节点 EnvBundle 才是权威来源，
    // 从节点没有同名环境时不应直接失败，继续用主节点下发值
    let env_id = match env_name {
        Some(name) => {
            let conn = pool
                .get()
                .map_err(|error| prepare_failure(format!("节点本地数据库不可用：{error}")))?;
            find_env_id(&conn, name)?
        }
        None => None,
    };
    let mut vars = match env_id {
        Some(id) => {
            let conn = pool
                .get()
                .map_err(|error| prepare_failure(format!("节点本地数据库不可用：{error}")))?;
            astroman_engine::vars::load_vars(&conn, id)
                .map_err(|error| prepare_failure(format!("读取环境变量失败：{error}")))?
        }
        None => HashMap::new(),
    };

    // 1) 解密主节点环境包（含主节点独有变量、secret 与接口 Cookie）
    let mut cookie_headers: Vec<String> = Vec::new();
    if let Some(bundle) = &payload.env_bundle {
        let peer = master_public.ok_or_else(|| {
            prepare_failure("缺少主节点公钥，无法解密环境变量包；请升级主从版本后重试")
        })?;
        let plaintext = super::env_bundle::decrypt_bundle(slave_secret, &peer, bundle)
            .map_err(prepare_failure)?;
        let value: serde_json::Value = serde_json::from_slice(&plaintext)
            .map_err(|error| prepare_failure(format!("环境变量包格式错误：{error}")))?;
        merge_bundle_vars(&mut vars, &value, payload.var_policy.as_str());
        // 主节点下发的接口 Cookie：优先于本机 Cookie 库，保证各节点登录态一致
        cookie_headers = cookies_from_bundle(&value);
    }

    // 1.5) 解密池切片：v4 固定把池条目（含 token 明文）加密分块下发，没有明文兜底
    let pool_slices: Vec<super::protocol::PoolSlice> = match &payload.pool_bundle {
        Some(bundle) => {
            let peer = master_public.ok_or_else(|| {
                prepare_failure("缺少主节点公钥，无法解密池数据；请升级主从版本后重试")
            })?;
            let plaintext = super::env_bundle::decrypt_bundle(slave_secret, &peer, bundle)
                .map_err(prepare_failure)?;
            let value: serde_json::Value = serde_json::from_slice(&plaintext)
                .map_err(|error| prepare_failure(format!("池数据格式错误：{error}")))?;
            serde_json::from_value(value.get("pools").cloned().unwrap_or_default())
                .map_err(|error| prepare_failure(format!("池数据解析失败：{error}")))?
        }
        None => Vec::new(),
    };

    // 2) OS 环境变量：只注入白名单内的变量
    let allow = state.stress_os_env_allow();
    let mut os_missing: Vec<String> = Vec::new();
    for name in &classified.os {
        if !astroman_proto::util::os_var_allowed(&allow, name) {
            os_missing.push(name.clone());
            continue;
        }
        match std::env::var(name) {
            Ok(value) => {
                // 双键写入：{{os:NAME}} 只认专用键，不会被池或环境变量同名覆盖
                vars.insert(astroman_proto::util::os_var_key(name), value.clone());
                vars.insert(name.clone(), value);
            }
            Err(_) => os_missing.push(name.clone()),
        }
    }

    // 3) 只有真正需要用户提供且仍缺失的变量才拦截
    // 池切片运行期会注入绑定变量（列名或 target），这些不该算环境变量缺失；
    // 主节点新版本已从 requiredVars 扣除，这里对旧主节点再兜底一次
    let provided = super::pool_injected_names(&config.pool_bindings, |name| {
        pool_slices
            .iter()
            .find(|slice| slice.name == name)
            .map(|slice| slice.columns.clone())
            .unwrap_or_default()
    });
    let mut missing: Vec<String> = payload
        .required_vars
        .iter()
        .filter(|name| !vars.contains_key(*name) && !provided.iter().any(|item| item == *name))
        .cloned()
        .collect();
    for name in os_missing {
        if !missing.contains(&name) {
            missing.push(format!("os:{name}"));
        }
    }
    if !missing.is_empty() {
        let detail = match env_name {
            Some(name) => format!("本机环境「{name}」缺少变量"),
            None => "主节点下发的环境变量不完整".to_string(),
        };
        return Err(PrepareFailure {
            error: detail,
            missing,
        });
    }

    let ignore_overlap = config.ignore_overlap;
    let mut config = config;
    config.env_id = env_id;
    // 主节点下发的接口 Cookie（空表时沿用本机 Cookie 库）
    config.cookie_headers = cookie_headers;
    // 主节点的计划 / 请求 / 项目 ID 属于主节点数据库，不能用来解析本机环境
    config.project_id = None;
    config.plan_id = None;
    config.request_id = None;
    config.run_group_id = None;
    config.baseline_report_id = None;
    config.concurrent = payload.concurrent.max(1);
    // 解密后的变量直接作为运行期变量，后续渲染不再依赖本机库
    config.vars = vars;
    // 参数池由主节点切片下发，从节点按池名取用（新主节点为加密包解密结果）
    // 声明了池绑定却没拿到任何切片时不能静默回落到本机同名池：
    // 否则各节点会拿不同账号施压，报告里也看不出差异
    if !config.pool_bindings.is_empty() && pool_slices.is_empty() {
        return Err(prepare_failure(
            "主节点未下发数据池切片，请确认池内有可用条目后重新准备",
        ));
    }
    if !pool_slices.is_empty() {
        config.pool_slices = pool_slices;
    }
    // 长稳确认已在主节点完成，各节点不再重复拦截
    config.long_run_ack = true;
    if config
        .name
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        config.name = Some(payload.plan_name.clone());
    }
    let target = config.url.clone();
    let method = config.method.clone();

    let prepared = prepare_stress_with_relay(state.as_engine(), config, abort.clone(), relay)
        .map_err(|error| prepare_failure(format!("节点准备失败：{error}")))?;
    let (max_jobs, max_total) = state.stress_limits();
    let draft = StressJobDraft {
        name: prepared.name.clone(),
        target: prepared.url_text.clone(),
        target_key: prepared.target_key.clone(),
        target_keys: prepared.target_keys.clone(),
        request_ids: prepared.request_ids.clone(),
        plan_id: None,
        request_id: None,
        concurrent: prepared.peak,
    };
    let (job_id, watch, _overlaps) = state
        .stress_jobs()
        .try_reserve(draft, max_jobs, max_total, ignore_overlap)
        .map_err(|error| prepare_failure(format!("节点无法登记本地任务：{error}")))?;
    let accepted = prepared.peak;
    Ok(LocalPrepare {
        prepared,
        job_id,
        watch,
        accepted,
        target,
        method,
    })
}

/// 查找本机同名环境；不存在时返回 None，由主节点 EnvBundle 兜底
fn find_env_id(conn: &rusqlite::Connection, name: &str) -> Result<Option<i64>, PrepareFailure> {
    conn.query_row(
        "SELECT id FROM environments WHERE name = ?1
         ORDER BY is_active DESC, id ASC LIMIT 1",
        params![name],
        |row| row.get(0),
    )
    .optional()
    .map_err(|error| prepare_failure(format!("查询本地环境失败：{error}")))
}

/// 从节点资源采样：每秒跟随采样上报，主节点据此展示资源曲线并写入报告
struct HostSampler {
    sys: System,
    networks: Networks,
    pid: sysinfo::Pid,
    last_tick: Instant,
    prev_rx: u64,
    prev_tx: u64,
    last_emit: Option<Instant>,
    cached: Option<HostSample>,
}

impl HostSampler {
    fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_memory();
        sys.refresh_cpu_usage();
        Self {
            sys,
            networks: Networks::new_with_refreshed_list(),
            pid: sysinfo::Pid::from_u32(std::process::id()),
            last_tick: Instant::now(),
            prev_rx: 0,
            prev_tx: 0,
            last_emit: None,
            cached: None,
        }
    }

    fn sample(&mut self) -> HostSample {
        if let (Some(last), Some(cached)) = (self.last_emit, self.cached.as_ref()) {
            if last.elapsed() < HOST_SAMPLE_INTERVAL {
                return cached.clone();
            }
        }
        let now = Instant::now();
        let elapsed = now
            .duration_since(self.last_tick)
            .as_secs_f64()
            .clamp(0.2, 30.0);
        self.last_tick = now;
        self.sys.refresh_memory();
        self.sys.refresh_cpu_usage();
        self.networks.refresh(true);
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[self.pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );

        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        for data in self.networks.values() {
            rx_total = rx_total.saturating_add(data.total_received());
            tx_total = tx_total.saturating_add(data.total_transmitted());
        }
        // 首帧没有基准，速率记 0，避免把开机以来的累计量当成一秒流量
        let first = self.prev_rx == 0 && self.prev_tx == 0;
        let net_rx_kbps = if first {
            0.0
        } else {
            rx_total.saturating_sub(self.prev_rx) as f64 / 1024.0 / elapsed
        };
        let net_tx_kbps = if first {
            0.0
        } else {
            tx_total.saturating_sub(self.prev_tx) as f64 / 1024.0 / elapsed
        };
        self.prev_rx = rx_total;
        self.prev_tx = tx_total;

        let process = self.sys.process(self.pid);
        let cpu = process
            .map(|item| item.cpu_usage() as f64 / 100.0)
            .unwrap_or(0.0);
        let mem_mb = process.map(|item| item.memory() / 1024 / 1024).unwrap_or(0);
        let total_mem = self.sys.total_memory().max(1) as f64;
        let sample = HostSample {
            cpu,
            host_cpu_percent: self.sys.global_cpu_usage() as f64,
            mem_mb,
            host_mem_percent: (self.sys.used_memory() as f64 / total_mem) * 100.0,
            threads: 0,
            net_rx_kbps,
            net_tx_kbps,
            load1: System::load_average().one,
            fd_count: 0,
        };
        self.emit_at(now, sample)
    }

    fn emit_at(&mut self, now: Instant, sample: HostSample) -> HostSample {
        self.last_emit = Some(now);
        self.cached = Some(sample.clone());
        sample
    }
}

/// 执行引擎并同时处理主节点消息：只在中止 / 失联时提前返回
#[allow(clippy::too_many_arguments)]
async fn run_session<S>(
    app: &dyn ClusterApp,
    tx: &mpsc::Sender<ClusterMessage>,
    state: &Arc<Mutex<SlaveState>>,
    abort: &Arc<AtomicBool>,
    notify: &Notify,
    read: &mut S,
    relay: Option<Arc<WsPoolRefreshRelay>>,
    prepared: PreparedStress,
    job_id: u64,
    watch: Arc<AtomicBool>,
    at_ms: i64,
) -> RunEnd
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    let state_for_sink = state.clone();
    let tx_for_sink = tx.clone();
    // 主节点消费不过来时的丢弃次数：并入 done.droppedSamples，报告会标不完整
    let dropped_out = Arc::new(AtomicU64::new(0));
    let dropped_for_sink = dropped_out.clone();
    let sampler = Arc::new(Mutex::new(HostSampler::new()));
    let sampler_for_sink = sampler.clone();
    let sink: EngineSampleSink = Arc::new(move |mut sample| {
        // 每秒采样顺手带上本机资源：主节点可直接展示，不必额外开通道
        let host = sampler_for_sink.lock().sample();
        sample.host = Some(host.clone());
        {
            let mut guard = state_for_sink.lock();
            guard.qps = sample.qps;
            guard.peak_host.absorb(&host);
            if sample.qps > guard.peak_qps {
                guard.peak_qps = sample.qps;
            }
            let stats = guard.engine_stats.get_or_insert_with(EngineStats::default);
            stats.elapsed_sec = sample.elapsed_sec;
            stats.concurrent = sample.concurrent;
            stats.qps = sample.qps;
            stats.total = stats
                .total
                .saturating_add(sample.success_count)
                .saturating_add(sample.error_count);
            stats.success = stats.success.saturating_add(sample.success_count);
            stats.errors = stats.errors.saturating_add(sample.error_count);
            stats.bytes = stats.bytes.saturating_add(sample.bytes);
            // 心跳带累计错误类型；采样本身不再逐秒重复保存这份快照
            stats.error_types = sample.error_types.clone();
            sample.error_types.clear();
        }
        // 给控制消息留空位：队列接近上限时丢弃本秒采样，避免无限堆积
        if tx_for_sink.capacity() <= SLAVE_QUEUE_RESERVED
            || tx_for_sink
                .try_send(ClusterMessage::Sample(sample))
                .is_err()
        {
            let dropped = dropped_for_sink.fetch_add(1, Ordering::Relaxed) + 1;
            if dropped == 1 || dropped.is_multiple_of(30) {
                log::warn!("主节点接收拥塞，已丢弃 {dropped} 个采样");
            }
        }
    });
    let engine = run_engine(
        prepared,
        job_id,
        None,
        Some(&watch),
        EngineOptions {
            start_at_ms: Some(at_ms),
            sink: Some(sink),
        },
    );
    tokio::pin!(engine);

    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    let mut last_rx = Instant::now();

    let (end, outcome) = loop {
        tokio::select! {
            outcome = &mut engine => break (RunEnd::Done, Some(outcome)),
            _ = notify.notified() => {
                abort.store(true, Ordering::SeqCst);
                watch.store(true, Ordering::SeqCst);
                let _ = tx.try_send(ClusterMessage::Abort(AbortPayload {
                    reason: Some("从节点主动断开".to_string()),
                }));
                break (RunEnd::Aborted("已断开与主节点的会话".to_string()), None);
            }
            _ = ticker.tick() => {
                if last_rx.elapsed() >= MASTER_SILENCE {
                    abort.store(true, Ordering::SeqCst);
                    watch.store(true, Ordering::SeqCst);
                    break (RunEnd::Lost("与主节点失联超过 6 秒".to_string()), None);
                }
            }
            frame = read.next() => {
                let Some(frame) = frame else {
                    abort.store(true, Ordering::SeqCst);
                    watch.store(true, Ordering::SeqCst);
                    break (RunEnd::Lost("主节点关闭了连接".to_string()), None);
                };
                last_rx = Instant::now();
                match frame {
                    Ok(Message::Text(text)) => {
                        // 运行期只有池刷新结果可能略大；心跳 / 时钟 / 中止都必须轻量
                        if !protocol::frame_within_budget(&text, &["poolRefreshResult"]) {
                            abort.store(true, Ordering::SeqCst);
                            watch.store(true, Ordering::SeqCst);
                            break (
                                RunEnd::Lost(format!(
                                    "主节点下发超限帧（{} 字节，上限 {}），已断开",
                                    text.len(),
                                    protocol::MAX_LIGHT_MESSAGE_BYTES
                                )),
                                None,
                            );
                        }
                        let message: ClusterMessage = match serde_json::from_str(&text) {
                            Ok(message) => message,
                            Err(_) => continue,
                        };
                        match message {
                            ClusterMessage::Ping(PingPayload { at_ms, .. }) => {
                                let stats = state.lock().engine_stats.clone();
                                let _ = tx.try_send(ClusterMessage::Pong(PongPayload {
                                    at_ms,
                                    stats,
                                }));
                            }
                            // 运行期时钟复测：主节点怕长任务里时钟漂了，回一拍即可
                            ClusterMessage::TimeProbe(TimeProbePayload { seq, t0 }) => {
                                let _ = tx.try_send(ClusterMessage::TimeAck(TimeAckPayload {
                                    seq,
                                    t0,
                                    t1: now_ms(),
                                }));
                            }
                            ClusterMessage::Abort(AbortPayload { reason }) => {
                                abort.store(true, Ordering::SeqCst);
                                watch.store(true, Ordering::SeqCst);
                                let detail = reason
                                    .filter(|text| !text.trim().is_empty())
                                    .unwrap_or_else(|| "主节点中止了任务".to_string());
                                break (RunEnd::Aborted(detail), None);
                            }
                            ClusterMessage::Error(ErrorPayload { message }) => {
                                abort.store(true, Ordering::SeqCst);
                                watch.store(true, Ordering::SeqCst);
                                break (RunEnd::Lost(format!("主节点报错：{message}")), None);
                            }
                            ClusterMessage::PoolRefreshResult(payload) => {
                                if let Some(relay) = &relay {
                                    relay.complete(payload);
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(Message::Close(_)) => {
                        abort.store(true, Ordering::SeqCst);
                        watch.store(true, Ordering::SeqCst);
                        break (RunEnd::Lost("主节点关闭了连接".to_string()), None);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        abort.store(true, Ordering::SeqCst);
                        watch.store(true, Ordering::SeqCst);
                        break (RunEnd::Lost(format!("读取主节点消息失败：{error}")), None);
                    }
                }
            }
        }
    };

    finish_local(app, job_id);

    if let Some(outcome) = outcome {
        let elapsed_sec = outcome
            .report
            .end_time
            .unwrap_or(0)
            .saturating_sub(outcome.report.start_time.unwrap_or(0))
            as u64
            / 1000;
        let offset_ms = state.lock().clock_offset_ms;
        {
            let mut guard = state.lock();
            guard.elapsed_sec = elapsed_sec;
            guard.qps = 0.0;
        }
        let mut payload = done_payload(&outcome, offset_ms);
        // 发送侧因拥塞丢弃的采样也算数据缺失，让报告如实标不完整
        payload.dropped_samples = payload
            .dropped_samples
            .saturating_add(dropped_out.load(Ordering::Relaxed));
        // Done 体积更大且决定报告能否合并：不能像采样一样在队列满时直接丢，
        // 给它一个有界等待，保证关键结果能排进发送队列。
        let _ = tokio::time::timeout(
            Duration::from_secs(10),
            tx.send(ClusterMessage::Done(payload)),
        )
        .await;
    } else {
        state.lock().qps = 0.0;
    }
    end
}

/* ---------- 公网断线续传 ---------- */

/// 断线期间的本地采样缓冲：连接恢复后按顺序补发，主节点按 elapsed 去重
///
/// 缓冲只保留最近 `SAMPLE_BUS_CAP` 秒，且不随发送删除：重连时按主节点回报的
/// `from_elapsed_sec` 裁掉已确认的秒数，其余重新补发一遍（重复由主节点丢弃），
/// 这样即使断线瞬间有采样已写进内核缓冲但没送达，也能在重连后补齐。
#[derive(Default)]
struct SampleBus {
    queue: VecDeque<SamplePayload>,
    last_elapsed: u64,
    /// 下一个待发秒：已发出的秒都小于它，用于判断补发是否结束、统计真正丢弃的采样
    next_elapsed: u64,
    dropped: u64,
}

struct ResumedConn {
    read: WsRead,
    tx: mpsc::Sender<ClusterMessage>,
    from_elapsed: u64,
}

enum ReconnectEnd {
    Connected(ResumedConn),
    EngineDone(Option<Box<EngineOutcome>>),
    Failed(String),
}

enum ConnEnd {
    Disconnected(String),
    Aborted(String),
    Lost(String),
    EngineDone(Box<EngineOutcome>),
}

fn push_buffered_sample(bus: &Arc<Mutex<SampleBus>>, notify: &Arc<Notify>, sample: SamplePayload) {
    let mut guard = bus.lock();
    if sample.elapsed_sec > guard.last_elapsed {
        guard.last_elapsed = sample.elapsed_sec;
    }
    if guard.queue.len() >= SAMPLE_BUS_CAP {
        if let Some(old) = guard.queue.pop_front() {
            // 只有还没发出去就被挤掉，才算真正丢了一份采样
            if old.elapsed_sec >= guard.next_elapsed {
                guard.dropped = guard.dropped.saturating_add(1);
            }
        }
    }
    guard.queue.push_back(sample);
    drop(guard);
    notify.notify_one();
}

/// 把本地缓冲按顺序喂给当前连接；发送失败时缓冲不动，重连后从缺口继续补发
///
/// `next_elapsed` 是本次连接要补发的第一秒：首次连接从 0 开始，
/// 重连时由主节点回报的 `from_elapsed_sec + 1` 决定。
fn spawn_sample_forwarder(
    bus: Arc<Mutex<SampleBus>>,
    notify: Arc<Notify>,
    tx: mpsc::Sender<ClusterMessage>,
    next_elapsed: u64,
) -> tokio::task::JoinHandle<()> {
    crate::spawn_task(async move {
        let mut cursor = next_elapsed;
        loop {
            let pending: Vec<SamplePayload> = {
                let guard = bus.lock();
                guard
                    .queue
                    .iter()
                    .filter(|sample| sample.elapsed_sec >= cursor)
                    .cloned()
                    .collect()
            };
            if pending.is_empty() {
                notify.notified().await;
                continue;
            }
            for sample in pending {
                let next = sample.elapsed_sec.saturating_add(1);
                if tx.send(ClusterMessage::Sample(sample)).await.is_err() {
                    return;
                }
                cursor = next;
                let mut guard = bus.lock();
                if next > guard.next_elapsed {
                    guard.next_elapsed = next;
                }
            }
        }
    })
}

/// 一次连接上的消息循环：引擎结束或连接断开时返回，由调用方决定是否重连
async fn run_connection(
    read: &mut WsRead,
    tx: &mpsc::Sender<ClusterMessage>,
    state: &Arc<Mutex<SlaveState>>,
    notify: &Notify,
    relay: &Option<Arc<WsPoolRefreshRelay>>,
    engine: &mut tokio::task::JoinHandle<EngineOutcome>,
) -> ConnEnd {
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    let mut last_rx = Instant::now();
    loop {
        tokio::select! {
            outcome = &mut *engine => {
                return match outcome {
                    Ok(outcome) => ConnEnd::EngineDone(Box::new(outcome)),
                    Err(error) => ConnEnd::Lost(format!("本机引擎异常：{error}")),
                };
            }
            _ = notify.notified() => {
                return ConnEnd::Aborted("已断开与主节点的会话".to_string());
            }
            _ = ticker.tick() => {
                if last_rx.elapsed() >= MASTER_SILENCE {
                    return ConnEnd::Disconnected("与主节点失联超过 6 秒".to_string());
                }
            }
            frame = read.next() => {
                let Some(frame) = frame else {
                    return ConnEnd::Disconnected("主节点关闭了连接".to_string());
                };
                last_rx = Instant::now();
                match frame {
                    Ok(Message::Text(text)) => {
                        // 运行期只有池刷新结果可能略大；其余帧超限视为协议违规，直接断开
                        if !protocol::frame_within_budget(&text, &["poolRefreshResult"]) {
                            return ConnEnd::Disconnected(format!(
                                "主节点下发超限帧（{} 字节，上限 {}），已断开",
                                text.len(),
                                protocol::MAX_LIGHT_MESSAGE_BYTES
                            ));
                        }
                        let Ok(message) = serde_json::from_str::<ClusterMessage>(&text) else {
                            continue;
                        };
                        match message {
                            ClusterMessage::Ping(PingPayload { at_ms, .. }) => {
                                let stats = state.lock().engine_stats.clone();
                                let _ = tx.try_send(ClusterMessage::Pong(PongPayload {
                                    at_ms,
                                    stats,
                                }));
                            }
                            ClusterMessage::TimeProbe(TimeProbePayload { seq, t0 }) => {
                                let _ = tx.try_send(ClusterMessage::TimeAck(TimeAckPayload {
                                    seq,
                                    t0,
                                    t1: now_ms(),
                                }));
                            }
                            ClusterMessage::Abort(AbortPayload { reason }) => {
                                let detail = reason
                                    .filter(|text| !text.trim().is_empty())
                                    .unwrap_or_else(|| "主节点中止了任务".to_string());
                                return ConnEnd::Aborted(detail);
                            }
                            ClusterMessage::Error(ErrorPayload { message }) => {
                                return ConnEnd::Lost(format!("主节点报错：{message}"));
                            }
                            ClusterMessage::PoolRefreshResult(payload) => {
                                if let Some(relay) = relay {
                                    relay.complete(payload);
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(Message::Close(_)) => {
                        return ConnEnd::Disconnected("主节点关闭了连接".to_string());
                    }
                    Ok(_) => {}
                    Err(error) => {
                        return ConnEnd::Disconnected(format!("读取主节点消息失败：{error}"));
                    }
                }
            }
        }
    }
}

/// 重连：反复尝试建立新连接并发送 hello(resumeToken)，直到超时或引擎结束
#[allow(clippy::too_many_arguments)]
async fn connect_resumed(
    master: &MasterAddr,
    node_name: &str,
    resume_token: &str,
    last_elapsed: u64,
    deadline: Instant,
    state: &Arc<Mutex<SlaveState>>,
    abort: &Arc<AtomicBool>,
    notify: &Notify,
    finished: &Arc<AtomicBool>,
    engine: &mut tokio::task::JoinHandle<EngineOutcome>,
) -> ReconnectEnd {
    let mut last_error = "重连未开始".to_string();
    while Instant::now() < deadline {
        if abort.load(Ordering::SeqCst) {
            return ReconnectEnd::Failed("已中止".to_string());
        }
        // 即使引擎已结束也继续尝试：窗口内接通就能把最终 done 回传，
        // 不要因为 finished 标志先到就提前放弃结果。
        match try_resume_once(master, node_name, resume_token, last_elapsed, state).await {
            Ok(conn) => return ReconnectEnd::Connected(conn),
            Err(error) => last_error = error,
        }
        tokio::select! {
            _ = notify.notified() => {
                abort.store(true, Ordering::SeqCst);
                return ReconnectEnd::Failed("已断开与主节点的会话".to_string());
            }
            _ = tokio::time::sleep(RESUME_RETRY) => {}
        }
    }
    if finished.load(Ordering::SeqCst) {
        // 窗口用完且引擎已结束：返回终态供上层记录“结果未能回传”
        return ReconnectEnd::EngineDone((&mut *engine).await.ok().map(Box::new));
    }
    ReconnectEnd::Failed(last_error)
}

async fn try_resume_once(
    master: &MasterAddr,
    node_name: &str,
    resume_token: &str,
    last_elapsed: u64,
    state: &Arc<Mutex<SlaveState>>,
) -> Result<ResumedConn, String> {
    let mut config = WebSocketConfig::default();
    // 重连只等 helloAck（以及随后运行期的轻量帧），不需要为 prepare 预留大包额度
    config.max_message_size = Some(MAX_LIGHT_MESSAGE_BYTES);
    config.max_frame_size = Some(MAX_LIGHT_MESSAGE_BYTES);
    let ws = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(master.ws_url.as_str(), Some(config), false),
    )
    .await
    .map_err(|_| "重连主节点超时".to_string())?
    .map_err(|error| format!("重连主节点失败：{error}"))?
    .0;
    let (mut sink, mut read) = ws.split();
    let (tx, mut rx) = mpsc::channel::<ClusterMessage>(SLAVE_QUEUE);
    crate::spawn_task(async move {
        while let Some(message) = rx.recv().await {
            let text = match serde_json::to_string(&message) {
                Ok(text) => text,
                Err(_) => continue,
            };
            if sink.send(Message::Text(text.into())).await.is_err() || sink.flush().await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });
    let (device_id, node_facts) = {
        let guard = state.lock();
        (guard.device_id.clone(), guard.facts.clone())
    };
    let _ = tx.try_send(ClusterMessage::Hello(HelloPayload {
        version: PROTOCOL_VERSION,
        pair_code: String::new(),
        node_name: node_name.to_string(),
        join_mode: Some("request".to_string()),
        invite_token: None,
        device_id: (!device_id.trim().is_empty()).then_some(device_id),
        capacity_concurrent: None,
        node_capacity: None,
        facts: node_facts,
        node_facts: true,
        public_key: None,
        pool_columns: true,
        pool_crypto: true,
        clock_recheck: true,
        url_stats: true,
        resume_token: resume_token.to_string(),
        last_elapsed_sec: last_elapsed,
    }));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("重连后等待主节点回执超时".to_string());
        }
        let frame = tokio::time::timeout(remaining, read.next())
            .await
            .map_err(|_| "重连后等待主节点回执超时".to_string())?;
        let Some(frame) = frame else {
            return Err("重连后主节点立即关闭了连接".to_string());
        };
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => return Err("重连后主节点关闭了连接".to_string()),
            Ok(Message::Ping(_)) | Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => continue,
            Ok(Message::Binary(_)) => return Err("主节点返回了二进制帧".to_string()),
            Err(error) => return Err(format!("重连读取失败：{error}")),
        };
        // 重连阶段主节点只回 helloAck / 时钟探测，全部应远低于轻量上限
        if !protocol::frame_within_budget(&text, &[]) {
            return Err("重连后主节点回执异常：消息体积超出上限".to_string());
        }
        let message: ClusterMessage = match serde_json::from_str(&text) {
            Ok(message) => message,
            Err(_) => continue,
        };
        match message {
            ClusterMessage::HelloAck(HelloAckPayload {
                version,
                from_elapsed_sec,
                node_id,
                job_id,
                ..
            }) => {
                if version != PROTOCOL_VERSION {
                    return Err(format!(
                        "协议版本不一致：主节点 v{version}，本机 v{PROTOCOL_VERSION}"
                    ));
                }
                {
                    let mut guard = state.lock();
                    guard.node_id = Some(node_id);
                    guard.master_job_id = Some(job_id);
                }
                return Ok(ResumedConn {
                    read,
                    tx: tx.clone(),
                    from_elapsed: from_elapsed_sec,
                });
            }
            ClusterMessage::HelloRejected(HelloRejectedPayload { reason }) => return Err(reason),
            ClusterMessage::Error(ErrorPayload { message }) => return Err(message),
            ClusterMessage::Ping(PingPayload { at_ms, .. }) => {
                let stats = state.lock().engine_stats.clone();
                let _ = tx.try_send(ClusterMessage::Pong(PongPayload { at_ms, stats }));
            }
            ClusterMessage::TimeProbe(TimeProbePayload { seq, t0 }) => {
                let _ = tx.try_send(ClusterMessage::TimeAck(TimeAckPayload {
                    seq,
                    t0,
                    t1: now_ms(),
                }));
            }
            _ => {}
        }
    }
}

async fn stop_engine(engine: &mut tokio::task::JoinHandle<EngineOutcome>) {
    let _ = tokio::time::timeout(Duration::from_secs(5), &mut *engine).await;
}

/// 引擎正常结束：把 done 发回当前连接，返回 Done
async fn finish_run(
    app: &dyn ClusterApp,
    state: &Arc<Mutex<SlaveState>>,
    bus: &Arc<Mutex<SampleBus>>,
    tx: mpsc::Sender<ClusterMessage>,
    job_id: u64,
    outcome: EngineOutcome,
) -> RunEnd {
    // 先等缓冲里的采样发完，再发 done；否则最后几秒会被 done 之后的消息挤到合并之后
    for _ in 0..100 {
        let caught_up = {
            let guard = bus.lock();
            guard.queue.is_empty() || guard.next_elapsed > guard.last_elapsed
        };
        if caught_up {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let elapsed_sec = outcome
        .report
        .end_time
        .unwrap_or(0)
        .saturating_sub(outcome.report.start_time.unwrap_or(0)) as u64
        / 1000;
    let offset_ms = state.lock().clock_offset_ms;
    {
        let mut guard = state.lock();
        guard.elapsed_sec = elapsed_sec;
        guard.qps = 0.0;
    }
    let mut payload = done_payload(&outcome, offset_ms);
    let bus_dropped = bus.lock().dropped;
    payload.dropped_samples = payload.dropped_samples.saturating_add(bus_dropped);
    let _ = tokio::time::timeout(
        Duration::from_secs(10),
        tx.send(ClusterMessage::Done(payload)),
    )
    .await;
    finish_local(app, job_id);
    RunEnd::Done
}

/// 公网可重连会话：引擎独立运行，断线时采样进本地缓冲，重连后按 elapsed 补发
#[allow(clippy::too_many_arguments)]
async fn run_session_resumable(
    app: &dyn ClusterApp,
    master: &MasterAddr,
    node_name: &str,
    resume_token: &str,
    tx: &mpsc::Sender<ClusterMessage>,
    state: &Arc<Mutex<SlaveState>>,
    abort: &Arc<AtomicBool>,
    notify: &Notify,
    read: &mut WsRead,
    relay: Option<Arc<WsPoolRefreshRelay>>,
    prepared: PreparedStress,
    job_id: u64,
    watch: Arc<AtomicBool>,
    at_ms: i64,
) -> RunEnd {
    let bus = Arc::new(Mutex::new(SampleBus::default()));
    let sample_notify = Arc::new(Notify::new());
    let sink: EngineSampleSink = {
        let state = state.clone();
        let bus = bus.clone();
        let sample_notify = sample_notify.clone();
        let sampler = Arc::new(Mutex::new(HostSampler::new()));
        Arc::new(move |mut sample| {
            // 每秒采样顺手带上本机资源：主节点可直接展示，不必额外开通道
            let host = sampler.lock().sample();
            sample.host = Some(host.clone());
            {
                let mut guard = state.lock();
                guard.qps = sample.qps;
                guard.peak_host.absorb(&host);
                if sample.qps > guard.peak_qps {
                    guard.peak_qps = sample.qps;
                }
                let stats = guard.engine_stats.get_or_insert_with(EngineStats::default);
                stats.elapsed_sec = sample.elapsed_sec;
                stats.concurrent = sample.concurrent;
                stats.qps = sample.qps;
                stats.total = stats
                    .total
                    .saturating_add(sample.success_count)
                    .saturating_add(sample.error_count);
                stats.success = stats.success.saturating_add(sample.success_count);
                stats.errors = stats.errors.saturating_add(sample.error_count);
                stats.bytes = stats.bytes.saturating_add(sample.bytes);
                stats.error_types = sample.error_types.clone();
                sample.error_types.clear();
            }
            push_buffered_sample(&bus, &sample_notify, sample);
        })
    };
    let mut current_tx = tx.clone();
    let mut forwarder =
        spawn_sample_forwarder(bus.clone(), sample_notify.clone(), current_tx.clone(), 0);
    // tauri 的 JoinHandle 没有 is_finished：用独立标志标记引擎是否已结束
    let finished = Arc::new(AtomicBool::new(false));
    let finished_task = finished.clone();
    let engine_watch = watch.clone();
    let mut engine = crate::spawn_task(async move {
        let outcome = run_engine(
            prepared,
            job_id,
            None,
            Some(&engine_watch),
            EngineOptions {
                start_at_ms: Some(at_ms),
                sink: Some(sink),
            },
        )
        .await;
        finished_task.store(true, Ordering::SeqCst);
        outcome
    });

    loop {
        match run_connection(read, &current_tx, state, notify, &relay, &mut engine).await {
            ConnEnd::EngineDone(outcome) => {
                let end = finish_run(app, state, &bus, current_tx.clone(), job_id, *outcome).await;
                forwarder.abort();
                return end;
            }
            ConnEnd::Aborted(reason) => {
                abort.store(true, Ordering::SeqCst);
                watch.store(true, Ordering::SeqCst);
                stop_engine(&mut engine).await;
                forwarder.abort();
                finish_local(app, job_id);
                return RunEnd::Aborted(reason);
            }
            ConnEnd::Lost(reason) => {
                abort.store(true, Ordering::SeqCst);
                watch.store(true, Ordering::SeqCst);
                stop_engine(&mut engine).await;
                forwarder.abort();
                finish_local(app, job_id);
                return RunEnd::Lost(reason);
            }
            ConnEnd::Disconnected(reason) => {
                {
                    let mut guard = state.lock();
                    guard.status = "reconnecting".to_string();
                    guard.error = Some(format!("{reason}，正在重连"));
                }
                emit_state(app, state);
                let last_elapsed = bus.lock().last_elapsed;
                let deadline = Instant::now() + RESUME_WINDOW;
                match connect_resumed(
                    master,
                    node_name,
                    resume_token,
                    last_elapsed,
                    deadline,
                    state,
                    abort,
                    notify,
                    &finished,
                    &mut engine,
                )
                .await
                {
                    ReconnectEnd::Connected(conn) => {
                        // 刷新中继必须跟着新连接走，否则之后所有 token 刷新都会失败
                        if let Some(relay) = &relay {
                            relay.rebind(conn.tx.clone());
                        }
                        let from_elapsed = conn.from_elapsed;
                        forwarder.abort();
                        current_tx = conn.tx.clone();
                        // 主节点已经有的秒数不必再发：裁掉后从缺口继续补发
                        {
                            let mut guard = bus.lock();
                            while guard
                                .queue
                                .front()
                                .map(|item| item.elapsed_sec <= from_elapsed)
                                .unwrap_or(false)
                            {
                                guard.queue.pop_front();
                            }
                            guard.next_elapsed = from_elapsed.saturating_add(1);
                        }
                        forwarder = spawn_sample_forwarder(
                            bus.clone(),
                            sample_notify.clone(),
                            current_tx.clone(),
                            from_elapsed.saturating_add(1),
                        );
                        *read = conn.read;
                        {
                            let mut guard = state.lock();
                            guard.status = "running".to_string();
                            guard.error = None;
                        }
                        emit_state(app, state);
                    }
                    ReconnectEnd::EngineDone(outcome) => {
                        // 重连窗口内引擎结束：已无可用连接，结果无法回传
                        if let Some(outcome) = outcome {
                            log::warn!(
                                "重连窗口内任务结束，结果未能回传：total={}",
                                outcome.report.total_requests
                            );
                        }
                        forwarder.abort();
                        finish_local(app, job_id);
                        return RunEnd::Lost("重连窗口内任务结束，结果未能回传".to_string());
                    }
                    ReconnectEnd::Failed(error) => {
                        // 重连窗口用完：先停本机引擎，避免游离任务继续施压
                        abort.store(true, Ordering::SeqCst);
                        watch.store(true, Ordering::SeqCst);
                        stop_engine(&mut engine).await;
                        forwarder.abort();
                        finish_local(app, job_id);
                        return RunEnd::Lost(format!("{reason}；重连失败：{error}"));
                    }
                }
            }
        }
    }
}

/// 从引擎结果生成 `done`：合并只认原始计数与毫秒桶
///
/// 时间戳按 `offset_ms` 换算回主节点时钟，避免各节点时钟不同步影响合并口径。
fn done_payload(outcome: &EngineOutcome, offset_ms: f64) -> DonePayload {
    let report = &outcome.report;
    let (start_ms, end_ms) = align_window(
        report.start_time.unwrap_or(0),
        report.end_time.unwrap_or(0),
        offset_ms,
    );
    let snapshot: serde_json::Value =
        serde_json::from_str(&outcome.config_snapshot).unwrap_or(serde_json::Value::Null);
    let (errors, errors_omitted) = take_error_samples(&outcome.errors);
    let mut payload = DonePayload {
        start_ms,
        end_ms,
        total: outcome.sparse.total,
        success: outcome.sparse.success,
        errors: outcome.sparse.errors,
        responses: outcome.sparse.responses,
        bytes: outcome.sparse.bytes,
        bytes_sent: outcome.sparse.bytes_sent,
        sum_rt_ms: outcome.sparse.sum_rt_ms,
        sum_ttfb_ms: outcome.sparse.sum_ttfb_ms,
        sum_body_ms: outcome.sparse.sum_body_ms,
        metrics_version: 2,
        apdex_satisfied: outcome.sparse.apdex_satisfied,
        apdex_tolerating: outcome.sparse.apdex_tolerating,
        min_rt: outcome.sparse.min_rt,
        max_rt: outcome.sparse.max_rt,
        latency_buckets: outcome.sparse.latency.clone(),
        ttfb_buckets: outcome.sparse.ttfb.clone(),
        body_buckets: outcome.sparse.body.clone(),
        status_codes: outcome.sparse.status_codes.clone(),
        error_types: outcome.sparse.error_types.clone(),
        cpu_peak: snapshot
            .get("cpuPeakCores")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.0),
        mem_peak_mb: snapshot
            .get("memPeakMb")
            .and_then(|value| value.as_u64())
            .unwrap_or(0),
        stopped: report.status == "stopped",
        errors_dropped: outcome.sparse.errors_dropped,
        records_dropped: outcome.sparse.records_dropped,
        dropped_samples: 0,
        pools: snapshot
            .get("pools")
            .and_then(|value| value.as_array())
            .cloned()
            .unwrap_or_default(),
        url_stats: outcome.url_stats.clone(),
        url_stats_complete: outcome.url_stats_complete,
        interface_stats: outcome.interface_stats.clone(),
        interface_stats_complete: true,
        error_samples: errors,
        errors_omitted,
    };
    crate::done_trim::fit_done_payload(&mut payload);
    payload
}

/// 本机时钟 → 主节点时钟：偏移为正表示本机更快，done 里的窗口要减回去
///
/// 只校正起止时间戳；逐秒采样的 `elapsed_sec` 是相对量，天然不受时钟差影响。
pub(crate) fn align_window(start_ms: i64, end_ms: i64, offset_ms: f64) -> (i64, i64) {
    let shift = offset_ms.round() as i64;
    (start_ms.saturating_sub(shift), end_ms.saturating_sub(shift))
}

/* ---------- 目标预检 ---------- */

struct Preflight {
    ok: bool,
    error: Option<String>,
}

/// 目标可达性检查（多接口时逐主机探测，共用 10s 总预算）
///
/// 有应用客户端时按与压测完全相同的网络链路探测（代理、客户端证书、TLS 校验），
/// 避免「只验收直连 TCP」把只能走代理的目标误判为不可达；没有客户端时退回 DNS + TCP。
/// 407 与 5xx 判失败：这类响应说明起跑后请求必然全失败，不能算「就绪」。
async fn preflight_target(
    url_texts: &[String],
    client: Option<&Result<reqwest::Client, String>>,
) -> Preflight {
    let deadline = Instant::now() + PREFLIGHT_TIMEOUT;
    for url_text in url_texts {
        if let Err(error) = preflight_one(url_text, client, deadline).await {
            return Preflight {
                ok: false,
                error: Some(error),
            };
        }
    }
    Preflight {
        ok: true,
        error: None,
    }
}

async fn preflight_one(
    url_text: &str,
    client: Option<&Result<reqwest::Client, String>>,
    deadline: Instant,
) -> Result<(), String> {
    let url = reqwest::Url::parse(url_text).map_err(|error| format!("目标 URL 不合法：{error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("不支持的目标协议：{}", url.scheme()));
    }
    if let Some(result) = client {
        let client = match result {
            Ok(client) => client,
            Err(error) => {
                return Err(format!(
                    "本机网络客户端不可用（请检查代理 / 客户端证书设置）：{error}"
                ))
            }
        };
        // HEAD 优先；部分服务会直接断开 HEAD，再用 GET 兜底。
        // 401 / 403 / 405 说明链路可达；407 与 5xx 说明后续请求必然失败。
        let mut last_error = String::new();
        for method in [reqwest::Method::HEAD, reqwest::Method::GET] {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match tokio::time::timeout(left, client.request(method.clone(), url.clone()).send())
                .await
            {
                Ok(Ok(response)) => {
                    let status = response.status();
                    if status == reqwest::StatusCode::PROXY_AUTHENTICATION_REQUIRED {
                        return Err(format!(
                            "{url} 返回 407：代理需要认证，请先在从节点完成代理凭据配置"
                        ));
                    }
                    if status.is_server_error() {
                        return Err(format!("{url} 返回 {status}：目标服务当前不可用"));
                    }
                    return Ok(());
                }
                Ok(Err(error)) => last_error = format!("{} {error}", method.as_str()),
                Err(_) => last_error = format!("{} 超时", method.as_str()),
            }
        }
        return Err(format!(
            "目标 {url} 请求失败（已按本节点代理 / 证书设置探测）：{last_error}"
        ));
    }
    let Some(host) = url.host_str().map(str::to_string) else {
        return Err("目标 URL 缺少主机名".to_string());
    };
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = match tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    {
        Ok(Ok(addrs)) => addrs.collect::<Vec<_>>(),
        Ok(Err(error)) => return Err(format!("无法解析目标主机 {host}：{error}")),
        Err(_) => return Err(format!("解析目标主机 {host} 超时")),
    };
    if addrs.is_empty() {
        return Err(format!("目标主机 {host} 没有可用地址"));
    }
    let mut last_error = String::new();
    for addr in addrs {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, TcpStream::connect(addr)).await {
            Ok(Ok(_)) => return Ok(()),
            Ok(Err(error)) => last_error = format!("{addr}: {error}"),
            Err(_) => last_error = format!("{addr}: 连接超时"),
        }
    }
    Err(format!(
        "目标 {host}:{port} 不可达{}",
        if last_error.is_empty() {
            String::new()
        } else {
            format!("（{last_error}）")
        }
    ))
}

/* ---------- 状态与清理 ---------- */

fn set_status(state: &Arc<Mutex<SlaveState>>, status: &str, error: Option<String>) {
    let mut guard = state.lock();
    guard.status = status.to_string();
    guard.error = error;
    if matches!(status, "done" | "lost" | "left" | "rejected") {
        guard.ended_at = Some(now_ms());
    }
    if status != "running" {
        guard.qps = 0.0;
    }
}

fn finish_with_error(
    app: &dyn ClusterApp,
    state: &Arc<Mutex<SlaveState>>,
    status: &str,
    message: String,
) {
    set_status(state, status, Some(message));
    emit_state(app, state);
}

fn emit_state(app: &dyn ClusterApp, state: &Arc<Mutex<SlaveState>>) {
    // 先取快照与历史同步项再发事件：事件派发期间不占状态锁，UI 查询不会被 emit 拖住
    let (snapshot, history) = {
        let mut guard = state.lock();
        let snapshot = guard.snapshot();
        let history = guard.take_history_sync();
        (snapshot, history)
    };
    if let Some((pool, sync)) = history {
        super::history::sync_slave_history(&pool, &sync);
    }
    app.emit_slave(snapshot);
}

fn finish_local(app: &dyn ClusterApp, job_id: u64) {
    if let Some(state) = app.try_state() {
        state.stress_jobs().finish(job_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::done_trim::fit_done_payload;
    use astroman_engine::config::BudgetSources;
    use astroman_proto::protocol::{DONE_KEEP_ERROR_SAMPLES, DONE_PAYLOAD_BUDGET_BYTES};

    #[test]
    fn advertised_capacity_respects_node_concurrency_cap() {
        let budget = ConcurrencyBudget {
            mode: "auto".to_string(),
            machine_limit: 4_000,
            per_job_limit: 4_000,
            active_jobs: 0,
            max_jobs: 0,
            sources: BudgetSources {
                cores: 8,
                mem_gb: 16.0,
                fd_limit: 1_024,
                probe_saturation: None,
                by_cpu: 4_096,
                by_fd: 768,
                by_mem: 6_144,
                limited_by: "fd".to_string(),
                computed_at: 0,
            },
        };
        let capped = advertised_node_capacity(Some(budget.clone()), 512);
        assert_eq!(capped.machine_limit, 512);
        assert_eq!(capped.limited_by, "config");
        let uncapped = advertised_node_capacity(Some(budget), 0);
        assert_eq!(uncapped.machine_limit, 4_000);
        assert_eq!(uncapped.limited_by, "fd");
        let fallback = advertised_node_capacity(None, 256);
        assert_eq!(fallback.machine_limit, 256);
        assert_eq!(fallback.limited_by, "config");
    }

    /// 构造一条等待分块补全的 prepare
    fn chunked_prepare(chunks: u32) -> PreparePayload {
        PreparePayload {
            job_id: 7,
            plan_name: "p".to_string(),
            config: serde_json::json!({}),
            env_name: None,
            var_policy: "master_wins".to_string(),
            required_vars: Vec::new(),
            concurrent: 1,
            total_concurrent: 1,
            env_bundle: None,
            pool_bundle: Some(EnvBundle {
                version: ENV_BUNDLE_VERSION,
                env_name: None,
                nonce: "n".to_string(),
                payload: String::new(),
                digest: "d".to_string(),
                secret_names: Vec::new(),
            }),
            pool_chunks: chunks,
            vu_start: 0,
            vu_count: 1,
        }
    }

    fn chunk(seq: u32, last: bool, data: &str) -> PrepareChunkPayload {
        PrepareChunkPayload {
            job_id: 7,
            blob: PREPARE_CHUNK_BLOB.to_string(),
            seq,
            last,
            data: data.to_string(),
        }
    }

    #[test]
    fn prepare_chunks_reassemble_in_order() {
        let mut slot = Some(PoolReassembly {
            payload: chunked_prepare(2),
            expected: 2,
            next: 0,
            data: String::new(),
        });
        assert!(matches!(
            append_prepare_chunk(&mut slot, chunk(0, false, "AAA")),
            ChunkOutcome::Pending
        ));
        match append_prepare_chunk(&mut slot, chunk(1, true, "BBB")) {
            ChunkOutcome::Ready(payload) => {
                assert_eq!(
                    payload.pool_bundle.as_ref().expect("元信息保留").payload,
                    "AAABBB"
                );
                // 收齐后不再标记分块，后续流程按整包解密
                assert_eq!(payload.pool_chunks, 0);
            }
            _ => panic!("按序分块应能收齐"),
        }
        assert!(slot.is_none());
    }

    #[test]
    fn prepare_chunks_reject_abnormal_sequences() {
        let mut slot = Some(PoolReassembly {
            payload: chunked_prepare(3),
            expected: 3,
            next: 0,
            data: String::new(),
        });
        // 乱序
        assert!(matches!(
            append_prepare_chunk(&mut slot, chunk(1, false, "A")),
            ChunkOutcome::Invalid(_)
        ));
        // 任务不一致
        let mut wrong_task = chunk(0, false, "A");
        wrong_task.job_id = 8;
        assert!(matches!(
            append_prepare_chunk(&mut slot, wrong_task),
            ChunkOutcome::Invalid(_)
        ));
        // 未知数据流
        let mut wrong_blob = chunk(0, false, "A");
        wrong_blob.blob = "other".to_string();
        assert!(matches!(
            append_prepare_chunk(&mut slot, wrong_blob),
            ChunkOutcome::Invalid(_)
        ));
        // 没有在途分块时收到块
        let mut empty: Option<PoolReassembly> = None;
        assert!(matches!(
            append_prepare_chunk(&mut empty, chunk(0, true, "A")),
            ChunkOutcome::Invalid(_)
        ));
        // 块数不足就收到最后一块
        let mut short = Some(PoolReassembly {
            payload: chunked_prepare(3),
            expected: 3,
            next: 0,
            data: String::new(),
        });
        assert!(matches!(
            append_prepare_chunk(&mut short, chunk(0, true, "A")),
            ChunkOutcome::Invalid(_)
        ));
    }

    #[test]
    fn parse_addr_defaults_port_and_rejects_public_ip() {
        let addr = parse_master_addr("192.168.1.10").unwrap();
        assert_eq!(addr.addr, "192.168.1.10:17801");
        assert_eq!(addr.ws_url, "ws://192.168.1.10:17801/");

        let addr = parse_master_addr(" ws://10.0.0.8:18800/ ").unwrap();
        assert_eq!(addr.addr, "10.0.0.8:18800");

        assert!(parse_master_addr("8.8.8.8:17801").is_err());
        assert!(parse_master_addr("wss://192.168.1.10:17801").is_err());
        assert!(parse_master_addr("192.168.1.10:17801/abc").is_err());
        assert!(parse_master_addr("192.168.1.10:0").is_err());
    }

    #[tokio::test]
    async fn pool_refresh_relay_uses_rebound_sender_after_reconnect() {
        let (old_tx, mut old_rx) = mpsc::channel(8);
        let (new_tx, mut new_rx) = mpsc::channel(8);
        let relay = Arc::new(WsPoolRefreshRelay::new(
            old_tx,
            x25519_dalek::StaticSecret::random(),
            [7u8; 32],
        ));
        // 模拟断线重连后切换到新连接
        relay.rebind(new_tx);

        let task_relay = relay.clone();
        let handle = tokio::spawn(async move { task_relay.refresh("pool-a", 1, 0).await });
        let message = new_rx.recv().await.expect("新连接应收到刷新请求");
        match message {
            ClusterMessage::PoolRefreshRequest(payload) => {
                assert_eq!(payload.pool, "pool-a");
            }
            _ => panic!("刷新中继发送了错误的消息"),
        }
        assert!(old_rx.try_recv().is_err(), "旧连接不应再收到刷新请求");
        handle.abort();
    }

    #[test]
    fn snapshot_idle_and_running_elapsed() {
        let idle = SlaveState::idle().snapshot();
        assert_eq!(idle.status, "idle");
        assert_eq!(idle.concurrent, 0);

        let mut state = SlaveState::new("192.168.1.10:17801".to_string(), "node-a".to_string());
        state.status = "running".to_string();
        state.start_at_ms = Some(now_ms() - 3_000);
        let snapshot = state.snapshot();
        assert!(snapshot.elapsed_sec >= 2, "{}", snapshot.elapsed_sec);
    }

    fn big_url_row(index: usize) -> astroman_proto::models::UrlStatRow {
        astroman_proto::models::UrlStatRow {
            method: "GET".to_string(),
            url: format!("https://a.test/{index}/{}", "x".repeat(2_000)),
            status_code: 200,
            requests: index as i64 + 1,
            success_count: index as i64 + 1,
            ..Default::default()
        }
    }

    fn big_error(index: i64) -> astroman_proto::models::ReportError {
        astroman_proto::models::ReportError {
            elapsed_sec: index,
            error_type: "timeout".to_string(),
            error_message: "e".repeat(400),
            request_url: format!("https://a.test/{}", "y".repeat(1_000)),
            response_status: None,
            response_body: String::new(),
            node: None,
        }
    }

    /// done 超出单消息预算时按序裁剪：错误样例 → URL 统计 → 池统计，核心计数不丢
    #[test]
    fn oversized_done_payload_is_trimmed_to_budget() {
        let mut payload = DonePayload {
            start_ms: 1,
            end_ms: 2,
            total: 10,
            success: 9,
            errors: 1,
            responses: 10,
            bytes: 4,
            bytes_sent: 5,
            sum_rt_ms: 6,
            sum_ttfb_ms: 7,
            sum_body_ms: 2,
            metrics_version: 2,
            apdex_satisfied: 9,
            apdex_tolerating: 0,
            min_rt: 1.0,
            max_rt: 9.0,
            latency_buckets: vec![(1, 9), (9, 1)],
            ttfb_buckets: vec![(0, 10)],
            body_buckets: vec![(2, 10)],
            status_codes: vec![(200, 9), (500, 1)],
            error_types: vec![("timeout".to_string(), 1)],
            cpu_peak: 0.5,
            mem_peak_mb: 128,
            stopped: false,
            errors_dropped: 0,
            records_dropped: 0,
            dropped_samples: 0,
            pools: vec![serde_json::json!({"name": "pool", "note": "z".repeat(2_000)})],
            url_stats: (0..5_000).map(big_url_row).collect(),
            url_stats_complete: true,
            interface_stats: Vec::new(),
            interface_stats_complete: true,
            error_samples: (0..200).map(big_error).collect(),
            errors_omitted: 7,
        };
        let before = serde_json::to_vec(&payload).unwrap().len();
        assert!(
            before > DONE_PAYLOAD_BUDGET_BYTES,
            "构造的 done 必须超预算，实际 {before}"
        );

        fit_done_payload(&mut payload);

        let after = serde_json::to_vec(&payload).unwrap().len();
        assert!(
            after <= DONE_PAYLOAD_BUDGET_BYTES,
            "裁剪后仍超预算：{after}"
        );
        assert_eq!(payload.error_samples.len(), DONE_KEEP_ERROR_SAMPLES);
        assert_eq!(
            payload.errors_omitted,
            7 + (200 - DONE_KEEP_ERROR_SAMPLES as u64)
        );
        assert!(!payload.url_stats_complete, "裁剪 URL 统计后必须标记不完整");
        assert!(payload.url_stats.len() < 5_000);
        // URL 统计按请求量降序保留头部
        assert_eq!(
            payload.url_stats.first().map(|row| row.requests),
            Some(5_000)
        );
        // 核心计数与直方图不被裁剪
        assert_eq!(payload.total, 10);
        assert_eq!(payload.latency_buckets, vec![(1, 9), (9, 1)]);
    }

    /// 预算内的小 done 原样返回，不产生任何裁剪副作用
    #[test]
    fn small_done_payload_is_untouched() {
        let mut payload = DonePayload {
            start_ms: 1,
            end_ms: 2,
            total: 3,
            success: 2,
            errors: 1,
            responses: 3,
            bytes: 4,
            bytes_sent: 5,
            sum_rt_ms: 6,
            sum_ttfb_ms: 7,
            sum_body_ms: 2,
            metrics_version: 2,
            apdex_satisfied: 2,
            apdex_tolerating: 0,
            min_rt: 1.0,
            max_rt: 9.0,
            latency_buckets: vec![(1, 2), (9, 1)],
            ttfb_buckets: vec![(0, 3)],
            body_buckets: vec![(2, 1)],
            status_codes: vec![(200, 2)],
            error_types: vec![("timeout".to_string(), 1)],
            cpu_peak: 0.5,
            mem_peak_mb: 128,
            stopped: false,
            errors_dropped: 0,
            records_dropped: 0,
            dropped_samples: 0,
            pools: Vec::new(),
            url_stats: vec![big_url_row(0)],
            url_stats_complete: true,
            interface_stats: Vec::new(),
            interface_stats_complete: true,
            error_samples: vec![big_error(1)],
            errors_omitted: 0,
        };
        fit_done_payload(&mut payload);
        assert_eq!(payload.url_stats.len(), 1);
        assert!(payload.url_stats_complete);
        assert_eq!(payload.error_samples.len(), 1);
        assert_eq!(payload.errors_omitted, 0);
    }

    #[test]
    fn five_minute_clock_skew_shifts_window_only() {
        // 从快机（+5 分钟）与从慢机（-5 分钟）都换算回主节点时间轴
        let start = 1_700_000_000_000;
        let (skew_start, skew_end) = align_window(start, start + 4_000, 300_000.0);
        assert_eq!(skew_start, start - 300_000);
        assert_eq!(skew_end - skew_start, 4_000);

        let (slow_start, slow_end) = align_window(start, start + 4_000, -300_000.0);
        assert_eq!(slow_start, start + 300_000);
        assert_eq!(slow_end - slow_start, 4_000);

        // 四舍五入：±0.4ms 不影响窗口，±0.6ms 进 1ms
        assert_eq!(align_window(start, start, 0.4), (start, start));
        assert_eq!(align_window(start, start, 0.6), (start - 1, start - 1));
    }

    #[test]
    fn bundle_vars_follow_master_or_local_policy() {
        let bundle = serde_json::json!({
            "vars": {"token": "master", "only_master": "m"},
            "secrets": {"secret:db": "master-db"}
        });

        let mut vars = HashMap::new();
        vars.insert("token".to_string(), "local".to_string());
        merge_bundle_vars(&mut vars, &bundle, "master_wins");
        assert_eq!(vars.get("token").map(String::as_str), Some("master"));
        assert_eq!(vars.get("only_master").map(String::as_str), Some("m"));
        assert_eq!(vars.get("secret:db").map(String::as_str), Some("master-db"));

        let mut vars = HashMap::new();
        vars.insert("token".to_string(), "local".to_string());
        merge_bundle_vars(&mut vars, &bundle, "LOCAL_WINS");
        assert_eq!(vars.get("token").map(String::as_str), Some("local"));
        // 本机没有的变量仍然从主节点补齐
        assert_eq!(vars.get("only_master").map(String::as_str), Some("m"));
        assert_eq!(vars.get("secret:db").map(String::as_str), Some("master-db"));
    }

    #[test]
    fn host_peaks_keep_max_of_each_metric() {
        let mut peaks = HostPeaks::default();
        peaks.absorb(&HostSample {
            cpu: 1.2,
            host_cpu_percent: 45.0,
            mem_mb: 320,
            net_rx_kbps: 800.0,
            net_tx_kbps: 200.0,
            ..HostSample::default()
        });
        // 第二帧回落：峰值不应被覆盖
        peaks.absorb(&HostSample {
            cpu: 0.8,
            host_cpu_percent: 30.0,
            mem_mb: 300,
            net_rx_kbps: 100.0,
            net_tx_kbps: 50.0,
            ..HostSample::default()
        });
        assert!((peaks.cpu - 1.2).abs() < 1e-9);
        assert_eq!(peaks.mem_mb, 320);
        assert!((peaks.host_cpu_percent - 45.0).abs() < 1e-9);
        assert!(
            (peaks.net_kbps - 1_000.0).abs() < 1e-9,
            "网络按收发合计取峰"
        );
    }

    #[test]
    fn cookies_from_bundle_reads_headers_and_tolerates_missing() {
        let value = serde_json::json!({
            "vars": {},
            "secrets": {},
            "cookies": ["sid=abc", ""],
        });
        assert_eq!(
            cookies_from_bundle(&value),
            vec!["sid=abc".to_string(), String::new()]
        );
        // 旧主节点没有 cookies 字段：空表，从节点回退本机 Cookie 库
        assert!(cookies_from_bundle(&serde_json::json!({ "vars": {} })).is_empty());
    }
}
