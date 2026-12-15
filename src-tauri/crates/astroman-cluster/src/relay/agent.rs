//! relay agent 控制客户端：组织登记、心跳、邀请同意与隧道接入。
//!
//! 工作方式：
//! 1. 用登记票据 `agent.enroll` 绑定组织与设备身份；
//! 2. 每 3 秒上报状态与「允许邀请」开关；
//! 3. 收到 `agent.events(invite)` 后由用户在本机确认；
//! 4. 接受后 relay 下发一次性隧道票据，agent 在本地开一个回环 TCP 端口，
//!    把隧道字节拼接为本地连接，再复用现有 `ClusterSlave` 加入主控任务。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, Notify};

use super::control::{is_loopback, parse_relay_url, send_line};
use super::tls;
use crate::client::{ClusterSlave, ClusterSlaveConnectPayload};
use crate::host::ClusterApp;
use astroman_proto::util::now_ms;
use astroman_proto::DbPool;

/// agent 状态事件：连接、允许邀请、进行中的任务
pub const EVENT_RELAY_AGENT: &str = "cluster:relay-agent";
/// 新邀请事件：前端据此弹出同意弹窗
pub const EVENT_RELAY_INVITE: &str = "cluster:relay-invite";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(3);
const TUNNEL_WAIT: Duration = Duration::from_secs(10);
/// 等待本地从节点接入隧道端口的窗口：从节点首次连接、控制面抖动都在这个窗口内完成
const LOCAL_ACCEPT_TIMEOUT: Duration = Duration::from_secs(30);
/// 隧道断开后等待 relay 重新签发票据的时间：覆盖主控 15 秒宽限与 relay 30 秒配对超时
const RESUME_TICKET_WAIT: Duration = Duration::from_secs(45);
const MAX_LINE_BYTES: usize = 1024 * 1024;
const DEFAULT_TUNNEL_PORT: u16 = 8443;

/// agent 连接 relay 的入参（前端 camelCase）。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayAgentConnectPayload {
    pub url: String,
    pub org_id: String,
    pub ticket: String,
    #[serde(default)]
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tls: Option<bool>,
    #[serde(default)]
    pub tunnel_port: Option<u16>,
}

/// 登记时上报的设备信息。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDevice {
    pub device_id: String,
    pub name: String,
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub cores: u32,
    pub mem_gb: f64,
    pub budget: u32,
    pub version: String,
    pub caps: Vec<String>,
    #[serde(default)]
    pub hardware_id: String,
    #[serde(default)]
    pub node_no: String,
    #[serde(default)]
    pub runtime: String,
    #[serde(default)]
    pub trust_level: String,
}

/// 收到的一条邀请。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RelayInvite {
    pub invite_id: String,
    pub job_id: String,
    pub master_name: String,
    pub name: String,
    pub target: Option<String>,
    pub concurrency: Option<u32>,
    pub duration_sec: Option<i64>,
    pub expires_at: i64,
    /// pending / accepted / rejected / cancelled / timeout
    pub status: String,
    pub received_at: i64,
}

/// agent 侧状态摘要。
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelayAgentStatus {
    pub state: String,
    pub relay_id: Option<String>,
    pub org_id: Option<String>,
    pub device_id: Option<String>,
    pub last_error: Option<String>,
    pub connected_at: Option<i64>,
    pub allow_invite: bool,
    pub active_job_id: Option<String>,
    pub active_tunnel_id: Option<String>,
    pub invites: Vec<RelayInvite>,
}

struct TunnelTicket {
    tunnel_id: String,
    ticket: String,
    job_id: String,
    expires_at: i64,
}

/// 一次连接尝试所需的参数，避免 `start_connection` 参数过多。
struct AgentConnectTarget<'a> {
    host: &'a str,
    port: u16,
    use_tls: bool,
    org_id: &'a str,
    ticket: &'a str,
    reconnect_token: Option<&'a str>,
    device: &'a AgentDevice,
    task_code: &'a str,
}

struct Inner {
    status: RelayAgentStatus,
    app: Option<Arc<dyn ClusterApp>>,
    writer: Option<mpsc::Sender<String>>,
    pending: HashMap<String, oneshot::Sender<Result<Value, String>>>,
    /// 控制面任务：读写与心跳，控制连接重建时整体替换
    tasks: Vec<tokio::task::JoinHandle<()>>,
    /// 隧道桥接任务：控制面断线重连时必须保留，否则会打断正在跑的压测
    bridge_tasks: Vec<tokio::task::JoinHandle<()>>,
    stop: Option<Arc<AtomicBool>>,
    next_id: u64,
    host: String,
    tunnel_port: u16,
    use_tls: bool,
    fingerprint: Option<String>,
    device: Option<AgentDevice>,
    /// 登记成功后由 relay 签发的设备令牌：同一进程内断线可用它重连，无需新票据
    device_token: String,
    /// tunnelId → 已下发但尚未使用的票据
    tunnel_tickets: HashMap<String, TunnelTicket>,
    ticket_notify: Arc<Notify>,
    /// 一次性任务码（claimJob 登记路径使用）
    task_code: String,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            status: RelayAgentStatus {
                state: "disconnected".to_string(),
                ..Default::default()
            },
            app: None,
            writer: None,
            pending: HashMap::new(),
            tasks: Vec::new(),
            bridge_tasks: Vec::new(),
            stop: None,
            next_id: 0,
            host: String::new(),
            tunnel_port: DEFAULT_TUNNEL_PORT,
            use_tls: true,
            fingerprint: None,
            device: None,
            device_token: String::new(),
            tunnel_tickets: HashMap::new(),
            ticket_notify: Arc::new(Notify::new()),
            task_code: String::new(),
        }
    }
}

/// 被邀请端 relay 客户端；由 `AppState` 持有，进程内单例。
#[derive(Clone, Default)]
pub struct RelayAgentClient {
    inner: Arc<Mutex<Inner>>,
}

impl RelayAgentClient {
    pub fn status(&self) -> RelayAgentStatus {
        self.inner.lock().status.clone()
    }

    /// 当前设备令牌（仅用于加密落盘；空串表示尚未登记成功）
    pub fn device_token(&self) -> String {
        self.inner.lock().device_token.clone()
    }

    /// 用一次性任务码登记并加入任务（临时设备，跑完即退）；登记后设备令牌只存在内存
    pub async fn connect_with_task_code(
        &self,
        app: Option<Arc<dyn ClusterApp>>,
        payload: RelayAgentConnectPayload,
        device: AgentDevice,
        task_code: &str,
    ) -> Result<RelayAgentStatus, String> {
        let code = task_code.trim().to_uppercase();
        if code.is_empty() {
            return Err("任务码不能为空".to_string());
        }
        self.inner.lock().task_code = code;
        let result = self.connect(app, payload, device).await;
        self.inner.lock().task_code.clear();
        result
    }

    /// 任务码认领后：等待 relay 推送的隧道票据并接入主控任务
    pub async fn join_claimed(
        &self,
        app: Arc<dyn ClusterApp>,
        pool: DbPool,
        slave: ClusterSlave,
        job_id: &str,
        node_name: String,
    ) -> Result<(), String> {
        let tunnel = self
            .wait_job_ticket(job_id)
            .await
            .ok_or_else(|| "等待 relay 隧道票据超时".to_string())?;
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|error| format!("打开本地隧道端口失败：{error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("读取本地隧道端口失败：{error}"))?
            .port();
        slave.connect_with(
            pool,
            app.clone(),
            ClusterSlaveConnectPayload {
                master_addr: format!("127.0.0.1:{port}"),
                pair_code: String::new(),
                join_mode: Some("relay".to_string()),
                invite_token: None,
                node_name: Some(node_name),
            },
        )?;
        let client = self.clone();
        let bridge_slave = slave.clone();
        let job_id = job_id.to_string();
        let bridges = crate::spawn_task(async move {
            if let Err(error) = client
                .start_bridge(tunnel, listener, bridge_slave, Some(app), job_id)
                .await
            {
                log::warn!("relay 隧道最终结束：{error}");
            }
        });
        self.inner.lock().bridge_tasks.push(bridges);
        Ok(())
    }

    async fn wait_job_ticket(&self, job_id: &str) -> Option<TunnelTicket> {
        let deadline = Instant::now() + TUNNEL_WAIT;
        loop {
            {
                let mut inner = self.inner.lock();
                let found = inner
                    .tunnel_tickets
                    .iter()
                    .find(|(_, ticket)| ticket.job_id == job_id)
                    .map(|(id, _)| id.clone());
                if let Some(id) = found {
                    return inner.tunnel_tickets.remove(&id);
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            let notify = self.inner.lock().ticket_notify.clone();
            let _ = tokio::time::timeout(Duration::from_millis(300), notify.notified()).await;
        }
    }

    /// 恢复已保存的设备身份与令牌（进程重启后免票据重连，通用包使用）
    pub fn restore_device(&self, device_id: &str, device_token: &str) {
        let mut inner = self.inner.lock();
        let device_id = device_id.trim();
        inner.status.device_id = if device_id.is_empty() {
            None
        } else {
            Some(device_id.to_string())
        };
        inner.device_token = device_token.trim().to_string();
    }

    /// 登记并连接 relay；成功后开始心跳与邀请接收。
    pub async fn connect(
        &self,
        app: Option<Arc<dyn ClusterApp>>,
        payload: RelayAgentConnectPayload,
        device: AgentDevice,
    ) -> Result<RelayAgentStatus, String> {
        // 同一进程内断线重连：优先复用已登记的设备令牌，避免再消耗一张票据；
        // 进行中的隧道状态也要保留，否则心跳会把设备误报为空闲。
        let (
            reuse_token,
            reuse_device_id,
            active_job,
            active_tunnel,
            prev_host,
            prev_org,
            prev_allow,
            prev_invites,
            task_code,
        ) = {
            let inner = self.inner.lock();
            (
                inner.device_token.clone(),
                inner.status.device_id.clone().unwrap_or_default(),
                inner.status.active_job_id.clone(),
                inner.status.active_tunnel_id.clone(),
                inner.host.clone(),
                inner.status.org_id.clone(),
                inner.status.allow_invite,
                inner.status.invites.clone(),
                inner.task_code.clone(),
            )
        };
        let (host, port) = parse_relay_url(&payload.url)?;
        let use_tls = payload.tls.unwrap_or(true);
        if !use_tls && !is_loopback(&host) {
            return Err("明文连接仅允许回环地址；公网必须启用 TLS".to_string());
        }
        let org_id = payload.org_id.trim().to_string();
        if org_id.is_empty()
            && task_code.is_empty()
            && !(payload.ticket.trim().is_empty() && !reuse_token.is_empty())
        {
            return Err("组织 ID 不能为空".to_string());
        }
        // 隧道仍在工作时不允许切到别的 relay / 组织，避免心跳上报到错误服务端
        if active_job.is_some()
            && (!prev_host.eq_ignore_ascii_case(&host)
                || prev_org.as_deref() != Some(org_id.as_str()))
        {
            return Err("公网任务进行中，不能切换 relay 或组织；请先结束当前任务".to_string());
        }
        // 只替换控制面：断线重连期间隧道桥接、票据与邀请记录都要原样保留
        self.shutdown_control().await;
        let ticket = payload.ticket.trim().to_string();
        if ticket.is_empty() && reuse_token.is_empty() && task_code.is_empty() {
            return Err(
                "登记票据不能为空；应用重启后设备令牌不再保留，请让主控重新生成加入串".to_string(),
            );
        }
        let tunnel_port = payload.tunnel_port.unwrap_or(DEFAULT_TUNNEL_PORT);
        if tunnel_port == 0 {
            return Err("隧道端口不合法".to_string());
        }
        {
            let mut inner = self.inner.lock();
            inner.app = app;
            inner.host = host.clone();
            inner.tunnel_port = tunnel_port;
            inner.use_tls = use_tls;
            inner.fingerprint = payload
                .fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            inner.device = Some(device.clone());
            inner.status = RelayAgentStatus {
                state: "connecting".to_string(),
                org_id: Some(org_id.clone()),
                // 首次接入默认允许邀请；已登记过的设备沿用用户上次的开关
                allow_invite: if reuse_token.is_empty() {
                    true
                } else {
                    prev_allow
                },
                active_job_id: active_job,
                active_tunnel_id: active_tunnel,
                device_id: if ticket.is_empty() && !reuse_device_id.is_empty() {
                    Some(reuse_device_id.clone())
                } else {
                    None
                },
                // 邀请记录跟着设备走，控制面重连不能把待确认邀请清掉
                invites: prev_invites,
                ..Default::default()
            };
        }
        self.emit_status();

        let reconnect_token =
            if ticket.is_empty() && task_code.is_empty() && !reuse_token.is_empty() {
                Some(reuse_token.as_str())
            } else {
                None
            };
        let result = self
            .start_connection(AgentConnectTarget {
                host: &host,
                port,
                use_tls,
                org_id: &org_id,
                ticket: &ticket,
                reconnect_token,
                device: &device,
                task_code: &task_code,
            })
            .await;
        match result {
            Ok(device_id) => {
                self.update_status(|status| {
                    status.state = "connected".to_string();
                    status.device_id = Some(device_id);
                    if !org_id.is_empty() {
                        status.org_id = Some(org_id.clone());
                    }
                    status.connected_at = Some(now_ms());
                    status.last_error = None;
                });
                Ok(self.status())
            }
            Err(error) => {
                // 连接失败同样只清控制面，已建立的隧道继续跑
                self.shutdown_control().await;
                self.update_status(|status| {
                    status.state = "error".to_string();
                    status.last_error = Some(error.clone());
                });
                Err(error)
            }
        }
    }

    pub async fn disconnect(&self) -> RelayAgentStatus {
        self.shutdown(true).await
    }

    /// 本机是否允许被邀请；心跳会同步给 relay。
    pub fn set_allow_invite(&self, enabled: bool) -> RelayAgentStatus {
        self.update_status(|status| status.allow_invite = enabled);
        self.status()
    }

    /// 拒绝邀请。
    pub async fn reject_invite(&self, invite_id: &str) -> Result<RelayAgentStatus, String> {
        self.request(
            "invite.respond",
            json!({ "inviteId": invite_id, "accept": false }),
        )
        .await?;
        self.mark_invite(invite_id, "rejected");
        Ok(self.status())
    }

    /// 接受邀请并接入主控任务。
    ///
    /// 顺序：回执同意 → 等隧道票据 → 开回环端口 → 复用 ClusterSlave 连本地端口
    /// → 连 relay 隧道并拼接。本地端口对现有协议完全透明。
    pub async fn accept_and_join(
        &self,
        app: Arc<dyn ClusterApp>,
        pool: DbPool,
        slave: ClusterSlave,
        invite_id: &str,
        node_name: String,
    ) -> Result<RelayAgentStatus, String> {
        if self.inner.lock().status.active_job_id.is_some() {
            return Err("已有公网任务在进行中，请先结束当前任务".to_string());
        }
        let invite = self
            .inner
            .lock()
            .status
            .invites
            .iter()
            .find(|item| item.invite_id == invite_id)
            .cloned()
            .ok_or_else(|| "邀请不存在或已失效".to_string())?;
        if invite.status != "pending" {
            return Err("该邀请已处理".to_string());
        }
        if invite.expires_at > 0 && invite.expires_at <= now_ms() {
            self.mark_invite(invite_id, "timeout");
            return Err("邀请已过期，请让主控重新邀请".to_string());
        }

        let response = self
            .request(
                "invite.respond",
                json!({ "inviteId": invite_id, "accept": true }),
            )
            .await?;
        self.mark_invite(invite_id, "accepted");
        let tunnel_id = response
            .get("tunnelId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "relay 未返回隧道信息，请让主控重新邀请".to_string())?
            .to_string();
        let tunnel = self.wait_tunnel(&tunnel_id).await?;

        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|error| format!("打开本地隧道端口失败：{error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("读取本地隧道端口失败：{error}"))?
            .port();
        let snapshot = slave.connect_with(
            pool,
            app.clone(),
            ClusterSlaveConnectPayload {
                master_addr: format!("127.0.0.1:{port}"),
                pair_code: String::new(),
                // relay 加入必须走专用模式：主控侧隧道都来自 127.0.0.1，
                // 用 request 模式会被局域网「5 秒/IP 一次」误杀
                join_mode: Some("relay".to_string()),
                invite_token: None,
                node_name: Some(node_name),
            },
        );
        if let Err(error) = snapshot {
            return Err(format!("加入主控任务失败：{error}"));
        }

        // 桥接循环贯穿整个任务：断线后等 relay 重新签发票据并替换上游连接。
        // 不能在这里 await，否则「接受邀请」接口会一直挂到任务结束。
        let client = self.clone();
        let bridge_slave = slave.clone();
        let bridges = crate::spawn_task(async move {
            if let Err(error) = client
                .start_bridge(
                    tunnel,
                    listener,
                    bridge_slave,
                    Some(app),
                    invite.job_id.clone(),
                )
                .await
            {
                log::warn!("relay 隧道最终结束：{error}");
            }
        });
        // 观察本地从节点会话：主控拒绝或隧道失败时把原因写回邀请状态，
        // 否则页面只看到「已接受」，用户不知道卡在哪一步
        let monitor = self.clone();
        let observed = slave.clone();
        let watched_invite = invite_id.to_string();
        let watcher = crate::spawn_task(async move {
            // 覆盖主控 120 秒审批等待与随后准备阶段：主控晚一点拒绝也能把原因写回邀请
            for _ in 0..150 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let snapshot = observed.snapshot();
                match snapshot.status.as_str() {
                    "rejected" | "lost" => {
                        monitor.mark_invite_failed(
                            &watched_invite,
                            snapshot
                                .error
                                .unwrap_or_else(|| "加入主控任务失败".to_string()),
                        );
                        return;
                    }
                    "pending" | "pairing" | "pairReady" | "preparing" | "preflight" | "ready"
                    | "running" => return,
                    _ => {}
                }
            }
        });
        {
            let mut inner = self.inner.lock();
            // 桥接任务单独存放：控制面重连只替换 tasks，不能动这里
            inner.bridge_tasks.retain(|task| !task.is_finished());
            inner.bridge_tasks.push(bridges);
            inner.bridge_tasks.push(watcher);
        }
        Ok(self.status())
    }

    /* ---------- 连接与读写 ---------- */

    async fn start_connection(&self, target: AgentConnectTarget<'_>) -> Result<String, String> {
        let (read_half, write_half): (
            Box<dyn AsyncRead + Unpin + Send>,
            Box<dyn AsyncWrite + Unpin + Send>,
        ) = if target.use_tls {
            let fingerprint = self.inner.lock().fingerprint.clone();
            let stream = tls::connect(target.host, target.port, fingerprint.as_deref()).await?;
            let (read, write) = tokio::io::split(stream);
            (Box::new(read), Box::new(write))
        } else {
            let stream = tokio::time::timeout(
                CONNECT_TIMEOUT,
                TcpStream::connect((target.host, target.port)),
            )
            .await
            .map_err(|_| format!("连接 relay {}:{} 超时", target.host, target.port))?
            .map_err(|error| format!("连接 relay {}:{} 失败：{error}", target.host, target.port))?;
            let (read, write) = tokio::io::split(stream);
            (Box::new(read), Box::new(write))
        };
        self.start_io(read_half, write_half, target).await
    }

    async fn start_io(
        &self,
        read_half: Box<dyn AsyncRead + Unpin + Send>,
        write_half: Box<dyn AsyncWrite + Unpin + Send>,
        target: AgentConnectTarget<'_>,
    ) -> Result<String, String> {
        let (tx, rx) = mpsc::channel::<String>(64);
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner.lock();
            inner.writer = Some(tx.clone());
            inner.stop = Some(stop.clone());
        }
        let writer_task = crate::spawn_task(writer_loop(write_half, rx));
        let reader_inner = self.inner.clone();
        let reader_task = crate::spawn_task(reader_loop(reader_inner, read_half));
        let heartbeat_inner = self.inner.clone();
        let heartbeat_task =
            crate::spawn_task(heartbeat_loop(heartbeat_inner, tx.clone(), stop.clone()));
        {
            let mut inner = self.inner.lock();
            inner.tasks.push(writer_task);
            inner.tasks.push(reader_task);
            inner.tasks.push(heartbeat_task);
        }

        send_line(
            &tx,
            &json!({
                "type": "hello",
                "v": 1,
                "role": "agent",
                "token": target.reconnect_token.unwrap_or_default(),
                "orgId": target.org_id,
                "deviceId": target.device.device_id,
                "ts": now_ms(),
            }),
        )
        .await?;

        // 一次性任务码：claimJob 完成登记 + 接受邀请，事务内下发临时设备令牌
        if !target.task_code.is_empty() {
            let response = self
                .request(
                    "agent.claimJob",
                    json!({
                        "code": target.task_code,
                        "device": target.device,
                    }),
                )
                .await?;
            let device_id = response
                .get("deviceId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "relay 未返回设备 ID".to_string())?
                .to_string();
            let device_token = response
                .get("deviceToken")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let job_id = response
                .get("jobId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let org_id = response
                .get("orgId")
                .and_then(Value::as_str)
                .map(str::to_string);
            {
                let mut inner = self.inner.lock();
                if !device_token.is_empty() {
                    inner.device_token = device_token;
                }
                if let Some(job_id) = job_id {
                    inner.status.active_job_id = Some(job_id);
                }
                if let Some(org_id) = org_id {
                    inner.status.org_id = Some(org_id);
                }
            }
            let _ = target.ticket;
            return Ok(device_id);
        }

        // 复用设备令牌重连：hello 本身没有响应，必须用一条需要 agent 身份的命令
        // 验证鉴权结果；ping 不校验身份，不能作为重连成功的依据。
        if target.reconnect_token.is_some() {
            let allow_invite = self.inner.lock().status.allow_invite;
            self.request(
                "agent.heartbeat",
                json!({
                    "ts": now_ms(),
                    "state": "idle",
                    "allowInvite": allow_invite,
                    "version": env!("CARGO_PKG_VERSION"),
                    "caps": ["relay", "consent"],
                }),
            )
            .await?;
            let device_id = self
                .inner
                .lock()
                .status
                .device_id
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| target.device.device_id.clone());
            return Ok(device_id);
        }

        let response = self
            .request(
                "agent.enroll",
                json!({
                    "orgId": target.org_id,
                    "ticket": target.ticket,
                    "device": target.device,
                }),
            )
            .await?;
        let device_id = response
            .get("deviceId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "relay 未返回设备 ID".to_string())?
            .to_string();
        let device_token = response
            .get("deviceToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !device_token.is_empty() {
            self.inner.lock().device_token = device_token;
        }
        Ok(device_id)
    }

    /// 只停控制面：隧道桥接、已下发票据与进行中任务全部保留。
    ///
    /// 控制连接闪断后前端会自动重连，若这里连桥接一起 abort，
    /// 正在跑的压测会随一次网络抖动直接中断。
    async fn shutdown_control(&self) {
        let (tasks, stop, writer, pending) = {
            let mut inner = self.inner.lock();
            (
                std::mem::take(&mut inner.tasks),
                inner.stop.take(),
                inner.writer.take(),
                std::mem::take(&mut inner.pending),
            )
        };
        if let Some(stop) = stop {
            stop.store(true, Ordering::SeqCst);
        }
        if let Some(writer) = writer {
            drop(writer);
        }
        for task in tasks {
            task.abort();
        }
        for (_, sender) in pending {
            let _ = sender.send(Err("relay 已断开".to_string()));
        }
    }

    async fn shutdown(&self, reset_status: bool) -> RelayAgentStatus {
        self.shutdown_control().await;
        let bridges = {
            let mut inner = self.inner.lock();
            inner.tunnel_tickets.clear();
            std::mem::take(&mut inner.bridge_tasks)
        };
        for task in bridges {
            task.abort();
        }
        if reset_status {
            {
                let mut inner = self.inner.lock();
                // 设备身份与组织保留：同一进程内重连要复用设备令牌
                let device_id = inner.status.device_id.clone();
                let org_id = inner.status.org_id.clone();
                let allow_invite = inner.status.allow_invite;
                inner.status = RelayAgentStatus {
                    state: "disconnected".to_string(),
                    device_id,
                    org_id,
                    allow_invite,
                    ..Default::default()
                };
            }
            self.emit_status();
        }
        self.status()
    }

    async fn request(&self, kind: &str, payload: Value) -> Result<Value, String> {
        let (req_id, rx, writer) = {
            let mut inner = self.inner.lock();
            let Some(writer) = inner.writer.clone() else {
                return Err("relay 未连接".to_string());
            };
            inner.next_id += 1;
            let req_id = format!("a-{}", inner.next_id);
            let (sender, receiver) = oneshot::channel();
            inner.pending.insert(req_id.clone(), sender);
            (req_id, receiver, writer)
        };
        let mut message = json!({ "type": kind, "reqId": req_id });
        if let Value::Object(extra) = payload {
            if let Value::Object(map) = &mut message {
                for (key, value) in extra {
                    if key != "type" && key != "reqId" {
                        map.insert(key, value);
                    }
                }
            }
        }
        if let Err(error) = send_line(&writer, &message).await {
            self.inner.lock().pending.remove(&req_id);
            return Err(error);
        }
        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(error),
            Ok(Err(_)) => Err("relay 响应通道已关闭".to_string()),
            Err(_) => {
                self.inner.lock().pending.remove(&req_id);
                Err(format!("relay 请求超时：{kind}"))
            }
        }
    }

    async fn wait_tunnel(&self, tunnel_id: &str) -> Result<TunnelTicket, String> {
        let deadline = Instant::now() + TUNNEL_WAIT;
        loop {
            if let Some(ticket) = self.inner.lock().tunnel_tickets.remove(tunnel_id) {
                return Ok(ticket);
            }
            if Instant::now() >= deadline {
                return Err("等待 relay 隧道票据超时".to_string());
            }
            let notify = self.inner.lock().ticket_notify.clone();
            let _ = tokio::time::timeout(Duration::from_millis(300), notify.notified()).await;
        }
    }

    async fn start_bridge(
        &self,
        tunnel: TunnelTicket,
        listener: TcpListener,
        slave: ClusterSlave,
        app: Option<Arc<dyn ClusterApp>>,
        job_id: String,
    ) -> Result<(), String> {
        // 本地监听端口在整个任务期间保持不变：断线重连时从节点重连同一个 127.0.0.1:port，
        // relay 重新签发隧道票据后，这里只替换上游 relay 连接。
        let mut ticket = Some(tunnel);
        loop {
            let active = match ticket.take() {
                // 首次票据代表任务刚开始，直接接入
                Some(item) => item,
                None => {
                    // 会话已结束（完成/中止/失联）就不必再等 relay 续签
                    if !self.should_resume(&slave) {
                        break;
                    }
                    match self.wait_next_ticket(&job_id, RESUME_TICKET_WAIT).await {
                        Some(item) => item,
                        None => break,
                    }
                }
            };
            let (host, port, use_tls, fingerprint) = {
                let inner = self.inner.lock();
                (
                    inner.host.clone(),
                    inner.tunnel_port,
                    inner.use_tls,
                    inner.fingerprint.clone(),
                )
            };
            let result = async {
                if use_tls {
                    let stream = tls::connect(&host, port, fingerprint.as_deref()).await?;
                    self.run_bridge(stream, &listener, active, &job_id).await
                } else {
                    let stream = tokio::time::timeout(
                        CONNECT_TIMEOUT,
                        TcpStream::connect((host.as_str(), port)),
                    )
                    .await
                    .map_err(|_| "连接 relay 隧道端口超时".to_string())?
                    .map_err(|error| format!("连接 relay 隧道端口失败：{error}"))?;
                    self.run_bridge(stream, &listener, active, &job_id).await
                }
            }
            .await;
            if let Err(error) = result {
                log::info!("relay 隧道本轮结束：{error}");
                // 任务仍在进行时把失败原因写回状态，前端「最近错误」可直接看到
                if self.should_resume(&slave) {
                    let reason = error.clone();
                    self.update_status(|status| status.last_error = Some(reason));
                }
            }
            // 任务已结束或用户主动断开：不再等待新票据
            if !self.should_resume(&slave) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        self.update_status(|status| {
            status.active_job_id = None;
            status.active_tunnel_id = None;
        });
        if let Some(app) = app.as_ref() {
            let message = self.inner.lock().status.last_error.clone();
            app.emit_relay_event(
                EVENT_RELAY_INVITE,
                json!({ "event": "tunnelClosed", "tunnelId": "", "message": message }),
            );
        }
        let _ = slave.disconnect();
        Ok(())
    }

    /// 从节点会话仍在进行且未被用户断开时，允许等待 relay 重新签发隧道票据
    fn should_resume(&self, slave: &ClusterSlave) -> bool {
        let status = slave.snapshot().status;
        // 只有真正在任务里的会话才值得续传；idle 说明任务已结束或从未开始
        let active = matches!(
            status.as_str(),
            "connecting"
                | "pending"
                | "pairing"
                | "pairReady"
                | "preparing"
                | "preflight"
                | "ready"
                | "running"
                | "reconnecting"
        );
        if !active {
            return false;
        }
        let stopped = self
            .inner
            .lock()
            .stop
            .as_ref()
            .map(|flag| flag.load(Ordering::SeqCst))
            .unwrap_or(false);
        !stopped
    }

    /// 等待 relay 为同一任务推送的下一张隧道票据（断线自动续传）
    async fn wait_next_ticket(&self, job_id: &str, timeout: Duration) -> Option<TunnelTicket> {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let mut inner = self.inner.lock();
                if let Some(id) = inner
                    .tunnel_tickets
                    .iter()
                    .find(|(_, ticket)| ticket.job_id == job_id)
                    .map(|(id, _)| id.clone())
                {
                    return inner.tunnel_tickets.remove(&id);
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            let notify = self.inner.lock().ticket_notify.clone();
            let _ = tokio::time::timeout(Duration::from_millis(300), notify.notified()).await;
        }
    }

    async fn run_bridge<S>(
        &self,
        mut stream: S,
        listener: &TcpListener,
        tunnel: TunnelTicket,
        job_id: &str,
    ) -> Result<(), String>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send,
    {
        // 固定 4 行、CRLF 结束；不额外发送空行，避免空行被 relay 当作隧道载荷。
        let header = super::control::tunnel_header("agent", &tunnel.tunnel_id, &tunnel.ticket);
        stream
            .write_all(header.as_bytes())
            .await
            .map_err(|error| format!("发送隧道握手失败：{error}"))?;
        stream
            .flush()
            .await
            .map_err(|error| format!("发送隧道握手失败：{error}"))?;
        log::info!(
            "relay 隧道已建立 tunnel={} job={} expiresAt={}",
            tunnel.tunnel_id,
            tunnel.job_id,
            tunnel.expires_at
        );
        self.update_status(|status| {
            status.active_job_id = Some(job_id.to_string());
            status.active_tunnel_id = Some(tunnel.tunnel_id.clone());
            // 隧道恢复成功：清掉上一轮断线留下的错误，避免页面一直挂着旧红字
            status.last_error = None;
        });
        let accepted = tokio::time::timeout(LOCAL_ACCEPT_TIMEOUT, listener.accept()).await;
        let (mut local, _peer) = match accepted {
            Ok(Ok(pair)) => pair,
            Ok(Err(error)) => return Err(format!("本地隧道端口 accept 失败：{error}")),
            Err(_) => return Err("等待从节点连接本地隧道端口超时".to_string()),
        };
        tokio::io::copy_bidirectional(&mut stream, &mut local)
            .await
            .map_err(|error| format!("隧道转发结束：{error}"))?;
        Ok(())
    }

    /* ---------- 状态与事件 ---------- */

    fn mark_invite(&self, invite_id: &str, status: &str) {
        let (changed, app) = {
            let mut inner = self.inner.lock();
            let mut changed = None;
            if let Some(item) = inner
                .status
                .invites
                .iter_mut()
                .find(|item| item.invite_id == invite_id)
            {
                item.status = status.to_string();
                changed = Some(item.clone());
            }
            (changed, inner.app.clone())
        };
        if let (Some(invite), Some(app)) = (changed, app) {
            app.emit_relay_event(
                EVENT_RELAY_INVITE,
                serde_json::to_value(&invite).unwrap_or(Value::Null),
            );
        }
        self.emit_status();
    }

    /// 接受邀请后加入失败：把原因写回状态，前端可显示在「最近错误」
    fn mark_invite_failed(&self, invite_id: &str, reason: String) {
        self.update_status(|status| {
            status.last_error = Some(reason);
            if let Some(item) = status
                .invites
                .iter_mut()
                .find(|item| item.invite_id == invite_id)
            {
                item.status = "failed".to_string();
            }
        });
    }

    fn update_status(&self, update: impl FnOnce(&mut RelayAgentStatus)) {
        let (status, app) = {
            let mut inner = self.inner.lock();
            update(&mut inner.status);
            (inner.status.clone(), inner.app.clone())
        };
        if let Some(app) = app {
            app.emit_relay_event(
                EVENT_RELAY_AGENT,
                serde_json::to_value(&status).unwrap_or(Value::Null),
            );
        }
    }

    fn emit_status(&self) {
        let (status, app) = {
            let inner = self.inner.lock();
            (inner.status.clone(), inner.app.clone())
        };
        if let Some(app) = app {
            app.emit_relay_event(
                EVENT_RELAY_AGENT,
                serde_json::to_value(&status).unwrap_or(Value::Null),
            );
        }
    }
}

async fn writer_loop<W>(mut writer: W, mut rx: mpsc::Receiver<String>)
where
    W: AsyncWrite + Unpin,
{
    while let Some(line) = rx.recv().await {
        if writer.write_all(line.as_bytes()).await.is_err() {
            break;
        }
        if writer.flush().await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
}

async fn reader_loop<R>(inner: Arc<Mutex<Inner>>, mut read: R)
where
    R: AsyncRead + Unpin,
{
    let mut pending_bytes: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut oversize = false;
    loop {
        let size = match read.read(&mut chunk).await {
            Ok(0) => break,
            Ok(size) => size,
            Err(_) => break,
        };
        pending_bytes.extend_from_slice(&chunk[..size]);
        while let Some(position) = pending_bytes.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = pending_bytes.drain(..=position).collect();
            if line.len() > MAX_LINE_BYTES {
                oversize = true;
                break;
            }
            let text = String::from_utf8_lossy(&line);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                handle_message(&inner, value);
            }
        }
        if oversize || pending_bytes.len() > MAX_LINE_BYTES {
            oversize = true;
            break;
        }
    }

    let pending = {
        let mut inner = inner.lock();
        std::mem::take(&mut inner.pending)
    };
    for (_, sender) in pending {
        let _ = sender.send(Err("relay 连接已断开".to_string()));
    }

    let (status, app) = {
        let mut inner = inner.lock();
        if inner.writer.is_some() {
            inner.writer = None;
            inner.status.state = "error".to_string();
            inner.status.last_error = Some(if oversize {
                "relay 消息超过大小限制，连接已断开".to_string()
            } else {
                "relay 连接已断开".to_string()
            });
        }
        (inner.status.clone(), inner.app.clone())
    };
    if let Some(app) = app {
        app.emit_relay_event(
            EVENT_RELAY_AGENT,
            serde_json::to_value(&status).unwrap_or(Value::Null),
        );
    }
}

fn handle_message(inner: &Arc<Mutex<Inner>>, value: Value) {
    let req_id = value
        .get("reqId")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(req_id) = req_id {
        let sender = inner.lock().pending.remove(&req_id);
        if let Some(sender) = sender {
            if value.get("type").and_then(Value::as_str) == Some("error") {
                let code = value
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("E_INTERNAL");
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("relay 返回错误");
                let _ = sender.send(Err(format!("{code}: {message}")));
            } else {
                let _ = sender.send(Ok(value));
            }
            return;
        }
    }
    handle_event(inner, &value);
}

fn handle_event(inner: &Arc<Mutex<Inner>>, value: &Value) {
    match value.get("type").and_then(Value::as_str).unwrap_or("") {
        "welcome" => {
            let mut state = inner.lock();
            state.status.relay_id = value
                .get("relayId")
                .and_then(Value::as_str)
                .map(str::to_string);
            // 隧道端口：本机仍用默认端口时跟随服务端下发值
            let advertised = value
                .get("tunnelPort")
                .and_then(Value::as_u64)
                .and_then(|port| u16::try_from(port).ok())
                .filter(|port| *port > 0);
            if let Some(port) = advertised {
                if state.tunnel_port == DEFAULT_TUNNEL_PORT {
                    state.tunnel_port = port;
                }
            }
        }
        "relay.draining" => {
            let mut state = inner.lock();
            state.status.last_error = Some("relay 正在 draining，连接即将断开".to_string());
        }
        "error" => {
            // 没有 reqId 的错误是服务端主动推送：记录原因，鉴权/版本类错误直接标记失败
            let code = value
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("E_INTERNAL");
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("relay 返回错误");
            let (status, app) = {
                let mut state = inner.lock();
                state.status.last_error = Some(format!("{code}: {message}"));
                if matches!(code, "E_AUTH" | "E_VERSION" | "E_ORG_DISABLED") {
                    state.status.state = "error".to_string();
                }
                (state.status.clone(), state.app.clone())
            };
            if let Some(app) = app {
                app.emit_relay_event(
                    EVENT_RELAY_AGENT,
                    serde_json::to_value(&status).unwrap_or(Value::Null),
                );
            }
        }
        "job.tunnel.ticket" => {
            if value.get("role").and_then(Value::as_str) != Some("agent") {
                return;
            }
            let tunnel_id = value
                .get("tunnelId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let ticket = value
                .get("ticket")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if tunnel_id.is_empty() || ticket.is_empty() {
                return;
            }
            let notify = {
                let mut state = inner.lock();
                state.tunnel_tickets.insert(
                    tunnel_id.clone(),
                    TunnelTicket {
                        tunnel_id,
                        ticket,
                        job_id: value
                            .get("jobId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        expires_at: value.get("expiresAt").and_then(Value::as_i64).unwrap_or(0),
                    },
                );
                state.ticket_notify.clone()
            };
            notify.notify_waiters();
        }
        "agent.events" => {
            let event = value.get("event").and_then(Value::as_str).unwrap_or("");
            match event {
                "invite" => receive_invite(inner, value),
                "inviteCancelled" => {
                    let invite_id = value
                        .get("inviteId")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if !invite_id.is_empty() {
                        let reason = value
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let status = if reason == "timeout" {
                            "timeout"
                        } else {
                            "cancelled"
                        };
                        mark_cancelled(inner, invite_id, status);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn receive_invite(inner: &Arc<Mutex<Inner>>, value: &Value) {
    let job = value.get("job").cloned().unwrap_or_else(|| json!({}));
    let invite_id = value
        .get("inviteId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if invite_id.is_empty() {
        return;
    }
    let invite = RelayInvite {
        invite_id: invite_id.clone(),
        job_id: value
            .get("jobId")
            .and_then(Value::as_str)
            .or_else(|| job.get("jobId").and_then(Value::as_str))
            .unwrap_or_default()
            .to_string(),
        master_name: job
            .get("masterName")
            .and_then(Value::as_str)
            .unwrap_or("master")
            .to_string(),
        name: job
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("未命名任务")
            .to_string(),
        target: job
            .get("target")
            .and_then(Value::as_str)
            .map(str::to_string),
        concurrency: job
            .get("concurrency")
            .and_then(Value::as_u64)
            .map(|value| value as u32),
        duration_sec: job.get("durationSec").and_then(Value::as_i64),
        expires_at: value.get("expiresAt").and_then(Value::as_i64).unwrap_or(0),
        status: "pending".to_string(),
        received_at: now_ms(),
    };
    let app = {
        let mut state = inner.lock();
        state
            .status
            .invites
            .retain(|item| item.invite_id != invite_id);
        state.status.invites.push(invite.clone());
        state
            .status
            .invites
            .sort_by_key(|item| std::cmp::Reverse(item.received_at));
        state.status.invites.truncate(20);
        state.app.clone()
    };
    if let Some(app) = app {
        app.emit_relay_event(
            EVENT_RELAY_INVITE,
            serde_json::to_value(&invite).unwrap_or(Value::Null),
        );
    }
    let status = inner.lock().status.clone();
    if let Some(app) = inner.lock().app.clone() {
        app.emit_relay_event(
            EVENT_RELAY_AGENT,
            serde_json::to_value(&status).unwrap_or(Value::Null),
        );
    }
}

fn mark_cancelled(inner: &Arc<Mutex<Inner>>, invite_id: &str, status: &str) {
    let (invite, app) = {
        let mut state = inner.lock();
        let mut found = None;
        if let Some(item) = state
            .status
            .invites
            .iter_mut()
            .find(|item| item.invite_id == invite_id)
        {
            item.status = status.to_string();
            found = Some(item.clone());
        }
        (found, state.app.clone())
    };
    if let (Some(invite), Some(app)) = (invite, app) {
        app.emit_relay_event(
            EVENT_RELAY_INVITE,
            serde_json::to_value(&invite).unwrap_or(Value::Null),
        );
    }
}

async fn heartbeat_loop(
    inner: Arc<Mutex<Inner>>,
    writer: mpsc::Sender<String>,
    stop: Arc<AtomicBool>,
) {
    // 设备池展示的整机 CPU / 内存：每 3 秒随心跳刷新，不参与压测采样
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.refresh_cpu_usage();
    loop {
        tokio::time::sleep(HEARTBEAT_INTERVAL).await;
        if stop.load(Ordering::SeqCst) {
            break;
        }
        sys.refresh_memory();
        sys.refresh_cpu_usage();
        let cpu = sys.global_cpu_usage() as f64;
        let host = json!({
            "cpuPct": if cpu.is_finite() { cpu } else { 0.0 },
            "memUsedMb": sys.used_memory() / 1024 / 1024,
        });
        let (connected, payload) = {
            let state = inner.lock();
            let connected = state.status.state == "connected";
            let running = state.status.active_job_id.is_some();
            (
                connected,
                json!({
                    "type": "agent.heartbeat",
                    "ts": now_ms(),
                    "state": if running { "running" } else { "idle" },
                    "allowInvite": state.status.allow_invite,
                    "currentJobId": state.status.active_job_id,
                    "host": host,
                    "version": env!("CARGO_PKG_VERSION"),
                    "caps": ["relay", "consent"],
                }),
            )
        };
        if !connected {
            continue;
        }
        if send_line(&writer, &payload).await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncBufReadExt;
    use tokio::io::BufReader;

    fn test_device() -> AgentDevice {
        AgentDevice {
            device_id: "dev-test".to_string(),
            name: "unit-agent".to_string(),
            labels: vec!["test".to_string()],
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            cores: 4,
            mem_gb: 8.0,
            budget: 100,
            version: "test".to_string(),
            caps: vec!["relay".to_string()],
            hardware_id: "hw-test".to_string(),
            node_no: "AST-TEST01".to_string(),
            runtime: "headless".to_string(),
            trust_level: "owned".to_string(),
        }
    }

    /// mock relay：验证 hello → 登记 → 回执设备身份。
    #[tokio::test]
    async fn enrolls_and_registers_device() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (hook_tx, mut hook_rx) = mpsc::unbounded_channel::<()>();
        crate::spawn_task(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = tokio::io::split(socket);
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let value: Value = match serde_json::from_str(line.trim()) {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                let req_id = value.get("reqId").and_then(Value::as_str).unwrap_or("");
                let replies: Vec<Value> = match kind {
                    "hello" => vec![json!({"type":"welcome","v":1,"relayId":"mock"})],
                    "agent.enroll" => vec![json!({
                        "type":"agent.enrolled","reqId":req_id,
                        "orgId":"org-1","deviceId":"dev-1","deviceToken":"tok"
                    })],
                    "invite.respond" => vec![
                        json!({
                            "type":"job.tunnel.ticket","role":"agent",
                            "tunnelId":"tn-1","ticket":"tk-1","jobId":"job-1",
                            "expiresAt": now_ms() + 30_000
                        }),
                        json!({
                            "type":"invite.responded","reqId":req_id,
                            "inviteId":"iv-1","jobId":"job-1","status":"accepted",
                            "accepted":true,"tunnelId":"tn-1"
                        }),
                    ],
                    "agent.heartbeat" => vec![],
                    _ => vec![json!({"type":"error","reqId":req_id,"code":"E_NOT_FOUND"})],
                };
                for reply in replies {
                    let mut text = serde_json::to_string(&reply).unwrap();
                    text.push('\n');
                    write_half.write_all(text.as_bytes()).await.unwrap();
                    write_half.flush().await.unwrap();
                }
                if kind == "agent.enroll" {
                    let _ = hook_tx.send(());
                }
            }
        });

        let client = RelayAgentClient::default();
        let status = client
            .connect(
                None,
                RelayAgentConnectPayload {
                    url: format!("127.0.0.1:{}", addr.port()),
                    org_id: "org-1".to_string(),
                    ticket: "ticket".to_string(),
                    fingerprint: None,
                    name: Some("unit-agent".to_string()),
                    tls: Some(false),
                    tunnel_port: None,
                },
                test_device(),
            )
            .await
            .unwrap();
        assert_eq!(status.state, "connected");
        assert_eq!(status.device_id.as_deref(), Some("dev-1"));
        let _ = hook_rx.recv().await;
        client.disconnect().await;
    }

    /// 同一进程内断线后可用已登记的设备令牌重连，无需再消耗票据。
    #[tokio::test]
    async fn reconnects_with_device_token_without_ticket() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        crate::spawn_task(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                crate::spawn_task(async move {
                    let (read_half, mut write_half) = tokio::io::split(socket);
                    let mut reader = BufReader::new(read_half);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                            break;
                        }
                        let value: Value = match serde_json::from_str(line.trim()) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };
                        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                        let req_id = value.get("reqId").and_then(Value::as_str).unwrap_or("");
                        if kind == "agent.heartbeat" && req_id.is_empty() {
                            // 定时心跳没有 reqId，服务端不回包
                            continue;
                        }
                        let reply = match kind {
                            "hello" => json!({"type":"welcome","v":1,"relayId":"mock"}),
                            "agent.enroll" => json!({
                                "type":"agent.enrolled","reqId":req_id,
                                "orgId":"org-1","deviceId":"dev-1","deviceToken":"tok-1"
                            }),
                            "agent.heartbeat" => json!({
                                "type":"agent.heartbeat.ack","reqId":req_id,"serverTime":now_ms()
                            }),
                            _ => json!({"type":"error","reqId":req_id,"code":"E_NOT_FOUND"}),
                        };
                        let mut text = serde_json::to_string(&reply).unwrap();
                        text.push('\n');
                        write_half.write_all(text.as_bytes()).await.unwrap();
                        write_half.flush().await.unwrap();
                    }
                });
            }
        });

        let client = RelayAgentClient::default();
        let first = client
            .connect(
                None,
                RelayAgentConnectPayload {
                    url: format!("127.0.0.1:{}", addr.port()),
                    org_id: "org-1".to_string(),
                    ticket: "ticket".to_string(),
                    fingerprint: None,
                    name: Some("unit-agent".to_string()),
                    tls: Some(false),
                    tunnel_port: None,
                },
                test_device(),
            )
            .await
            .unwrap();
        assert_eq!(first.device_id.as_deref(), Some("dev-1"));
        client.disconnect().await;
        // 模拟隧道仍在工作：控制面重连后必须保留进行中任务，心跳不能误报空闲
        client.inner.lock().status.active_job_id = Some("job-x".to_string());
        client.inner.lock().status.active_tunnel_id = Some("tn-x".to_string());
        client.inner.lock().status.allow_invite = false;

        let second = client
            .connect(
                None,
                RelayAgentConnectPayload {
                    url: format!("127.0.0.1:{}", addr.port()),
                    org_id: "org-1".to_string(),
                    ticket: String::new(),
                    fingerprint: None,
                    name: Some("unit-agent".to_string()),
                    tls: Some(false),
                    tunnel_port: None,
                },
                test_device(),
            )
            .await
            .unwrap();
        assert_eq!(second.state, "connected");
        assert_eq!(second.device_id.as_deref(), Some("dev-1"));
        assert_eq!(second.active_job_id.as_deref(), Some("job-x"));
        assert_eq!(second.active_tunnel_id.as_deref(), Some("tn-x"));
        assert!(!second.allow_invite, "重连不应重置用户的允许邀请开关");
        client.disconnect().await;
    }

    /// 设备令牌失效时，重连必须失败，不能把 ping 成功误判为已鉴权。
    #[tokio::test]
    async fn reconnect_fails_on_invalid_device_token() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        crate::spawn_task(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = tokio::io::split(socket);
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let value: Value = match serde_json::from_str(line.trim()) {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                let req_id = value.get("reqId").and_then(Value::as_str).unwrap_or("");
                let reply = match kind {
                    "hello" => json!({"type":"welcome","v":1,"relayId":"mock"}),
                    // 模拟旧实现：ping 不校验身份，会“成功”，因此不能作为鉴权依据
                    "ping" => json!({"type":"pong","reqId":req_id}),
                    "agent.heartbeat" => json!({
                        "type":"error","reqId":req_id,"code":"E_AUTH",
                        "message":"设备令牌无效","retryable":false
                    }),
                    _ => json!({"type":"error","reqId":req_id,"code":"E_NOT_FOUND"}),
                };
                let mut text = serde_json::to_string(&reply).unwrap();
                text.push('\n');
                write_half.write_all(text.as_bytes()).await.unwrap();
                write_half.flush().await.unwrap();
            }
        });

        let client = RelayAgentClient::default();
        {
            let mut inner = client.inner.lock();
            inner.device_token = "bad-token".to_string();
            inner.status.device_id = Some("dev-1".to_string());
        }
        let error = client
            .connect(
                None,
                RelayAgentConnectPayload {
                    url: format!("127.0.0.1:{}", addr.port()),
                    org_id: "org-1".to_string(),
                    ticket: String::new(),
                    fingerprint: None,
                    name: Some("unit-agent".to_string()),
                    tls: Some(false),
                    tunnel_port: None,
                },
                test_device(),
            )
            .await
            .unwrap_err();
        assert!(error.contains("E_AUTH"), "unexpected error: {error}");
    }

    /// agent 隧道必须发送正确的握手头，并能在本地端口与 relay 之间双向搬运字节。
    #[tokio::test]
    async fn agent_bridge_sends_header_and_relays_bytes() {
        let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay_port = relay.local_addr().unwrap().port();
        let (header_tx, header_rx) = oneshot::channel::<String>();
        crate::spawn_task(async move {
            let (mut socket, _) = relay.accept().await.unwrap();
            let mut header = Vec::new();
            let mut lines = 0;
            loop {
                let mut byte = [0u8; 1];
                socket.read_exact(&mut byte).await.unwrap();
                header.push(byte[0]);
                if byte[0] == b'\n' {
                    lines += 1;
                    if lines == 4 {
                        break;
                    }
                }
            }
            let _ = header_tx.send(String::from_utf8_lossy(&header).to_string());
            let mut data = [0u8; 5];
            socket.read_exact(&mut data).await.unwrap();
            assert_eq!(&data, b"hello");
            socket.write_all(b"world").await.unwrap();
            socket.flush().await.unwrap();
        });

        let client = RelayAgentClient::default();
        {
            let mut inner = client.inner.lock();
            inner.host = "127.0.0.1".to_string();
            inner.tunnel_port = relay_port;
            inner.use_tls = false;
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local_port = listener.local_addr().unwrap().port();
        let tunnel = TunnelTicket {
            tunnel_id: "tn-1".to_string(),
            ticket: "tk-1".to_string(),
            job_id: "job-1".to_string(),
            expires_at: now_ms() + 30_000,
        };
        // start_bridge 贯穿整个任务，测试里后台运行即可
        let bridge_client = client.clone();
        let bridge = crate::spawn_task(async move {
            let _ = bridge_client
                .start_bridge(
                    tunnel,
                    listener,
                    ClusterSlave::default(),
                    None,
                    "job-1".to_string(),
                )
                .await;
        });

        let header = header_rx.await.unwrap();
        assert_eq!(
            header,
            "ASTROMAN-RELAY/1\r\nrole: agent\r\ntunnel: tn-1\r\nticket: tk-1\r\n"
        );

        let mut local = TcpStream::connect(("127.0.0.1", local_port)).await.unwrap();
        local.write_all(b"hello").await.unwrap();
        local.flush().await.unwrap();
        let mut data = [0u8; 5];
        tokio::time::timeout(Duration::from_secs(3), local.read_exact(&mut data))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&data, b"world");
        drop(local);

        for _ in 0..40 {
            if client.status().active_job_id.is_none() {
                bridge.abort();
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        bridge.abort();
        panic!("隧道结束后未清理 activeJobId");
    }

    /// 邀请事件应写入状态；隧道票据即使先于响应到达也能被等待方取到。
    #[tokio::test]
    async fn stores_invite_and_tunnel_ticket() {
        let client = RelayAgentClient::default();
        handle_event(
            &client.inner,
            &json!({
                "type": "agent.events",
                "event": "invite",
                "inviteId": "iv-1",
                "jobId": "job-1",
                "expiresAt": now_ms() + 60_000,
                "job": {
                    "jobId": "job-1",
                    "masterName": "master-a",
                    "name": "公网压测",
                    "target": "https://example.com",
                    "concurrency": 200,
                    "durationSec": 60
                }
            }),
        );
        {
            let state = client.inner.lock();
            assert_eq!(state.status.invites.len(), 1);
            let invite = &state.status.invites[0];
            assert_eq!(invite.invite_id, "iv-1");
            assert_eq!(invite.name, "公网压测");
            assert_eq!(invite.concurrency, Some(200));
        }

        handle_event(
            &client.inner,
            &json!({
                "type": "job.tunnel.ticket",
                "role": "agent",
                "tunnelId": "tn-1",
                "ticket": "tk-1",
                "jobId": "job-1",
                "expiresAt": now_ms() + 30_000
            }),
        );
        let ticket = client.wait_tunnel("tn-1").await.unwrap();
        assert_eq!(ticket.ticket, "tk-1");
        assert_eq!(ticket.job_id, "job-1");

        handle_event(
            &client.inner,
            &json!({
                "type": "agent.events",
                "event": "inviteCancelled",
                "inviteId": "iv-1",
                "reason": "timeout"
            }),
        );
        let state = client.inner.lock();
        let invite = state
            .status
            .invites
            .iter()
            .find(|item| item.invite_id == "iv-1")
            .unwrap();
        assert_eq!(invite.status, "timeout");
    }

    #[test]
    fn invite_event_name_is_stable() {
        assert_eq!(EVENT_RELAY_INVITE, "cluster:relay-invite");
    }

    /// 真实 relay 端到端隧道：主控桥 ↔ relay 8443 ↔ agent 桥 ↔ 本地回环。
    ///
    /// 默认忽略；本地启动 relay 后设置环境变量运行：
    /// `ASTROMAN_RELAY_TEST_URL`、`ASTROMAN_RELAY_TEST_FINGERPRINT`、
    /// `ASTROMAN_RELAY_TEST_ORG_KEY`、`ASTROMAN_RELAY_TEST_TUNNEL_PORT`。
    #[tokio::test]
    #[ignore = "需要本地 relay：ASTROMAN_RELAY_TEST_URL / FINGERPRINT / ORG_KEY / TUNNEL_PORT"]
    async fn relay_tunnel_end_to_end_over_tls() {
        use crate::relay::{RelayClient, RelayConnectPayload};

        let url = std::env::var("ASTROMAN_RELAY_TEST_URL").expect("缺少 RELAY_TEST_URL");
        let fingerprint = std::env::var("ASTROMAN_RELAY_TEST_FINGERPRINT").ok();
        let org_key = std::env::var("ASTROMAN_RELAY_TEST_ORG_KEY").expect("缺少 ORG_KEY");
        let tunnel_port: u16 = std::env::var("ASTROMAN_RELAY_TEST_TUNNEL_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(8443);

        // 模拟本地主控监听端口：收到什么回什么
        let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo.local_addr().unwrap().port();
        crate::spawn_task(async move {
            let (mut socket, _) = echo.accept().await.unwrap();
            let (mut read, mut write) = socket.split();
            let _ = tokio::io::copy(&mut read, &mut write).await;
        });

        let master = RelayClient::default();
        let status = master
            .connect(
                None,
                RelayConnectPayload {
                    url: url.clone(),
                    org_key,
                    fingerprint: fingerprint.clone(),
                    name: Some("e2e-master".to_string()),
                    tls: Some(true),
                    tunnel_port: Some(tunnel_port),
                },
            )
            .await
            .unwrap();
        assert_eq!(status.state, "connected");
        let org_id = status.org_id.unwrap();
        let ticket = master.ticket_create(1, 600, 1).await.unwrap();
        let job = master
            .job_create(
                1,
                echo_port,
                false,
                json!({"name":"e2e-tunnel","target":"https://example.com","concurrency":10}),
            )
            .await
            .unwrap();

        let agent = RelayAgentClient::default();
        let agent_status = agent
            .connect(
                None,
                RelayAgentConnectPayload {
                    url,
                    org_id,
                    ticket: ticket[0].ticket.clone().unwrap(),
                    fingerprint,
                    name: Some("e2e-agent".to_string()),
                    tls: Some(true),
                    tunnel_port: Some(tunnel_port),
                },
                test_device(),
            )
            .await
            .unwrap();
        assert_eq!(agent_status.state, "connected");
        let device_id = agent_status.device_id.unwrap();

        let results = master
            .job_invite(&job.relay_job_id, vec![device_id])
            .await
            .unwrap();
        assert_eq!(results[0].status, "pending", "{results:?}");

        let invite = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Some(item) = agent
                    .status()
                    .invites
                    .into_iter()
                    .find(|item| item.status == "pending")
                {
                    break item;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("等待邀请超时");

        let response = agent
            .request(
                "invite.respond",
                json!({ "inviteId": invite.invite_id, "accept": true }),
            )
            .await
            .unwrap();
        let tunnel_id = response
            .get("tunnelId")
            .and_then(Value::as_str)
            .unwrap()
            .to_string();
        let tunnel = agent.wait_tunnel(&tunnel_id).await.unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local_port = listener.local_addr().unwrap().port();
        agent
            .start_bridge(
                tunnel,
                listener,
                ClusterSlave::default(),
                None,
                invite.job_id.clone(),
            )
            .await
            .unwrap();

        let mut local = TcpStream::connect(("127.0.0.1", local_port)).await.unwrap();
        local.write_all(b"hello-e2e").await.unwrap();
        local.flush().await.unwrap();
        let mut data = [0u8; 9];
        tokio::time::timeout(Duration::from_secs(5), local.read_exact(&mut data))
            .await
            .expect("等待隧道回包超时")
            .unwrap();
        assert_eq!(&data, b"hello-e2e");

        let _ = master.job_close(&job.relay_job_id).await;
        agent.disconnect().await;
        master.disconnect().await;
    }
}
