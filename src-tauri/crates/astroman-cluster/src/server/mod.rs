//! 主节点服务（一期）
//!
//! 主节点监听 WebSocket 端口，从节点反向连接后用配对码加入：
//!
//! 1. `hello{pairCode}` → 单次配对码换令牌，登记节点；
//! 2. 主节点连发 5 个 `timeProbe`，取 RTT 最小样本计算时钟偏移；
//! 3. `prepare` 下发配置模板与分配并发，从节点本地解析环境变量并回执；
//! 4. 从节点完成目标预检后回 `preflight`，全部就绪才允许 `start{atMs}`；
//! 5. 运行中每秒收 `sample`，结束时收 `done`；心跳 2s，6s 无消息判失联。
//!
//! 采样合并与报告落库在 W4，本模块先把会话、状态机与持久化打通。
//! 令牌在一期与连接绑定：消息本身不带令牌，断线重连（三期）再补。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use super::host::ClusterApp;
use super::merge::{self, MergeNode, MergeRequest};
use super::pool_refresh::{DbRefreshSource, LocalPoolRefreshRelay, PoolRefreshCore};
use super::protocol;
use super::protocol::{
    AbortPayload, ClusterMasterSnapshot, ClusterMessage, ClusterNodeInfo, ClusterSampleFrame,
    DonePayload, EngineStats, ErrorPayload, HelloAckPayload, HelloPayload, HelloPendingPayload,
    HelloRejectedPayload, HostSample, NodeCapacity, NodeEvent, NodeFacts, NodeSampleLite,
    PendingNodeInfo, PingPayload, PongPayload, PoolItem, PoolRefreshRequestPayload,
    PoolRefreshResultPayload, PoolSizeEstimate, PoolSlice, PreflightPayload, PrepareAckPayload,
    PreparePayload, SamplePayload, SparseBuckets, StartPayload, TimeAckPayload, TimeProbePayload,
    CLOCK_SAMPLE_ROUNDS, DEFAULT_PORT, HEARTBEAT_MISSES, HEARTBEAT_SEC, MAX_MESSAGE_BYTES,
    MAX_NODES, MAX_PAIR_CODE_TTL_SEC, MAX_POOL_SLICE_BYTES, MIN_PAIR_CODE_TTL_SEC,
    PAIR_CODE_DIGITS, PAIR_CODE_TTL_SEC, PROTOCOL_VERSION,
};
use super::protocol::{PrepareChunkPayload, PREPARE_CHUNK_BLOB, PREPARE_CHUNK_BYTES};
use astroman_engine::config::StressJobDraft;
use astroman_engine::stress::{
    prepare_stress_with_relay, run_engine, save_report, EngineOptions, EngineOutcome,
    EngineSampleSink, PoolRefreshRelay, PreparedStress, ReportPayload,
};
use astroman_proto::models::{ReportRequestRecord, SlowRequest, StressConfig};
use astroman_proto::util::{err, now_ms};
use astroman_proto::DbPool;

mod pairing;
mod persist;
#[cfg(test)]
mod tests;

pub(crate) use pairing::clock_metrics;
use pairing::{new_pair_code, register_pair_failure};
pub use persist::recover_stale_jobs;
use persist::{
    insert_job, save_cluster_samples, update_job, update_job_finished, update_job_start,
    update_job_total_concurrent, update_pair_expiry, update_weights, update_worker, upsert_worker,
    WorkerRow,
};

/// 任务开跑前的统一提前量：留出网络单程与从节点建引擎的时间
pub const START_LEAD_MS: i64 = 2_000;
/// 准备阶段等待从节点回执的上限
///
/// 大池（加密切片 + 解密 + JSON 解析）与代理预检都会占用时间；
/// 15s 在弱机 / 大池下偏紧，放宽到 30s，节点掉线由 waiting-empty 快速失败兜底。
pub const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
/// 准备阶段在途配置预算：已下发但未回执的池切片总量上限（256MB）。
///
/// 单节点切片最高 16MB，加密后 base64 再膨胀 1/3；多个节点一次性排队仍会吃掉大量内存，
/// 因此按字节预算串行化下发，超出后等 PrepareAck 释放名额（SETUP_TIMEOUT 兜底）。
const PREPARE_INFLIGHT_BYTES: u64 = 256 * 1024 * 1024;
/// 已登记连接的空闲上限：只是半开连接兜底
///
/// 正常节点每 2s 一次心跳；准备阶段最长 30s（SETUP_TIMEOUT）+ 预检 10s 不回消息也合法，
/// 所以取 65s —— 既能回收半开连接，又不会误杀正在解大池 / 预检的节点。
const CONN_IDLE_TIMEOUT: Duration = Duration::from_secs(65);
/// 单连接允许的非法消息条数：超过即断开，避免解析错误回包把发送队列撑爆
const MAX_INVALID_FRAMES: u32 = 8;
/// 集群端口允许同时存在的连接数：超过即拒绝新连接。
///
/// 许可随连接生命周期持有（含尚未 hello 的半开连接）：单任务最多 MAX_NODES 个节点，
/// 再留 16 个给重连重叠与临时探测，避免内网/公网洪泛把句柄与内存打满。
const MAX_LIVE_CONNECTIONS: usize = MAX_NODES + 16;
/// 审批模式：从节点等待主机接受的最长时间（秒）
pub const JOIN_WAIT_SEC: u64 = 120;
/// 审批模式：同一 IP 两次申请的最小间隔（毫秒）
const JOIN_RATE_MS: i64 = 5_000;
/// 审批模式：待接受申请上限
const MAX_PENDING_JOINS: usize = 3;
/// 发现广播间隔（秒）
const BEACON_SEC: u64 = 2;
/// 任务结束后单节点保留的每秒采样上限（AI 诊断最多取 300 条）。
///
/// 运行期按 `MAX_LIVE_SAMPLES` 保留（合并报告要用完整曲线，失联节点也依赖失联前的数据）；
/// 合并落库完成后才回落到该上限，避免已完成任务长期占着整段曲线。
const SAMPLE_RETAIN: usize = 300;
/// 运行期单节点采样的硬上限。
///
/// 64 节点 24 小时会产生 86400 条/节点，按每条约 1~2KB 估算可达数 GB；
/// 达到上限后把最旧的两秒合并成一条：总量 / 直方图不丢，老数据分辨率逐级降低，
/// 既能覆盖长任务，又让内存有明确上界（约 1 小时 1 秒分辨率，之后按 2/4/8 秒合并）。
const MAX_LIVE_SAMPLES: usize = 3_600;
/// 单条采样允许携带的桶 / 接口数量上限：防止异常节点用超大采样放大主控内存与 CPU
const MAX_SAMPLE_BUCKETS: usize = 512;
const MAX_SAMPLE_INTERFACES: usize = 256;
/// 主节点 → 从节点的发送队列上限
///
/// 该方向只有控制消息（hello 回执、时钟探测、配置、起跑、中止、心跳），
/// 正常速率远低于每秒一条；队列打满说明对端已经写不出去，
/// 此时必须丢弃并告警，不能像无界队列那样把消息无限堆在内存里。
const NODE_SEND_QUEUE: usize = 64;
/// 运行期节点状态落库的最小间隔，避免每来一条采样就写一次库
const PERSIST_INTERVAL_MS: i64 = 5_000;
/// 自动开始：从机全部对齐后等待聚合窗口，期间有新设备对齐会重新计时
const AUTO_PREPARE_WAIT_MS: i64 = 5_000;
/// 自动开始：全部就绪后开跑前的确认窗口
const AUTO_LAUNCH_WAIT_MS: i64 = 3_000;
/// 配对码失败限速：统计窗口
const PAIR_FAIL_WINDOW_MS: i64 = 10_000;
/// 配对码失败限速：同一来源在窗口内允许的失败次数
const PAIR_FAIL_PER_WINDOW: u32 = 5;
/// 配对码失败上限：当前码累计错误达到该值即作废并换新码
const PAIR_FAIL_TOTAL: u32 = 10;
/// 运行期时钟复测间隔（秒）：长任务靠它发现晶振漂移
const CLOCK_RECHECK_SEC: u64 = 60;
/// 复测 seq 起点：与配对阶段的 0..CLOCK_SAMPLE_ROUNDS 区分
const RECHECK_SEQ_BASE: u32 = 900_000;
pub const EVENT_MASTER: &str = "cluster:master";
/// 采样帧事件：每秒一帧，替代逐节点逐条推送
pub const EVENT_SAMPLE_FRAME: &str = "cluster:sample-frame";

/// 主节点启动参数
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterMasterStartPayload {
    /// 计划 ID：仅用于报告归属，可空
    #[serde(default)]
    pub plan_id: Option<i64>,
    /// 计划名：为空时取配置里的 name，再退到 URL
    #[serde(default)]
    pub plan_name: Option<String>,
    pub config: StressConfig,
    /// 环境名：从节点用于查找本机同名环境做兜底；
    /// 本次配置实际引用的变量 / 密钥 / Cookie 会通过加密环境包下发
    #[serde(default)]
    pub env_name: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    /// 配对码有效期（秒）：缺省 5 分钟，每次配对成功后按该值刷新
    #[serde(default)]
    pub pair_code_ttl_sec: Option<i64>,
    /// 主节点自身在集群中的显示名
    #[serde(default)]
    pub master_name: Option<String>,
    /// 主节点是否参与施压：false = 仅调度，不跑本地引擎、不占并发、不进报告节点
    #[serde(default)]
    pub master_participates: Option<bool>,
    /// 公网任务断线宽限（秒）：缺省取设置里的 cluster_wan_reconnect_grace_sec
    #[serde(default)]
    pub wan_grace_sec: Option<i64>,
}

/// 校验并归一化配对码有效期：缺省 300 秒，允许 1 分钟到 1 小时
fn resolve_pair_code_ttl(value: Option<i64>) -> Result<i64, String> {
    let ttl = value.unwrap_or(PAIR_CODE_TTL_SEC);
    if !(MIN_PAIR_CODE_TTL_SEC..=MAX_PAIR_CODE_TTL_SEC).contains(&ttl) {
        return Err(format!(
            "配对码有效期需在 {} 到 {} 分钟之间",
            MIN_PAIR_CODE_TTL_SEC / 60,
            MAX_PAIR_CODE_TTL_SEC / 60
        ));
    }
    Ok(ttl)
}

/// 单节点权重与并发边界：缺省权重 1，主节点与从节点一视同仁
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterNodeWeight {
    pub node_id: String,
    pub weight: f64,
    /// 该节点至少分配的并发；缺省 1
    #[serde(default)]
    pub min_concurrent: Option<u32>,
    /// 该节点最多分配的并发；缺省取本机预算
    #[serde(default)]
    pub max_concurrent: Option<u32>,
}

/// 采样帧缓冲：按秒分桶累积各节点的图表字段，由 watchdog 每秒 flush 一次
///
/// 按秒分桶而不是只留最后一秒：不同节点跨秒边界时会各自归档到自己的秒，
/// 避免整帧被最后一条采样的秒号带偏。
#[derive(Default)]
struct SampleFrameBuffer {
    frames: HashMap<u64, HashMap<String, NodeSampleLite>>,
}

/* ---------- 会话数据 ---------- */

struct PairCode {
    code: String,
    expires_at: i64,
}

struct NodeState {
    id: String,
    name: String,
    role: String,
    addr: String,
    weight: f64,
    concurrent: u32,
    status: String,
    qps: f64,
    cpu: Option<f64>,
    mem_mb: Option<u64>,
    /// 最近一帧整机资源（从节点每秒随采样上报）
    host_cpu_percent: Option<f64>,
    host_mem_percent: Option<f64>,
    net_rx_kbps: Option<f64>,
    net_tx_kbps: Option<f64>,
    node_threads: Option<u32>,
    load1: Option<f64>,
    clock_offset_ms: Option<f64>,
    clock_uncertainty_ms: Option<f64>,
    /// 时钟对齐时 RTT 最小的那一轮的误差（毫秒）
    clock_best_error_ms: f64,
    clock_probes: HashMap<u32, i64>,
    clock_samples: u32,
    /// 从节点是否支持运行期时钟复测（Hello 声明；旧节点缺省 false）
    clock_recheck: bool,
    /// 运行期复测的漂移：相对配对时刻偏移的变化量（毫秒）
    clock_drift_ms: f64,
    /// 最近一次复测时刻
    clock_recheck_at: Option<i64>,
    dropped_samples: u64,
    joined_at: i64,
    last_seen_at: Option<i64>,
    error: Option<String>,
    tx: Option<mpsc::Sender<ClusterMessage>>,
    prepare_ok: Option<bool>,
    preflight_ok: Option<bool>,
    samples: Vec<SamplePayload>,
    /// 最近一次落库时刻：运行期按 PERSIST_INTERVAL_MS 节流
    last_persist_at: i64,
    done: Option<DonePayload>,
    /// 节点能力：核数/内存/本机预算
    capacity: Option<NodeCapacity>,
    /// 节点身份与配置：系统 / 架构 / 版本 / IP / 设备指纹
    facts: Option<NodeFacts>,
    /// 链路类型：lan / relay
    transport: String,
    /// 经公网 relay 中转时的任务标识
    relay_id: Option<String>,
    /// 本次分配并发上限（预算与 min/max 共同决定）
    quota: u32,
    /// 全局 VU 区间
    vu_start: u32,
    vu_count: u32,
    /// 运行期峰值
    peak_qps: f64,
    peak_concurrent: u32,
    /// 资源峰值：配对以来整机 CPU% / 内存% / 网卡收发合计 KB/s
    peak_host_cpu: Option<f64>,
    peak_host_mem: Option<f64>,
    peak_net_kbps: Option<f64>,
    /// 采集健康度
    first_sample_ms: Option<i64>,
    last_sample_ms: Option<i64>,
    received_samples: u64,
    /// 引擎实际采样步长（秒）：长任务会降频到 2s / 5s，0 表示尚未观测到
    sample_step_sec: u64,
    last_stats: Option<EngineStats>,
    /// X25519 对端公钥（主节点侧保存从节点公钥）
    peer_public_key: Option<[u8; 32]>,
    /// 审批模式的申请 ID（接受后清空）
    request_id: Option<String>,
    /// 设备指纹：审批展示与白名单
    device_id: Option<String>,
    /// 最近一次 PrepareAck 报告的缺失变量（含 `os:NAME`）
    missing_vars: Vec<String>,
    /// 从节点是否支持数据池自定义列（v20）；旧节点缺省 false
    pool_columns: bool,
    /// 从节点是否支持加密池切片；v4 起必须为 true，否则拒绝下发池数据
    pool_crypto: bool,
    /// 本次下发的池切片字节数（prepare 时写入）
    pool_slice_bytes: Option<u64>,
    /// 池数据分块：已投递给该节点的块数
    pool_chunks_sent: u32,
    /// 池数据分块：本次准备的总块数（0 表示没有分块数据）
    pool_chunks_total: u32,
    /// 调度时间线：进入配对、准备、开跑、结束、失联等关键事件（最多保留 24 条）
    events: Vec<NodeEvent>,
    /// 宽限截止时刻：reconnecting 期间保留节点，超时才判失联
    reconnect_until: Option<i64>,
    /// 本任务重连成功次数
    resume_count: u32,
    /// 已接收的最大采样秒：断线重连后按它去重，避免重复计入
    last_elapsed_sec: Option<u64>,
    /// 断线重连令牌：由主节点生成并随 HelloAck 下发
    resume_token: String,
    /// 连接代数：旧连接迟到的断开通知据此忽略，避免把已重连的节点标回失联
    epoch: u64,
}

/// 只升不降地记录峰值；非有限值（采集失败时的 NaN）直接丢弃，避免把峰值写成 NaN
fn bump_peak(slot: &mut Option<f64>, value: f64) {
    if !value.is_finite() {
        return;
    }
    *slot = Some(match *slot {
        Some(peak) if peak >= value => peak,
        _ => value,
    });
}

/// 按请求数加权平均；两侧计数都为 0 时退化为算术平均
fn weighted_avg(first: f64, first_weight: u64, second: f64, second_weight: u64) -> f64 {
    let total = first_weight as f64 + second_weight as f64;
    if total > 0.0 {
        (first * first_weight as f64 + second * second_weight as f64) / total
    } else {
        (first + second) / 2.0
    }
}

/// 稀疏直方图相加：两秒的桶按毫秒归并
fn merge_sparse_buckets(target: &mut SparseBuckets, extra: &SparseBuckets) {
    if extra.is_empty() {
        return;
    }
    let mut merged: BTreeMap<u32, u64> = target.iter().copied().collect();
    for (ms, count) in extra {
        *merged.entry(*ms).or_insert(0) += *count;
    }
    *target = merged.into_iter().collect();
}

/// 接口增量合并：计数/耗时相加，QPS 取两秒均值，均值按累加耗时重算
fn merge_interface_samples(
    target: &mut Vec<astroman_proto::models::InterfaceSample>,
    extra: &[astroman_proto::models::InterfaceSample],
) {
    for item in extra {
        match target.iter_mut().find(|row| row.index == item.index) {
            Some(row) => {
                row.qps = (row.qps + item.qps) / 2.0;
                row.success_count += item.success_count;
                row.error_count += item.error_count;
                row.sum_rt_ms += item.sum_rt_ms;
                let count = row.success_count + row.error_count;
                if count > 0 {
                    row.avg_rt = row.sum_rt_ms as f64 / count as f64;
                }
            }
            None => target.push(item.clone()),
        }
    }
}

/// 资源快照合并：比率类取均值（两秒等权），计数类取较大值
fn merge_host_sample(target: &mut Option<HostSample>, extra: Option<HostSample>) {
    let Some(extra) = extra else {
        return;
    };
    match target {
        Some(host) => {
            host.cpu = (host.cpu + extra.cpu) / 2.0;
            host.host_cpu_percent = (host.host_cpu_percent + extra.host_cpu_percent) / 2.0;
            host.mem_mb = host.mem_mb.max(extra.mem_mb);
            host.host_mem_percent = (host.host_mem_percent + extra.host_mem_percent) / 2.0;
            host.threads = host.threads.max(extra.threads);
            host.net_rx_kbps = (host.net_rx_kbps + extra.net_rx_kbps) / 2.0;
            host.net_tx_kbps = (host.net_tx_kbps + extra.net_tx_kbps) / 2.0;
            host.load1 = (host.load1 + extra.load1) / 2.0;
            host.fd_count = host.fd_count.max(extra.fd_count);
        }
        None => *target = Some(extra),
    }
}

/// 把最旧的两秒合并成一条：保留时间跨度与总量，老数据分辨率逐级降低
///
/// 秒号沿用较早的那一条；QPS 取两秒均值（避免合并后速率翻倍），
/// 平均耗时按请求数加权，直方图桶相加后由合并方重新计算分位。
fn compact_oldest_samples(samples: &mut Vec<SamplePayload>) {
    let extra = samples.remove(1);
    let first = &mut samples[0];
    let first_requests = first.success_count + first.error_count;
    let extra_requests = extra.success_count + extra.error_count;
    // TTFB / 响应体均值只对有响应的请求有意义；旧节点 responseCount=0 时回退到请求数
    let first_responses = if first.response_count > 0 {
        first.response_count
    } else {
        first_requests
    };
    let extra_responses = if extra.response_count > 0 {
        extra.response_count
    } else {
        extra_requests
    };
    first.avg_rt = weighted_avg(first.avg_rt, first_requests, extra.avg_rt, extra_requests);
    first.ttfb_avg = weighted_avg(
        first.ttfb_avg,
        first_responses,
        extra.ttfb_avg,
        extra_responses,
    );
    first.body_avg = weighted_avg(
        first.body_avg,
        first_responses,
        extra.body_avg,
        extra_responses,
    );
    first.qps = (first.qps + extra.qps) / 2.0;
    // 并发是瞬时量：合并后取两秒峰值，避免相加后虚高
    first.concurrent = first.concurrent.max(extra.concurrent);
    first.bytes += extra.bytes;
    first.success_count += extra.success_count;
    first.error_count += extra.error_count;
    first.response_count += extra.response_count;
    first.sum_rt_ms += extra.sum_rt_ms;
    first.sum_ttfb_ms += extra.sum_ttfb_ms;
    first.sum_body_ms += extra.sum_body_ms;
    merge_sparse_buckets(&mut first.latency_buckets, &extra.latency_buckets);
    merge_sparse_buckets(&mut first.body_buckets, &extra.body_buckets);
    merge_interface_samples(&mut first.interfaces, &extra.interfaces);
    merge_host_sample(&mut first.host, extra.host);
}

impl NodeState {
    fn master(
        name: String,
        addr: String,
        joined_at: i64,
        facts: Option<NodeFacts>,
        machine_limit: u32,
    ) -> Self {
        // 主节点自身也参与施压：能力按本机预算回填，卡片不再显示「未上报」
        let capacity = facts.as_ref().map(|item| NodeCapacity {
            cores: item.cores,
            mem_gb: item.mem_gb,
            machine_limit: if item.budget > 0 {
                item.budget
            } else {
                machine_limit
            },
            limited_by: item.limited_by.clone(),
        });
        Self {
            id: "master".to_string(),
            name,
            role: "master".to_string(),
            addr,
            weight: 1.0,
            concurrent: 0,
            status: "pairing".to_string(),
            qps: 0.0,
            cpu: None,
            mem_mb: None,
            host_cpu_percent: None,
            host_mem_percent: None,
            net_rx_kbps: None,
            net_tx_kbps: None,
            node_threads: None,
            load1: None,
            clock_offset_ms: None,
            clock_uncertainty_ms: None,
            clock_best_error_ms: f64::INFINITY,
            clock_probes: HashMap::new(),
            clock_samples: 0,
            clock_recheck: false,
            clock_drift_ms: 0.0,
            clock_recheck_at: None,
            dropped_samples: 0,
            joined_at,
            last_seen_at: Some(joined_at),
            error: None,
            tx: None,
            prepare_ok: None,
            preflight_ok: None,
            samples: Vec::new(),
            last_persist_at: 0,
            done: None,
            capacity,
            facts,
            transport: "lan".to_string(),
            relay_id: None,
            quota: 0,
            vu_start: 0,
            vu_count: 0,
            peak_qps: 0.0,
            peak_concurrent: 0,
            peak_host_cpu: None,
            peak_host_mem: None,
            peak_net_kbps: None,
            first_sample_ms: None,
            last_sample_ms: None,
            received_samples: 0,
            sample_step_sec: 0,
            last_stats: None,
            peer_public_key: None,
            request_id: None,
            device_id: None,
            missing_vars: Vec::new(),
            pool_columns: true,
            pool_crypto: true,
            pool_slice_bytes: None,
            pool_chunks_sent: 0,
            pool_chunks_total: 0,
            events: Vec::new(),
            reconnect_until: None,
            resume_count: 0,
            last_elapsed_sec: None,
            resume_token: String::new(),
            epoch: 0,
        }
    }

    /// 记录一个调度事件；同一事件重复触发（如重复心跳）不重复写入
    fn push_event(&mut self, kind: &str, detail: Option<String>, at: i64) {
        if self.events.last().is_some_and(|last| last.kind == kind) {
            return;
        }
        if self.events.len() >= 24 {
            self.events.remove(0);
        }
        self.events.push(NodeEvent {
            at,
            kind: kind.to_string(),
            detail,
        });
    }

    fn info(&self, start_at_ms: Option<i64>, now: i64) -> ClusterNodeInfo {
        ClusterNodeInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            role: self.role.clone(),
            addr: self.addr.clone(),
            weight: self.weight,
            concurrent: self.concurrent,
            status: self.status.clone(),
            qps: self.qps,
            cpu: self.cpu,
            mem_mb: self.mem_mb,
            host_cpu_percent: self.host_cpu_percent,
            host_mem_percent: self.host_mem_percent,
            net_rx_kbps: self.net_rx_kbps,
            net_tx_kbps: self.net_tx_kbps,
            threads: self.node_threads,
            load1: self.load1,
            clock_offset_ms: self.clock_offset_ms,
            clock_uncertainty_ms: self.clock_uncertainty_ms,
            clock_drift_ms: self.clock_drift_ms,
            clock_recheck_at: self.clock_recheck_at,
            dropped_samples: self.dropped_samples,
            joined_at: self.joined_at,
            last_seen_at: self.last_seen_at,
            error: self.error.clone(),
            capacity: self.capacity.clone(),
            facts: self.facts.clone(),
            transport: self.transport.clone(),
            relay_id: self.relay_id.clone(),
            quota: self.quota,
            device_id: self.device_id.clone(),
            health: self.health(start_at_ms, now),
            peak_qps: self.peak_qps,
            peak_concurrent: self.peak_concurrent,
            peak_host_cpu_percent: self.peak_host_cpu,
            peak_host_mem_percent: self.peak_host_mem,
            peak_net_kbps: self.peak_net_kbps,
            vu_start: self.vu_start,
            vu_count: self.vu_count,
            engine_stats: self.last_stats.clone(),
            missing_vars: self.missing_vars.clone(),
            pool_columns: self.pool_columns,
            pool_crypto: self.pool_crypto,
            env_bundle: self.role == "master" || self.peer_public_key.is_some(),
            pool_slice_bytes: self.pool_slice_bytes,
            pool_chunks_sent: self.pool_chunks_sent,
            pool_chunks_total: self.pool_chunks_total,
            events: self.events.clone(),
            reconnect_until: self.reconnect_until,
            resume_count: self.resume_count,
        }
    }

    /// 是否参与本轮施压：配对阶段掉线 / 被拒的节点没有分配并发、采样和终态，
    /// 不应进入报告，也不应触发“结果不完整”。
    fn participates(&self) -> bool {
        self.vu_count > 0 || self.done.is_some() || !self.samples.is_empty()
    }

    /// 采集健康度：区分「还没开始」「首样超时」「中途缺口」「已结束」「失联」
    fn health(&self, start_at_ms: Option<i64>, now: i64) -> crate::protocol::SampleHealth {
        use crate::protocol::{SampleHealth, FIRST_SAMPLE_BAD_SEC, FIRST_SAMPLE_WARN_SEC};
        // 运行中按当前时刻算期望采样数；已结束 / 失联的节点按最后一条采样截断，
        // 否则任务结束后 expected 会随时间继续增长，把正常的 done 节点误报成缺口。
        let live = matches!(
            self.status.as_str(),
            "pending" | "pairing" | "preparing" | "ready" | "running"
        );
        let reference = if live { Some(now) } else { self.last_sample_ms };
        let elapsed = match (start_at_ms, reference) {
            (Some(start), Some(at)) => (at - start).max(0) as u64 / 1000,
            _ => 0,
        };
        // 用累计计数而不是 samples.len()：运行期保留全量、结束后会裁剪，
        // 数组长度都不再等于实际收到的采样数。
        let received = self.received_samples;
        // 长任务引擎会降频采样（>2h 每 2s、>6h 每 5s），期望值与“多久没新采样”
        // 都要按实际步长折算，否则正常的降频采样会被误报成缺口。
        let step = self.sample_step_sec.max(1);
        let expected = if matches!(self.status.as_str(), "running" | "done") {
            if self.sample_step_sec == 0 {
                // 步长尚未观测到（首两个采样之间）：按已收数兜底，避免开头误报
                received
            } else {
                elapsed / step
            }
        } else {
            0
        };
        // 运行中最后一个采样区间可能还在路上，允许 1 个采样的容差
        let tolerance = u64::from(self.status == "running");
        let lost = expected.saturating_sub(received).saturating_sub(tolerance);
        let gap_sec = if live {
            self.last_sample_ms
                .map(|last| (now - last).max(0) as u64 / 1000)
                .unwrap_or(elapsed)
        } else {
            0
        };
        let (state, message) = match self.status.as_str() {
            "running" => {
                if received == 0 {
                    if elapsed >= FIRST_SAMPLE_BAD_SEC {
                        (
                            "lost",
                            Some(format!("首样超时 {elapsed}s，检查从节点引擎是否启动")),
                        )
                    } else if elapsed >= FIRST_SAMPLE_WARN_SEC {
                        ("waiting", Some(format!("等待首样（{elapsed}s）")))
                    } else {
                        ("waiting", None)
                    }
                } else if gap_sec > step.saturating_mul(2) {
                    ("gap", Some(format!("已 {gap_sec}s 没有新采样")))
                } else if lost > 0 {
                    ("gap", Some(format!("丢失 {lost} 个采样点")))
                } else {
                    ("ok", None)
                }
            }
            "done" => {
                if lost > 0 {
                    ("gap", Some(format!("丢失 {lost} 个采样点")))
                } else {
                    ("done", None)
                }
            }
            "lost" => ("lost", self.error.clone()),
            "left" | "rejected" => ("lost", self.error.clone()),
            _ => ("waiting", None),
        };
        SampleHealth {
            state: state.to_string(),
            first_sample_ms: self.first_sample_ms,
            last_sample_ms: self.last_sample_ms,
            expected,
            received,
            lost,
            gap_sec,
            message,
        }
    }

    fn is_active(&self) -> bool {
        !matches!(self.status.as_str(), "lost" | "left" | "rejected" | "done")
    }
}

/// 心跳回传的引擎计数：顺手把节点资源用量写回状态
///
/// 之前只在收到 `Done` 时才赋值，导致运行期节点表的 CPU/内存一直是空的。
fn apply_engine_stats(node: &mut NodeState, stats: EngineStats) {
    if node.status == "running" {
        node.qps = stats.qps;
        if stats.cpu > 0.0 {
            node.cpu = Some(stats.cpu);
        }
        if stats.mem_mb > 0 {
            node.mem_mb = Some(stats.mem_mb);
        }
    }
    node.last_stats = Some(stats);
}

/// 运行期时钟复测：只记录与配对偏移的差值，不改 offset
///
/// 施压中途改 offset 会让已上报的 `elapsed_sec` 和对齐的起跑时刻一起跳变，
/// 曲线会出现垂直断层；因此这里只量化漂移，用告警提示用户时钟跑偏了。
fn apply_clock_recheck(node: &mut NodeState, offset: f64, at: i64) {
    if let Some(baseline) = node.clock_offset_ms {
        node.clock_drift_ms = offset - baseline;
    }
    node.clock_recheck_at = Some(at);
}

struct SessionState {
    status: String,
    start_at_ms: Option<i64>,
    report_id: Option<i64>,
    incomplete: bool,
    message: Option<String>,
    pair_code: Option<PairCode>,
    nodes: Vec<NodeState>,
    next_node: u32,
    /// 加入申请限流：IP → 最近一次申请时刻
    join_requests: HashMap<String, i64>,
    /// 配对码错误限速：IP → (窗口内次数, 窗口起点)
    pair_failures: HashMap<String, (u32, i64)>,
    /// 当前配对码累计错误次数：达到上限即作废换码
    pair_fail_total: u32,
    /// 主节点是否参与施压：false 时只调度，不占并发也不进报告节点
    master_participates: bool,
    /// 自动开始阶段：空 = 等待节点对齐，prepare / launch = 倒计时中
    auto_stage: String,
    /// 自动开始倒计时截止时刻（毫秒）
    auto_deadline_ms: Option<i64>,
    /// 自动开始的节点集合签名：节点变化时重置聚合窗口
    auto_signature: String,
}

/// 主节点本地引擎的逐请求明细：集群报告只收主节点的明细，需在报告里标注
struct LocalDetails {
    requests: Vec<ReportRequestRecord>,
    slow_requests: Vec<SlowRequest>,
    config_snapshot: String,
    request_id: Option<i64>,
    run_group_id: Option<i64>,
}

struct MasterSession {
    job_id: i64,
    plan_id: i64,
    plan_name: String,
    target: String,
    method: String,
    config: serde_json::Value,
    /// 主节点本地执行用的原始配置（保留 envId 等，仅供本机解析变量）
    local_config: StressConfig,
    env_name: Option<String>,
    /// 报告环境指纹的 HMAC 密钥：避免把 secret 值的裸摘要暴露在报告里
    env_digest_key: [u8; 32],
    required_vars: Vec<String>,
    total_concurrent: AtomicU32,
    port: u16,
    pair_code_ttl_sec: i64,
    created_at: i64,
    local_addresses: Vec<String>,
    /// 主节点展示名：随 HelloAck 下发给从节点
    master_name: String,
    /// 主节点身份与配置：随 HelloAck 下发给从节点，并写进报告
    master_facts: Option<NodeFacts>,
    db: DbPool,
    app: Arc<dyn ClusterApp>,
    shutdown: Arc<AtomicBool>,
    state: Mutex<SessionState>,
    /// 本地引擎已准备但未启动；启动时取走
    local_prepared: Mutex<Option<PreparedStress>>,
    /// 本地引擎在任务注册表中的 id（准备阶段登记，结束时释放）
    local_job: Mutex<Option<u64>>,
    /// 本地引擎取消位：与注册表共用，停止按钮能直接停掉主节点本地压测
    local_watch: Mutex<Option<Arc<AtomicBool>>>,
    /// 本地引擎结束后的明细，等所有节点结算后一起落库
    local_details: Mutex<Option<LocalDetails>>,
    /// 采样帧缓冲：每秒推送一次图表数据，避免逐条 IPC
    sample_frame: Mutex<SampleFrameBuffer>,
    /// 手动中止：引擎仍会产出 stopped 结果，报告要标注不完整
    aborting: AtomicBool,
    /// 合并落库只允许执行一次
    finalizing: AtomicBool,
    /// 本机并发预算（主节点）
    budget: u32,
    /// 分配模式：auto / even / custom
    allocation_mode: Mutex<String>,
    /// 创建任务时按池条目估算的体量，供下发前提示；无池绑定为 None
    pool_estimate: Option<PoolSizeEstimate>,
    /// 本会话 X25519 私钥（EnvBundle 加密）
    x25519_secret: x25519_dalek::StaticSecret,
    /// 本会话 X25519 公钥（base64）
    x25519_public: String,
    /// Token 刷新单飞核心：从节点与本地引擎共用（8.10.5）
    pool_refresh: Arc<PoolRefreshCore>,
    /// accept 任务句柄：终态时中止并释放端口
    accept: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// 进入终态的时间（毫秒）：用于完成后快照的保留清理
    terminal_at: Mutex<Option<i64>>,
    /// 本次任务是否自动接受加入申请
    auto_accept: AtomicBool,
    /// 自动开始：全部从机完成时钟对齐后自动下发配置并开跑
    ///
    /// 由主控 watchdog 每秒推进，不依赖前端页面是否在前台，
    /// 避免窗口最小化时定时器被系统节流导致开跑被无限延后。
    auto_start: AtomicBool,
    /// 自动开始使用的分配模式：arm 时由前端带入（缺省 auto）
    auto_start_mode: Mutex<Option<String>>,
    /// 是否广播局域网发现
    discovery: bool,
    /// 公网 relay 标识：由 relay 任务登记时写入，报告标注传输方式用
    relay_id: Mutex<Option<String>>,
    /// 本次公网任务已邀请的设备号：relay 加入必须命中该集合，
    /// 不能复用局域网「按来源 IP 限流」的那套规则（隧道在主控侧都来自 127.0.0.1）
    relay_invited: Mutex<HashSet<String>>,
    /// 公网任务断线宽限（秒）：0 表示不宽限，局域网任务固定 0
    grace_sec: i64,
    /// 运行期时钟复测的序号：跨节点共享，回包按 seq 认领
    recheck_seq: AtomicU64,
    /// 快照序号：每次生成快照自增，前端据此丢弃迟到的旧快照
    snapshot_seq: AtomicU64,
}

struct RunningMaster {
    session: Arc<MasterSession>,
}

/// 主节点会话管理器：随 AppState 存活
#[derive(Default)]
pub struct ClusterMaster {
    sessions: Mutex<HashMap<i64, RunningMaster>>,
}

impl ClusterMaster {
    /// 建任务、绑端口并开始等待从节点连接
    pub async fn create(
        &self,
        pool: DbPool,
        app: Arc<dyn ClusterApp>,
        payload: ClusterMasterStartPayload,
    ) -> Result<ClusterMasterSnapshot, String> {
        self.create_with(pool, app, payload).await
    }

    /// 与 `create` 相同，接受解耦后的宿主接口
    pub async fn create_with(
        &self,
        pool: DbPool,
        app: Arc<dyn ClusterApp>,
        payload: ClusterMasterStartPayload,
    ) -> Result<ClusterMasterSnapshot, String> {
        // v1.1.2：不再限制同时保留的集群任务数；终态会释放监听，完成快照仍可查看
        self.prune_finished();
        let (config, mut required_vars) = shared_config(&payload.config)?;
        // 池绑定在运行期注入的变量不算「需要环境提供」：主从必须同一口径，
        // 否则从节点会把池列名（keyword / pageSize …）当成缺失的环境变量
        if let Ok(conn) = pool.get() {
            let provided = super::pool_injected_names(&payload.config.pool_bindings, |name| {
                astroman_proto::pool::pool_columns(&conn, name).unwrap_or_default()
            });
            required_vars.retain(|name| !provided.iter().any(|item| item == name));
        }
        let total_concurrent = payload.config.concurrent;
        // 主控仅调度：不跑本地引擎、不占并发，报告里也不出现主控节点
        let master_participates = payload.master_participates.unwrap_or(true);
        // 公网断线宽限：只对 relay 任务生效，局域网仍按 0 处理
        let grace_sec = payload.wan_grace_sec.unwrap_or(15).clamp(0, 120);
        let plan_name = payload
            .plan_name
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .or_else(|| {
                payload
                    .config
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| payload.config.url.trim().to_string());
        let listener = bind_cluster_listener(payload.port).await?;
        let port = listener.local_addr().map_err(err)?.port();
        let budget = app
            .try_state()
            .map(|state| state.budget().machine_limit)
            .unwrap_or(1000);
        let discovery = app
            .try_state()
            .map(|state| state.cluster_discovery_enabled())
            .unwrap_or(true);
        let x25519_secret = x25519_dalek::StaticSecret::random();
        // 独立随机密钥只用于报告环境指纹，不与传输密钥复用
        let env_digest_key = x25519_dalek::StaticSecret::random().to_bytes();
        let x25519_public = astroman_engine::vars::base64_encode(
            x25519_dalek::PublicKey::from(&x25519_secret).as_bytes(),
        );
        let pair_code_ttl = resolve_pair_code_ttl(payload.pair_code_ttl_sec)?;
        let created_at = now_ms();
        let pair_code = PairCode {
            code: new_pair_code(),
            expires_at: created_at + pair_code_ttl * 1000,
        };
        let local_addresses = super::local_addresses();
        let master_name = payload
            .master_name
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| local_node_name("master"));
        // 主节点自身身份与配置：用于节点详情、从节点握手与报告追溯
        let master_facts = app
            .try_state()
            .map(|state| super::presence::local_facts_with(Some(state), &app.node_meta()));
        let master_host = local_addresses
            .first()
            .cloned()
            .unwrap_or_else(|| "127.0.0.1".to_string());
        let master_addr = format!("{master_host}:{port}");
        let job_config = serde_json::json!({
            "config": config.clone(),
            "envName": payload.env_name.clone(),
            "requiredVars": required_vars.clone(),
            "weights": {},
        });
        let job_id = insert_job(
            &pool,
            created_at,
            &master_name,
            payload.plan_id,
            &plan_name,
            port,
            &job_config.to_string(),
            pair_code.expires_at,
            total_concurrent,
        )?;
        let master_node = NodeState::master(
            master_name.clone(),
            master_addr,
            created_at,
            master_facts.clone(),
            budget,
        );
        upsert_worker(&pool, job_id, &master_node)?;
        let pool_estimate = estimate_pool_bytes(&pool, &payload.config.pool_bindings);
        // 刷新用的环境变量：与主节点本地引擎同源，供刷新地址/请求体渲染
        let refresh_vars = master_refresh_vars(&pool, &payload.config, payload.env_name.as_deref());
        let pool_refresh = Arc::new(PoolRefreshCore::new(
            Box::new(DbRefreshSource::new(pool.clone())),
            refresh_vars,
        ));
        let session = Arc::new(MasterSession {
            job_id,
            plan_id: payload.plan_id.unwrap_or(0),
            plan_name,
            target: payload.config.url.trim().to_string(),
            method: payload.config.method.clone(),
            config,
            local_config: payload.config,
            env_name: payload.env_name,
            env_digest_key,
            required_vars,
            total_concurrent: AtomicU32::new(total_concurrent),
            port,
            pair_code_ttl_sec: pair_code_ttl,
            created_at,
            local_addresses,
            master_name,
            master_facts,
            db: pool,
            app,
            shutdown: Arc::new(AtomicBool::new(false)),
            state: Mutex::new(SessionState {
                status: "pairing".to_string(),
                start_at_ms: None,
                report_id: None,
                incomplete: false,
                message: None,
                pair_code: Some(pair_code),
                nodes: vec![master_node],
                next_node: 1,
                join_requests: HashMap::new(),
                pair_failures: HashMap::new(),
                pair_fail_total: 0,
                master_participates,
                auto_stage: String::new(),
                auto_deadline_ms: None,
                auto_signature: String::new(),
            }),
            local_prepared: Mutex::new(None),
            local_job: Mutex::new(None),
            local_watch: Mutex::new(None),
            local_details: Mutex::new(None),
            sample_frame: Mutex::new(SampleFrameBuffer::default()),
            aborting: AtomicBool::new(false),
            finalizing: AtomicBool::new(false),
            budget,
            allocation_mode: Mutex::new("auto".to_string()),
            pool_estimate,
            x25519_secret,
            x25519_public,
            pool_refresh,
            accept: Mutex::new(None),
            terminal_at: Mutex::new(None),
            auto_accept: AtomicBool::new(false),
            auto_start: AtomicBool::new(false),
            auto_start_mode: Mutex::new(None),
            discovery,
            relay_id: Mutex::new(None),
            relay_invited: Mutex::new(HashSet::new()),
            grace_sec,
            recheck_seq: AtomicU64::new(0),
            snapshot_seq: AtomicU64::new(0),
        });
        let accept = crate::spawn_task(accept_loop(session.clone(), listener));
        *session.accept.lock() = Some(accept);
        crate::spawn_task(watchdog_loop(session.clone()));
        if discovery {
            MasterSession::spawn_beacon(session.clone());
        }
        let snapshot = session.snapshot();
        self.sessions.lock().insert(
            job_id,
            RunningMaster {
                session: session.clone(),
            },
        );
        session.emit_snapshot();
        Ok(snapshot)
    }

    pub fn snapshot(&self, job_id: i64) -> Result<ClusterMasterSnapshot, String> {
        Ok(self.session(job_id)?.snapshot())
    }

    /// 登记该任务经公网 relay 中转：快照与最终报告都会带上 relayId
    pub fn set_relay_transport(&self, job_id: i64, relay_id: Option<String>) -> Result<(), String> {
        let session = self.session(job_id)?;
        let relay = relay_id.clone();
        {
            // 已加入的节点同步链路标识：公网任务里节点不再显示为纯局域网
            let mut state = session.state.lock();
            for node in state.nodes.iter_mut() {
                if node.role != "slave" {
                    continue;
                }
                node.transport = if relay.is_some() {
                    "relay".to_string()
                } else {
                    "lan".to_string()
                };
                if relay.is_some() {
                    node.relay_id = relay.clone();
                }
            }
        }
        *session.relay_id.lock() = relay_id;
        session.emit_snapshot();
        Ok(())
    }

    /// 公网任务关闭 / 过期后停止按 relay 模式处理新加入和断线宽限。
    /// 已连接节点的 transport / relayId 保留为历史链路信息，供最终报告区分公网与局域网。
    pub fn detach_relay(&self, job_id: i64) -> Result<(), String> {
        let session = self.session(job_id)?;
        *session.relay_id.lock() = None;
        session.emit_snapshot();
        Ok(())
    }

    /// 记录本次公网任务已邀请的设备号：relay 加入按设备校验，而不是按来源 IP 限流
    pub fn add_relay_invited(&self, job_id: i64, device_ids: &[String]) -> Result<(), String> {
        let session = self.session(job_id)?;
        let mut invited = session.relay_invited.lock();
        for device_id in device_ids {
            let device_id = device_id.trim();
            if !device_id.is_empty() {
                invited.insert(device_id.to_string());
            }
        }
        Ok(())
    }

    /// 邀请失败 / 设备不可达时撤销白名单登记，避免长期保留未生效的加入授权
    pub fn remove_relay_invited(&self, job_id: i64, device_ids: &[String]) -> Result<(), String> {
        let session = self.session(job_id)?;
        let mut invited = session.relay_invited.lock();
        for device_id in device_ids {
            invited.remove(device_id.trim());
        }
        Ok(())
    }

    /// 关闭公网任务或重置邀请时清空设备集合，避免旧邀请长期残留
    pub fn clear_relay_invited(&self, job_id: i64) -> Result<(), String> {
        let session = self.session(job_id)?;
        session.relay_invited.lock().clear();
        Ok(())
    }

    pub fn snapshots(&self) -> Vec<ClusterMasterSnapshot> {
        self.prune_finished();
        let sessions: Vec<Arc<MasterSession>> = self
            .sessions
            .lock()
            .values()
            .map(|running| running.session.clone())
            .collect();
        sessions.iter().map(|session| session.snapshot()).collect()
    }

    /// 清理已完成的集群快照：超时（30 分钟）或超出数量上限（20 个）时移除
    ///
    /// 运行中的任务不受影响；终态会话在进入终态时已释放监听端口，
    /// 这里只回收内存里的快照，任务与报告仍在数据库里。
    fn prune_finished(&self) {
        let now = now_ms();
        let mut sessions = self.sessions.lock();
        let mut finished: Vec<(i64, i64)> = sessions
            .iter()
            .filter_map(|(id, running)| {
                let session = &running.session;
                let terminal =
                    matches!(session.state.lock().status.as_str(), "finished" | "failed");
                if !terminal {
                    return None;
                }
                let at = session.terminal_at.lock().unwrap_or(session.created_at);
                Some((*id, at))
            })
            .collect();
        finished.sort_by_key(|(_, at)| *at);
        let mut remaining = finished.len();
        for (id, at) in finished {
            let expired = now - at > crate::protocol::RETENTION_SEC * 1000;
            let overflow = remaining > crate::protocol::RETENTION_MAX_TASKS;
            if expired || overflow {
                sessions.remove(&id);
                remaining = remaining.saturating_sub(1);
            }
        }
    }

    fn session(&self, job_id: i64) -> Result<Arc<MasterSession>, String> {
        self.sessions
            .lock()
            .get(&job_id)
            .map(|running| running.session.clone())
            .ok_or_else(|| format!("分布式压测任务 {job_id} 不存在或已关闭"))
    }

    /// 按分配模式下发配置并等待从节点回执
    pub async fn prepare(
        &self,
        job_id: i64,
        mode: Option<String>,
        weights: Vec<ClusterNodeWeight>,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.prepare(mode, weights).await?;
        Ok(session.snapshot())
    }

    pub fn launch(&self, job_id: i64) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.launch()?;
        Ok(session.snapshot())
    }

    pub fn abort(
        &self,
        job_id: i64,
        reason: Option<String>,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.abort(reason)?;
        Ok(session.snapshot())
    }

    /// 接受一个待审批的加入申请
    pub fn approve(&self, job_id: i64, node_id: &str) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.approve_join(node_id)?;
        Ok(session.snapshot())
    }

    /// 拒绝一个待审批的加入申请
    pub fn reject(
        &self,
        job_id: i64,
        node_id: &str,
        reason: Option<String>,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.reject_join(node_id, reason)?;
        Ok(session.snapshot())
    }

    /// 本次任务自动接受加入申请
    pub fn set_auto_accept(
        &self,
        job_id: i64,
        enabled: bool,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.set_auto_accept(enabled);
        Ok(session.snapshot())
    }

    /// 调整配对阶段的总并发（「每节点并发 × 参与节点数」换算后调用）
    pub fn set_total_concurrent(
        &self,
        job_id: i64,
        total: u32,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.set_total_concurrent(total)?;
        Ok(session.snapshot())
    }

    /// 开启/关闭自动开始：全部从机就绪后由主控自动下发配置并开跑
    pub fn set_auto_start(
        &self,
        job_id: i64,
        enabled: bool,
        mode: Option<String>,
    ) -> Result<ClusterMasterSnapshot, String> {
        let session = self.session(job_id)?;
        session.set_auto_start(enabled, mode)?;
        Ok(session.snapshot())
    }

    /// 节点最近 N 个每秒采样（默认 30，最多 300），用于 AI 诊断
    pub fn node_samples(
        &self,
        job_id: i64,
        node_id: &str,
        limit: Option<usize>,
    ) -> Result<Vec<SamplePayload>, String> {
        let session = self.session(job_id)?;
        let limit = limit.unwrap_or(30).clamp(1, 300);
        let state = session.state.lock();
        let Some(node) = state.nodes.iter().find(|node| node.id == node_id) else {
            return Err("节点不存在".to_string());
        };
        let start = node.samples.len().saturating_sub(limit);
        Ok(node.samples[start..].to_vec())
    }

    /// 变量体检：只读检查下发前的变量来源与各节点状态（不含变量值）
    pub fn var_audit(&self, job_id: i64) -> Result<super::protocol::VarAuditReport, String> {
        let session = self.session(job_id)?;
        Ok(session.var_audit())
    }

    /// 关闭并移除会话（运行中会先中止）
    pub fn close(&self, job_id: i64) -> Result<(), String> {
        let running = self
            .sessions
            .lock()
            .remove(&job_id)
            .ok_or_else(|| format!("分布式压测任务 {job_id} 不存在或已关闭"))?;
        running.session.shutdown.store(true, Ordering::SeqCst);
        running.session.release_transport();
        if matches!(
            running.session.state.lock().status.as_str(),
            "pairing" | "preparing" | "ready" | "running"
        ) {
            let _ = running.session.abort(Some("任务已关闭".to_string()));
        }
        Ok(())
    }
}

impl MasterSession {
    /// 配对阶段每 2 秒广播一次发现 Beacon；离开配对阶段或进程关闭即自动结束
    fn spawn_beacon(session: Arc<MasterSession>) {
        crate::spawn_task(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(BEACON_SEC));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticker.tick().await;
                if session.shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let snapshot = session.snapshot();
                if snapshot.status != "pairing" {
                    break;
                }
                super::discovery::broadcast_master(&snapshot);
            }
        });
    }

    /// 释放监听端口并停止 accept / 心跳 / 看门狗：
    /// 任务进入终态时调用，已完成快照仍保留在会话表里可查看
    fn release_transport(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.accept.lock().take() {
            handle.abort();
        }
    }

    /// 记录终态时间：完成后快照按「30 分钟 / 20 个任务」保留
    fn mark_terminal(&self) {
        let mut at = self.terminal_at.lock();
        if at.is_none() {
            *at = Some(now_ms());
        }
    }

    fn snapshot(&self) -> ClusterMasterSnapshot {
        let now = now_ms();
        let state = self.state.lock();
        let (pair_code, pair_expires) = match &state.pair_code {
            Some(code) if code.expires_at > now => (Some(code.code.clone()), Some(code.expires_at)),
            _ => (None, None),
        };
        let elapsed_sec = state
            .start_at_ms
            .map(|at| (now - at).max(0) as u64 / 1000)
            .unwrap_or(0);
        // 自动开始的倒计时按截止时刻换算，前端只负责展示，不参与计时
        let auto_start = self.auto_start.load(Ordering::SeqCst);
        let auto_start_countdown_sec = if auto_start {
            state
                .auto_deadline_ms
                .map(|at| ((at - now).max(0) + 999) as u64 / 1000)
                .unwrap_or(0) as u32
        } else {
            0
        };
        ClusterMasterSnapshot {
            // 每次生成快照自增：前端据此丢弃迟到的旧快照（1s 轮询与事件并发时）
            seq: self.snapshot_seq.fetch_add(1, Ordering::Relaxed) + 1,
            job_id: self.job_id,
            name: self.plan_name.clone(),
            plan_id: self.plan_id,
            target: self.target.clone(),
            method: self.method.clone(),
            status: state.status.clone(),
            port: self.port,
            pair_code,
            pair_code_expires_at: pair_expires,
            pair_code_ttl_sec: self.pair_code_ttl_sec,
            local_addresses: self.local_addresses.clone(),
            total_concurrent: self.total_concurrent.load(Ordering::Relaxed),
            allocation_mode: self.allocation_mode.lock().clone(),
            budget: self.budget,
            start_at_ms: state.start_at_ms,
            elapsed_sec,
            report_id: state.report_id,
            incomplete: state.incomplete,
            message: state.message.clone(),
            nodes: state
                .nodes
                .iter()
                .map(|node| node.info(state.start_at_ms, now))
                .collect(),
            pending: state
                .nodes
                .iter()
                .filter(|node| node.status == "pending")
                .filter_map(|node| {
                    Some(PendingNodeInfo {
                        request_id: node.request_id.clone()?,
                        node_id: node.id.clone(),
                        name: node.name.clone(),
                        addr: node.addr.clone(),
                        device_id: node.device_id.clone(),
                        capacity: node.capacity.clone(),
                        facts: node.facts.clone(),
                        requested_at: node.joined_at,
                    })
                })
                .collect(),
            auto_accept: self.auto_accept.load(Ordering::SeqCst),
            auto_start,
            auto_start_stage: if auto_start {
                state.auto_stage.clone()
            } else {
                String::new()
            },
            auto_start_countdown_sec,
            discovery: self.discovery,
            pool_estimate: self.pool_estimate.clone(),
            pool_slice_limit_bytes: MAX_POOL_SLICE_BYTES as u64,
            invites: super::presence::master_invites_for(self.job_id),
            relay_id: self.relay_id.lock().clone(),
            master_participates: state.master_participates,
            created_at: self.created_at,
        }
    }

    fn emit_snapshot(&self) {
        self.app.emit_master(self.snapshot());
    }

    fn set_job_status(
        &self,
        status: &str,
        message: Option<&str>,
        incomplete: bool,
        finished: bool,
    ) {
        let finished_at = finished.then(now_ms);
        if let Err(error) = update_job(
            &self.db,
            self.job_id,
            status,
            message,
            incomplete,
            finished_at,
        ) {
            log::warn!("更新集群任务状态失败：{error}");
        }
        // 终态即释放监听：用户不必点「关闭」，同端口可立即重建下一个任务
        if matches!(status, "finished" | "failed") {
            // 终态前把最后一秒的采样发出去，曲线不缺尾点
            self.flush_sample_frame();
            self.mark_terminal();
            self.release_transport();
        }
    }

    fn persist_node(&self, node_id: &str) {
        let node = {
            let state = self.state.lock();
            state
                .nodes
                .iter()
                .find(|node| node.id == node_id)
                .map(|node| WorkerRow {
                    name: node.name.clone(),
                    addr: node.addr.clone(),
                    role: node.role.clone(),
                    device_id: node.device_id.clone(),
                    facts_json: node
                        .facts
                        .as_ref()
                        .and_then(|facts| serde_json::to_string(facts).ok()),
                    transport: node.transport.clone(),
                    relay_id: node.relay_id.clone(),
                    weight: node.weight,
                    concurrent: node.concurrent,
                    status: node.status.clone(),
                    qps: node.qps,
                    cpu: node.cpu,
                    mem_mb: node.mem_mb,
                    clock_offset_ms: node.clock_offset_ms,
                    clock_uncertainty_ms: node.clock_uncertainty_ms,
                    dropped_samples: node.dropped_samples,
                    joined_at: node.joined_at,
                    last_seen_at: node.last_seen_at,
                    error: node.error.clone(),
                })
        };
        let Some(row) = node else { return };
        if let Err(error) = update_worker(&self.db, self.job_id, &row) {
            log::warn!("更新集群节点失败：{error}");
        }
        self.persist_journal();
    }

    /// 把任务与节点游标写入 journal：主控异常退出后仍能核对收到多少数据
    fn persist_journal(&self) {
        let (status, relay_id, started_at, nodes) = {
            let state = self.state.lock();
            let nodes: Vec<serde_json::Value> = state
                .nodes
                .iter()
                .map(|node| {
                    serde_json::json!({
                        "name": node.name,
                        "role": node.role,
                        "status": node.status,
                        "concurrent": node.concurrent,
                        "receivedSamples": node.received_samples,
                        "lastSampleMs": node.last_sample_ms,
                        "droppedSamples": node.dropped_samples,
                        "error": node.error,
                    })
                })
                .collect();
            (
                state.status.clone(),
                self.relay_id.lock().clone(),
                state.start_at_ms,
                serde_json::Value::Array(nodes).to_string(),
            )
        };
        if let Err(error) = super::audit::save_journal(
            &self.db,
            self.job_id,
            &status,
            relay_id.as_deref(),
            started_at,
            &nodes,
        ) {
            log::warn!("写入任务 journal 失败：{error}");
        }
    }

    /// 运行期节流落库：节点 qps/并发每秒都在变，没必要每条采样都写一次库
    ///
    /// 状态变更（就绪、完成、失联）仍走 `persist_node` 立即写，只有采样路径用这里。
    fn persist_node_throttled(&self, node_id: &str) {
        let now = now_ms();
        {
            let mut state = self.state.lock();
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            if now - node.last_persist_at < PERSIST_INTERVAL_MS {
                return;
            }
            node.last_persist_at = now;
        }
        self.persist_node(node_id);
    }

    /// 合并落库后把采样回落到诊断窗口：运行期按上限保留完整曲线是为了报告，
    /// 结束后再长期持有会让已完成任务占住整段采样。
    fn trim_samples(&self) {
        let mut state = self.state.lock();
        for node in &mut state.nodes {
            if node.samples.len() > SAMPLE_RETAIN {
                let overflow = node.samples.len() - SAMPLE_RETAIN;
                node.samples.drain(..overflow);
            }
        }
    }

    fn send(&self, node_id: &str, message: ClusterMessage) -> bool {
        let state = self.state.lock();
        state
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .and_then(|node| node.tx.as_ref())
            .map(|tx| try_send(tx, message))
            .unwrap_or(false)
    }

    /// 分块下发池数据（背压）
    ///
    /// 队列只有 `NODE_SEND_QUEUE` 个槽位，而池数据可能有上百块，
    /// 因此这里逐块投递：队列接近满时等待写任务消费，并且始终留出空位给心跳。
    /// 只有取发送端时短暂持锁，等待全程在锁外，不会拖住采样与心跳。
    async fn send_pool_chunks(&self, node_id: &str, data: &str) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }
        let (tx, job_id) = {
            let state = self.state.lock();
            let Some(node) = state.nodes.iter().find(|node| node.id == node_id) else {
                return Err(format!("节点连接已断开，无法下发池数据：{node_id}"));
            };
            let Some(tx) = node.tx.clone() else {
                return Err(format!("节点连接已断开，无法下发池数据：{node_id}"));
            };
            (tx, self.job_id)
        };
        let total = data.len().div_ceil(PREPARE_CHUNK_BYTES);
        // 快照进度：总块数先登记，之后每投递一块更新一次（供前端展示准备进度）
        {
            let mut state = self.state.lock();
            if let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) {
                node.pool_chunks_total = total as u32;
                node.pool_chunks_sent = 0;
            }
        }
        // 写任务卡住时不能无限等：整体按准备超时兜底
        let deadline = Instant::now() + SETUP_TIMEOUT;
        // 给心跳 / 中止留出空位：分块只占用剩余容量，否则慢链路下心跳会被挤掉、
        // 节点被误判失联
        let reserved = NODE_SEND_QUEUE / 4;
        for (seq, raw) in data.as_bytes().chunks(PREPARE_CHUNK_BYTES).enumerate() {
            // 密文是 base64 文本，按字节切不会破坏 UTF-8
            let Ok(text) = std::str::from_utf8(raw) else {
                return Err("池数据不是合法的 base64 文本".to_string());
            };
            let mut message = ClusterMessage::PrepareChunk(PrepareChunkPayload {
                job_id,
                blob: PREPARE_CHUNK_BLOB.to_string(),
                seq: seq as u32,
                last: seq + 1 == total,
                data: text.to_string(),
            });
            loop {
                if Instant::now() >= deadline {
                    return Err(format!("下发池数据超时：{node_id}"));
                }
                if tx.capacity() > reserved {
                    match tx.try_send(message) {
                        Ok(()) => break,
                        // 与心跳抢同一个槽位：拿回消息后稍等再试
                        Err(mpsc::error::TrySendError::Full(back)) => message = back,
                        Err(mpsc::error::TrySendError::Closed(_)) => {
                            return Err(format!("节点连接已断开，无法下发池数据：{node_id}"));
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            // 进度落快照：只在锁内改两个计数，不持有其它状态
            let mut state = self.state.lock();
            if let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) {
                node.pool_chunks_sent = (seq + 1) as u32;
            }
        }
        Ok(())
    }

    fn reject_hello(&self, tx: &mpsc::Sender<ClusterMessage>, message: impl Into<String>) {
        let _ = try_send(
            tx,
            ClusterMessage::Error(ErrorPayload {
                message: message.into(),
            }),
        );
    }

    fn register(
        &self,
        peer: SocketAddr,
        hello: HelloPayload,
        tx: mpsc::Sender<ClusterMessage>,
    ) -> Result<String, String> {
        if hello.version != PROTOCOL_VERSION {
            return Err(format!(
                "协议版本不一致：主节点 v{}，从节点 v{}，请升级后重试",
                PROTOCOL_VERSION, hello.version
            ));
        }
        // 断线重连：携带令牌时复用原节点，不再走配对/审批与时钟对齐
        if !hello.resume_token.trim().is_empty() {
            return self.resume_node(peer, hello, tx);
        }
        if hello.join_mode.as_deref() == Some("relay") {
            return self.register_relay(peer, hello, tx);
        }
        if hello.join_mode.as_deref() == Some("request") {
            return self.register_request(peer, hello, tx, false, true);
        }
        if hello.join_mode.as_deref() == Some("invite") {
            return self.register_invite(peer, hello, tx);
        }
        let now = now_ms();
        let ttl_sec = self.pair_code_ttl_sec;
        let peer_public_key = match hello.public_key.as_deref() {
            Some(raw) => Some(super::env_bundle::decode_public(raw)?),
            None => None,
        };
        let capacity = hello.node_capacity.clone();
        let transport = if self.relay_id.lock().is_some() {
            "relay"
        } else {
            "lan"
        }
        .to_string();
        let relay_id = self.relay_id.lock().clone();
        let (node_id, token, probes, pair_expires) = {
            let mut state = self.state.lock();
            if state.status != "pairing" {
                return Err("任务已开始或已结束，不能再加入节点".to_string());
            }
            if hello.version != PROTOCOL_VERSION {
                return Err(format!(
                    "协议版本不一致：主节点 v{}，从节点 v{}，请升级后重试",
                    PROTOCOL_VERSION, hello.version
                ));
            }
            let code = state
                .pair_code
                .as_ref()
                .filter(|code| code.expires_at > now)
                .ok_or_else(|| "配对码已过期，请在主节点刷新配对码".to_string())?
                .code
                .clone();
            if hello.pair_code.trim() != code {
                // 配对码错误：按来源限速；累计错误达到上限直接作废当前码，避免 6 位码被枚举
                return Err(register_pair_failure(
                    &mut state,
                    &peer.ip().to_string(),
                    now,
                    ttl_sec,
                ));
            }
            state.pair_fail_total = 0;
            state.pair_failures.remove(&peer.ip().to_string());
            let name = hello.node_name.trim();
            if name.is_empty() {
                return Err("节点名不能为空".to_string());
            }
            if name.chars().count() > 64 {
                return Err("节点名不能超过 64 个字符".to_string());
            }
            if let Some(index) = state.nodes.iter().position(|node| node.name == name) {
                if state.nodes[index].is_active() {
                    return Err(format!("节点名「{name}」已被占用，请更换节点名"));
                }
                state.nodes.remove(index);
            }
            // 上限按历史节点总数计算：lost/rejected 也计入，
            // 避免被反复掉线 / 被拒的节点把会话列表撑爆。
            let slaves = state
                .nodes
                .iter()
                .filter(|node| node.role == "slave")
                .count();
            if slaves >= MAX_NODES {
                return Err(format!(
                    "单任务最多 {MAX_NODES} 个从节点（含已失联 / 已拒绝）"
                ));
            }
            let id = format!("node-{}", state.next_node);
            state.next_node += 1;
            let next_code = {
                let previous = code.as_str();
                let mut candidate = new_pair_code();
                while candidate == previous {
                    candidate = new_pair_code();
                }
                candidate
            };
            let pair_expires = now + ttl_sec * 1000;
            state.pair_code = Some(PairCode {
                code: next_code,
                expires_at: pair_expires,
            });
            let mut probes = Vec::with_capacity(CLOCK_SAMPLE_ROUNDS as usize);
            let mut clock_probes = HashMap::new();
            for seq in 0..CLOCK_SAMPLE_ROUNDS {
                let at = now_ms();
                clock_probes.insert(seq, at);
                probes.push(TimeProbePayload { seq, t0: at });
            }
            state.nodes.push(NodeState {
                id: id.clone(),
                name: name.to_string(),
                role: "slave".to_string(),
                addr: peer.to_string(),
                weight: 1.0,
                concurrent: 0,
                status: "pairing".to_string(),
                qps: 0.0,
                cpu: None,
                mem_mb: None,
                host_cpu_percent: None,
                host_mem_percent: None,
                net_rx_kbps: None,
                net_tx_kbps: None,
                node_threads: None,
                load1: None,
                clock_offset_ms: None,
                clock_uncertainty_ms: None,
                clock_best_error_ms: f64::INFINITY,
                clock_probes,
                clock_samples: 0,
                dropped_samples: 0,
                joined_at: now,
                last_seen_at: Some(now),
                error: None,
                tx: Some(tx.clone()),
                prepare_ok: None,
                preflight_ok: None,
                samples: Vec::new(),
                last_persist_at: 0,
                done: None,
                capacity,
                facts: hello.facts.clone(),
                transport,
                relay_id,
                quota: 0,
                vu_start: 0,
                vu_count: 0,
                peak_qps: 0.0,
                peak_concurrent: 0,
                peak_host_cpu: None,
                peak_host_mem: None,
                peak_net_kbps: None,
                first_sample_ms: None,
                last_sample_ms: None,
                received_samples: 0,
                sample_step_sec: 0,
                last_stats: None,
                peer_public_key,
                request_id: None,
                device_id: hello.device_id.clone(),
                missing_vars: Vec::new(),
                pool_columns: hello.pool_columns,
                pool_crypto: hello.pool_crypto,
                clock_recheck: hello.clock_recheck,
                clock_drift_ms: 0.0,
                clock_recheck_at: None,
                pool_slice_bytes: None,
                pool_chunks_sent: 0,
                pool_chunks_total: 0,
                events: vec![NodeEvent {
                    at: now,
                    kind: "joined".to_string(),
                    detail: Some("已建立连接，开始时钟对齐".to_string()),
                }],
                reconnect_until: None,
                resume_count: 0,
                last_elapsed_sec: None,
                resume_token: Uuid::new_v4().simple().to_string(),
                epoch: 0,
            });
            (
                id,
                Uuid::new_v4().simple().to_string(),
                probes,
                pair_expires,
            )
        };

        let resume_token = self
            .state
            .lock()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.resume_token.clone())
            .unwrap_or_default();
        // 只有公网 relay 任务才下发重连令牌：局域网保持原行为（断线即失联）
        let resume_token = if self.relay_id.lock().is_some() {
            resume_token
        } else {
            String::new()
        };
        let ack = ClusterMessage::HelloAck(HelloAckPayload {
            version: PROTOCOL_VERSION,
            token,
            node_id: node_id.clone(),
            job_id: self.job_id,
            public_key: Some(self.x25519_public.clone()),
            pool_refresh_relay: true,
            pool_columns: true,
            resume_token: (!resume_token.is_empty()).then_some(resume_token),
            from_elapsed_sec: 0,
            master_name: Some(self.master_name.clone()),
            master_facts: self.master_facts.clone(),
        });
        if !try_send(&tx, ack) {
            return Err("连接已断开".to_string());
        }
        for probe in probes {
            if !try_send(&tx, ClusterMessage::TimeProbe(probe)) {
                return Err("连接已断开".to_string());
            }
        }
        if let Err(error) = update_pair_expiry(&self.db, self.job_id, pair_expires) {
            log::warn!("更新配对码有效期失败：{error}");
        }
        self.persist_node(&node_id);
        self.emit_snapshot();
        Ok(node_id)
    }

    /// 断线重连：按 resume_token 复用原节点，跳过配对与时钟对齐
    ///
    /// 只接受运行期（或刚进入准备/就绪）的节点；已完成/已结束的任务直接拒绝，
    /// 从节点收到错误后按失联处理，不会产生重复节点。
    fn resume_node(
        &self,
        peer: SocketAddr,
        hello: HelloPayload,
        tx: mpsc::Sender<ClusterMessage>,
    ) -> Result<String, String> {
        let token = hello.resume_token.trim().to_string();
        if self.relay_id.lock().is_none() {
            return Err("当前任务不支持断线重连".to_string());
        }
        let now = now_ms();
        let ack_tx = tx.clone();
        let (node_id, from_elapsed, resume_token, resumable) = {
            let mut state = self.state.lock();
            if matches!(state.status.as_str(), "finished" | "failed") {
                return Err("任务已结束，重连已失效".to_string());
            }
            let Some(index) = state
                .nodes
                .iter()
                .position(|node| node.role == "slave" && node.resume_token == token)
            else {
                return Err("重连令牌已失效，请重新加入".to_string());
            };
            if !matches!(
                state.nodes[index].status.as_str(),
                "reconnecting" | "running" | "ready" | "preparing"
            ) {
                return Err("节点当前状态不支持重连".to_string());
            }
            let session_status = state.status.clone();
            let node = &mut state.nodes[index];
            node.epoch = node.epoch.saturating_add(1);
            node.tx = Some(tx);
            node.addr = peer.to_string();
            if let Some(facts) = hello.facts.clone() {
                node.facts = Some(facts);
            }
            if let Some(device_id) = hello
                .device_id
                .clone()
                .filter(|value| !value.trim().is_empty())
            {
                node.device_id = Some(device_id);
            }
            node.last_seen_at = Some(now);
            node.reconnect_until = None;
            node.error = None;
            node.resume_count = node.resume_count.saturating_add(1);
            // 恢复断线前的阶段状态：随后 start / 采样都会按 running 继续
            node.status = match session_status.as_str() {
                "running" => "running",
                "ready" => "ready",
                "preparing" => "preparing",
                _ => node.status.as_str(),
            }
            .to_string();
            let from_elapsed = node.last_elapsed_sec.unwrap_or(0);
            let detail = format!(
                "第 {} 次重连，主节点已有 {} 秒采样，后续补发去重",
                node.resume_count, from_elapsed
            );
            node.push_event("resumed", Some(detail), now);
            (
                node.id.clone(),
                from_elapsed,
                node.resume_token.clone(),
                state.status.clone(),
            )
        };
        if resumable.is_empty() {
            return Err("任务状态异常，无法重连".to_string());
        }
        let ack = ClusterMessage::HelloAck(HelloAckPayload {
            version: PROTOCOL_VERSION,
            token: String::new(),
            node_id: node_id.clone(),
            job_id: self.job_id,
            public_key: Some(self.x25519_public.clone()),
            pool_refresh_relay: true,
            pool_columns: true,
            resume_token: Some(resume_token),
            from_elapsed_sec: from_elapsed,
            master_name: Some(self.master_name.clone()),
            master_facts: self.master_facts.clone(),
        });
        if !try_send(&ack_tx, ack) {
            return Err("连接已断开".to_string());
        }
        super::audit::record(
            &self.db,
            Some(self.job_id),
            Some(&node_id),
            hello.device_id.as_deref(),
            "node.resumed",
            Some(format!("fromElapsedSec={from_elapsed}")),
        );
        self.persist_node(&node_id);
        self.emit_snapshot();
        Ok(node_id)
    }

    /// 当前连接代数：旧连接断开时用来忽略过期通知
    fn node_epoch(&self, node_id: &str) -> u64 {
        self.state
            .lock()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.epoch)
            .unwrap_or(0)
    }

    /// 公网 relay 加入：邀请已由主控主动发出，设备号必须命中本次任务的邀请集合。
    ///
    /// 不能复用 `register_request` 的「按来源 IP 限流」：relay 隧道在主控侧
    /// 全部来自 127.0.0.1，多台设备同时接受时会被误判为频繁申请而直接拒绝。
    fn register_relay(
        &self,
        peer: SocketAddr,
        hello: HelloPayload,
        tx: mpsc::Sender<ClusterMessage>,
    ) -> Result<String, String> {
        if hello.version != PROTOCOL_VERSION {
            return Err(format!(
                "协议版本不一致：主节点 v{}，从节点 v{}，请升级后重试",
                PROTOCOL_VERSION, hello.version
            ));
        }
        // relay 加入必须来自本机桥接的回环端口：挡住局域网内直接伪装成 relay 的加入
        if !peer.ip().is_loopback() {
            return Err("公网 relay 加入必须经本机隧道接入".to_string());
        }
        let device_id = hello
            .device_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        {
            let invited = self.relay_invited.lock();
            relay_join_authorized(&invited, device_id.as_deref())?;
        }
        let node_id = self.register_request(peer, hello, tx, true, true)?;
        // 邀请由主控主动发出、设备也已在本机确认，命中邀请集合即可直接放行；
        // 不能再依赖局域网「自动接受」开关，否则设备会停在待审批直到连接空闲超时
        let still_pending = {
            let state = self.state.lock();
            state
                .nodes
                .iter()
                .any(|node| node.id == node_id && node.status == "pending")
        };
        if still_pending {
            self.approve_join(&node_id)?;
        }
        log::info!(
            "公网 relay 设备 {} 已加入节点 {node_id}",
            device_id.as_deref().unwrap_or("-")
        );
        Ok(node_id)
    }

    /// 邀请模式加入：校验一次性令牌后直接放行，不再走待审批
    ///
    /// 邀请是主节点用户主动发出的，对方也在本机点了「接受」，
    /// 因此这里不再要求配对码，也不需要第二次人工审批。
    fn register_invite(
        &self,
        peer: SocketAddr,
        hello: HelloPayload,
        tx: mpsc::Sender<ClusterMessage>,
    ) -> Result<String, String> {
        if hello.version != PROTOCOL_VERSION {
            return Err(format!(
                "协议版本不一致：主节点 v{}，从节点 v{}，请升级后重试",
                PROTOCOL_VERSION, hello.version
            ));
        }
        let token = hello
            .invite_token
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .ok_or_else(|| "邀请令牌缺失，请在主节点重新邀请".to_string())?;
        // 复用审批模式的登记流程：它已经包含名称校验、限流与待接受上限检查。
        // 先登记再消费令牌：登记失败（例如节点名冲突）时令牌仍可重试。
        // 但令牌校验通过前禁止自动接受，避免无效令牌先拿到 HelloAck 和时钟探测。
        // 令牌绑定设备与来源地址，hello 会被 register_request 消费，这里先取出设备号
        let invite_device = hello.device_id.clone();
        let node_id = self.register_request(peer, hello, tx, true, false)?;
        if let Err(error) = super::presence::consume_invite_token(
            &token,
            self.job_id,
            invite_device.as_deref(),
            peer.ip(),
        ) {
            self.remove_pending(&node_id);
            return Err(error);
        }
        let still_pending = {
            let state = self.state.lock();
            state
                .nodes
                .iter()
                .any(|node| node.id == node_id && node.status == "pending")
        };
        if still_pending {
            self.approve_join(&node_id)?;
        }
        Ok(node_id)
    }

    /// 审批模式加入：登记待接受申请，接受后仍走同一套时钟对齐
    fn register_request(
        &self,
        peer: SocketAddr,
        hello: HelloPayload,
        tx: mpsc::Sender<ClusterMessage>,
        invited: bool,
        allow_auto: bool,
    ) -> Result<String, String> {
        let now = now_ms();
        let peer_public_key = match hello.public_key.as_deref() {
            Some(raw) => Some(super::env_bundle::decode_public(raw)?),
            None => None,
        };
        let capacity = hello.node_capacity.clone();
        let transport = if self.relay_id.lock().is_some() {
            "relay"
        } else {
            "lan"
        }
        .to_string();
        let relay_id = self.relay_id.lock().clone();
        let name = hello.node_name.trim();
        if name.is_empty() {
            return Err("节点名不能为空".to_string());
        }
        if name.chars().count() > 64 {
            return Err("节点名不能超过 64 个字符".to_string());
        }
        // 真实设备号只取 hello 里显式上报的值：缺省时用来源 IP 兜底，
        // 但兜底值不能参与「同一设备幂等替换」，否则同一 IP 的多个节点会互相顶掉
        let provided_device = hello
            .device_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let device_id = provided_device
            .clone()
            .unwrap_or_else(|| peer.ip().to_string());
        let auto = self.auto_accept.load(Ordering::SeqCst);
        let (node_id, request_id) = {
            let mut state = self.state.lock();
            if state.status != "pairing" {
                return Err("任务已开始或已结束，不能再加入节点".to_string());
            }
            let ip = peer.ip().to_string();
            // 邀请已由主节点用户主动发出，不再受「申请频率 / 待处理上限」限制
            if !invited {
                if let Some(last) = state.join_requests.get(&ip) {
                    if now - *last < JOIN_RATE_MS {
                        return Err("加入申请过于频繁，请 5 秒后重试".to_string());
                    }
                }
                state.join_requests.insert(ip.clone(), now);
            }
            // 限流表只保留最近 1 分钟，避免长期任务无限增长
            state.join_requests.retain(|_, at| now - *at <= 60_000);
            let pending = state
                .nodes
                .iter()
                .filter(|node| node.role == "slave" && node.status == "pending")
                .count();
            if !invited && pending >= MAX_PENDING_JOINS {
                return Err("待接受申请过多，请先在主节点处理".to_string());
            }
            if let Some(index) = state.nodes.iter().position(|node| node.name == name) {
                // 同一台设备重新接受邀请或短时间重试时，直接把旧节点替换掉，
                // 不能因为上一次会话还没被判定失联就报「节点名已被占用」
                let same_device = provided_device
                    .as_deref()
                    .is_some_and(|id| state.nodes[index].device_id.as_deref() == Some(id));
                if state.nodes[index].is_active() && !same_device {
                    return Err(format!("节点名「{name}」已被占用，请更换节点名"));
                }
                state.nodes.remove(index);
            }
            // 上限按历史节点总数计算：lost/rejected 也计入，
            // 避免被反复掉线 / 被拒的节点把会话列表撑爆。
            let slaves = state
                .nodes
                .iter()
                .filter(|node| node.role == "slave")
                .count();
            if slaves >= MAX_NODES {
                return Err(format!(
                    "单任务最多 {MAX_NODES} 个从节点（含已失联 / 已拒绝）"
                ));
            }
            let id = format!("node-{}", state.next_node);
            state.next_node += 1;
            let request_id = Uuid::new_v4().simple().to_string();
            state.nodes.push(NodeState {
                id: id.clone(),
                name: name.to_string(),
                role: "slave".to_string(),
                addr: peer.to_string(),
                weight: 1.0,
                concurrent: 0,
                status: "pending".to_string(),
                qps: 0.0,
                cpu: None,
                mem_mb: None,
                host_cpu_percent: None,
                host_mem_percent: None,
                net_rx_kbps: None,
                net_tx_kbps: None,
                node_threads: None,
                load1: None,
                clock_offset_ms: None,
                clock_uncertainty_ms: None,
                clock_best_error_ms: f64::INFINITY,
                clock_probes: HashMap::new(),
                clock_samples: 0,
                dropped_samples: 0,
                joined_at: now,
                last_seen_at: Some(now),
                error: None,
                tx: Some(tx.clone()),
                prepare_ok: None,
                preflight_ok: None,
                samples: Vec::new(),
                last_persist_at: 0,
                done: None,
                capacity,
                facts: hello.facts.clone(),
                transport,
                relay_id,
                quota: 0,
                vu_start: 0,
                vu_count: 0,
                peak_qps: 0.0,
                peak_concurrent: 0,
                peak_host_cpu: None,
                peak_host_mem: None,
                peak_net_kbps: None,
                first_sample_ms: None,
                last_sample_ms: None,
                received_samples: 0,
                sample_step_sec: 0,
                last_stats: None,
                peer_public_key,
                request_id: Some(request_id.clone()),
                device_id: Some(device_id),
                missing_vars: Vec::new(),
                pool_columns: hello.pool_columns,
                pool_crypto: hello.pool_crypto,
                clock_recheck: hello.clock_recheck,
                clock_drift_ms: 0.0,
                clock_recheck_at: None,
                pool_slice_bytes: None,
                pool_chunks_sent: 0,
                pool_chunks_total: 0,
                events: vec![NodeEvent {
                    at: now,
                    kind: "joined".to_string(),
                    detail: Some("已建立连接，开始时钟对齐".to_string()),
                }],
                reconnect_until: None,
                resume_count: 0,
                last_elapsed_sec: None,
                resume_token: Uuid::new_v4().simple().to_string(),
                epoch: 0,
            });
            (id, request_id)
        };
        let pending = ClusterMessage::HelloPending(HelloPendingPayload {
            request_id,
            message: Some("等待主机接受".to_string()),
            timeout_sec: JOIN_WAIT_SEC,
        });
        if !try_send(&tx, pending) {
            self.remove_pending(&node_id);
            return Err("连接已断开".to_string());
        }
        self.emit_snapshot();
        if allow_auto && auto {
            if let Err(error) = self.approve_join(&node_id) {
                log::warn!("自动接受节点失败：{error}");
            }
        }
        Ok(node_id)
    }

    /// 接受待审批节点：发送 HelloAck 与 5 轮时钟探测
    fn approve_join(&self, node_id: &str) -> Result<(), String> {
        let now = now_ms();
        let (token, probes) = {
            let mut state = self.state.lock();
            if state.status != "pairing" {
                return Err("当前任务不在配对阶段".to_string());
            }
            let Some(index) = state.nodes.iter().position(|node| node.id == node_id) else {
                return Err("节点不存在或连接已断开".to_string());
            };
            if state.nodes[index].status != "pending" {
                return Err("该节点不在待接受状态".to_string());
            }
            let mut probes = Vec::with_capacity(CLOCK_SAMPLE_ROUNDS as usize);
            for seq in 0..CLOCK_SAMPLE_ROUNDS {
                let at = now_ms();
                state.nodes[index].clock_probes.insert(seq, at);
                probes.push(TimeProbePayload { seq, t0: at });
            }
            state.nodes[index].status = "pairing".to_string();
            state.nodes[index].request_id = None;
            state.nodes[index].joined_at = now;
            state.nodes[index].last_seen_at = Some(now);
            state.nodes[index].error = None;
            (Uuid::new_v4().simple().to_string(), probes)
        };
        let resume_token = self
            .state
            .lock()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| node.resume_token.clone())
            .unwrap_or_default();
        let resume_token = if self.relay_id.lock().is_some() {
            resume_token
        } else {
            String::new()
        };
        let ack = ClusterMessage::HelloAck(HelloAckPayload {
            version: PROTOCOL_VERSION,
            token,
            node_id: node_id.to_string(),
            job_id: self.job_id,
            public_key: Some(self.x25519_public.clone()),
            pool_refresh_relay: true,
            pool_columns: true,
            resume_token: (!resume_token.is_empty()).then_some(resume_token),
            from_elapsed_sec: 0,
            master_name: Some(self.master_name.clone()),
            master_facts: self.master_facts.clone(),
        });
        if !self.send(node_id, ack) {
            return Err("节点连接已断开".to_string());
        }
        for probe in probes {
            if !self.send(node_id, ClusterMessage::TimeProbe(probe)) {
                return Err("节点连接已断开".to_string());
            }
        }
        self.persist_node(node_id);
        self.emit_snapshot();
        Ok(())
    }

    /// 拒绝待审批节点：通知原因并关闭连接
    fn reject_join(&self, node_id: &str, reason: Option<String>) -> Result<(), String> {
        let message = reason
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "主机拒绝了加入申请".to_string());
        let _ = self.send(
            node_id,
            ClusterMessage::HelloRejected(HelloRejectedPayload {
                reason: message.clone(),
            }),
        );
        let mut state = self.state.lock();
        let Some(index) = state.nodes.iter().position(|node| node.id == node_id) else {
            return Err("节点不存在".to_string());
        };
        if state.nodes[index].participates() {
            let node = &mut state.nodes[index];
            node.status = "rejected".to_string();
            node.error = Some(message);
            node.request_id = None;
            node.tx = None;
        } else {
            // 未参与施压的待审批节点直接移除，避免 rejected 列表长期堆积
            state.nodes.remove(index);
        }
        drop(state);
        self.emit_snapshot();
        Ok(())
    }

    /// 删除未被接受的申请（连接断开时清理）
    fn remove_pending(&self, node_id: &str) {
        let mut state = self.state.lock();
        state
            .nodes
            .retain(|node| !(node.id == node_id && node.status == "pending"));
        drop(state);
        self.emit_snapshot();
    }

    /// 本次任务自动接受开关
    fn set_auto_accept(&self, enabled: bool) {
        self.auto_accept.store(enabled, Ordering::SeqCst);
        self.emit_snapshot();
    }

    /// 只允许在配对阶段改总并发；配置下发后各节点的切分已固定
    fn set_total_concurrent(&self, total: u32) -> Result<(), String> {
        if !(1..=100_000).contains(&total) {
            return Err("总并发必须在 1..100000 之间".to_string());
        }
        let status = self.state.lock().status.clone();
        if status != "pairing" {
            return Err(
                "当前任务已下发配置，只能在配对阶段调整总并发；请关闭任务后重新创建".to_string(),
            );
        }
        self.total_concurrent.store(total, Ordering::Relaxed);
        if let Err(error) = update_job_total_concurrent(&self.db, self.job_id, total) {
            log::warn!("更新集群任务总并发失败：{error}");
        }
        self.emit_snapshot();
        Ok(())
    }

    /// 开启/关闭自动开始：只允许在配对或就绪阶段操作
    fn set_auto_start(&self, enabled: bool, mode: Option<String>) -> Result<(), String> {
        if enabled {
            let state = self.state.lock();
            match state.status.as_str() {
                "pairing" | "ready" => {}
                "preparing" => {
                    return Err("节点配置已下发，请等全部就绪后再开启自动开跑".to_string())
                }
                "running" => return Err("任务已经在运行".to_string()),
                _ => return Err("当前任务状态不允许开启自动开始".to_string()),
            }
        }
        {
            let mut state = self.state.lock();
            state.auto_stage.clear();
            state.auto_deadline_ms = None;
            state.auto_signature.clear();
        }
        *self.auto_start_mode.lock() = mode;
        self.auto_start.store(enabled, Ordering::SeqCst);
        self.emit_snapshot();
        Ok(())
    }

    /// 自动开始状态机：由 watchdog 每秒推进，不依赖前端是否在前台
    ///
    /// pairing 且全部从机 pairReady → 5 秒聚合窗口 → 自动下发配置；
    /// ready → 3 秒 → 自动开跑。节点集合变化会重置聚合窗口。
    fn auto_start_tick(self: &Arc<Self>) {
        if !self.auto_start.load(Ordering::SeqCst) {
            return;
        }
        enum AutoAction {
            Prepare,
            Launch,
        }
        let now = now_ms();
        let action = {
            let mut state = self.state.lock();
            match state.status.as_str() {
                "pairing" => {
                    let slaves: Vec<(String, String)> = state
                        .nodes
                        .iter()
                        .filter(|node| node.role == "slave" && node.is_active())
                        .map(|node| (node.id.clone(), node.status.clone()))
                        .collect();
                    let all_paired = !slaves.is_empty()
                        && slaves.iter().all(|(_, status)| status == "pairReady");
                    if !all_paired {
                        state.auto_stage.clear();
                        state.auto_deadline_ms = None;
                        state.auto_signature.clear();
                        return;
                    }
                    let mut signature = slaves
                        .iter()
                        .map(|(id, status)| format!("{id}:{status}"))
                        .collect::<Vec<_>>();
                    signature.sort();
                    let signature = signature.join(",");
                    if state.auto_signature != signature {
                        state.auto_signature = signature;
                        state.auto_stage = "prepare".to_string();
                        state.auto_deadline_ms = Some(now + AUTO_PREPARE_WAIT_MS);
                        return;
                    }
                    if matches!(state.auto_deadline_ms, Some(at) if now >= at) {
                        state.auto_deadline_ms = None;
                        Some(AutoAction::Prepare)
                    } else {
                        None
                    }
                }
                "preparing" => {
                    state.auto_deadline_ms = None;
                    None
                }
                "ready" => {
                    let all_ready = state
                        .nodes
                        .iter()
                        .all(|node| matches!(node.status.as_str(), "ready" | "done" | "left"));
                    if !all_ready {
                        state.auto_deadline_ms = None;
                        return;
                    }
                    if state.auto_stage != "launch" {
                        state.auto_stage = "launch".to_string();
                        state.auto_deadline_ms = Some(now + AUTO_LAUNCH_WAIT_MS);
                        return;
                    }
                    if matches!(state.auto_deadline_ms, Some(at) if now >= at) {
                        state.auto_deadline_ms = None;
                        Some(AutoAction::Launch)
                    } else {
                        None
                    }
                }
                _ => {
                    // 运行中/终态：自动开始使命结束
                    state.auto_stage.clear();
                    state.auto_deadline_ms = None;
                    drop(state);
                    self.auto_start.store(false, Ordering::SeqCst);
                    self.emit_snapshot();
                    return;
                }
            }
        };
        match action {
            Some(AutoAction::Prepare) => {
                // 池参数必须人工确认：绑定了参数/Token 池时停在这里，交给用户手动下发
                if !self.local_config.pool_bindings.is_empty() {
                    self.auto_start.store(false, Ordering::SeqCst);
                    let mut state = self.state.lock();
                    state.auto_stage.clear();
                    state.auto_deadline_ms = None;
                    state.message = Some(
                        "计划绑定了参数/Token 池，自动开始已停止；请确认池参数后手动下发配置"
                            .to_string(),
                    );
                    drop(state);
                    self.emit_snapshot();
                    return;
                }
                // 与人工下发保持一致：离开配对阶段后不再接受新设备，取消未处理的公网邀请
                if let Some(app_state) = self.app.try_state() {
                    if let Some(job) = app_state
                        .relay()
                        .jobs()
                        .into_iter()
                        .find(|item| item.local_job_id == self.job_id)
                    {
                        let relay = app_state.relay().clone();
                        crate::spawn_task(async move {
                            let _ = relay.job_cancel_invites(&job.relay_job_id).await;
                        });
                    }
                }
                let mode = self.auto_start_mode.lock().clone();
                let session = Arc::clone(self);
                crate::spawn_task(async move {
                    if let Err(error) = session.prepare(mode, Vec::new()).await {
                        session.auto_start.store(false, Ordering::SeqCst);
                        let mut state = session.state.lock();
                        state.auto_stage.clear();
                        state.auto_deadline_ms = None;
                        if state.message.is_none() {
                            state.message = Some(format!("自动开始已停止：{error}"));
                        }
                        drop(state);
                        log::warn!("自动开始下发配置失败：{error}");
                        session.emit_snapshot();
                    } else {
                        session.emit_snapshot();
                    }
                });
            }
            Some(AutoAction::Launch) => {
                let session = Arc::clone(self);
                crate::spawn_task(async move {
                    if let Err(error) = session.launch() {
                        session.auto_start.store(false, Ordering::SeqCst);
                        let mut state = session.state.lock();
                        state.auto_stage.clear();
                        state.auto_deadline_ms = None;
                        if state.message.is_none() {
                            state.message = Some(format!("自动开跑失败：{error}"));
                        }
                        drop(state);
                        session.emit_snapshot();
                    } else {
                        session.emit_snapshot();
                    }
                });
            }
            None => {}
        }
    }

    fn touch(&self, node_id: &str) {
        let mut state = self.state.lock();
        if let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) {
            node.last_seen_at = Some(now_ms());
        }
    }

    fn handle_message(self: &Arc<Self>, node_id: &str, message: ClusterMessage) {
        self.touch(node_id);
        match message {
            ClusterMessage::TimeAck(payload) => self.on_time_ack(node_id, payload),
            ClusterMessage::PrepareAck(payload) => self.on_prepare_ack(node_id, payload),
            ClusterMessage::PoolRefreshRequest(payload) => {
                self.spawn_pool_refresh(node_id.to_string(), payload)
            }
            ClusterMessage::Preflight(payload) => self.on_preflight(node_id, payload),
            ClusterMessage::Sample(payload) => self.on_sample(node_id, payload),
            ClusterMessage::Done(payload) => self.on_done(node_id, payload),
            ClusterMessage::Ping(payload) => {
                if let Some(stats) = payload.stats.clone() {
                    let mut state = self.state.lock();
                    if let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) {
                        apply_engine_stats(node, stats);
                    }
                }
                let _ = self.send(
                    node_id,
                    ClusterMessage::Pong(PongPayload {
                        at_ms: payload.at_ms,
                        stats: None,
                    }),
                );
            }
            ClusterMessage::Pong(payload) => {
                if let Some(stats) = payload.stats {
                    let mut state = self.state.lock();
                    if let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) {
                        apply_engine_stats(node, stats);
                    }
                }
            }
            ClusterMessage::Abort(payload) => self.on_remote_abort(node_id, payload.reason),
            ClusterMessage::Hello(_) => {
                let _ = self.send(
                    node_id,
                    ClusterMessage::Error(ErrorPayload {
                        message: "重复的 hello".to_string(),
                    }),
                );
            }
            _ => {}
        }
    }

    /// 从节点请求刷新 token：后台单飞，避免阻塞连接读取循环
    fn spawn_pool_refresh(self: &Arc<Self>, node_id: String, payload: PoolRefreshRequestPayload) {
        let session = self.clone();
        crate::spawn_task(async move {
            let result = session
                .pool_refresh
                .refresh(&payload.pool, payload.item_id, payload.item_index)
                .await;
            // 刷新结果要写明写入列：优先按池列定义解析（token 优先否则首列）
            let column = session
                .db
                .get()
                .ok()
                .and_then(|conn| astroman_proto::pool::pool_columns(&conn, &payload.pool).ok())
                .map(|columns| astroman_engine::stress::refresh_column_of(&columns))
                .or_else(|| match &result {
                    Ok((_, _, Some(column))) => Some(column.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| "value".to_string());
            let (tx, peer) = {
                let state = session.state.lock();
                let Some(node) = state.nodes.iter().find(|node| node.id == node_id) else {
                    return;
                };
                (node.tx.clone(), node.peer_public_key)
            };
            let Some(tx) = tx else {
                return;
            };
            let message = session.pool_refresh_result(payload.request_id, peer, result, &column);
            let _ = try_send(&tx, ClusterMessage::PoolRefreshResult(message));
        });
    }

    /// 刷新结果：成功用会话密钥加密回传，失败只回错误文案（不含 token）
    ///
    /// `column` 是本次刷新写入的列名，成功与失败都带上，便于从节点对齐 `data`。
    fn pool_refresh_result(
        &self,
        request_id: String,
        peer: Option<[u8; 32]>,
        result: Result<(String, i64, Option<String>), String>,
        column: &str,
    ) -> PoolRefreshResultPayload {
        let (value, expires_at) = match result {
            Ok((value, expires_at, _)) => (value, expires_at),
            Err(error) => {
                return PoolRefreshResultPayload {
                    request_id,
                    ok: false,
                    error: Some(error),
                    nonce: String::new(),
                    payload: String::new(),
                    digest: String::new(),
                    column: Some(column.to_string()),
                }
            }
        };
        let Some(peer) = peer else {
            return PoolRefreshResultPayload {
                request_id,
                ok: false,
                error: Some("缺少会话密钥，无法回传刷新结果".to_string()),
                nonce: String::new(),
                payload: String::new(),
                digest: String::new(),
                column: Some(column.to_string()),
            };
        };
        let plaintext = serde_json::json!({
            "value": value,
            "expiresAt": expires_at,
        })
        .to_string();
        match super::env_bundle::encrypt_bundle(&self.x25519_secret, &peer, plaintext.as_bytes()) {
            Ok((nonce, payload, digest)) => PoolRefreshResultPayload {
                request_id,
                ok: true,
                error: None,
                nonce,
                payload,
                digest,
                column: Some(column.to_string()),
            },
            Err(error) => PoolRefreshResultPayload {
                request_id,
                ok: false,
                error: Some(error),
                nonce: String::new(),
                payload: String::new(),
                digest: String::new(),
                column: Some(column.to_string()),
            },
        }
    }

    /// 时钟回包：配对阶段取最优样本，运行期只更新漂移（不动机器已对齐的起跑时刻）
    fn on_time_ack(&self, node_id: &str, payload: TimeAckPayload) {
        let mut paired = false;
        let mut drift_updated = false;
        {
            let mut state = self.state.lock();
            let recheck = payload.seq >= RECHECK_SEQ_BASE;
            if state.status != "pairing" && !recheck {
                return;
            }
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            let Some(t0) = node.clock_probes.remove(&payload.seq) else {
                return;
            };
            if t0 != payload.t0 {
                return;
            }
            let t2 = now_ms();
            let (offset, uncertainty) = clock_metrics(t0, payload.t1, t2);
            if recheck {
                apply_clock_recheck(node, offset, t2);
                drift_updated = true;
            } else {
                node.clock_samples += 1;
                if uncertainty < node.clock_best_error_ms {
                    node.clock_best_error_ms = uncertainty;
                    node.clock_offset_ms = Some(offset);
                    node.clock_uncertainty_ms = Some(uncertainty);
                }
                if node.clock_samples >= CLOCK_SAMPLE_ROUNDS {
                    node.status = "pairReady".to_string();
                    node.push_event(
                        "joined",
                        Some(format!("时钟对齐完成，不确定度 {uncertainty:.0}ms")),
                        now_ms(),
                    );
                    paired = true;
                }
            }
        }
        if paired {
            self.persist_node(node_id);
            self.emit_snapshot();
        } else if drift_updated {
            self.emit_snapshot();
        }
    }

    /// 向单个节点发一拍时钟复测：只在施压中用，判定漂移是否超过告警阈值
    fn probe_clock_drift(&self, node_id: &str) {
        let seq = RECHECK_SEQ_BASE + self.recheck_seq.fetch_add(1, Ordering::Relaxed) as u32;
        let at = now_ms();
        let allowed = {
            let mut state = self.state.lock();
            if !matches!(state.status.as_str(), "ready" | "running" | "preparing") {
                return;
            }
            match state.nodes.iter_mut().find(|node| node.id == node_id) {
                Some(node) if node.clock_recheck => {
                    // 未回包的复测条目不能无限累积：超过 64 条先丢最旧的一条
                    if node.clock_probes.len() >= 64 {
                        if let Some(oldest) = node
                            .clock_probes
                            .iter()
                            .min_by_key(|(seq, _)| **seq)
                            .map(|(seq, _)| *seq)
                        {
                            node.clock_probes.remove(&oldest);
                        }
                    }
                    node.clock_probes.insert(seq, at);
                    true
                }
                _ => false,
            }
        };
        if allowed {
            self.send(
                node_id,
                ClusterMessage::TimeProbe(TimeProbePayload { seq, t0: at }),
            );
        }
    }

    fn on_prepare_ack(&self, node_id: &str, payload: PrepareAckPayload) {
        let mut failure: Option<String> = None;
        let mut ready = false;
        {
            let mut state = self.state.lock();
            if state.status != "preparing" {
                return;
            }
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            let node_name = node.name.clone();
            if !payload.ok {
                let detail = payload
                    .error
                    .clone()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or_else(|| "从节点拒绝执行".to_string());
                let message = if payload.missing_vars.is_empty() {
                    detail
                } else {
                    format!("{detail}；缺少变量：{}", payload.missing_vars.join("、"))
                };
                node.status = "rejected".to_string();
                node.tx = None;
                node.error = Some(message.clone());
                node.missing_vars = payload.missing_vars.clone();
                node.push_event("rejected", Some(message.clone()), now_ms());
                failure = Some(format!("节点「{node_name}」准备失败：{message}"));
            } else {
                node.prepare_ok = Some(true);
                node.missing_vars.clear();
                if payload.accepted_concurrent > 0 {
                    node.concurrent = payload.accepted_concurrent;
                }
                // 预检可能先于回执到达，避免把已就绪节点退回 preflight
                let next_status = if node.preflight_ok == Some(true) {
                    "ready"
                } else {
                    "preflight"
                };
                node.status = next_status.to_string();
                node.push_event(next_status, None, now_ms());
            }
            if setup_ready(&state) {
                state.status = "ready".to_string();
                ready = true;
            }
        }
        self.persist_node(node_id);
        if let Some(message) = failure {
            self.fail(message);
            return;
        }
        if ready {
            self.set_job_status("ready", None, false, false);
            self.emit_snapshot();
        }
    }

    fn on_preflight(&self, node_id: &str, payload: PreflightPayload) {
        let mut failure: Option<String> = None;
        let mut ready = false;
        {
            let mut state = self.state.lock();
            if !matches!(state.status.as_str(), "preparing" | "ready") {
                return;
            }
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            let node_name = node.name.clone();
            if !payload.ok {
                let detail = payload
                    .error
                    .clone()
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or_else(|| "目标预检失败".to_string());
                node.status = "rejected".to_string();
                node.tx = None;
                node.error = Some(detail.clone());
                node.push_event("rejected", Some(detail.clone()), now_ms());
                failure = Some(format!("节点「{node_name}」无法访问目标：{detail}"));
            } else {
                node.preflight_ok = Some(true);
                if node.prepare_ok == Some(true) {
                    node.status = "ready".to_string();
                    node.push_event("ready", None, now_ms());
                }
            }
            if setup_ready(&state) {
                state.status = "ready".to_string();
                ready = true;
            }
        }
        self.persist_node(node_id);
        if let Some(message) = failure {
            self.fail(message);
            return;
        }
        if ready {
            self.set_job_status("ready", None, false, false);
            self.emit_snapshot();
        }
    }

    fn on_sample(&self, node_id: &str, mut payload: SamplePayload) {
        // 错误类型只经心跳累计，避免主节点为每秒采样重复保存一份
        payload.error_types.clear();
        // 单条采样也要限长：合法节点远低于这些上限，异常节点不能靠超大数组放大主控
        payload.latency_buckets.truncate(MAX_SAMPLE_BUCKETS);
        payload.body_buckets.truncate(MAX_SAMPLE_BUCKETS);
        payload.interfaces.truncate(MAX_SAMPLE_INTERFACES);
        // 先取出图表帧要用的轻量字段，再把完整采样移进缓冲，避免每条采样多一次深拷贝
        let sec = payload.elapsed_sec;
        let lite = NodeSampleLite {
            node_id: node_id.to_string(),
            qps: payload.qps,
            concurrent: payload.concurrent,
            avg_rt: payload.avg_rt,
            error_count: payload.error_count,
            cpu: payload.host.as_ref().map(|host| host.cpu),
            mem_mb: payload.host.as_ref().map(|host| host.mem_mb),
        };
        {
            let mut state = self.state.lock();
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            if !matches!(node.status.as_str(), "running" | "reconnecting") {
                return;
            }
            // 断线重连后的补发可能重复：按 elapsed 秒去重，避免重复计入 QPS 与总量
            if let Some(last) = node.last_elapsed_sec {
                if payload.elapsed_sec <= last {
                    return;
                }
                // 取相邻采样间隔的最小值作为引擎步长：偶发丢样会把间隔放大，
                // 用最小值避免把 2s / 5s 降频误判成丢样。
                let delta = payload.elapsed_sec - last;
                if (1..=5).contains(&delta) {
                    node.sample_step_sec = if node.sample_step_sec == 0 {
                        delta
                    } else {
                        node.sample_step_sec.min(delta)
                    };
                }
            }
            node.last_elapsed_sec = Some(payload.elapsed_sec);
            node.qps = payload.qps;
            // `concurrent` 是分配并发，不能被每秒在途并发覆盖：
            // 否则报告“分配并发”和集群目标 RPS 会随最后一秒抖动。
            node.received_samples += 1;
            let now = now_ms();
            let is_first = node.first_sample_ms.is_none();
            node.first_sample_ms.get_or_insert(now);
            node.last_sample_ms = Some(now);
            if is_first {
                node.push_event("firstSample", None, now);
            }
            if payload.qps > node.peak_qps {
                node.peak_qps = payload.qps;
            }
            if payload.concurrent > node.peak_concurrent {
                node.peak_concurrent = payload.concurrent;
            }
            // 顺带把资源用量写回节点状态：运行期节点表才有 CPU/内存/网络可看
            if let Some(host) = &payload.host {
                node.cpu = Some(host.cpu);
                node.mem_mb = Some(host.mem_mb);
                node.host_cpu_percent = Some(host.host_cpu_percent);
                node.host_mem_percent = Some(host.host_mem_percent);
                node.net_rx_kbps = Some(host.net_rx_kbps);
                node.net_tx_kbps = Some(host.net_tx_kbps);
                if host.threads > 0 {
                    node.node_threads = Some(host.threads);
                }
                node.load1 = Some(host.load1);
                // 资源峰值：卡片上要和当前值对照，看「这台机子最吃紧到过什么程度」
                bump_peak(&mut node.peak_host_cpu, host.host_cpu_percent);
                bump_peak(&mut node.peak_host_mem, host.host_mem_percent);
                bump_peak(&mut node.peak_net_kbps, host.net_rx_kbps + host.net_tx_kbps);
            }
            // 运行期保留完整曲线（合并报告与失联节点都要用），但必须有硬上限：
            // 超过 MAX_LIVE_SAMPLES 后把最旧两秒合并，长任务分辨率逐级降低而不是无限增长。
            if node.samples.len() >= MAX_LIVE_SAMPLES {
                compact_oldest_samples(&mut node.samples);
            }
            node.samples.push(payload);
        }
        self.persist_node_throttled(node_id);
        // 先按秒分桶攒进帧缓冲：由 watchdog 每秒统一发一次，避免逐条 IPC
        {
            let mut buffer = self.sample_frame.lock();
            buffer
                .frames
                .entry(sec)
                .or_default()
                .insert(node_id.to_string(), lite);
        }
    }

    /// 把缓冲里的采样按秒发成帧；没有新采样时什么都不做
    fn flush_sample_frame(&self) {
        let frames: Vec<(u64, Vec<NodeSampleLite>)> = {
            let mut buffer = self.sample_frame.lock();
            if buffer.frames.is_empty() {
                return;
            }
            let mut frames: Vec<(u64, Vec<NodeSampleLite>)> = buffer
                .frames
                .drain()
                .map(|(sec, nodes)| {
                    let mut nodes: Vec<NodeSampleLite> = nodes.into_values().collect();
                    nodes.sort_by(|a, b| a.node_id.cmp(&b.node_id));
                    (sec, nodes)
                })
                .collect();
            frames.sort_by_key(|(sec, _)| *sec);
            frames
        };
        // 正常一次 flush 只有一个秒桶；节点跨秒边界时会多出一帧，按秒号顺序补发
        for (sec, nodes) in frames {
            self.app.emit_sample_frame(ClusterSampleFrame {
                job_id: self.job_id,
                sec,
                nodes,
            });
        }
    }

    fn on_done(&self, node_id: &str, mut payload: DonePayload) {
        // 廉价预检：重复 / 迟到 / 未知节点的 done 不必进入裁剪
        {
            let state = self.state.lock();
            let Some(node) = state.nodes.iter().find(|node| node.id == node_id) else {
                return;
            };
            if node.done.is_some() {
                return;
            }
            if !matches!(node.status.as_str(), "running" | "reconnecting") {
                log::warn!(
                    "忽略节点「{}」在 {} 状态上报的 done",
                    node.name,
                    node.status
                );
                return;
            }
        }
        // 主节点不信任从节点的裁剪结果：落库前统一再裁一次。
        // 这里必须放在锁外，避免持锁做 JSON 序列化拖住采样与心跳。
        crate::done_trim::fit_done_payload(&mut payload);
        let stopped = payload.stopped;
        let node_name;
        {
            let mut state = self.state.lock();
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            node_name = node.name.clone();
            if node.done.is_some() {
                return;
            }
            // 运行结束后才接受 done：旧连接 / 已失联节点迟到的终态不能复活节点
            if !matches!(node.status.as_str(), "running" | "reconnecting") {
                log::warn!(
                    "忽略节点「{}」在 {} 状态上报的 done",
                    node.name,
                    node.status
                );
                return;
            }
            let elapsed_ms = payload.end_ms.saturating_sub(payload.start_ms).max(0) as f64;
            node.qps = if elapsed_ms > 0.0 {
                payload.total as f64 / (elapsed_ms / 1000.0)
            } else {
                0.0
            };
            node.dropped_samples = payload.dropped_samples;
            node.cpu = Some(payload.cpu_peak);
            node.mem_mb = Some(payload.mem_peak_mb);
            node.status = "done".to_string();
            node.push_event("done", None, now_ms());
            node.done = Some(payload);
            node.tx = None;
        }
        self.persist_node(node_id);
        self.emit_snapshot();
        // 从节点提前停止（手动 / 错误率 / SLA）时同步结束整个集群，
        // 避免其他节点继续跑满导致各节点时长与请求量口径不一致
        if stopped && !self.aborting.load(Ordering::SeqCst) {
            let running = self.state.lock().status == "running";
            if running {
                let _ = self.abort(Some(format!("节点「{node_name}」已停止，集群任务随之结束")));
                return;
            }
        }
        // 从节点全部结算且主节点本地已结束时，在这里触发合并落库
        self.maybe_finalize();
    }

    fn on_remote_abort(&self, node_id: &str, reason: Option<String>) {
        let detail = reason
            .clone()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "从节点主动中止".to_string());
        let mut failure: Option<String> = None;
        let running_abort;
        {
            let mut state = self.state.lock();
            let in_setup = matches!(state.status.as_str(), "preparing" | "ready");
            let running = state.status == "running";
            let Some(node) = state.nodes.iter_mut().find(|node| node.id == node_id) else {
                return;
            };
            node.error = Some(detail.clone());
            node.status = "left".to_string();
            node.push_event("left", Some(detail.clone()), now_ms());
            node.tx = None;
            if in_setup {
                failure = Some(format!("节点「{}」中止：{detail}", node.name));
            } else if running {
                state.incomplete = true;
            }
            running_abort = running;
        }
        self.persist_node(node_id);
        if let Some(message) = failure {
            self.fail(message);
        } else if running_abort {
            // 运行期从节点主动中止：同步结束其他节点，避免时长与请求量口径不一致
            let _ = self.abort(Some(format!("节点已主动中止：{detail}")));
        } else {
            self.emit_snapshot();
            self.maybe_finalize();
        }
    }

    fn on_disconnect(&self, node_id: &str, epoch: u64) {
        {
            let mut state = self.state.lock();
            if matches!(state.status.as_str(), "finished" | "failed") {
                return;
            }
            let Some(index) = state.nodes.iter().position(|node| node.id == node_id) else {
                return;
            };
            // 旧连接迟到的断开通知：节点已经重连过，忽略，避免把新连接标回失联
            if state.nodes[index].epoch != epoch {
                return;
            }
            // 待审批节点还没配对：直接移除，避免占用待接受列表
            if state.nodes[index].status == "pending" {
                state.nodes.remove(index);
                drop(state);
                self.emit_snapshot();
                return;
            }
            // 配对阶段掉线的节点从未参与施压：直接移除，避免长期堆积成 lost 列表
            if state.status == "pairing" {
                state.nodes.remove(index);
                drop(state);
                self.emit_snapshot();
                return;
            }
            let in_task = matches!(state.status.as_str(), "preparing" | "ready" | "running");
            let node = &mut state.nodes[index];
            if !node.is_active() {
                return;
            }
            // 公网任务：运行期断线先进入宽限，超时未回才判失联（局域网 grace=0 走原逻辑）
            let grace = if self.relay_id.lock().is_some() {
                self.grace_sec
            } else {
                0
            };
            let was_live = matches!(
                node.status.as_str(),
                "preparing" | "preflight" | "ready" | "running"
            );
            if grace > 0 && in_task && was_live {
                node.status = "reconnecting".to_string();
                node.reconnect_until = Some(now_ms() + grace * 1000);
                node.tx = None;
                node.error = Some(format!("连接断开，{grace} 秒内等待重连"));
                node.push_event(
                    "reconnecting",
                    Some(format!("连接断开，{grace} 秒内等待重连")),
                    now_ms(),
                );
            } else {
                node.status = "lost".to_string();
                node.tx = None;
                node.reconnect_until = None;
                node.error = Some("连接断开".to_string());
                node.push_event("lost", Some("连接断开".to_string()), now_ms());
                if state.status == "running" {
                    state.incomplete = true;
                }
            }
        }
        self.persist_node(node_id);
        self.emit_snapshot();
        self.maybe_finalize();
    }

    async fn prepare(
        &self,
        mode: Option<String>,
        weights: Vec<ClusterNodeWeight>,
    ) -> Result<(), String> {
        let allocations = {
            let mut state = self.state.lock();
            if state.status != "pairing" {
                return Err(match state.status.as_str() {
                    "preparing" => "节点配置已下发，请等待回执".to_string(),
                    "ready" => "节点已全部就绪，可以直接启动".to_string(),
                    _ => "当前任务状态不允许重新准备节点".to_string(),
                });
            }
            // 只统计可参与的从节点：配对阶段掉线 / 被拒后留存的节点不能算数，
            // 否则用户会看到“至少需要加入一个从节点”以外的误导性超时。
            let slaves = state
                .nodes
                .iter()
                .filter(|node| node.role == "slave" && node.is_active())
                .count();
            if slaves == 0 {
                return Err("至少需要加入一个可用从节点后才能准备".to_string());
            }
            let not_paired: Vec<&str> = state
                .nodes
                .iter()
                // 已经掉线 / 被拒绝的节点不再阻塞准备：否则一个节点在配对阶段掉线，
                // 只能关闭整个任务，其他节点已完成的时钟对齐全部作废
                .filter(|node| {
                    node.role == "slave" && node.is_active() && node.status != "pairReady"
                })
                .map(|node| node.name.as_str())
                .collect();
            if !not_paired.is_empty() {
                return Err(format!(
                    "以下节点尚未完成时钟对齐：{}",
                    not_paired.join("、")
                ));
            }
            // 能力感知默认权重：主节点用本机预算，从节点用上报预算；
            // 显式传入权重时以用户为准（custom）。
            let master_participates = state.master_participates;
            let participants: Vec<(String, f64)> = state
                .nodes
                .iter()
                // 掉线 / 被拒绝的节点不参与分配，避免把并发分给已经收不到任务的机器
                .filter(|node| {
                    (node.role == "master" && master_participates)
                        || (node.role != "master" && node.is_active())
                })
                .map(|node| {
                    let default = if node.role == "master" {
                        self.budget as f64
                    } else {
                        node.capacity
                            .as_ref()
                            .map(|capacity| capacity.machine_limit as f64)
                            .filter(|value| *value > 0.0)
                            .unwrap_or(512.0)
                    };
                    (node.id.clone(), default)
                })
                .collect();
            // 显式模式优先；旧前端未传时按是否携带权重推断
            let requested = weights;
            let mode = normalize_allocation_mode(mode.as_deref(), !requested.is_empty())?;
            *self.allocation_mode.lock() = mode.to_string();
            let weights = resolve_weights(&participants, &requested, mode)?;
            // 每节点硬上限：主节点预算 / 从节点上报预算
            let caps: Vec<(String, u32)> = state
                .nodes
                .iter()
                .filter(|node| {
                    (node.role == "master" && master_participates)
                        || (node.role != "master" && node.is_active())
                })
                .map(|node| {
                    let cap = if node.role == "master" {
                        self.budget
                    } else {
                        node.capacity
                            .as_ref()
                            .map(|capacity| capacity.machine_limit)
                            .filter(|value| *value > 0)
                            .unwrap_or(u32::MAX / 4)
                    };
                    (node.id.clone(), cap)
                })
                .collect();
            // 每节点 min/max：custom 由用户填写，其余模式为 1..本机预算
            let limits: Vec<(String, u32, u32)> = state
                .nodes
                .iter()
                .filter(|node| {
                    (node.role == "master" && master_participates)
                        || (node.role != "master" && node.is_active())
                })
                .map(|node| {
                    let cap = caps
                        .iter()
                        .find(|(id, _)| id == &node.id)
                        .map(|(_, cap)| *cap)
                        .unwrap_or(u32::MAX);
                    let requested = requested.iter().find(|item| item.node_id == node.id);
                    let min = requested
                        .and_then(|item| item.min_concurrent)
                        .unwrap_or(1)
                        .max(1);
                    let max = requested
                        .and_then(|item| item.max_concurrent)
                        .unwrap_or(cap)
                        .min(cap);
                    (node.id.clone(), min, max)
                })
                .collect();
            let allocations = allocate_concurrency_capped(
                self.total_concurrent.load(Ordering::Relaxed),
                &participants,
                &weights,
                &caps,
                &limits,
            )?;
            let mut vu_cursor = 0u32;
            for node in &mut state.nodes {
                if let Some((_, weight)) = weights.iter().find(|(id, _)| id == &node.id) {
                    node.weight = *weight;
                }
                let Some((_, concurrent)) = allocations.iter().find(|(id, _)| id == &node.id)
                else {
                    // 非参与者（配对阶段掉线 / 被拒）保持原状态：它们不会收到 Prepare，
                    // 若在这里改回 preparing，setup_ready 会永远等不到 ready。
                    node.concurrent = 0;
                    node.quota = 0;
                    node.vu_start = 0;
                    node.vu_count = 0;
                    if node.role == "master" {
                        // 主控仅调度：不参与分配，但快照仍按就绪展示
                        node.status = "ready".to_string();
                    }
                    continue;
                };
                node.concurrent = *concurrent;
                node.quota = caps
                    .iter()
                    .find(|(id, _)| id == &node.id)
                    .map(|(_, cap)| *cap)
                    .unwrap_or(0);
                node.vu_start = vu_cursor;
                node.vu_count = *concurrent;
                vu_cursor = vu_cursor.saturating_add(*concurrent);
                node.prepare_ok = None;
                node.preflight_ok = None;
                node.error = None;
                node.missing_vars.clear();
                node.pool_slice_bytes = None;
                node.pool_chunks_sent = 0;
                node.pool_chunks_total = 0;
                if node.role == "master" {
                    node.status = "ready".to_string();
                } else {
                    node.status = "preparing".to_string();
                    node.push_event("preparing", None, now_ms());
                }
            }
            state.status = "preparing".to_string();
            allocations
        };

        // 主节点本地引擎与从节点同一时点准备：环境缺失、变量未解析等问题在启动前暴露
        let master_concurrent = allocations
            .iter()
            .find(|(id, _)| id == "master")
            .map(|(_, concurrent)| *concurrent)
            .unwrap_or(1);
        // 主节点本地引擎也按从节点同一规则切片：per_request / random 若不切片，
        // 主节点会轮全量条目，与从节点分片重叠，同一条目被多台机器同时使用
        // 参与者紧凑序号：池切片只按真正参与施压的节点编号。
        // 之前用「全局下标 + 活跃节点总数」：配对期掉线/被拒的节点会占号，
        // 主控仅调度时主节点又占掉 0 号，导致分片重复或整段池数据无人使用。
        let (master_index, node_count, total_vus, node_view) = {
            let state = self.state.lock();
            if !state.nodes.iter().any(|node| node.role == "master") {
                let message = "集群会话缺少主节点".to_string();
                drop(state);
                self.fail(message.clone());
                return Err(message);
            }
            let master_participates = state.master_participates;
            let mut participants: Vec<&NodeState> = state
                .nodes
                .iter()
                .filter(|node| {
                    (node.role == "master" && master_participates)
                        || (node.role == "slave" && node.is_active())
                })
                .collect();
            // 主节点固定排 0：本地引擎按 0 号切片，与从节点保持一致
            participants.sort_by_key(|node| usize::from(node.role != "master"));
            let node_count = participants.len();
            let total_vus = state.nodes.iter().map(|node| node.concurrent).sum::<u32>();
            let view: HashMap<String, PrepareNodeView> = participants
                .iter()
                .enumerate()
                .map(|(index, node)| {
                    (
                        node.id.clone(),
                        PrepareNodeView {
                            index,
                            name: node.name.clone(),
                            role: node.role.clone(),
                            vu_start: node.vu_start,
                            vu_count: node.vu_count,
                            pool_crypto: node.pool_crypto,
                            peer_public_key: node.peer_public_key,
                        },
                    )
                })
                .collect();
            (0usize, node_count, total_vus, view)
        };
        // 池数据只读一次，所有节点切片复用；Cookie 也在这里取一次
        let pool_sources = match self.load_pool_sources() {
            Ok(sources) => sources,
            Err(message) => {
                self.fail(message.clone());
                return Err(message);
            }
        };
        let cookie_headers = self.cookie_headers_for_prepare();
        // 借用设备安全闸门：敏感环境变量 / Cookie / 数据池默认禁止下发到 borrowed 节点
        let borrowed_nodes: Vec<String> = {
            let state = self.state.lock();
            state
                .nodes
                .iter()
                .filter(|node| {
                    node.role == "slave"
                        && node.is_active()
                        && node
                            .facts
                            .as_ref()
                            .map(|facts| facts.trust_level.trim() == "borrowed")
                            .unwrap_or(false)
                })
                .map(|node| node.name.clone())
                .collect()
        };
        if !borrowed_nodes.is_empty()
            && !self.local_config.allow_borrowed_sensitive.unwrap_or(false)
        {
            let has_sensitive = !self.local_config.pool_bindings.is_empty()
                || self.env_bundle_plain(&cookie_headers).is_some()
                || !cookie_headers.is_empty();
            if has_sensitive {
                let message = format!(
                    "E_BORROWED_SENSITIVE: 任务包含敏感环境变量 / Cookie / 数据池，不能下发到借用设备（{}）；请改用自有设备，或在任务中显式允许借用设备接收敏感数据",
                    borrowed_nodes.join("、")
                );
                self.fail(message.clone());
                return Err(message);
            }
        }
        // 主控仅调度：不初始化本地引擎，避免把主节点算进并发与报告
        let master_participates = self.state.lock().master_participates;
        if master_participates {
            if let Err(message) = self.prepare_local_engine(
                master_concurrent,
                master_index,
                node_count,
                total_vus,
                &pool_sources,
            ) {
                self.fail(message.clone());
                return Err(message);
            }
        }

        let weight_map: HashMap<String, f64> = {
            let state = self.state.lock();
            state
                .nodes
                .iter()
                .map(|node| (node.id.clone(), node.weight))
                .collect()
        };
        if let Err(error) = update_weights(&self.db, self.job_id, &weight_map) {
            log::warn!("记录节点权重失败：{error}");
        }
        self.set_job_status("preparing", None, false, false);

        // 自定义列能力校验：列出全部不支持的从节点，给出升级或降级绑定方式两种处置
        let needs_columns = self
            .local_config
            .pool_bindings
            .iter()
            .any(|binding| !binding.column.trim().is_empty());
        if needs_columns {
            let legacy: Vec<String> = {
                let state = self.state.lock();
                state
                    .nodes
                    .iter()
                    .filter(|node| node.role == "slave" && node.is_active() && !node.pool_columns)
                    .map(|node| node.name.clone())
                    .collect()
            };
            if !legacy.is_empty() {
                let message = format!(
                    "从节点 {} 版本较低，不支持数据池自定义列或自动注入。请升级后重新加入；\
或把池绑定改为「取 value 列」的旧式绑定后重试",
                    legacy.join("、")
                );
                self.fail(message.clone());
                return Err(message);
            }
        }

        // 节点快照：锁内只复制字段。池切片序列化（最高 16MB）、环境包查库解密与加密
        // 全部放到锁外，避免 16 节点时把采样 / 心跳 / 快照刷新一起卡住
        let (slice_node_count, slice_total_vus) = (node_count, total_vus);
        if !self.local_config.pool_bindings.is_empty() {
            let ranges: Vec<(u32, u32)> = node_view
                .values()
                .filter(|node| node.vu_count > 0)
                .map(|node| (node.vu_start, node.vu_start.saturating_add(node.vu_count)))
                .collect();
            if let Err(message) = validate_vu_ranges(&ranges, slice_total_vus) {
                self.fail(message.clone());
                return Err(message);
            }
        }
        // 环境包明文与具体节点无关：查库 / secret 解析只做一次，各节点复用
        let env_plain = self.env_bundle_plain(&cookie_headers);
        // 在途配置预算：已下发但未回执的池切片字节数。单节点切片最高 16MB，
        // 加密后 base64 再膨胀 1/3，多个节点一次性排队仍会吃掉大量内存。
        let mut inflight: HashMap<String, u64> = HashMap::new();
        let mut pending_bytes: u64 = 0;
        let prep_deadline = Instant::now() + SETUP_TIMEOUT;
        for (node_id, concurrent) in &allocations {
            let Some(node) = node_view.get(node_id) else {
                continue;
            };
            if node.role == "master" {
                continue;
            }
            let pool_check: Result<(Vec<PoolSlice>, u64), String> =
                if self.local_config.pool_bindings.is_empty() {
                    Ok((Vec::new(), 0))
                } else {
                    self.pool_slices_for(
                        &PoolSliceRequest {
                            node_index: node.index,
                            node_name: &node.name,
                            vu_start: node.vu_start,
                            vu_count: node.vu_count,
                            node_count: slice_node_count,
                            total_vus: slice_total_vus,
                        },
                        &pool_sources,
                    )
                };
            let env_bundle = node
                .peer_public_key
                .zip(env_plain.as_ref())
                .and_then(|(peer, plain)| self.env_bundle_for(peer, plain));
            // 池切片含 token / 账号明文：新版本从节点走会话密钥加密
            let peer_pool = if node.pool_crypto {
                node.peer_public_key
            } else {
                None
            };
            let (pool_slices, slice_bytes) = match pool_check {
                Ok(item) => item,
                Err(message) => {
                    self.fail(message.clone());
                    return Err(message);
                }
            };
            {
                let mut state = self.state.lock();
                // 视图里的 index 是参与者紧凑序号，不能再当 nodes 数组下标用
                if let Some(slot) = state.nodes.iter_mut().find(|item| item.id == *node_id) {
                    slot.pool_slice_bytes = Some(slice_bytes);
                }
            }
            // 池切片含 token / 账号明文：v4 起只走会话密钥加密 + 分块，
            // 不支持加密的节点直接失败，避免明文大包既泄露又绕过单帧预算
            let pool_bundle = if pool_slices.is_empty() {
                None
            } else {
                let Some(peer) = peer_pool else {
                    let message = format!(
                        "从节点未启用池加密（协议 v4 要求），无法下发池数据：{node_id}，请升级从节点"
                    );
                    self.fail(message.clone());
                    return Err(message);
                };
                match self.pool_bundle_for(peer, &pool_slices) {
                    Ok(bundle) => Some(bundle),
                    Err(message) => {
                        self.fail(message.clone());
                        return Err(message);
                    }
                }
            };
            // 在途预算：加密切片按 base64 膨胀 1/3 估算；超出后等已下发节点回执释放名额，
            // 总等待时间由 prep_deadline 兜底，节点迟迟不回执时继续下发而不是把任务卡死。
            let inflight_bytes = if pool_bundle.is_some() {
                slice_bytes + slice_bytes / 3
            } else {
                slice_bytes
            };
            while inflight_bytes > 0
                && pending_bytes.saturating_add(inflight_bytes) > PREPARE_INFLIGHT_BYTES
            {
                if Instant::now() >= prep_deadline {
                    log::warn!(
                        "准备阶段在途配置超过 {} MB 且等待超时，继续下发剩余节点",
                        PREPARE_INFLIGHT_BYTES / (1024 * 1024)
                    );
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                let waiting: HashSet<String> = {
                    let state = self.state.lock();
                    state
                        .nodes
                        .iter()
                        .filter(|node| node.is_active() && node.prepare_ok.is_none())
                        .map(|node| node.id.clone())
                        .collect()
                };
                inflight.retain(|id, _| waiting.contains(id));
                pending_bytes = inflight.values().copied().sum();
            }
            // 池数据体积随条目增长：prepare 只带元信息（nonce / digest / 块数），
            // 密文拆成若干块紧随其后下发，避免单帧把从节点内存顶到上限
            let (pool_bundle, pool_chunks, pool_data) = match pool_bundle {
                Some(mut bundle) => {
                    let data = std::mem::take(&mut bundle.payload);
                    let chunks = data.len().div_ceil(PREPARE_CHUNK_BYTES) as u32;
                    (Some(bundle), chunks, data)
                }
                None => (None, 0, String::new()),
            };
            let payload = PreparePayload {
                job_id: self.job_id,
                plan_name: self.plan_name.clone(),
                config: self.config.clone(),
                env_name: self.env_name.clone(),
                var_policy: astroman_proto::util::normalize_var_policy(
                    self.local_config.var_policy.as_deref(),
                )
                .to_string(),
                required_vars: self.required_vars.clone(),
                concurrent: *concurrent,
                total_concurrent: self.total_concurrent.load(Ordering::Relaxed),
                env_bundle,
                vu_start: node.vu_start,
                vu_count: node.vu_count,
                pool_bundle,
                pool_chunks,
            };
            if !self.send(node_id, ClusterMessage::Prepare(payload)) {
                self.fail(format!("节点连接已断开，无法下发配置：{node_id}"));
                return Err("节点连接已断开，无法下发配置".to_string());
            }
            // 分块必须背压发送：队列只有 64 个槽位，一块一块等写任务消费
            if let Err(error) = self.send_pool_chunks(node_id, &pool_data).await {
                self.fail(error.clone());
                return Err(error);
            }
            inflight.insert(node_id.clone(), inflight_bytes);
            pending_bytes = pending_bytes.saturating_add(inflight_bytes);
        }
        self.emit_snapshot();

        let deadline = Instant::now() + SETUP_TIMEOUT;
        loop {
            let (status, message, waiting) = {
                let state = self.state.lock();
                let waiting: Vec<String> = state
                    .nodes
                    .iter()
                    .filter(|node| {
                        node.role == "slave"
                            && !matches!(
                                node.status.as_str(),
                                "ready" | "lost" | "left" | "rejected"
                            )
                    })
                    .map(|node| node.name.clone())
                    .collect();
                (state.status.clone(), state.message.clone(), waiting)
            };
            match status.as_str() {
                "ready" => return Ok(()),
                "failed" | "finished" => {
                    return Err(message.unwrap_or_else(|| "节点准备失败".to_string()))
                }
                _ => {}
            }
            // 没有 ready 节点却已没有等待项：节点都在准备阶段失联，立即失败而不是空转到 15s
            if waiting.is_empty() {
                let detail = "节点在准备阶段失联，启动已取消".to_string();
                self.fail(detail.clone());
                return Err(detail);
            }
            if Instant::now() >= deadline {
                let detail = if waiting.is_empty() {
                    "等待节点回执超时".to_string()
                } else {
                    format!("等待节点回执超时：{}", waiting.join("、"))
                };
                self.fail(detail.clone());
                return Err(detail);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn launch(self: &Arc<Self>) -> Result<(), String> {
        // 主控仅调度：没有本地引擎，不能要求本地准备完成
        let master_participates = self.state.lock().master_participates;
        if master_participates && self.local_prepared.lock().is_none() {
            return Err("主节点本地压测尚未准备完成，请重新下发配置".to_string());
        }
        let at_ms = now_ms() + START_LEAD_MS;
        {
            let mut state = self.state.lock();
            if state.status != "ready" {
                return Err(match state.status.as_str() {
                    "pairing" => "请先配对从节点并下发配置".to_string(),
                    "preparing" => "节点仍在准备中，请等待全部就绪".to_string(),
                    "running" => "任务已经在运行".to_string(),
                    _ => "当前任务状态不允许启动".to_string(),
                });
            }
            state.status = "running".to_string();
            state.start_at_ms = Some(at_ms);
            // 每节点带上自己的时钟偏移：从节点按本机时间换算起跑时刻
            let mut senders: Vec<(mpsc::Sender<ClusterMessage>, f64)> = Vec::new();
            let mut dropped: Vec<String> = Vec::new();
            for node in state.nodes.iter_mut() {
                if node.role != "slave" {
                    continue;
                }
                if node.status != "ready" {
                    // 已分配到并发却没就绪：不能静默跳过，必须让用户看到降级结果
                    if node.participates() {
                        dropped.push(node.name.clone());
                        if node.status != "rejected" {
                            // 启动时仍未就绪的节点不再接受迟到 resume
                            node.status = "lost".to_string();
                            node.reconnect_until = None;
                        }
                        node.error = Some("启动前失联，未参与本轮施压".to_string());
                        node.push_event(
                            "lost",
                            Some("启动前失联，未参与本轮施压".to_string()),
                            at_ms,
                        );
                    }
                    continue;
                }
                node.status = "running".to_string();
                node.push_event("running", None, at_ms);
                if let Some(tx) = node.tx.clone() {
                    senders.push((tx, node.clock_offset_ms.unwrap_or(0.0)));
                }
            }
            if !dropped.is_empty() {
                let detail = format!(
                    "{} 个节点在启动前失联，已按剩余节点启动：{}",
                    dropped.len(),
                    dropped.join("、")
                );
                log::warn!("{detail}");
                state.message = Some(detail);
            }
            for (tx, offset_ms) in senders {
                let _ = try_send(
                    &tx,
                    ClusterMessage::Start(StartPayload { at_ms, offset_ms }),
                );
            }
            if let Some(master) = state.nodes.iter_mut().find(|node| node.role == "master") {
                master.status = "running".to_string();
            }
        }
        if let Err(error) = update_job_start(&self.db, self.job_id, at_ms) {
            log::warn!("记录集群任务起跑时间失败：{error}");
        }
        // 主节点自己也施压：与从节点同一 atMs 起跑，采样通过 sink 进入合并
        if let Some(prepared) = self.local_prepared.lock().take() {
            let watch = self.local_watch.lock().clone();
            let session = Arc::clone(self);
            crate::spawn_task(async move {
                session.run_local(prepared, at_ms, watch).await;
            });
        }
        self.emit_snapshot();
        Ok(())
    }

    /// 主节点本地引擎：每秒采样并入主节点节点状态，结束后结算报告
    async fn run_local(
        self: Arc<Self>,
        prepared: PreparedStress,
        at_ms: i64,
        watch: Option<Arc<AtomicBool>>,
    ) {
        let session = Arc::clone(&self);
        let sink: EngineSampleSink = Arc::new(move |sample| {
            session.on_sample("master", sample);
        });
        let outcome = run_engine(
            prepared,
            0,
            None,
            watch.as_ref(),
            EngineOptions {
                start_at_ms: Some(at_ms),
                sink: Some(sink),
            },
        )
        .await;
        self.on_local_done(outcome);
    }

    /// 主节点环境变量（解密后的明文只用于本次下发，不落盘）
    fn master_env(&self) -> Option<(HashMap<String, String>, std::collections::HashSet<String>)> {
        let conn = self.db.get().ok()?;
        let env_id = match self.local_config.env_id {
            Some(id) => Some(id),
            None => {
                let name = self.env_name.as_deref()?.trim();
                if name.is_empty() {
                    return None;
                }
                conn.query_row(
                    "SELECT id FROM environments WHERE name = ?1
                     ORDER BY is_active DESC, id ASC LIMIT 1",
                    params![name],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .ok()
                .flatten()
            }
        }?;
        astroman_engine::vars::load_vars_with_secrets(&conn, env_id).ok()
    }

    /// 变量体检：只读汇总每个变量的来源、主节点是否有值和各从节点状态。
    /// 不返回任何变量值，也不触发下发。
    fn var_audit(&self) -> super::protocol::VarAuditReport {
        use super::protocol::{VarAuditItem, VarAuditNode};

        let texts = astroman_proto::util::config_texts(&self.local_config);
        let classified =
            astroman_proto::util::required_vars_in_texts(texts.iter().map(String::as_str));
        let master_env = self.master_env();
        let os_allow = self
            .app
            .try_state()
            .map(|state| state.stress_os_env_allow())
            .unwrap_or_default();
        let var_policy =
            astroman_proto::util::normalize_var_policy(self.local_config.var_policy.as_deref())
                .to_string();
        // 池绑定注入的变量名：`*` 展开为池列名，指定列绑定取 target。
        // 体检必须把它们从「环境变量缺失」里排除，否则 {{token}} 会被误报。
        let mut pool_targets: HashMap<String, String> = HashMap::new();
        // 池是否可用：存在且至少有一个启用条目，否则即使绑定了也注入不了值
        let mut pool_ready: HashMap<String, (bool, usize)> = HashMap::new();
        if let Ok(conn) = self.db.get() {
            for binding in &self.local_config.pool_bindings {
                let pool = binding.pool.trim();
                if pool.is_empty() {
                    continue;
                }
                pool_ready
                    .entry(pool.to_string())
                    .or_insert_with(|| pool_availability(&conn, pool));
                if binding.column.trim() == "*" {
                    for column in
                        astroman_proto::pool::pool_columns(&conn, pool).unwrap_or_default()
                    {
                        pool_targets
                            .entry(column)
                            .or_insert_with(|| pool.to_string());
                    }
                } else if !binding.target.trim().is_empty() {
                    pool_targets
                        .entry(binding.target.trim().to_string())
                        .or_insert_with(|| pool.to_string());
                }
            }
        }

        let state = self.state.lock();
        let nodes: Vec<VarAuditNode> = state
            .nodes
            .iter()
            .filter(|node| node.role == "slave")
            .map(|node| VarAuditNode {
                id: node.id.clone(),
                name: node.name.clone(),
                addr: node.addr.clone(),
                status: node.status.clone(),
            })
            .collect();

        let probe_state = |names: &[String]| {
            let mut map = HashMap::new();
            for node in state.nodes.iter().filter(|node| node.role == "slave") {
                map.insert(node.id.clone(), var_node_state(node, names));
            }
            map
        };

        // 池注入的变量独立成行：不再按环境变量判缺失，并顺带暴露池为空 / 不存在
        let make_pool_item = |name: &String| -> Option<VarAuditItem> {
            let pool = pool_targets.get(name)?.clone();
            let binding = self.local_config.pool_bindings.iter().find(|binding| {
                binding.pool.trim() == pool
                    && (binding.column.trim() == "*" || binding.target.trim() == name.as_str())
            });
            let mode = match binding.map(|binding| binding.mode.as_str()).unwrap_or("") {
                "per_vu" => "每 VU 固定",
                "per_request" => "逐请求轮换",
                "random" => "随机",
                _ => "默认策略",
            };
            let refresh = binding
                .filter(|binding| binding.refresh_on_401)
                .map(|_| "，401 时自动切换")
                .unwrap_or("");
            let (exists, count) = pool_ready.get(&pool).copied().unwrap_or((true, 0));
            let ready = exists && count > 0;
            let message = if !exists {
                format!("池「{pool}」不存在，运行期无法注入")
            } else if count == 0 {
                format!("池「{pool}」没有启用条目，运行时会因池为空失败")
            } else {
                format!("由池「{pool}」按{mode}注入{refresh}（可用条目 {count} 条）")
            };
            Some(VarAuditItem {
                name: name.clone(),
                kind: "pool".to_string(),
                master_has_value: ready,
                source: if ready { "pool" } else { "none" }.to_string(),
                message: Some(message),
                node_states: probe_state(std::slice::from_ref(name)),
            })
        };

        let mut items: Vec<VarAuditItem> = Vec::new();
        let mut seen: Vec<String> = Vec::new();

        for name in &classified.user {
            if seen.contains(name) {
                continue;
            }
            seen.push(name.clone());
            if let Some(item) = make_pool_item(name) {
                items.push(item);
                continue;
            }
            let has = master_env
                .as_ref()
                .map(|(vars, _)| vars.contains_key(name))
                .unwrap_or(false);
            let missing_message = if var_policy == "local_wins" {
                "主节点环境没有；将从节点本机同名变量补齐，本机也没有才会拦截".to_string()
            } else {
                "主节点环境里没有这个变量；从节点会按缺失拦截".to_string()
            };
            items.push(VarAuditItem {
                name: name.clone(),
                kind: "user".to_string(),
                master_has_value: has,
                source: if has { "env" } else { "none" }.to_string(),
                message: if has { None } else { Some(missing_message) },
                node_states: probe_state(std::slice::from_ref(name)),
            });
        }

        for name in &classified.secret {
            if seen.contains(name) {
                continue;
            }
            seen.push(name.clone());
            // {{secret:token}} 也可能由池注入，不能因为不在环境里就报缺失
            if let Some(item) = make_pool_item(name) {
                items.push(item);
                continue;
            }
            let has = master_env
                .as_ref()
                .map(|(vars, _)| vars.contains_key(name))
                .unwrap_or(false);
            items.push(VarAuditItem {
                name: name.clone(),
                kind: "secret".to_string(),
                master_has_value: has,
                source: if has { "env" } else { "none" }.to_string(),
                message: Some(if has {
                    "值通过加密环境包下发，报告与日志不会出现明文".to_string()
                } else {
                    "主节点环境里没有这个 secret；从节点会按缺失拦截".to_string()
                }),
                node_states: probe_state(std::slice::from_ref(name)),
            });
        }

        for name in &classified.os {
            let allowed = astroman_proto::util::os_var_allowed(&os_allow, name);
            items.push(VarAuditItem {
                name: name.clone(),
                kind: "os".to_string(),
                master_has_value: allowed && std::env::var(name).is_ok(),
                source: "os".to_string(),
                message: Some(if allowed {
                    "由各节点读取本机环境变量".to_string()
                } else {
                    "未加入 OS 变量白名单（设置 → 压测 → OS 变量），各节点会按缺失拦截".to_string()
                }),
                node_states: probe_state(&[format!("os:{name}")]),
            });
        }

        for name in &classified.pools {
            if seen.contains(name) {
                continue;
            }
            seen.push(name.clone());
            // {{pool:x}} 的 x 是被注入的变量名：先按列名 / target 找绑定
            if let Some(item) = make_pool_item(name) {
                items.push(item);
                continue;
            }
            items.push(VarAuditItem {
                name: name.clone(),
                kind: "pool".to_string(),
                master_has_value: false,
                source: "none".to_string(),
                message: Some("未绑定数据池，运行时会按缺少变量处理".to_string()),
                node_states: probe_state(std::slice::from_ref(name)),
            });
        }

        let (env_var_count, secret_count) = master_env
            .as_ref()
            .map(|(vars, secrets)| (vars.len() as u32, secrets.len() as u32))
            .unwrap_or((0, 0));

        super::protocol::VarAuditReport {
            job_id: self.job_id,
            env_name: self.env_name.clone(),
            var_policy: astroman_proto::util::normalize_var_policy(
                self.local_config.var_policy.as_deref(),
            )
            .to_string(),
            env_var_count,
            secret_count,
            nodes,
            items,
        }
    }

    /// 报告配置快照追加环境元信息（名称、摘要、变量数、secret 数、策略），不记录变量值
    ///
    /// 摘要只覆盖实际下发给从节点的那部分变量，和 EnvBundle 保持一致。
    fn decorate_env_snapshot(&self, merged: &mut merge::MergedReport) {
        let Some((vars, secrets)) = self.master_env() else {
            return;
        };
        let required: std::collections::HashSet<&str> =
            self.required_vars.iter().map(String::as_str).collect();
        let mut pairs: Vec<(&String, &String)> = vars
            .iter()
            .filter(|(key, _)| required.contains(key.as_str()))
            .collect();
        pairs.sort_by(|left, right| left.0.cmp(right.0));
        let var_count = pairs
            .iter()
            .filter(|(key, _)| !secrets.contains(*key))
            .count();
        let secret_count = pairs.len() - var_count;
        let mut canonical = String::new();
        for (key, value) in pairs {
            let kind = if secrets.contains(key) {
                "secret"
            } else {
                "var"
            };
            canonical.push_str(kind);
            canonical.push(':');
            canonical.push_str(key);
            canonical.push('=');
            canonical.push_str(value);
            canonical.push('\n');
        }
        let Ok(mut config) = serde_json::from_str::<serde_json::Value>(&merged.config_snapshot)
        else {
            return;
        };
        let Some(object) = config.as_object_mut() else {
            return;
        };
        object.insert(
            "envInfo".to_string(),
            serde_json::json!({
                "name": self.env_name,
                "bundleDigest": super::env_bundle::keyed_digest_hex(
                    &self.env_digest_key,
                    canonical.as_bytes(),
                ),
                "varCount": var_count,
                "secretCount": secret_count,
                "policy": astroman_proto::util::normalize_var_policy(
                    self.local_config.var_policy.as_deref()
                ),
            }),
        );
        merged.config_snapshot = config.to_string();
    }

    /// 构建本次下发的环境包明文（变量 / 密钥 / Cookie），与具体节点无关
    ///
    /// 只包含本次压测实际引用的变量与密钥，避免把整份环境（含无关 secret）
    /// 扩散到每台从节点。prepare 时算一次，各节点的加密包复用同一份明文。
    fn env_bundle_plain(&self, cookie_headers: &[String]) -> Option<(Vec<u8>, Vec<String>)> {
        let (all_vars, all_secrets) = self.master_env().unwrap_or_default();
        let required: std::collections::HashSet<&str> =
            self.required_vars.iter().map(String::as_str).collect();
        let mut plain_vars = serde_json::Map::new();
        let mut plain_secrets = serde_json::Map::new();
        let mut secret_names: Vec<String> = Vec::new();
        for (key, value) in &all_vars {
            // 未被本次配置引用的变量不下发
            if !required.contains(key.as_str()) {
                continue;
            }
            if all_secrets.contains(key) {
                secret_names.push(key.clone());
                plain_secrets.insert(key.clone(), serde_json::Value::String(value.clone()));
            } else {
                plain_vars.insert(key.clone(), serde_json::Value::String(value.clone()));
            }
        }
        if plain_vars.is_empty() && plain_secrets.is_empty() && cookie_headers.is_empty() {
            return None;
        }
        let plaintext = serde_json::to_vec(&serde_json::json!({
            "vars": plain_vars,
            "secrets": plain_secrets,
            "cookies": cookie_headers,
        }))
        .ok()?;
        Some((plaintext, secret_names))
    }

    /// 用会话密钥把环境包明文加密给指定从节点；没有公钥时返回 None（退回旧流程）
    fn env_bundle_for(
        &self,
        peer: [u8; 32],
        plain: &(Vec<u8>, Vec<String>),
    ) -> Option<super::protocol::EnvBundle> {
        let (nonce, payload, digest) =
            super::env_bundle::encrypt_bundle(&self.x25519_secret, &peer, &plain.0).ok()?;
        Some(super::protocol::EnvBundle {
            version: super::protocol::ENV_BUNDLE_VERSION,
            env_name: self.env_name.clone(),
            nonce,
            payload,
            digest,
            secret_names: plain.1.clone(),
        })
    }

    /// 主节点本机 Cookie（按生效接口顺序）
    ///
    /// 集群下随环境包加密下发给各从节点：依赖 Cookie 登录态的接口不会因为
    /// 从节点本机没有登录记录而全部 401。没有 Cookie 时返回空表，退回旧行为。
    fn cookie_headers_for_prepare(&self) -> Vec<String> {
        let config = &self.local_config;
        if !config.cookie_enabled.unwrap_or(true) {
            return Vec::new();
        }
        let vars = master_refresh_vars(&self.db, config, self.env_name.as_deref());
        let Ok(conn) = self.db.get() else {
            return Vec::new();
        };
        let mut headers: Vec<String> = Vec::new();
        let mut any = false;
        for def in astroman_engine::stress::effective_requests(config) {
            let raw = astroman_proto::util::render(def.url.trim(), &vars);
            let raw = raw.trim();
            if raw.is_empty() || raw.contains("{{") {
                headers.push(String::new());
                continue;
            }
            let full = if raw.contains("://") {
                raw.to_string()
            } else {
                format!("http://{raw}")
            };
            let Ok(url) = reqwest::Url::parse(&full) else {
                headers.push(String::new());
                continue;
            };
            let header = astroman_engine::cookies::cookies_for_url(&conn, &url).join("; ");
            if !header.is_empty() {
                any = true;
            }
            headers.push(header);
        }
        if any {
            headers
        } else {
            Vec::new()
        }
    }

    /// 为指定从节点加密池切片
    ///
    /// 池条目含 token / 账号明文，和 EnvBundle 复用同一套会话密钥；
    /// 加密失败直接中止准备，绝不退回明文下发。
    fn pool_bundle_for(
        &self,
        peer: [u8; 32],
        slices: &[PoolSlice],
    ) -> Result<super::protocol::EnvBundle, String> {
        let plaintext = serde_json::to_vec(&serde_json::json!({ "pools": slices }))
            .map_err(|error| format!("池切片序列化失败：{error}"))?;
        let (nonce, payload, digest) =
            super::env_bundle::encrypt_bundle(&self.x25519_secret, &peer, &plaintext)?;
        Ok(super::protocol::EnvBundle {
            version: super::protocol::ENV_BUNDLE_VERSION,
            env_name: self.env_name.clone(),
            nonce,
            payload,
            digest,
            secret_names: Vec::new(),
        })
    }

    /// 准备阶段一次性读取所有池数据，供各节点切片复用
    ///
    /// 之前每个节点都重新读库、解析 JSON、读列定义，节点多 + 大池时 CPU 很高；
    /// 这里只加载一次，切片时按需拷贝。
    fn load_pool_sources(&self) -> Result<HashMap<String, PoolSource>, String> {
        use astroman_proto::pool::{E_POOL_BINDING_INVALID, E_POOL_EMPTY};
        let bindings = &self.local_config.pool_bindings;
        if bindings.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .get()
            .map_err(|error| format!("{E_POOL_BINDING_INVALID}: 读取本机池失败：{error}"))?;
        let mut sources: HashMap<String, PoolSource> = HashMap::new();
        for binding in bindings {
            let name = binding.pool.trim();
            if name.is_empty() || sources.contains_key(name) {
                continue;
            }
            let items = astroman_proto::pool::load_items(&conn, name)?;
            if items.is_empty() {
                return Err(format!("{E_POOL_EMPTY}: 池「{name}」没有可用条目"));
            }
            let columns = astroman_proto::pool::pool_columns(&conn, name)?;
            let kind = astroman_proto::pool::pool_kind(&conn, name);
            let refresh = astroman_proto::pool::pool_refresh_configs(&conn, &[name.to_string()])?
                .remove(name);
            sources.insert(
                name.to_string(),
                PoolSource {
                    items,
                    columns,
                    kind,
                    refresh,
                },
            );
        }
        Ok(sources)
    }

    /// 为指定从节点切出池数据
    ///
    /// 按池去重：同一池的多个绑定共用一份条目，只生成一个切片；
    /// - `per_vu`：条目数 ≥ 总 VU 时按全局 VU 区间切连续窗口；不足时只下发本节点
    ///   实际会用到的窗口（长度 = min(本节点并发, 条目数)），按全局 VU 取模保持身份；
    /// - `per_request` / `random`：按节点序号做分片，避免跨机重复。
    fn pool_slices_for(
        &self,
        request: &PoolSliceRequest<'_>,
        sources: &HashMap<String, PoolSource>,
    ) -> Result<(Vec<PoolSlice>, u64), String> {
        use astroman_engine::stress::binding_mode;
        use astroman_proto::pool::{E_POOL_BINDING_INVALID, E_POOL_SHARD_EMPTY};
        let bindings = &self.local_config.pool_bindings;
        if bindings.is_empty() {
            return Ok((Vec::new(), 0));
        }
        // 按池去重：同一池的多个绑定只能有一份切片
        let mut pools: Vec<(&str, Vec<&astroman_proto::models::PoolBinding>)> = Vec::new();
        for binding in bindings {
            let name = binding.pool.trim();
            // target 为空仅在 column == "*" 时允许
            if name.is_empty() || (binding.target.trim().is_empty() && binding.column.trim() != "*")
            {
                return Err(format!(
                    "{E_POOL_BINDING_INVALID}: 池绑定缺少池名或目标变量"
                ));
            }
            if let Some((_, group)) = pools.iter_mut().find(|(pool, _)| *pool == name) {
                group.push(binding);
            } else {
                pools.push((name, vec![binding]));
            }
        }
        let mut slices = Vec::with_capacity(pools.len());
        for (name, group) in pools {
            // 同池多个绑定的轮换模式必须一致
            let mode = binding_mode(group[0]);
            if group.iter().any(|binding| binding_mode(binding) != mode) {
                return Err(format!(
                    "{E_POOL_BINDING_INVALID}: 池「{name}」的多条绑定轮换模式必须一致"
                ));
            }
            let Some(source) = sources.get(name) else {
                return Err(format!("{E_POOL_BINDING_INVALID}: 池「{name}」不存在"));
            };
            let total_items = source.items.len();
            let (items, start_index) = slice_pool_items(
                &source.items,
                mode,
                request.node_index,
                request.node_count,
                request.vu_start,
                request.vu_count,
                request.total_vus,
            );
            if items.is_empty() {
                return Err(format!(
                    "{E_POOL_SHARD_EMPTY}: 池「{name}」在节点 {} 上的分片为空",
                    request.node_index
                ));
            }
            slices.push(PoolSlice {
                name: name.to_string(),
                kind: source.kind.clone(),
                items,
                total_items,
                start_index,
                columns: source.columns.clone(),
                refresh: source.refresh.clone(),
            });
        }
        ensure_pool_slice_size(&slices, request.node_name).map(|bytes| (slices, bytes))
    }

    /// 准备主节点本地引擎：与从节点一样受本机任务注册表约束
    fn prepare_local_engine(
        &self,
        concurrent: u32,
        node_index: usize,
        node_count: usize,
        total_vus: u32,
        sources: &HashMap<String, PoolSource>,
    ) -> Result<(), String> {
        let app_state = self
            .app
            .try_state()
            .ok_or_else(|| "应用状态不可用".to_string())?;
        if app_state.capacity_running() {
            return Err(
                "本机能力检测正在运行，检测期间不能启动压测；请等待检测结束或先取消检测"
                    .to_string(),
            );
        }
        let mut config = self.local_config.clone();
        config.concurrent = concurrent.max(1);
        // 主节点与从节点共用同一套切片，避免 per_request / random 下主节点轮全量、
        // 从节点只轮分片造成同一条目被多机重复使用
        if !config.pool_bindings.is_empty() {
            let (name, vu_start, vu_count) = {
                let state = self.state.lock();
                let node = state
                    .nodes
                    .get(node_index)
                    .ok_or_else(|| "集群会话缺少主节点".to_string())?;
                (node.name.clone(), node.vu_start, node.vu_count)
            };
            let (slices, bytes) = self.pool_slices_for(
                &PoolSliceRequest {
                    node_index,
                    node_name: &name,
                    vu_start,
                    vu_count,
                    node_count,
                    total_vus,
                },
                sources,
            )?;
            config.pool_slices = slices;
            let mut state = self.state.lock();
            if let Some(node) = state.nodes.get_mut(node_index) {
                node.pool_slice_bytes = Some(bytes);
            }
        }
        if config
            .name
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        {
            config.name = Some(self.plan_name.clone());
        }
        // 先用占位取消位准备，拿到注册表取消位后再替换，停止按钮才能停掉引擎
        let placeholder = Arc::new(AtomicBool::new(false));
        // 本地引擎与从节点共用同一个单飞核心：进程内直接调用，不再各刷一次
        let relay: Arc<dyn PoolRefreshRelay> =
            Arc::new(LocalPoolRefreshRelay::new(self.pool_refresh.clone()));
        let mut prepared = prepare_stress_with_relay(
            app_state.as_engine(),
            config.clone(),
            placeholder,
            Some(relay),
        )?;
        let draft = StressJobDraft {
            name: prepared.name.clone(),
            target: prepared.url_text.clone(),
            target_key: prepared.target_key.clone(),
            target_keys: prepared.target_keys.clone(),
            request_ids: prepared.request_ids.clone(),
            plan_id: config.plan_id,
            request_id: config.request_id,
            concurrent: prepared.peak,
        };
        let (max_jobs, max_total) = app_state.stress_limits();
        let (job_id, cancel, _overlaps) = app_state.stress_jobs().try_reserve(
            draft,
            max_jobs,
            max_total,
            config.ignore_overlap,
        )?;
        prepared.replace_cancel(cancel.clone());
        *self.local_prepared.lock() = Some(prepared);
        *self.local_job.lock() = Some(job_id);
        *self.local_watch.lock() = Some(cancel);
        Ok(())
    }

    /// 释放本地引擎的任务登记（未启动 / 启动失败 / 结束）
    fn release_local_job(&self) {
        let job = self.local_job.lock().take();
        drop(self.local_prepared.lock().take());
        drop(self.local_watch.lock().take());
        if let (Some(job), Some(state)) = (job, self.app.try_state()) {
            state.stress_jobs().finish(job);
        }
    }

    fn on_local_done(&self, outcome: EngineOutcome) {
        let payload = merge::done_from_outcome(&outcome);
        let stopped = payload.stopped;
        let aborted = self.aborting.load(Ordering::SeqCst);
        {
            let mut state = self.state.lock();
            if let Some(node) = state.nodes.iter_mut().find(|node| node.role == "master") {
                let elapsed = (payload.end_ms - payload.start_ms).max(0) as f64 / 1000.0;
                node.qps = if elapsed > 0.0 {
                    payload.total as f64 / elapsed
                } else {
                    0.0
                };
                node.dropped_samples = payload.dropped_samples;
                node.cpu = Some(payload.cpu_peak);
                node.mem_mb = Some(payload.mem_peak_mb);
                // 中止时仍保留 done：合并报告按 stopped 统计到停止时刻
                node.status = if aborted { "left" } else { "done" }.to_string();
                node.done = Some(payload);
            }
        }
        *self.local_details.lock() = Some(LocalDetails {
            requests: outcome.requests,
            slow_requests: outcome.slow_requests,
            config_snapshot: outcome.config_snapshot,
            request_id: outcome.report.request_id,
            run_group_id: outcome.report.run_group_id,
        });
        self.persist_node("master");
        self.release_local_job();
        self.emit_snapshot();
        // 本地被停止或自动停止：同步中止从节点，避免两边结果时长不一致
        if stopped && !aborted {
            let running = self.state.lock().status == "running";
            if running {
                let _ = self.abort(Some("主节点本地压测已停止，集群任务随之结束".to_string()));
            }
        }
        self.maybe_finalize();
    }

    /// 所有节点结算后合并落库：只执行一次
    fn maybe_finalize(&self) {
        {
            let state = self.state.lock();
            if state.report_id.is_some() || !nodes_settled(&state) {
                return;
            }
            if !matches!(state.status.as_str(), "running" | "finished") {
                return;
            }
        }
        if self.finalizing.swap(true, Ordering::SeqCst) {
            return;
        }
        let finished_at = now_ms();
        // 先在锁外取本地明细快照：同一个 let 语句里的临时 MutexGuard 会活到语句末尾，
        // 若在 MergeRequest 字面量里反复 local_details.lock() 会撞上不可重入锁自锁
        let local = {
            let details = self.local_details.lock();
            details.as_ref().map(|details| {
                (
                    details.request_id,
                    details.run_group_id,
                    details.config_snapshot.clone(),
                )
            })
        };
        let request = {
            let mut state = self.state.lock();
            if !matches!(state.status.as_str(), "running" | "finished")
                || state.report_id.is_some()
                || !nodes_settled(&state)
            {
                // 第二次检查失败时必须复位，否则后续再也不会尝试生成报告
                drop(state);
                self.finalizing.store(false, Ordering::SeqCst);
                return;
            }
            // 只统计本轮参与者：配对阶段掉线 / 被拒的节点没有分配并发、采样和终态，
            // 既不应进入报告，也不应把整份报告标记为不完整。
            let participants: Vec<&NodeState> = state
                .nodes
                .iter()
                .filter(|node| node.participates())
                .collect();
            let unavailable: Vec<String> = participants
                .iter()
                .filter(|node| matches!(node.status.as_str(), "lost" | "left" | "rejected"))
                .map(|node| node.name.clone())
                .collect();
            let incomplete = state.incomplete || !unavailable.is_empty();
            let mut notes = vec!["逐请求明细仅来自主节点本地压测".to_string()];
            if let Some(message) = state.message.clone() {
                notes.insert(0, message);
            }
            if !state.master_participates {
                notes.push("主控仅调度，未参与施压".to_string());
            }
            if !unavailable.is_empty() {
                let completed = participants
                    .iter()
                    .filter(|node| node.done.is_some())
                    .count();
                notes.push(format!(
                    "结果不完整（{completed}/{} 节点）：{}",
                    participants.len(),
                    unavailable.join("、")
                ));
            }
            let nodes: Vec<MergeNode> = participants
                .iter()
                // 主控仅调度：主节点不进报告节点，避免把它当成 0 并发的施压机
                .filter(|node| node.role != "master" || state.master_participates)
                .map(|node| MergeNode {
                    name: node.name.clone(),
                    role: node.role.clone(),
                    addr: node.addr.clone(),
                    device_id: node.device_id.clone(),
                    facts: node.facts.clone(),
                    transport: node.transport.clone(),
                    relay_id: node.relay_id.clone(),
                    weight: node.weight,
                    concurrent: node.concurrent,
                    status: node.status.clone(),
                    clock_offset_ms: node.clock_offset_ms.unwrap_or(0.0),
                    clock_uncertainty_ms: node.clock_uncertainty_ms.unwrap_or(0.0),
                    clock_drift_ms: node.clock_drift_ms,
                    samples: node.samples.clone(),
                    done: node.done.clone(),
                    stats: node.last_stats.clone(),
                })
                .collect();
            drop(participants);
            // 报告只保留参与者：清掉配对阶段掉线 / 被拒的残留节点，避免快照长期膨胀
            state
                .nodes
                .retain(|node| node.role == "master" || node.participates());
            state.status = "finished".to_string();
            state.incomplete = incomplete;
            state.start_at_ms = state.start_at_ms.or(Some(finished_at));
            // 结束后配对码立即失效，避免快照里还展示可加入的码
            state.pair_code = None;
            self.mark_terminal();
            let relay_id = self.relay_id.lock().clone();
            let transport = Some(if relay_id.is_some() {
                "relay".to_string()
            } else {
                "lan".to_string()
            });
            MergeRequest {
                plan_id: (self.plan_id > 0).then_some(self.plan_id),
                plan_name: self.plan_name.clone(),
                request_id: local.as_ref().and_then(|(request_id, _, _)| *request_id),
                run_group_id: local
                    .as_ref()
                    .and_then(|(_, run_group_id, _)| *run_group_id),
                total_concurrent: self.total_concurrent.load(Ordering::Relaxed),
                node_target_rps: self
                    .local_config
                    .target_rps
                    .map(|value| value.max(0.0).round())
                    .unwrap_or(0.0),
                started_at: state.start_at_ms.unwrap_or(self.created_at),
                finished_at,
                incomplete,
                note: Some(notes.join("；")),
                transport,
                relay_id,
                config_snapshot: local
                    .as_ref()
                    .map(|(_, _, snapshot)| snapshot.clone())
                    .unwrap_or_else(|| self.config.to_string()),
                nodes,
            }
        };
        // 终态统一收尾：先把最后一帧采样发出去，再释放监听端口与 accept / watchdog。
        // 之前只有 abort / fail 走 set_job_status 才会释放，正常跑完会一直占着端口。
        self.flush_sample_frame();
        self.persist_journal();
        self.release_transport();
        let details = self.local_details.lock().take();
        let mut merged = merge::merge(request);
        // 合并已经消费完完整曲线，回落到诊断窗口，避免已完成任务长期持有全量采样
        self.trim_samples();
        self.decorate_env_snapshot(&mut merged);
        let empty_requests: Vec<ReportRequestRecord> = Vec::new();
        let empty_slow: Vec<SlowRequest> = Vec::new();
        let empty_stages: Vec<astroman_proto::models::StageSummary> = Vec::new();
        let (requests, slow) = match details {
            Some(details) => (details.requests, details.slow_requests),
            None => (empty_requests, empty_slow),
        };
        let saved = save_report(
            &self.db,
            ReportPayload {
                report: &merged.report,
                samples: &merged.samples,
                errors: &merged.errors,
                requests: &requests,
                stages: &empty_stages,
                status_codes: &merged.status_codes,
                histogram: &merged.histogram,
                body_histogram: &merged.body_histogram,
                slow_requests: &slow,
                error_types: &merged.error_types,
                url_stats: &merged.url_stats,
                interface_samples: &merged.interface_samples,
                config: &merged.config_snapshot,
            },
        );
        let incomplete = merged.meta.incomplete;
        if let Ok(report_id) = &saved {
            if let Err(error) = save_cluster_samples(&self.db, *report_id, &merged.meta.node_series)
            {
                log::warn!("写入集群节点采样失败：{error}");
            }
        }
        let message = match &saved {
            Ok(report_id) => format!("合并报告 #{report_id} 已生成"),
            Err(error) => format!("报告保存失败：{error}"),
        };
        let report_id = saved.as_ref().ok().copied();
        {
            let mut state = self.state.lock();
            state.report_id = report_id;
            state.incomplete = incomplete;
            state.message = Some(message.clone());
        }
        if let Err(error) =
            update_job_finished(&self.db, self.job_id, &message, incomplete, report_id)
        {
            log::warn!("更新集群任务报告编号失败：{error}");
        }
        self.emit_snapshot();
    }

    fn abort(&self, reason: Option<String>) -> Result<(), String> {
        let detail = reason
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| "任务已取消".to_string());
        let was_running;
        {
            let mut state = self.state.lock();
            if !matches!(
                state.status.as_str(),
                "pairing" | "preparing" | "ready" | "running"
            ) {
                return Err("任务已结束，无需中止".to_string());
            }
            was_running = state.status == "running";
            state.status = "finished".to_string();
            state.message = Some(detail.clone());
            state.pair_code = None;
            if was_running {
                state.incomplete = true;
            }
            let senders: Vec<mpsc::Sender<ClusterMessage>> = state
                .nodes
                .iter_mut()
                .filter(|node| node.is_active())
                .filter_map(|node| {
                    if node.role == "slave" {
                        node.status = "left".to_string();
                    }
                    node.tx.take()
                })
                .collect();
            for tx in senders {
                let _ = try_send(
                    &tx,
                    ClusterMessage::Abort(AbortPayload {
                        reason: Some(detail.clone()),
                    }),
                );
            }
        }
        if was_running {
            // 本地引擎可能在跑：置取消位，等它产出 stopped 结果后再合并报告
            self.aborting.store(true, Ordering::SeqCst);
            if let Some(flag) = self.local_watch.lock().as_ref() {
                flag.store(true, Ordering::SeqCst);
            }
        } else {
            self.release_local_job();
        }
        self.set_job_status("finished", Some(&detail), was_running, true);
        self.emit_snapshot();
        self.maybe_finalize();
        Ok(())
    }

    fn fail(&self, message: String) {
        let mut already = false;
        {
            let mut state = self.state.lock();
            if matches!(state.status.as_str(), "finished" | "failed") {
                already = true;
            } else {
                state.status = "failed".to_string();
                state.message = Some(message.clone());
                state.pair_code = None;
                state.incomplete = true;
                let senders: Vec<mpsc::Sender<ClusterMessage>> = state
                    .nodes
                    .iter_mut()
                    .filter(|node| node.is_active())
                    .filter_map(|node| {
                        if node.role == "slave" && node.status != "rejected" {
                            node.status = "left".to_string();
                        }
                        node.tx.take()
                    })
                    .collect();
                for tx in senders {
                    let _ = try_send(
                        &tx,
                        ClusterMessage::Abort(AbortPayload {
                            reason: Some(message.clone()),
                        }),
                    );
                }
                // 失败收尾同样清理从未参与施压的残留节点
                state
                    .nodes
                    .retain(|node| node.role == "master" || node.participates());
            }
        }
        if already {
            return;
        }
        self.release_local_job();
        self.trim_samples();
        self.set_job_status("failed", Some(&message), true, true);
        self.emit_snapshot();
    }

    fn check_lost(&self) {
        let now = now_ms();
        let threshold = (HEARTBEAT_SEC * HEARTBEAT_MISSES as u64 * 1000) as i64;
        let mut lost: Vec<(String, String)> = Vec::new();
        let mut setup_failure: Option<String> = None;
        {
            let mut state = self.state.lock();
            if matches!(state.status.as_str(), "finished" | "failed") {
                return;
            }
            for node in state.nodes.iter_mut() {
                if node.role != "slave" || !node.is_active() {
                    continue;
                }
                // 准备阶段从节点在读循环里同步解密大池切片 / 做目标预检，
                // 期间不会回 Pong（预检最长 PREFLIGHT_TIMEOUT=10s，远超 6s 心跳阈值）；
                // 由 prepare() 的 SETUP_TIMEOUT 统一兜底，不能按心跳误判失联把整轮任务取消
                if matches!(node.status.as_str(), "pending" | "preparing" | "preflight") {
                    continue;
                }
                // 公网宽限：reconnecting 节点不参与心跳淘汰，到期才判失联
                if node.status == "reconnecting" {
                    let expired = node
                        .reconnect_until
                        .map(|until| now >= until)
                        .unwrap_or(true);
                    if !expired {
                        continue;
                    }
                    node.status = "lost".to_string();
                    node.tx = None;
                    node.reconnect_until = None;
                    node.error = Some("宽限期内未重连，判定失联".to_string());
                    node.push_event("lost", Some("宽限期内未重连".to_string()), now);
                    lost.push((node.id.clone(), node.name.clone()));
                    continue;
                }
                let last_seen = node.last_seen_at.unwrap_or(node.joined_at);
                if now - last_seen <= threshold {
                    continue;
                }
                node.status = "lost".to_string();
                node.tx = None;
                node.error = Some(format!("心跳超时（{}s 未收到消息）", threshold / 1000));
                node.push_event(
                    "lost",
                    Some(format!("心跳超时（{}s 未收到消息）", threshold / 1000)),
                    now,
                );
                lost.push((node.id.clone(), node.name.clone()));
            }
            if lost.is_empty() {
                return;
            }
            let running = state.status == "running";
            if running {
                state.incomplete = true;
            } else if matches!(state.status.as_str(), "preparing" | "ready") {
                let names: Vec<&str> = lost.iter().map(|(_, name)| name.as_str()).collect();
                setup_failure = Some(format!("节点失联，启动已取消：{}", names.join("、")));
            }
        }
        // 失联也要落库，否则任务台账里该节点会一直停在 running
        for (id, _) in &lost {
            self.persist_node(id);
        }
        self.emit_snapshot();
        if let Some(message) = setup_failure {
            self.fail(message);
        } else {
            self.maybe_finalize();
        }
    }
}

/* ---------- 连接处理 ---------- */

/// 公网 relay 加入的准入判断：只看设备号是否在本次任务的邀请集合里
fn relay_join_authorized(invited: &HashSet<String>, device_id: Option<&str>) -> Result<(), String> {
    let device_id =
        device_id.ok_or_else(|| "公网加入缺少设备号，请重新接入后再接受邀请".to_string())?;
    if !invited.contains(device_id) {
        return Err("该设备不在本次公网任务的邀请列表中，请让主控重新邀请".to_string());
    }
    Ok(())
}

async fn accept_loop(session: Arc<MasterSession>, listener: TcpListener) {
    // 未握手连接与正式连接共享同一配额：许可在连接结束时释放
    let permits = Arc::new(tokio::sync::Semaphore::new(MAX_LIVE_CONNECTIONS));
    loop {
        if session.shutdown.load(Ordering::SeqCst) {
            break;
        }
        let accepted = listener.accept().await;
        let (stream, peer) = match accepted {
            Ok(item) => item,
            Err(error) => {
                if session.shutdown.load(Ordering::SeqCst) {
                    break;
                }
                log::warn!("集群端口 accept 失败：{error}");
                continue;
            }
        };
        if !super::is_private(peer.ip()) {
            log::warn!("拒绝非内网地址连接集群端口：{peer}");
            drop(stream);
            continue;
        }
        let permit = match permits.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                log::warn!("集群连接数已达上限（{MAX_LIVE_CONNECTIONS}），拒绝新连接：{peer}");
                drop(stream);
                continue;
            }
        };
        let session = session.clone();
        crate::spawn_task(async move {
            handle_connection(session, stream, peer).await;
            drop(permit);
        });
    }
}

/// 非阻塞发送一条主 → 从消息
///
/// 返回 false 表示消息没有进入队列：连接已关闭，或队列已满被丢弃。
/// 所有调用点都在同步上下文（多数还持着 `state` 锁），因此不能等待，
/// 队列满时只告警；该连接随后会被心跳 / 空闲超时判成失联。
fn try_send(tx: &mpsc::Sender<ClusterMessage>, message: ClusterMessage) -> bool {
    match tx.try_send(message) {
        Ok(()) => true,
        Err(mpsc::error::TrySendError::Full(_)) => {
            log::warn!("节点发送队列已满（上限 {NODE_SEND_QUEUE}），消息已丢弃");
            false
        }
        Err(mpsc::error::TrySendError::Closed(_)) => false,
    }
}

async fn handle_connection(session: Arc<MasterSession>, stream: TcpStream, peer: SocketAddr) {
    let mut config = WebSocketConfig::default();
    config.max_message_size = Some(MAX_MESSAGE_BYTES);
    config.max_frame_size = Some(MAX_MESSAGE_BYTES);
    let ws = match tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::accept_async_with_config(stream, Some(config)),
    )
    .await
    {
        Ok(Ok(ws)) => ws,
        Ok(Err(error)) => {
            log::warn!("集群 WebSocket 握手失败（{peer}）：{error}");
            return;
        }
        Err(_) => {
            log::warn!("集群 WebSocket 握手超时（{peer}）");
            return;
        }
    };
    let (mut sink, mut read) = ws.split();
    // 有界队列：对端写不出去时丢弃并告警，避免消息在此处无限堆积
    let (tx, mut rx) = mpsc::channel::<ClusterMessage>(NODE_SEND_QUEUE);
    let mut writer = crate::spawn_task(async move {
        while let Some(message) = rx.recv().await {
            let text = match serde_json::to_string(&message) {
                Ok(text) => text,
                Err(error) => {
                    log::warn!("集群消息序列化失败：{error}");
                    continue;
                }
            };
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
            // 立即刷出：拒绝对端前的最后一条消息不能输给随后的 close 帧
            if sink.flush().await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let mut node_id: Option<String> = None;
    let mut node_epoch = 0u64;
    let mut hello_deadline = Box::pin(tokio::time::sleep(Duration::from_secs(10)));
    // 非法帧计数：内网洪泛时不能无限回 Error 把队列撑爆
    let mut invalid_frames = 0u32;
    loop {
        let frame = if node_id.is_none() {
            tokio::select! {
                _ = &mut hello_deadline => {
                    let _ = try_send(&tx, ClusterMessage::Error(ErrorPayload {
                        message: "等待 hello 超时".to_string(),
                    }));
                    break;
                }
                frame = read.next() => frame,
            }
        } else {
            // 只做半开连接兜底：节点在准备阶段会长时间不回消息，不能用心跳阈值
            match tokio::time::timeout(CONN_IDLE_TIMEOUT, read.next()).await {
                Ok(frame) => frame,
                Err(_) => {
                    log::warn!("集群连接空闲超时（{peer}），断开");
                    break;
                }
            }
        };
        let Some(frame) = frame else { break };
        let text = match frame {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => break,
            Ok(Message::Ping(_)) | Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => continue,
            Ok(Message::Binary(_)) => {
                invalid_frames += 1;
                if invalid_frames > MAX_INVALID_FRAMES {
                    log::warn!("集群连接非法消息过多（{peer}），断开");
                    break;
                }
                let _ = try_send(
                    &tx,
                    ClusterMessage::Error(ErrorPayload {
                        message: "集群协议只接受 JSON 文本消息".to_string(),
                    }),
                );
                continue;
            }
            Err(error) => {
                log::debug!("集群连接读取结束（{peer}）：{error}");
                break;
            }
        };
        // 采样 / 心跳等高频帧只允许轻量体积：只有 done 需要携带终态大包。
        // 在 JSON 解析前拦截，避免异常节点用接近 8MB 的采样反复占用解析与内存。
        if !protocol::frame_within_budget(&text, &["done"]) {
            invalid_frames += 1;
            log::warn!(
                "集群连接收到超限的轻量帧（{} 字节，上限 {}，{peer}），已丢弃",
                text.len(),
                protocol::MAX_LIGHT_MESSAGE_BYTES
            );
            if invalid_frames > MAX_INVALID_FRAMES {
                log::warn!("集群连接非法消息过多（{peer}），断开");
                break;
            }
            let _ = try_send(
                &tx,
                ClusterMessage::Error(ErrorPayload {
                    message: format!(
                        "消息超出轻量帧上限（{} 字节），只有 done 允许更大体积",
                        protocol::MAX_LIGHT_MESSAGE_BYTES
                    ),
                }),
            );
            continue;
        }
        let message: ClusterMessage = match serde_json::from_str(&text) {
            Ok(message) => message,
            Err(error) => {
                invalid_frames += 1;
                if invalid_frames > MAX_INVALID_FRAMES {
                    log::warn!("集群连接非法消息过多（{peer}），断开");
                    break;
                }
                let _ = try_send(
                    &tx,
                    ClusterMessage::Error(ErrorPayload {
                        message: format!("消息解析失败：{error}"),
                    }),
                );
                continue;
            }
        };
        if node_id.is_none() {
            match message {
                ClusterMessage::Hello(hello) => match session.register(peer, hello, tx.clone()) {
                    Ok(id) => {
                        let heartbeat_epoch = session.node_epoch(&id);
                        let heartbeat_session = session.clone();
                        let heartbeat_tx = tx.clone();
                        let heartbeat_id = id.clone();
                        crate::spawn_task(async move {
                            heartbeat_loop(
                                heartbeat_session,
                                heartbeat_id,
                                heartbeat_tx,
                                heartbeat_epoch,
                            )
                            .await;
                        });
                        node_epoch = heartbeat_epoch;
                        node_id = Some(id);
                    }
                    Err(error) => {
                        session.reject_hello(&tx, error);
                        break;
                    }
                },
                _ => {
                    session.reject_hello(&tx, "第一条消息必须是 hello");
                    break;
                }
            }
            continue;
        }
        let id = node_id.as_deref().unwrap_or_default();
        // resume 后节点 epoch 会递增：旧连接必须立刻失效，不能再改写采样 / 终态
        if node_epoch != session.node_epoch(id) {
            log::warn!("集群连接已被新的会话顶替（{peer}），断开旧连接");
            break;
        }
        session.handle_message(id, message);
    }

    if let Some(id) = node_id {
        session.on_disconnect(&id, node_epoch);
    }
    drop(tx);
    if tokio::time::timeout(Duration::from_secs(2), &mut writer)
        .await
        .is_err()
    {
        writer.abort();
    }
}

async fn heartbeat_loop(
    session: Arc<MasterSession>,
    node_id: String,
    tx: mpsc::Sender<ClusterMessage>,
    epoch: u64,
) {
    let mut ticker = tokio::time::interval(Duration::from_secs(HEARTBEAT_SEC));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticker.tick().await;
    // 复测节拍：心跳是 2s 一次，60s 复测等于每 30 拍
    let recheck_every = (CLOCK_RECHECK_SEC / HEARTBEAT_SEC.max(1)).max(1);
    let mut ticks: u64 = 0;
    loop {
        if session.shutdown.load(Ordering::SeqCst) {
            break;
        }
        // 连接已被新的 resume 连接顶替：旧连接的心跳不能再继续
        if session.node_epoch(&node_id) != epoch {
            break;
        }
        match tx.try_send(ClusterMessage::Ping(PingPayload {
            at_ms: now_ms(),
            stats: None,
        })) {
            Ok(()) => {}
            // 连接已关闭：心跳没有继续的意义
            Err(mpsc::error::TrySendError::Closed(_)) => break,
            // 队列打满：本轮心跳跳过，失联与否交给 pong 超时判定
            Err(mpsc::error::TrySendError::Full(_)) => {
                log::warn!("节点 {node_id} 发送队列已满，跳过本轮心跳");
                ticker.tick().await;
                continue;
            }
        }
        if session
            .state
            .lock()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .map(|node| !node.is_active())
            .unwrap_or(true)
        {
            break;
        }
        ticks += 1;
        if ticks.is_multiple_of(recheck_every) {
            session.probe_clock_drift(&node_id);
        }
        ticker.tick().await;
    }
}

async fn watchdog_loop(session: Arc<MasterSession>) {
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.tick().await;
    loop {
        ticker.tick().await;
        if session.shutdown.load(Ordering::SeqCst) {
            break;
        }
        session.check_lost();
        session.auto_start_tick();
        session.flush_sample_frame();
    }
}

/* ---------- 规则与算法 ---------- */

/// 主节点刷新的渲染变量：环境变量（含 secret）+ 配置里的运行期变量
///
/// 只在建立会话时读取一次；池刷新地址里的 `{{base_url}}` 等占位符依赖它。
fn master_refresh_vars(
    pool: &DbPool,
    config: &StressConfig,
    env_name: Option<&str>,
) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    if let Ok(conn) = pool.get() {
        let env_id = config.env_id.or_else(|| {
            let name = env_name?.trim();
            if name.is_empty() {
                return None;
            }
            conn.query_row(
                "SELECT id FROM environments WHERE name = ?1
                 ORDER BY is_active DESC, id ASC LIMIT 1",
                params![name],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
        });
        if let Some(id) = env_id {
            if let Ok((loaded, _secrets)) = astroman_engine::vars::load_vars_with_secrets(&conn, id)
            {
                vars = loaded;
            }
        }
    }
    for (key, value) in &config.vars {
        if !key.trim().is_empty() {
            vars.insert(key.clone(), value.clone());
        }
    }
    vars
}

/// 从配置提取变量名并校验一期边界
pub(crate) fn shared_config(
    config: &StressConfig,
) -> Result<(serde_json::Value, Vec<String>), String> {
    if config.concurrent == 0 {
        return Err("并发必须大于 0".to_string());
    }
    if !config.stages.is_empty() {
        return Err("分布式压测一期仅支持单场景，请先取消阶梯加压".to_string());
    }
    if config.auto_saturation {
        return Err("自动饱和模式仅支持单机；分布式请关闭自动饱和后按固定并发运行".to_string());
    }
    if !config.vars.is_empty() {
        return Err("分布式压测不携带运行期变量，请把变量放进环境后重试".to_string());
    }
    // 认证信息只允许引用变量：单接口与多接口都按同一口径校验，避免明文随配置下发到各节点
    let check_auth =
        |auth: &astroman_proto::models::RequestAuth, prefix: &str| -> Result<(), String> {
            for (label, value) in [
                ("token", auth.token.as_str()),
                ("password", auth.password.as_str()),
                ("clientSecret", auth.client_secret.as_str()),
                ("value", auth.value.as_str()),
            ] {
                let trimmed = value.trim();
                if !trimmed.is_empty() && !trimmed.contains("{{") {
                    return Err(format!(
                        "分布式压测不发送明文认证信息（{prefix}{label}），请改用环境变量引用后重试"
                    ));
                }
            }
            Ok(())
        };
    if let Some(auth) = &config.auth {
        check_auth(auth, "")?;
    }
    for (index, request) in config.requests.iter().enumerate() {
        if let Some(auth) = &request.auth {
            check_auth(auth, &format!("接口 {} 的 ", index + 1))?;
        }
    }
    let required_vars = collect_required_vars(config);
    let mut clean = config.clone();
    clean.env_id = None;
    clean.vars.clear();
    let value = serde_json::to_value(&clean).map_err(err)?;
    Ok((value, required_vars))
}

/// 池体检状态：是否存在、有多少启用条目（只查计数，不读取任何值）
fn pool_availability(conn: &rusqlite::Connection, name: &str) -> (bool, usize) {
    match astroman_proto::pool::pool_id_by_name(conn, name) {
        Ok(Some(id)) => {
            let count = conn
                .query_row(
                    "SELECT COUNT(*) FROM data_pool_items WHERE pool_id = ?1 AND enabled = 1",
                    params![id],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap_or(0);
            (true, count.max(0) as usize)
        }
        _ => (false, 0),
    }
}

/// 变量体检中的单节点状态：优先看 PrepareAck 的缺失清单，其次看准备结果
fn var_node_state(node: &NodeState, names: &[String]) -> super::protocol::VarAuditNodeState {
    use super::protocol::VarAuditNodeState;
    if node
        .missing_vars
        .iter()
        .any(|missing| names.iter().any(|name| name == missing))
    {
        return VarAuditNodeState {
            state: "missing".to_string(),
            detail: Some("从节点回执缺少该变量".to_string()),
        };
    }
    match node.prepare_ok {
        Some(true) => VarAuditNodeState {
            state: "ok".to_string(),
            detail: None,
        },
        Some(false) => VarAuditNodeState {
            state: "unknown".to_string(),
            detail: node
                .error
                .clone()
                .or_else(|| Some("节点准备失败，无法确认该变量".to_string())),
        },
        None if node.status == "rejected" => VarAuditNodeState {
            state: "unknown".to_string(),
            detail: node
                .error
                .clone()
                .or_else(|| Some("节点准备失败，原因未注明".to_string())),
        },
        None => VarAuditNodeState {
            state: "pending".to_string(),
            detail: Some("尚未下发配置".to_string()),
        },
    }
}

/// 收集需要从节点实际提供的变量名
///
/// v1.1.2 起必须走统一分类：`{{$timestamp}}`、`{{uuid}}`、`{{randomInt(...)}}`、
/// `{{faker:...}}` 由各节点本地生成，`{{os:NAME}}` 由各节点读本机环境，
/// `{{pool:x}}` 由池注入——这些都不再误判为「用户变量缺失」。
/// `{{secret:TOKEN}}` 归一化为 `TOKEN`，仍需主节点提供（值通过 EnvBundle 下发）。
fn collect_required_vars(config: &StressConfig) -> Vec<String> {
    let texts = astroman_proto::util::config_texts(config);
    let classified = astroman_proto::util::required_vars_in_texts(texts.iter().map(String::as_str));
    let mut names = classified.user;
    for name in classified.secret {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// 归一化分配模式：auto / even / custom；未传时按是否携带权重推断
pub(crate) fn normalize_allocation_mode(
    value: Option<&str>,
    has_weights: bool,
) -> Result<&'static str, String> {
    let normalized = value
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    match normalized.as_deref() {
        None => Ok(if has_weights { "custom" } else { "auto" }),
        Some("auto") => Ok("auto"),
        Some("even") => Ok("even"),
        Some("custom") => Ok("custom"),
        Some(other) => Err(format!(
            "分配模式「{other}」不支持，可选 auto（能力分配）/ even（平均分配）/ custom（自定义权重）"
        )),
    }
}

/// 把前端可选权重落到所有参与节点（主节点恒参与）
fn resolve_weights(
    participants: &[(String, f64)],
    requested: &[ClusterNodeWeight],
    mode: &str,
) -> Result<Vec<(String, f64)>, String> {
    let unknown: Vec<&str> = requested
        .iter()
        .map(|item| item.node_id.as_str())
        .filter(|id| !participants.iter().any(|(node, _)| node == id))
        .collect();
    if !unknown.is_empty() {
        return Err(format!("权重包含未知节点：{}", unknown.join("、")));
    }
    // even：忽略自定义权重，按节点平均；auto：按能力预算作为权重
    if mode == "even" {
        return Ok(participants
            .iter()
            .map(|(id, _)| (id.clone(), 1.0))
            .collect());
    }
    if mode == "auto" {
        return Ok(participants.to_vec());
    }
    let mut weights = Vec::with_capacity(participants.len());
    for (id, default) in participants {
        let weight = requested
            .iter()
            .find(|item| &item.node_id == id)
            .map(|item| item.weight)
            .unwrap_or(*default);
        if !weight.is_finite() || weight <= 0.0 {
            return Err(format!("节点「{id}」的权重必须大于 0"));
        }
        weights.push((id.clone(), weight));
    }
    Ok(weights)
}

/// 绑定集群端口：指定端口优先；未指定时 17801 → 17811..17860 → 临时端口
async fn bind_cluster_listener(requested: Option<u16>) -> Result<TcpListener, String> {
    if let Some(port) = requested.filter(|port| *port != 0) {
        return TcpListener::bind(("0.0.0.0", port))
            .await
            .map_err(|error| format!("集群端口 {port} 监听失败：{error}"));
    }
    let mut candidates = vec![DEFAULT_PORT];
    candidates.extend((DEFAULT_PORT + 10)..=super::protocol::AUTO_PORT_END);
    for port in candidates {
        if let Ok(listener) = TcpListener::bind(("0.0.0.0", port)).await {
            return Ok(listener);
        }
    }
    TcpListener::bind(("0.0.0.0", 0))
        .await
        .map_err(|error| format!("无法分配集群端口：{error}"))
}

/// 带每节点 min/max 的分配：
/// 先为每个节点保留最小并发，再按权重分配剩余额度；超出上限时按权重回补给未满节点。
/// 如果所有节点都达到上限仍有剩余，直接报错，避免静默少分配。
fn allocate_concurrency_capped(
    total: u32,
    participants: &[(String, f64)],
    weights: &[(String, f64)],
    caps: &[(String, u32)],
    limits: &[(String, u32, u32)],
) -> Result<Vec<(String, u32)>, String> {
    if participants.is_empty() {
        return Err("没有可分配的节点".to_string());
    }
    let cap_of = |id: &str| {
        caps.iter()
            .find(|(node, _)| node == id)
            .map(|(_, cap)| *cap)
            .unwrap_or(u32::MAX)
    };
    let weight_of = |id: &str| {
        weights
            .iter()
            .find(|(node, _)| node == id)
            .map(|(_, weight)| *weight)
            .unwrap_or(1.0)
    };
    let limit_of = |id: &str| {
        limits
            .iter()
            .find(|(node, _, _)| node == id)
            .map(|(_, min, max)| (*min, *max))
            .unwrap_or((1, cap_of(id)))
    };

    let mut min_sum = 0u32;
    for (id, _) in participants {
        let (min, max) = limit_of(id);
        if min < 1 {
            return Err(format!("节点「{id}」的最小并发必须大于等于 1"));
        }
        if max < min {
            return Err(format!(
                "节点「{id}」的并发上限 {max} 小于下限 {min}，请调整范围"
            ));
        }
        if min > cap_of(id) {
            return Err(format!(
                "节点「{id}」的并发下限 {min} 超过本机预算 {}，请下调下限",
                cap_of(id)
            ));
        }
        min_sum = min_sum.saturating_add(min);
    }
    if min_sum > total {
        return Err(format!(
            "各节点最小并发之和 {min_sum} 超过总并发 {total}，请下调下限或提高总并发"
        ));
    }

    let mut result: Vec<(String, u32)> = participants
        .iter()
        .map(|(id, _)| (id.clone(), limit_of(id).0))
        .collect();
    let mut remaining = total - min_sum;
    if remaining > 0 {
        let sum: f64 = participants.iter().map(|(id, _)| weight_of(id)).sum();
        if sum <= 0.0 {
            return Err("权重之和必须大于 0".to_string());
        }
        // 先按权重向下取整分配，并限制在 max 以内
        let pool = remaining;
        let mut fractions: Vec<(usize, f64, u32)> = Vec::with_capacity(participants.len());
        for (index, (id, _)) in participants.iter().enumerate() {
            let (min, max) = limit_of(id);
            let room = max.saturating_sub(min);
            let share = pool as f64 * weight_of(id) / sum;
            let add = (share.floor() as u32).min(room);
            result[index].1 += add;
            remaining -= add;
            fractions.push((index, share.fract(), room - add));
        }
        // 余数从大到小逐轮补 1，仍然受 max 约束
        fractions.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        while remaining > 0 {
            let mut progressed = false;
            for (index, _, room) in fractions.iter_mut() {
                if remaining == 0 {
                    break;
                }
                if *room > 0 {
                    result[*index].1 += 1;
                    *room -= 1;
                    remaining -= 1;
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        if remaining > 0 {
            let cap_sum: u32 = participants
                .iter()
                .map(|(id, _)| limit_of(id).1)
                .fold(0u32, |acc, value| acc.saturating_add(value));
            return Err(format!(
                "各节点并发上限之和 {cap_sum} 小于总并发 {total}，请提高节点上限或减少总并发"
            ));
        }
    }
    Ok(result)
}

/// NTP 单样本：偏移 = t1 - (t0 + t2) / 2，误差取单程 RTT / 2
fn setup_ready(state: &SessionState) -> bool {
    // 只要求本轮参与者就绪：配对阶段掉线 / 被拒的节点不会收到 Prepare，
    // 把它们算进来会让整个任务永远等不到 ready。
    let slaves: Vec<&NodeState> = state
        .nodes
        .iter()
        .filter(|node| {
            node.role == "slave" && !matches!(node.status.as_str(), "lost" | "left" | "rejected")
        })
        .collect();
    !slaves.is_empty() && slaves.iter().all(|node| node.status == "ready")
}

/// 所有节点都已结算：done / lost / left / rejected；主节点本地引擎也在内
///
/// 主控仅调度模式下主节点不会进入运行态，按已结算处理，避免任务永远等不到合并。
fn nodes_settled(state: &SessionState) -> bool {
    !state.nodes.is_empty()
        && state.nodes.iter().all(|node| {
            matches!(node.status.as_str(), "done" | "lost" | "left" | "rejected")
                || (node.role == "master" && !state.master_participates)
        })
}

/// 本机计算机名；取不到时用调用方给的兜底名（主节点 / 从节点展示不同）
pub fn local_node_name(fallback: &str) -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

fn validate_vu_ranges(ranges_in: &[(u32, u32)], total_vus: u32) -> Result<(), String> {
    use astroman_proto::pool::E_POOL_SLICE_GAP;
    let mut ranges: Vec<(u32, u32)> = ranges_in.to_vec();
    ranges.sort_unstable();
    let mut cursor = 0u32;
    for (start, end) in ranges {
        if start != cursor {
            return Err(format!(
                "{E_POOL_SLICE_GAP}: 节点 VU 区间在 {cursor} 处不连续（下一段从 {start} 开始）"
            ));
        }
        if end < start {
            return Err(format!("{E_POOL_SLICE_GAP}: 节点 VU 区间非法"));
        }
        cursor = end;
    }
    if cursor != total_vus {
        return Err(format!(
            "{E_POOL_SLICE_GAP}: 节点 VU 区间只覆盖 {cursor}/{total_vus}"
        ));
    }
    Ok(())
}

/// 按池条目估算下发体量：创建任务时算一次，供前端在下发前提示
///
/// 只读 `COUNT` 与 `LENGTH`，不加载条目；行开销按分片字段与 JSON 键名粗估。
fn estimate_pool_bytes(
    db: &DbPool,
    bindings: &[astroman_proto::models::PoolBinding],
) -> Option<PoolSizeEstimate> {
    let mut names: Vec<String> = Vec::new();
    for binding in bindings {
        let name = binding.pool.trim();
        if name.is_empty() || names.iter().any(|item| item == name) {
            continue;
        }
        names.push(name.to_string());
    }
    if names.is_empty() {
        return None;
    }
    let conn = db.get().ok()?;
    let mut estimate = PoolSizeEstimate::default();
    for name in names {
        let Ok(Some(pool_id)) = astroman_proto::pool::pool_id_by_name(&conn, &name) else {
            continue;
        };
        let columns = astroman_proto::pool::pool_columns(&conn, &name)
            .map(|items| items.len() as u64)
            .unwrap_or(0);
        let Ok((count, raw_bytes)) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(LENGTH(value) + LENGTH(COALESCE(account, '')) + LENGTH(data_json)), 0)
             FROM data_pool_items WHERE pool_id = ?1 AND enabled = 1",
            params![pool_id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        ) else {
            continue;
        };
        if count <= 0 {
            continue;
        }
        let count = count as u64;
        estimate.pools += 1;
        estimate.items += count;
        // 60 字节覆盖 id/权重/过期时间与 JSON 字段名，列名再按每个 16 字节估算
        estimate.bytes += raw_bytes.max(0) as u64 + count * (60 + columns * 16);
    }
    (estimate.pools > 0).then_some(estimate)
}

/// 单次准备阶段复用的池数据：避免每个节点重复读库 / 解析 JSON
struct PoolSource {
    items: Vec<PoolItem>,
    columns: Vec<String>,
    kind: String,
    refresh: Option<astroman_proto::pool::PoolRefreshConfig>,
}

/// 单节点切片参数：节点身份 + 并发/VU 区间
struct PoolSliceRequest<'a> {
    node_index: usize,
    node_name: &'a str,
    vu_start: u32,
    vu_count: u32,
    node_count: usize,
    total_vus: u32,
}

/// 准备阶段用到的节点字段快照：锁内只复制这些值，构造下发内容放到锁外
struct PrepareNodeView {
    index: usize,
    name: String,
    role: String,
    vu_start: u32,
    vu_count: u32,
    pool_crypto: bool,
    peer_public_key: Option<[u8; 32]>,
}

/// 为一个节点切出池条目，返回（本节点条目, 全局起始下标）
///
/// - `per_vu`：条目数 ≥ 全局总 VU 时按 `[vu_start, vu_start+vu_count)` 切连续窗口；
///   不足时只下发本节点会用到的窗口（长度 = min(vu_count, 条目数)），
///   窗口按 `vu_start % len` 对齐，全局同一 VU 仍命中同一条；
/// - 其余模式（per_request / random）按节点序号分片，所有节点拼起来正好覆盖整池。
fn slice_pool_items(
    items: &[PoolItem],
    mode: &str,
    node_index: usize,
    node_count: usize,
    vu_start: u32,
    vu_count: u32,
    total_vus: u32,
) -> (Vec<PoolItem>, usize) {
    if mode == "per_vu" {
        let len = items.len();
        if len == 0 {
            return (Vec::new(), 0);
        }
        if len >= total_vus as usize && (vu_start as usize) < len {
            let start = vu_start as usize;
            let end = (start + vu_count as usize).min(len);
            return (items[start..end].to_vec(), 0);
        }
        // 条目少于总 VU：全局身份是 (全局 VU % len)，本节点只需要覆盖
        // 自己 VU 区间对应的窗口，避免每台机器都收整池
        if (vu_count as usize) < len {
            let start = (vu_start as usize) % len;
            let window: Vec<PoolItem> = (0..vu_count as usize)
                .map(|offset| items[(start + offset) % len].clone())
                .collect();
            return (window, 0);
        }
        return (items.to_vec(), vu_start as usize % len);
    }
    if node_count == 0 {
        return (items.to_vec(), 0);
    }
    (
        items
            .iter()
            .enumerate()
            .filter(|(index, _)| index % node_count == node_index)
            .map(|(_, item)| item.clone())
            .collect(),
        0,
    )
}

/// 单节点池切片体积校验：序列化后超过 16 MB 直接拒绝
///
/// 返回该节点的实际字节数，供前端展示占用；超过 80% 时记告警日志。
fn ensure_pool_slice_size(slices: &[PoolSlice], node_name: &str) -> Result<u64, String> {
    let bytes = serde_json::to_vec(slices)
        .map_err(|error| format!("池切片序列化失败：{error}"))?
        .len();
    if bytes > MAX_POOL_SLICE_BYTES {
        // 找出占比最大的池，让用户知道该缩减哪个池
        let largest = slices
            .iter()
            .filter_map(|slice| serde_json::to_vec(slice).ok().map(|raw| (slice, raw.len())))
            .max_by_key(|(_, size)| *size);
        let detail = match largest {
            Some((slice, size)) => format!(
                "；最大来源是池「{}」（{} 条 × {} 列，约 {:.1} MB）",
                slice.name,
                slice.items.len(),
                slice.columns.len().max(1),
                size as f64 / 1024.0 / 1024.0
            ),
            None => String::new(),
        };
        let limit_mb = MAX_POOL_SLICE_BYTES / (1024 * 1024);
        return Err(format!(
            "{}: 节点「{}」的池切片 {:.1} MB 超过 {} MB 上限{}。请减少池条目、精简列，或增加从节点分摊后重试",
            astroman_proto::pool::E_POOL_SLICE_TOO_LARGE,
            node_name,
            bytes as f64 / 1024.0 / 1024.0,
            limit_mb,
            detail
        ));
    }
    if bytes * 5 > MAX_POOL_SLICE_BYTES * 4 {
        log::warn!(
            "节点「{}」的池切片已用 {:.1}/{:.0} MB，接近上限",
            node_name,
            bytes as f64 / 1024.0 / 1024.0,
            MAX_POOL_SLICE_BYTES as f64 / 1024.0 / 1024.0
        );
    }
    Ok(bytes as u64)
}

#[cfg(test)]
fn ensure_pool_slice_bytes(bytes: usize, node_name: &str) -> Result<(), String> {
    if bytes > MAX_POOL_SLICE_BYTES {
        let limit_mb = MAX_POOL_SLICE_BYTES / (1024 * 1024);
        return Err(format!(
            "{}: 节点「{}」的池切片 {:.1} MB 超过 {} MB 上限，请缩小池条目或增加节点",
            astroman_proto::pool::E_POOL_SLICE_TOO_LARGE,
            node_name,
            bytes as f64 / 1024.0 / 1024.0,
            limit_mb
        ));
    }
    Ok(())
}
