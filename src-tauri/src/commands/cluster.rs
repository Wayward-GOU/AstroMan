//! 分布式压测命令入口
//!
//! 主节点会话的协议、状态机与持久化都在 `services::cluster::server`；
//! 这里只做 Tauri 参数/返回值适配，方便后续 CLI 与 E2E 复用。

use tauri::{AppHandle, State};

use crate::services::cluster::audit;
use crate::services::cluster::client::{parse_master_addr, ClusterSlaveConnectPayload};
use crate::services::cluster::discovery::{self, DiscoveredMaster, DiscoveryStatus};
use crate::services::cluster::history::{
    self, ClusterJobDetail, ClusterJobPage, ClusterSlaveHistoryItem,
};
use crate::services::cluster::presence::{self, DiscoveredPeer, MasterInvite, PresenceStatus};
use crate::services::cluster::protocol::{
    ClusterMasterSnapshot, ClusterProtocolInfo, ClusterSlaveSnapshot,
};
use crate::services::cluster::relay::{
    AgentDevice, PoolDevice, RelayAgentConnectPayload, RelayAgentStatus, RelayConnectPayload,
    RelayInviteOutcome, RelayJobInfo, RelayStatus, RelayTaskCode, RelayTicket,
};
use crate::services::cluster::server::{ClusterMasterStartPayload, ClusterNodeWeight};
use crate::state::AppState;

/// 组织密钥与设备令牌在设置文件中的加密用途标识（AAD 必须稳定，否则旧密文解不开）
const RELAY_ORG_KEY_AAD: &str = "relay.org-key";
const RELAY_AGENT_TOKEN_AAD: &str = "relay.device-token";
const DEFAULT_RELAY_TUNNEL_PORT: u16 = 8443;

/// 写一条主控侧调度审计；失败只记日志，不影响任务
fn cluster_audit(
    state: &AppState,
    job_id: Option<i64>,
    kind: &str,
    detail: Option<serde_json::Value>,
) {
    crate::services::cluster::audit::record(
        &state.pool,
        job_id,
        None,
        None,
        kind,
        detail.map(|value| value.to_string()),
    );
}

/// 连接成功后保存主控侧 relay 参数，供下次自动连接与断线重连使用
fn persist_master_relay(state: &AppState, payload: &RelayConnectPayload) -> Result<(), String> {
    let mut settings = state.settings();
    settings.relay_url = payload.url.trim().to_string();
    settings.relay_fingerprint = payload
        .fingerprint
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    settings.relay_tunnel_port = payload.tunnel_port.unwrap_or(DEFAULT_RELAY_TUNNEL_PORT);
    settings.relay_tls = payload.tls.unwrap_or(true);
    if let Ok(cipher) = crate::secret::encrypt(RELAY_ORG_KEY_AAD, payload.org_key.trim()) {
        settings.relay_org_key_enc = cipher;
    }
    state.update_settings(settings).map(|_| ())
}

/// 从机接入成功后保存参数与设备令牌，应用重启后可自动恢复在线
fn persist_agent_relay(
    state: &AppState,
    payload: &RelayAgentConnectPayload,
    device_token: &str,
) -> Result<(), String> {
    let mut settings = state.settings();
    settings.relay_agent_url = payload.url.trim().to_string();
    settings.relay_agent_org_id = payload.org_id.trim().to_string();
    settings.relay_agent_tunnel_port = payload.tunnel_port.unwrap_or(DEFAULT_RELAY_TUNNEL_PORT);
    settings.relay_agent_fingerprint = payload
        .fingerprint
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();
    settings.relay_agent_tls = payload.tls.unwrap_or(true);
    if !device_token.is_empty() {
        if let Ok(cipher) = crate::secret::encrypt(RELAY_AGENT_TOKEN_AAD, device_token) {
            settings.relay_agent_token_enc = cipher;
        }
    }
    state.update_settings(settings).map(|_| ())
}

/// 构造本机设备信息（主控与从机共用同一套核数/内存/预算口径）
fn local_relay_device(state: &AppState, name_override: Option<&str>) -> AgentDevice {
    let settings = state.settings();
    let budget = state.budget();
    let fallback = crate::services::cluster::server::local_node_name("relay-node");
    let name = name_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let value = settings.cluster_device_name.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        })
        .unwrap_or(fallback);
    AgentDevice {
        device_id: crate::services::cluster::presence::device_id_for(&state.data_dir),
        name,
        labels: Vec::new(),
        os: sysinfo::System::name().unwrap_or_default(),
        arch: std::env::consts::ARCH.to_string(),
        cores: budget.sources.cores,
        mem_gb: budget.sources.mem_gb,
        budget: budget.machine_limit,
        version: env!("CARGO_PKG_VERSION").to_string(),
        caps: vec!["relay".to_string(), "consent".to_string()],
        hardware_id: crate::services::cluster::identity::hardware_id(),
        node_no: crate::services::cluster::identity::node_no_from_hardware_id(
            &crate::services::cluster::identity::hardware_id(),
        ),
        runtime: "desktop".to_string(),
        trust_level: "owned".to_string(),
    }
}

/// 协议参数：端口、配对码有效期、心跳与时钟对齐口径
#[tauri::command]
pub fn cluster_protocol_info() -> ClusterProtocolInfo {
    ClusterProtocolInfo::default()
}

/// 本机可用于配对的地址：优先默认出口网卡的私网地址，再补 127.0.0.1
#[tauri::command]
pub fn cluster_local_addresses() -> Vec<String> {
    crate::services::cluster::local_addresses()
}

/// 创建主节点任务：绑定端口、生成配对码、等待从节点反向连接
#[tauri::command]
pub async fn cluster_master_create(
    state: State<'_, AppState>,
    app: AppHandle,
    payload: ClusterMasterStartPayload,
) -> Result<ClusterMasterSnapshot, String> {
    state.policy().ensure_lan(Some("0.0.0.0"))?;
    let mut payload = payload;
    if payload.wan_grace_sec.is_none() {
        payload.wan_grace_sec = Some(
            state
                .settings()
                .cluster_wan_reconnect_grace_sec
                .clamp(0, 120),
        );
    }
    let snapshot = state
        .cluster
        .create(
            state.pool.clone(),
            crate::services::cluster::tauri_host(&app),
            payload,
        )
        .await?;
    cluster_audit(
        &state,
        Some(snapshot.job_id),
        "job.created",
        Some(serde_json::json!({
            "target": snapshot.target,
            "planId": snapshot.plan_id,
            "masterParticipates": snapshot.master_participates,
        })),
    );
    Ok(snapshot)
}

/// 任务快照：前端每秒轮询或按 `cluster:master` 事件刷新
#[tauri::command]
pub fn cluster_master_snapshot(
    state: State<'_, AppState>,
    job_id: i64,
) -> Result<ClusterMasterSnapshot, String> {
    state.cluster.snapshot(job_id)
}

/// 当前进程内所有主节点任务
#[tauri::command]
pub fn cluster_master_sessions(state: State<'_, AppState>) -> Vec<ClusterMasterSnapshot> {
    state.cluster.snapshots()
}

/// 下发配置与并发分配，等待从节点回执与目标预检结果
#[tauri::command]
pub async fn cluster_master_prepare(
    state: State<'_, AppState>,
    job_id: i64,
    mode: Option<String>,
    weights: Option<Vec<ClusterNodeWeight>>,
) -> Result<ClusterMasterSnapshot, String> {
    // 离开配对阶段后不再允许新设备加入，取消尚未处理的公网邀请
    if let Some(job) = state
        .cluster_relay
        .jobs()
        .into_iter()
        .find(|item| item.local_job_id == job_id)
    {
        let relay = state.cluster_relay.clone();
        tauri::async_runtime::spawn(async move {
            let _ = relay.job_cancel_invites(&job.relay_job_id).await;
        });
    }
    let snapshot = state
        .cluster
        .prepare(job_id, mode, weights.unwrap_or_default())
        .await?;
    cluster_audit(&state, Some(job_id), "job.prepare", None);
    Ok(snapshot)
}

/// 全部节点就绪后同步开跑
#[tauri::command]
pub fn cluster_master_launch(
    state: State<'_, AppState>,
    job_id: i64,
) -> Result<ClusterMasterSnapshot, String> {
    let snapshot = state.cluster.launch(job_id)?;
    cluster_audit(&state, Some(job_id), "job.launch", None);
    Ok(snapshot)
}

/// 开启/关闭自动开始：全部从机就绪后由主控自动下发配置并开跑
#[tauri::command]
pub fn cluster_master_auto_start(
    state: State<'_, AppState>,
    job_id: i64,
    enabled: bool,
    mode: Option<String>,
) -> Result<ClusterMasterSnapshot, String> {
    let snapshot = state.cluster.set_auto_start(job_id, enabled, mode)?;
    cluster_audit(
        &state,
        Some(job_id),
        if enabled {
            "job.auto-start.on"
        } else {
            "job.auto-start.off"
        },
        None,
    );
    Ok(snapshot)
}

/// 关闭本地主控任务对应的公网任务。
///
/// 与 `cluster_relay_job_close` 保持同一套收尾：恢复创建前的自动接受开关、
/// 清空本次邀请设备集合，再异步关闭 relay 任务。同步部分先做，避免任务已进入
/// 终态后本地会话已被删除、状态无从恢复。
fn close_relay_job_for_local(state: &AppState, local_job_id: i64) {
    let Some(info) = state
        .cluster_relay
        .jobs()
        .into_iter()
        .find(|item| item.local_job_id == local_job_id)
    else {
        return;
    };
    let _ = state
        .cluster
        .set_auto_accept(local_job_id, info.previous_auto_accept);
    let _ = state.cluster.clear_relay_invited(local_job_id);
    let relay = state.cluster_relay.clone();
    tauri::async_runtime::spawn(async move {
        let _ = relay.job_close(&info.relay_job_id).await;
    });
}

/// 中止任务：准备阶段直接失败，运行阶段保留已收到数据并标记不完整
#[tauri::command]
pub fn cluster_master_abort(
    state: State<'_, AppState>,
    job_id: i64,
    reason: Option<String>,
) -> Result<ClusterMasterSnapshot, String> {
    let snapshot = state.cluster.abort(job_id, reason.clone())?;
    cluster_audit(
        &state,
        Some(job_id),
        "job.abort",
        Some(serde_json::json!({ "reason": reason })),
    );
    // 中止后任务已进入终态，同步关闭公网任务，避免遗留隧道
    close_relay_job_for_local(&state, job_id);
    Ok(snapshot)
}

/// 关闭并移除会话（运行中会先中止）
#[tauri::command]
pub fn cluster_master_close(state: State<'_, AppState>, job_id: i64) -> Result<(), String> {
    // 本地主控任务关闭时同步关闭对应公网任务，避免隧道继续指向已释放的端口
    close_relay_job_for_local(&state, job_id);
    let result = state.cluster.close(job_id);
    if result.is_ok() {
        cluster_audit(&state, Some(job_id), "job.close", None);
    }
    result
}

/// 节点最近 N 个每秒采样（AI 诊断用，默认 30，最多 300）
#[tauri::command]
pub fn cluster_node_samples(
    state: State<'_, AppState>,
    job_id: i64,
    node_id: String,
    limit: Option<usize>,
) -> Result<Vec<crate::services::cluster::protocol::SamplePayload>, String> {
    state.cluster.node_samples(job_id, &node_id, limit)
}

/// 变量体检：列出每个变量的来源、主节点是否有值与各从节点状态（不含变量值）
#[tauri::command]
pub fn cluster_var_audit(
    state: State<'_, AppState>,
    job_id: i64,
) -> Result<crate::services::cluster::protocol::VarAuditReport, String> {
    state.cluster.var_audit(job_id)
}

/// 接受一个待审批节点（审批配对）
#[tauri::command]
pub fn cluster_master_approve(
    state: State<'_, AppState>,
    job_id: i64,
    node_id: String,
) -> Result<ClusterMasterSnapshot, String> {
    state.cluster.approve(job_id, &node_id)
}

/// 拒绝一个待审批节点
#[tauri::command]
pub fn cluster_master_reject(
    state: State<'_, AppState>,
    job_id: i64,
    node_id: String,
    reason: Option<String>,
) -> Result<ClusterMasterSnapshot, String> {
    state.cluster.reject(job_id, &node_id, reason)
}

/// 本次任务自动接受加入申请
#[tauri::command]
pub fn cluster_master_auto_accept(
    state: State<'_, AppState>,
    job_id: i64,
    enabled: bool,
) -> Result<ClusterMasterSnapshot, String> {
    state.cluster.set_auto_accept(job_id, enabled)
}

/// 调整配对阶段的总并发（按每节点并发换算后调用）
#[tauri::command]
pub fn cluster_master_set_total(
    state: State<'_, AppState>,
    job_id: i64,
    total: u32,
) -> Result<ClusterMasterSnapshot, String> {
    state.cluster.set_total_concurrent(job_id, total)
}

/// 启动局域网发现监听（从节点侧）
#[tauri::command]
pub fn cluster_discovery_start() -> Result<DiscoveryStatus, String> {
    discovery::start_listener()?;
    Ok(discovery::status())
}

/// 停止局域网发现监听
#[tauri::command]
pub fn cluster_discovery_stop() -> DiscoveryStatus {
    discovery::stop_listener();
    discovery::status()
}

/// 发现状态：是否监听、端口与错误
#[tauri::command]
pub fn cluster_discovery_status() -> DiscoveryStatus {
    discovery::status()
}

/// 附近的主节点列表（6 秒内有 Beacon）
#[tauri::command]
pub fn cluster_discovery_list() -> Vec<DiscoveredMaster> {
    discovery::list_discovered()
}

/// 发现后申请加入：审批模式，等待主机接受
#[tauri::command]
pub fn cluster_join_discovered(
    state: State<'_, AppState>,
    app: AppHandle,
    master_addr: String,
    node_name: Option<String>,
) -> Result<ClusterSlaveSnapshot, String> {
    let master = parse_master_addr(&master_addr)?;
    state.policy().ensure_lan(Some(&master.host))?;
    state.cluster_slave.connect(
        state.pool.clone(),
        crate::services::cluster::tauri_host(&app),
        ClusterSlaveConnectPayload {
            master_addr,
            pair_code: String::new(),
            join_mode: Some("request".to_string()),
            invite_token: None,
            node_name,
        },
    )
}

/// 从节点加入主节点：反向连接、配对码换节点身份、本地解析环境后等待下发配置
#[tauri::command]
pub fn cluster_slave_connect(
    state: State<'_, AppState>,
    app: AppHandle,
    payload: ClusterSlaveConnectPayload,
) -> Result<ClusterSlaveSnapshot, String> {
    let master = parse_master_addr(&payload.master_addr)?;
    state.policy().ensure_lan(Some(&master.host))?;
    state.cluster_slave.connect(
        state.pool.clone(),
        crate::services::cluster::tauri_host(&app),
        payload,
    )
}

/// 从节点会话快照：前端可按 `cluster:slave` 事件刷新
#[tauri::command]
pub fn cluster_slave_snapshot(state: State<'_, AppState>) -> ClusterSlaveSnapshot {
    state.cluster_slave.snapshot()
}

/// 主动断开从节点会话：运行中会同时中止本机引擎
#[tauri::command]
pub fn cluster_slave_disconnect(state: State<'_, AppState>) -> Result<(), String> {
    state.cluster_slave.disconnect()
}

/* ---------- 公网 relay（P3：控制客户端 + 设备池） ---------- */

/// 证书指纹与首次信任不一致时直接拒绝；证书轮换需先显式重置信任
fn guard_relay_trust(state: &AppState, url: &str, fingerprint: Option<&str>) -> Result<(), String> {
    let Some(fingerprint) = fingerprint.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let Some(existing) = audit::relay_trust(&state.pool, url.trim()) else {
        return Ok(());
    };
    if !audit::same_fingerprint(&existing.fingerprint, fingerprint) {
        return Err(format!(
            "relay 证书指纹与首次信任的不一致：已信任 {}，本次 {}。\
             若证书确已轮换，请先在「公网设备池 → 连接参数」点「重置信任」再连接。",
            existing.fingerprint,
            audit::normalize_fingerprint(fingerprint)
        ));
    }
    Ok(())
}

/// 连接成功后记录信任关系；首次信任写一条审计
fn remember_relay_trust(state: &AppState, payload: &RelayConnectPayload, status: &RelayStatus) {
    let Some(fingerprint) = payload
        .fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return;
    };
    match audit::trust_relay(
        &state.pool,
        payload.url.trim(),
        status.relay_id.as_deref(),
        fingerprint,
        status.org_id.as_deref(),
    ) {
        Ok(first) => cluster_audit(
            state,
            None,
            if first {
                "relay.trusted"
            } else {
                "relay.connected"
            },
            Some(serde_json::json!({
                "url": payload.url,
                "relayId": status.relay_id,
                "orgId": status.org_id,
            })),
        ),
        Err(error) => log::warn!("记录 relay 信任失败：{error}"),
    }
}

/// 连接 relay 并完成组织注册；成功后保存参数以便下次自动连接
#[tauri::command]
pub async fn cluster_relay_connect(
    state: State<'_, AppState>,
    app: AppHandle,
    payload: RelayConnectPayload,
) -> Result<RelayStatus, String> {
    let saved = payload.clone();
    guard_relay_trust(&state, &payload.url, payload.fingerprint.as_deref())?;
    let status = state
        .cluster_relay
        .connect(Some(crate::services::cluster::tauri_host(&app)), payload)
        .await?;
    remember_relay_trust(&state, &saved, &status);
    // 落盘失败不影响本次连接，只记录日志；下次打开页面会提示重新输入
    if let Err(error) = persist_master_relay(&state, &saved) {
        log::warn!("保存 relay 连接参数失败：{error}");
    }
    Ok(status)
}

/// 使用保存的组织密钥自动连接 relay（前端进入页面或断线重连时调用）
#[tauri::command]
pub async fn cluster_relay_auto_connect(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RelayStatus, String> {
    let current = state.cluster_relay.status();
    if current.state == "connected" {
        return Ok(current);
    }
    let settings = state.settings();
    if settings.relay_url.trim().is_empty() {
        return Err("尚未保存 relay 地址，请先手动连接一次".to_string());
    }
    let org_key = crate::secret::decrypt(RELAY_ORG_KEY_AAD, &settings.relay_org_key_enc);
    if org_key.trim().is_empty() {
        return Err("尚未保存组织密钥，请先手动连接一次".to_string());
    }
    let payload = RelayConnectPayload {
        url: settings.relay_url.clone(),
        org_key,
        fingerprint: {
            let value = settings.relay_fingerprint.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        },
        name: None,
        tls: Some(settings.relay_tls),
        tunnel_port: Some(settings.relay_tunnel_port.max(1)),
    };
    guard_relay_trust(&state, &payload.url, payload.fingerprint.as_deref())?;
    let status = state
        .cluster_relay
        .connect(
            Some(crate::services::cluster::tauri_host(&app)),
            payload.clone(),
        )
        .await?;
    remember_relay_trust(&state, &payload, &status);
    Ok(status)
}

/// 主控/从机持久化设置视图：只返回是否已保存，不返回明文密钥
#[tauri::command]
pub fn cluster_relay_settings(state: State<'_, AppState>) -> serde_json::Value {
    let settings = state.settings();
    serde_json::json!({
        "master": {
            "url": settings.relay_url,
            "fingerprint": settings.relay_fingerprint,
            "tunnelPort": settings.relay_tunnel_port,
            "tls": settings.relay_tls,
            "hasOrgKey": !settings.relay_org_key_enc.trim().is_empty(),
            "autoConnect": settings.relay_auto_connect,
        },
        "agent": {
            "url": settings.relay_agent_url,
            "orgId": settings.relay_agent_org_id,
            "tunnelPort": settings.relay_agent_tunnel_port,
            "fingerprint": settings.relay_agent_fingerprint,
            "tls": settings.relay_agent_tls,
            "hasToken": !settings.relay_agent_token_enc.trim().is_empty(),
            "autoAccept": settings.relay_agent_auto_accept,
            "autoReconnect": settings.relay_agent_auto_reconnect,
        }
    })
}

/// 更新自动连接/自动接受/自动重连开关，或清除已保存的密钥
#[tauri::command]
pub fn cluster_relay_settings_set(
    state: State<'_, AppState>,
    auto_connect: Option<bool>,
    forget_org_key: Option<bool>,
    agent_auto_accept: Option<bool>,
    agent_auto_reconnect: Option<bool>,
    forget_agent_token: Option<bool>,
) -> Result<(), String> {
    let mut settings = state.settings();
    if let Some(value) = auto_connect {
        settings.relay_auto_connect = value;
    }
    if let Some(value) = agent_auto_accept {
        settings.relay_agent_auto_accept = value;
    }
    if let Some(value) = agent_auto_reconnect {
        settings.relay_agent_auto_reconnect = value;
    }
    if forget_org_key.unwrap_or(false) {
        settings.relay_org_key_enc.clear();
    }
    if forget_agent_token.unwrap_or(false) {
        settings.relay_agent_token_enc.clear();
    }
    state.update_settings(settings).map(|_| ())
}

/// 断开 relay 控制连接：先关闭公网任务，避免遗留隧道
#[tauri::command]
pub async fn cluster_relay_disconnect(state: State<'_, AppState>) -> Result<RelayStatus, String> {
    for job in state.cluster_relay.jobs() {
        let _ = state.cluster_relay.job_close(&job.relay_job_id).await;
        // 与关闭单个公网任务保持一致：恢复用户原来的自动接受开关
        let _ = state
            .cluster
            .set_auto_accept(job.local_job_id, job.previous_auto_accept);
        let _ = state.cluster.clear_relay_invited(job.local_job_id);
        let _ = state.cluster.detach_relay(job.local_job_id);
    }
    Ok(state.cluster_relay.disconnect().await)
}

/// 当前 relay 连接状态
#[tauri::command]
pub fn cluster_relay_status(state: State<'_, AppState>) -> RelayStatus {
    state.cluster_relay.status()
}

/// 生成登记票据（明文只在本次响应里出现）
#[tauri::command]
pub async fn cluster_relay_ticket_create(
    state: State<'_, AppState>,
    count: Option<u32>,
    ttl_sec: Option<i64>,
    max_uses: Option<u32>,
) -> Result<Vec<RelayTicket>, String> {
    let count = count.unwrap_or(1).clamp(1, 20);
    let ttl_sec = ttl_sec.unwrap_or(86_400).clamp(60, 30 * 86_400);
    let max_uses = max_uses.unwrap_or(1).clamp(1, 100);
    state
        .cluster_relay
        .ticket_create(count, ttl_sec, max_uses)
        .await
}

/// 票据列表（不返回明文）
#[tauri::command]
pub async fn cluster_relay_ticket_list(
    state: State<'_, AppState>,
) -> Result<Vec<RelayTicket>, String> {
    state.cluster_relay.ticket_list().await
}

/// 撤销登记票据
#[tauri::command]
pub async fn cluster_relay_ticket_revoke(
    state: State<'_, AppState>,
    ticket_id: String,
) -> Result<(), String> {
    state.cluster_relay.ticket_revoke(&ticket_id).await
}

/// 在线设备池
#[tauri::command]
pub async fn cluster_relay_pool_list(
    state: State<'_, AppState>,
) -> Result<Vec<PoolDevice>, String> {
    state.cluster_relay.pool_list().await
}

/// 把本地主控任务登记为 relay 公网任务（仅配对阶段可创建）
#[tauri::command]
pub async fn cluster_relay_job_create(
    state: State<'_, AppState>,
    local_job_id: i64,
    duration_sec: Option<i64>,
    name: Option<String>,
) -> Result<RelayJobInfo, String> {
    let snapshot = state.cluster.snapshot(local_job_id)?;
    if snapshot.status != "pairing" {
        return Err("只有配对阶段的主控任务才能创建公网任务".to_string());
    }
    // 公网任务默认拒绝：白名单为空或目标未命中都不允许创建，避免被当成压测跳板
    let allowlist = state.settings().cluster_target_allowlist;
    if !crate::services::cluster::target::allows(&allowlist, &snapshot.target) {
        return Err(format!(
            "目标「{}」不在公网压测白名单内。{}",
            snapshot.target,
            crate::services::cluster::target::summary(&allowlist)
        ));
    }
    if let Some(existing) = state
        .cluster_relay
        .jobs()
        .into_iter()
        .find(|item| item.local_job_id == local_job_id)
    {
        return Err(format!(
            "该主控任务已有公网任务：{}，请先关闭或直接使用",
            existing.relay_job_id
        ));
    }
    let summary = serde_json::json!({
        "name": name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(&snapshot.name),
        "masterName": snapshot.name,
        "target": snapshot.target,
        "concurrency": snapshot.total_concurrent,
        "durationSec": duration_sec,
        "sensitivePool": false,
    });
    let previous_auto_accept = snapshot.auto_accept;
    let job = state
        .cluster_relay
        .job_create(local_job_id, snapshot.port, previous_auto_accept, summary)
        .await?;
    if let Err(error) = state.cluster.set_auto_accept(local_job_id, true) {
        let _ = state.cluster_relay.job_close(&job.relay_job_id).await;
        return Err(format!("开启自动接受加入申请失败：{error}"));
    }
    // 记录传输方式：最终报告会标注经 relay 中转，便于事后区分公网与局域网任务
    let relay_id = state.cluster_relay.status().relay_id;
    if let Err(error) = state
        .cluster
        .set_relay_transport(local_job_id, relay_id.clone())
    {
        log::warn!("登记公网传输方式失败：{error}");
    }
    cluster_audit(
        &state,
        Some(local_job_id),
        "relay.jobCreated",
        Some(serde_json::json!({
            "relayJobId": job.relay_job_id,
            "relayId": relay_id,
            "target": snapshot.target,
            "durationSec": duration_sec,
        })),
    );
    Ok(job)
}

/// 邀请设备加入公网任务
#[tauri::command]
pub async fn cluster_relay_job_invite(
    state: State<'_, AppState>,
    job_id: String,
    device_ids: Vec<String>,
) -> Result<Vec<RelayInviteOutcome>, String> {
    let device_ids: Vec<String> = device_ids
        .into_iter()
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect();
    if device_ids.is_empty() {
        return Err("请选择要邀请的设备".to_string());
    }
    // 邀请前再次确认本地任务仍在配对阶段，并确保自动接受开启：
    // 避免用户中途关闭自动接受后，设备接受邀请却卡在待审批。
    let mut local_job_id = None;
    if let Some(info) = state
        .cluster_relay
        .jobs()
        .into_iter()
        .find(|item| item.relay_job_id == job_id)
    {
        let snapshot = state.cluster.snapshot(info.local_job_id)?;
        if snapshot.status != "pairing" {
            return Err("主控任务已离开配对阶段，不能再邀请新设备".to_string());
        }
        local_job_id = Some(info.local_job_id);
    }
    // 没有本地任务映射时不能继续：relay 加入需要按设备号授权，否则设备接受后必被拒绝
    let Some(local_job_id) = local_job_id else {
        return Err("公网任务与本地主控任务的映射已丢失，请重新创建公网任务".to_string());
    };
    state.cluster.set_auto_accept(local_job_id, true)?;
    // 先把待邀请设备登记到主控会话：relay 隧道回到主控时只有 127.0.0.1，
    // 必须按设备号放行，不能等邀请结果回来再登记（自动接受可能先到）
    state.cluster.add_relay_invited(local_job_id, &device_ids)?;
    let outcomes = match state
        .cluster_relay
        .job_invite(&job_id, device_ids.clone())
        .await
    {
        Ok(outcomes) => outcomes,
        Err(error) => {
            let _ = state
                .cluster
                .remove_relay_invited(local_job_id, &device_ids);
            return Err(error);
        }
    };
    // 未送达 / 被拒绝的设备不能继续保留加入授权
    let failed: Vec<String> = outcomes
        .iter()
        .filter(|item| item.status != "pending")
        .map(|item| item.device_id.clone())
        .collect();
    if !failed.is_empty() {
        let _ = state.cluster.remove_relay_invited(local_job_id, &failed);
    }
    cluster_audit(
        &state,
        Some(local_job_id),
        "relay.invite",
        Some(serde_json::json!({
            "relayJobId": job_id,
            "devices": device_ids,
            "results": outcomes.iter().map(|item| serde_json::json!({
                "deviceId": item.device_id,
                "status": item.status,
            })).collect::<Vec<_>>(),
        })),
    );
    Ok(outcomes)
}

/// 生成一次性任务码：临时施压端（通用包 / 容器）用短码自动登记并加入任务
#[tauri::command]
pub async fn cluster_relay_task_code_create(
    state: State<'_, AppState>,
    relay_job_id: String,
    ttl_sec: Option<u32>,
    max_uses: Option<u32>,
) -> Result<RelayTaskCode, String> {
    let code = state
        .cluster_relay
        .job_task_code_create(
            &relay_job_id,
            ttl_sec.unwrap_or(1800),
            max_uses.unwrap_or(1),
        )
        .await?;
    cluster_audit(
        &state,
        None,
        "relay.task_code.create",
        Some(serde_json::json!({
            "relayJobId": relay_job_id,
            "expiresAt": code.expires_at,
            "maxUses": code.max_uses,
        })),
    );
    Ok(code)
}

/// 撤销任务码（不传 code 时撤销该任务下全部任务码）
#[tauri::command]
pub async fn cluster_relay_task_code_revoke(
    state: State<'_, AppState>,
    relay_job_id: String,
    code: Option<String>,
) -> Result<u32, String> {
    let revoked = state
        .cluster_relay
        .job_task_code_revoke(&relay_job_id, code.as_deref())
        .await?;
    cluster_audit(
        &state,
        None,
        "relay.task_code.revoke",
        Some(serde_json::json!({
            "relayJobId": relay_job_id,
            "revoked": revoked,
        })),
    );
    Ok(revoked)
}

/// 取消公网任务下全部待处理邀请
#[tauri::command]
pub async fn cluster_relay_job_cancel_invites(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<(), String> {
    state.cluster_relay.job_cancel_invites(&job_id).await
}

/// 关闭公网任务（取消邀请并断开隧道）
#[tauri::command]
pub async fn cluster_relay_job_close(
    state: State<'_, AppState>,
    job_id: String,
) -> Result<(), String> {
    let info = state
        .cluster_relay
        .jobs()
        .into_iter()
        .find(|item| item.relay_job_id == job_id);
    state.cluster_relay.job_close(&job_id).await?;
    if let Some(info) = info {
        let _ = state
            .cluster
            .set_auto_accept(info.local_job_id, info.previous_auto_accept);
        let _ = state.cluster.clear_relay_invited(info.local_job_id);
        let _ = state.cluster.detach_relay(info.local_job_id);
        cluster_audit(
            &state,
            Some(info.local_job_id),
            "relay.jobClosed",
            Some(serde_json::json!({ "relayJobId": job_id })),
        );
    }
    Ok(())
}

/* ---------- relay agent：被邀请端 ---------- */

/// 用登记票据加入组织并保持在线；成功后持久化设备令牌供重启后自动恢复
#[tauri::command]
pub async fn cluster_relay_agent_connect(
    state: State<'_, AppState>,
    app: AppHandle,
    payload: RelayAgentConnectPayload,
) -> Result<RelayAgentStatus, String> {
    let saved = payload.clone();
    let device = local_relay_device(&state, payload.name.as_deref());
    let host: std::sync::Arc<dyn crate::services::cluster::host::ClusterApp> =
        crate::services::cluster::tauri_host(&app);
    let status = state
        .cluster_relay_agent
        .connect(Some(host), payload, device)
        .await?;
    let token = state.cluster_relay_agent.device_token();
    if let Err(error) = persist_agent_relay(&state, &saved, &token) {
        log::warn!("保存从机接入参数失败：{error}");
    }
    Ok(status)
}

/// 使用保存的设备令牌自动恢复从机在线（应用重启/断线重连时调用）
#[tauri::command]
pub async fn cluster_relay_agent_auto_connect(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<RelayAgentStatus, String> {
    let current = state.cluster_relay_agent.status();
    if current.state == "connected" {
        return Ok(current);
    }
    let settings = state.settings();
    if settings.relay_agent_url.trim().is_empty() || settings.relay_agent_org_id.trim().is_empty() {
        return Err("尚未保存从机接入参数，请先粘贴加入串接入一次".to_string());
    }
    // 优先用内存令牌（同进程断线），否则解密持久化令牌（应用重启）
    let mut token = state.cluster_relay_agent.device_token();
    if token.trim().is_empty() {
        token = crate::secret::decrypt(RELAY_AGENT_TOKEN_AAD, &settings.relay_agent_token_enc);
    }
    if token.trim().is_empty() {
        return Err("设备令牌已失效，请让主控重新生成加入串".to_string());
    }
    let payload = RelayAgentConnectPayload {
        url: settings.relay_agent_url.clone(),
        org_id: settings.relay_agent_org_id.clone(),
        ticket: String::new(),
        fingerprint: {
            let value = settings.relay_agent_fingerprint.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        },
        name: None,
        tls: Some(settings.relay_agent_tls),
        tunnel_port: Some(settings.relay_agent_tunnel_port.max(1)),
    };
    let device = local_relay_device(&state, None);
    let host: std::sync::Arc<dyn crate::services::cluster::host::ClusterApp> =
        crate::services::cluster::tauri_host(&app);
    state
        .cluster_relay_agent
        .connect(Some(host), payload, device)
        .await
}

/// 断开 relay agent 控制连接；进行中的公网任务同时中止
#[tauri::command]
pub async fn cluster_relay_agent_disconnect(
    state: State<'_, AppState>,
) -> Result<RelayAgentStatus, String> {
    let status = state.cluster_relay_agent.status();
    let next = state.cluster_relay_agent.disconnect().await;
    if status.active_job_id.is_some() {
        let _ = state.cluster_slave.disconnect();
    }
    Ok(next)
}

/// agent 连接状态与收到的邀请
#[tauri::command]
pub fn cluster_relay_agent_status(state: State<'_, AppState>) -> RelayAgentStatus {
    state.cluster_relay_agent.status()
}

/// 是否允许被邀请（心跳同步给 relay）
#[tauri::command]
pub fn cluster_relay_agent_allow_invite(
    state: State<'_, AppState>,
    enabled: bool,
) -> RelayAgentStatus {
    state.cluster_relay_agent.set_allow_invite(enabled)
}

/// 处理邀请：接受后建立隧道并加入主控任务；拒绝只回执
#[tauri::command]
pub async fn cluster_relay_agent_invite_respond(
    state: State<'_, AppState>,
    app: AppHandle,
    invite_id: String,
    accept: bool,
) -> Result<RelayAgentStatus, String> {
    if !accept {
        return state.cluster_relay_agent.reject_invite(&invite_id).await;
    }
    let slave = state.cluster_slave.snapshot();
    if !matches!(
        slave.status.as_str(),
        "idle" | "done" | "lost" | "left" | "rejected"
    ) {
        return Err("本机已有从节点会话在进行中，请先在「从节点」断开".to_string());
    }
    let settings = state.settings();
    let node_name = settings.cluster_device_name.trim().to_string();
    let node_name = if node_name.is_empty() {
        crate::services::cluster::server::local_node_name("relay-node")
    } else {
        node_name
    };
    // 与主控侧校验保持一致：超长名称直接截断，避免接受邀请后才失败
    let node_name: String = node_name.chars().take(64).collect();
    let host: std::sync::Arc<dyn crate::services::cluster::host::ClusterApp> =
        crate::services::cluster::tauri_host(&app);
    state
        .cluster_relay_agent
        .accept_and_join(
            host,
            state.pool.clone(),
            state.cluster_slave.clone(),
            &invite_id,
            node_name,
        )
        .await
}

/// 公网目标白名单（默认拒绝，空数组表示全部拒绝）
#[tauri::command]
pub fn cluster_relay_allowlist_get(state: State<'_, AppState>) -> Vec<String> {
    state.settings().cluster_target_allowlist
}

/// 保存公网目标白名单：逐条校验格式并去重，非法规则直接报错
#[tauri::command]
pub fn cluster_relay_allowlist_set(
    state: State<'_, AppState>,
    entries: Vec<String>,
) -> Result<Vec<String>, String> {
    let normalized = crate::services::cluster::target::normalize_entries(&entries)?;
    let mut settings = state.settings();
    settings.cluster_target_allowlist = normalized.clone();
    state.update_settings(settings)?;
    cluster_audit(
        &state,
        None,
        "allowlist.updated",
        Some(serde_json::json!({ "count": normalized.len(), "entries": normalized })),
    );
    Ok(normalized)
}

/// 主控侧调度审计（最近 N 条，默认 100）
#[tauri::command]
pub fn cluster_audit_list(
    state: State<'_, AppState>,
    job_id: Option<i64>,
    limit: Option<usize>,
) -> Result<Vec<audit::ClusterAuditEntry>, String> {
    audit::list(&state.pool, job_id, limit.unwrap_or(100))
}

/// 已信任的 relay：首次连接固化证书指纹，之后的连接都按它校验
#[tauri::command]
pub fn cluster_relay_trusted(state: State<'_, AppState>) -> Vec<audit::TrustedRelay> {
    audit::relay_trusted_list(&state.pool)
}

/// 清除某个 relay 的信任（证书轮换或换服务器后由运维显式重置）
#[tauri::command]
pub fn cluster_relay_trust_reset(state: State<'_, AppState>, url: String) -> Result<(), String> {
    let url = url.trim().to_string();
    if url.is_empty() {
        return Err("relay 地址不能为空".to_string());
    }
    audit::reset_relay_trust(&state.pool, &url)?;
    cluster_audit(
        &state,
        None,
        "relay.trustReset",
        Some(serde_json::json!({ "url": url })),
    );
    Ok(())
}

/// 任务 journal：主控异常退出后仍可查看节点游标与收到多少采样
#[tauri::command]
pub fn cluster_journal_get(state: State<'_, AppState>, job_id: i64) -> Option<audit::JobJournal> {
    audit::journal(&state.pool, job_id)
}

/// 一键诊断包：任务、节点时间线、relay 状态与最近错误，脱敏后可直接贴给排障人员
#[tauri::command]
pub fn cluster_diagnostics(
    state: State<'_, AppState>,
    job_id: i64,
) -> Result<serde_json::Value, String> {
    let snapshot = state.cluster.snapshot(job_id)?;
    let relay = state.cluster_relay.status();
    let nodes: Vec<serde_json::Value> = snapshot
        .nodes
        .iter()
        .map(|node| {
            serde_json::json!({
                "name": node.name,
                "role": node.role,
                "status": node.status,
                "addr": node.addr,
                "deviceId": node.device_id,
                "facts": node.facts,
                "capacity": node.capacity,
                "transport": node.transport,
                "relayId": node.relay_id,
                "concurrent": node.concurrent,
                "quota": node.quota,
                "qps": node.qps,
                "health": node.health,
                "clockOffsetMs": node.clock_offset_ms,
                "clockUncertaintyMs": node.clock_uncertainty_ms,
                "droppedSamples": node.dropped_samples,
                "error": node.error,
                "events": node.events,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "generatedAt": crate::util::now_ms(),
        "platform": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "job": {
            "id": snapshot.job_id,
            "name": snapshot.name,
            "target": snapshot.target,
            "method": snapshot.method,
            "status": snapshot.status,
            "totalConcurrent": snapshot.total_concurrent,
            "incomplete": snapshot.incomplete,
            "message": snapshot.message,
            "createdAt": snapshot.created_at,
            "relayId": snapshot.relay_id,
        },
        "relay": {
            "state": relay.state,
            "relayId": relay.relay_id,
            "orgId": relay.org_id,
            "role": relay.role,
            "lastError": relay.last_error,
            "deviceCount": relay.device_count,
            "ticketCount": relay.ticket_count,
        },
        "nodes": nodes,
        "invites": snapshot.invites,
        "journal": audit::journal(&state.pool, job_id),
        "recentAudit": audit::list(&state.pool, Some(job_id), 30).unwrap_or_default(),
    }))
}

/* ---------- 设备在场发现与邀请 ---------- */
/// 启动设备发现与邀请监听（端口 17803；名称 / 策略取自设置）
#[tauri::command]
pub fn cluster_presence_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PresenceStatus, String> {
    let settings = state.settings();
    presence::start(
        crate::services::cluster::tauri_host(&app),
        &state.data_dir,
        &settings.cluster_device_name,
        settings.cluster_presence_enabled,
        &settings.cluster_invite_policy,
    )?;
    Ok(presence::status())
}

/// 停止设备发现：不再广播，也不再接受邀请
#[tauri::command]
pub fn cluster_presence_stop() -> PresenceStatus {
    presence::stop();
    presence::status()
}

/// 在场状态：是否运行、本机身份、在线设备数、错误
#[tauri::command]
pub fn cluster_presence_status() -> PresenceStatus {
    presence::status()
}

/// 当前在线设备（按可邀请与最近活跃排序）
#[tauri::command]
pub fn cluster_presence_list() -> Vec<DiscoveredPeer> {
    presence::list_peers()
}

/// 主节点向在线设备发起邀请，等待对方在本机确认
#[tauri::command]
pub async fn cluster_invite_send(
    state: State<'_, AppState>,
    job_id: i64,
    host: String,
    port: u16,
    device_id: Option<String>,
) -> Result<MasterInvite, String> {
    presence::send_invite(state.inner(), job_id, &host, port, device_id).await
}

/// 被邀请方处理邀请：接受后立即反向连接主节点
#[tauri::command]
pub fn cluster_invite_respond(
    app: AppHandle,
    request_id: String,
    accept: bool,
) -> Result<crate::services::cluster::protocol::ClusterSlaveSnapshot, String> {
    presence::respond(
        &crate::services::cluster::tauri_host(&app),
        &request_id,
        accept,
    )
}

/* ---------- 历史记录 ---------- */

/// 主节点任务历史（分页）；状态与关键字传空串表示不过滤
#[tauri::command]
pub fn cluster_jobs_list(
    state: State<'_, AppState>,
    page: Option<u32>,
    page_size: Option<u32>,
    status: Option<String>,
    keyword: Option<String>,
) -> Result<ClusterJobPage, String> {
    history::list_jobs(
        &state.pool,
        page.unwrap_or(1).max(1),
        page_size.unwrap_or(20).clamp(1, 100),
        status.as_deref().unwrap_or(""),
        keyword.as_deref().unwrap_or(""),
    )
}

/// 主节点任务详情：任务本身 + 节点明细
#[tauri::command]
pub fn cluster_job_detail(
    state: State<'_, AppState>,
    job_id: i64,
) -> Result<ClusterJobDetail, String> {
    history::job_detail(&state.pool, job_id)
}

/// 清理已结束的任务历史；`keep_days` 为 0 时清空全部已结束任务
#[tauri::command]
pub fn cluster_jobs_clear(
    state: State<'_, AppState>,
    keep_days: Option<i64>,
) -> Result<u32, String> {
    history::clear_jobs(&state.pool, keep_days.unwrap_or(0))
}

/// 从节点参与记录：本机连过的主节点与任务
#[tauri::command]
pub fn cluster_slave_history_list(
    state: State<'_, AppState>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<Vec<ClusterSlaveHistoryItem>, String> {
    history::list_slave_history(
        &state.pool,
        limit.unwrap_or(50).clamp(1, 200),
        offset.unwrap_or(0),
    )
}

/// 清空从节点参与记录
#[tauri::command]
pub fn cluster_slave_history_clear(state: State<'_, AppState>) -> Result<u32, String> {
    history::clear_slave_history(&state.pool)
}
