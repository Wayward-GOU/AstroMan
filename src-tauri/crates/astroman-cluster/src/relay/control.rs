//! relay 控制面客户端：TLS + NDJSON、请求/响应关联、设备池与票据。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};

use super::auth;
use super::tls;
use crate::host::ClusterApp;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(20);
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// 隧道面默认端口：与 relay 配置 listen.tunnel 一致
const DEFAULT_TUNNEL_PORT: u16 = 8443;
pub const EVENT_RELAY: &str = "cluster:relay";
/// 主控侧 relay 事件（邀请、隧道、节点上下线），供前端刷新
pub const EVENT_RELAY_EVENT: &str = "cluster:relay-event";

/// 一次性任务码（对接通用包 `astroman-agent join --task`）
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayTaskCode {
    pub job_id: String,
    pub code: String,
    pub expires_at: i64,
    pub max_uses: u32,
}

/// 主控连接 relay 的参数（前端 camelCase）。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayConnectPayload {
    pub url: String,
    pub org_key: String,
    #[serde(default)]
    pub fingerprint: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    /// 回环联调可显式关闭；生产必须为 true
    #[serde(default)]
    pub tls: Option<bool>,
    /// 隧道面端口：缺省 8443；地址与证书沿用控制面
    #[serde(default)]
    pub tunnel_port: Option<u16>,
}

/// 前端展示用的 relay 连接状态。
#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatus {
    pub state: String,
    pub relay_id: Option<String>,
    pub org_id: Option<String>,
    pub role: Option<String>,
    pub last_error: Option<String>,
    pub connected_at: Option<i64>,
    pub device_count: usize,
    pub ticket_count: usize,
    /// relay 下发的单任务节点上限（welcome.limits.maxNodesPerJob）
    pub max_nodes_per_job: Option<u32>,
    /// 由主控创建的公网任务：relay 任务 → 本地主控任务映射
    pub jobs: Vec<RelayJobInfo>,
}

/// 主控在 relay 上创建的任务，与本地主控会话一一对应。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RelayJobInfo {
    pub relay_job_id: String,
    pub local_job_id: i64,
    /// 本地主控监听端口：隧道主控侧拼接回 127.0.0.1:<local_port>
    pub local_port: u16,
    pub name: String,
    pub target: String,
    pub concurrency: u32,
    pub duration_sec: Option<i64>,
    pub created_at: i64,
    /// 创建公网任务前本地任务的自动接受开关，关闭时恢复，避免覆盖用户设置
    #[serde(default)]
    pub previous_auto_accept: bool,
}

/// `job.invite` 的逐台结果。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RelayInviteOutcome {
    pub device_id: String,
    pub status: String,
    pub invite_id: Option<String>,
    pub message: Option<String>,
}

/// 设备池中的一台机器；字段与 relay `agents.list` 对齐。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PoolDevice {
    pub device_id: String,
    pub name: String,
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub cores: u32,
    pub mem_gb: f64,
    pub budget: u32,
    pub state: String,
    pub allow_invite: bool,
    pub current_job_id: Option<String>,
    pub host: Option<HostSummary>,
    pub last_seen: Option<i64>,
    pub rtt_ms: Option<u32>,
    pub online: bool,
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct HostSummary {
    pub cpu_pct: Option<f64>,
    pub mem_used_mb: Option<u64>,
    pub net_kbps: Option<f64>,
}

/// 登记票据；`ticket` 明文只在 create 响应中出现一次。
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RelayTicket {
    pub ticket_id: String,
    pub org_id: Option<String>,
    pub ticket: Option<String>,
    pub max_uses: u32,
    pub used: u32,
    pub expires_at: i64,
    pub revoked: bool,
    pub created_at: Option<i64>,
}

struct Inner {
    status: RelayStatus,
    app: Option<Arc<dyn ClusterApp>>,
    #[allow(dead_code)]
    org_id: String,
    #[allow(dead_code)]
    master_token: String,
    writer: Option<mpsc::Sender<String>>,
    pending: HashMap<String, oneshot::Sender<Result<Value, String>>>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    stop: Option<Arc<AtomicBool>>,
    next_id: u64,
    /// 隧道连接参数：与控制面同主机、同证书指纹
    host: String,
    tunnel_port: u16,
    use_tls: bool,
    fingerprint: Option<String>,
    /// relay 任务 ID → 本地主控映射
    relay_jobs: HashMap<String, RelayJobInfo>,
}

/// 一次连接尝试所需的参数，避免 `start_connection` 参数过多。
struct ConnectTarget<'a> {
    host: &'a str,
    port: u16,
    use_tls: bool,
    fingerprint: Option<&'a str>,
    name: Option<&'a str>,
    org_id: &'a str,
    org_auth: &'a str,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            status: RelayStatus {
                state: "disconnected".to_string(),
                ..Default::default()
            },
            app: None,
            org_id: String::new(),
            master_token: String::new(),
            writer: None,
            pending: HashMap::new(),
            tasks: Vec::new(),
            stop: None,
            next_id: 0,
            host: String::new(),
            tunnel_port: DEFAULT_TUNNEL_PORT,
            use_tls: true,
            fingerprint: None,
            relay_jobs: HashMap::new(),
        }
    }
}

/// relay 控制客户端；由 `AppState` 持有，进程内单例。
#[derive(Clone, Default)]
pub struct RelayClient {
    inner: Arc<Mutex<Inner>>,
}

impl RelayClient {
    pub fn status(&self) -> RelayStatus {
        self.inner.lock().status.clone()
    }

    /// 连接 relay 并完成组织注册；连接断开后需要用户重新连接（P4 接入自动重连）。
    pub async fn connect(
        &self,
        app: Option<Arc<dyn ClusterApp>>,
        payload: RelayConnectPayload,
    ) -> Result<RelayStatus, String> {
        // 先校验输入，避免参数错误时把当前可用连接拆掉
        let (host, port) = parse_relay_url(&payload.url)?;
        let use_tls = payload.tls.unwrap_or(true);
        if !use_tls && !is_loopback(&host) {
            return Err("明文连接仅允许回环地址；公网必须启用 TLS".to_string());
        }
        let key = auth::parse_org_key(&payload.org_key)?;
        let (org_id, org_auth) = auth::derive_org(&key);
        let tunnel_port = payload.tunnel_port.unwrap_or(DEFAULT_TUNNEL_PORT);
        if tunnel_port == 0 {
            return Err("隧道端口不合法".to_string());
        }
        {
            let inner = self.inner.lock();
            let same_relay = inner.host.eq_ignore_ascii_case(&host)
                && inner.tunnel_port == tunnel_port
                && inner.org_id == org_id;
            if !same_relay && !inner.relay_jobs.is_empty() {
                return Err(
                    "仍有公网任务未关闭，不能切换 relay 或组织；请先关闭任务或点「断开」"
                        .to_string(),
                );
            }
        }
        self.shutdown(false).await;
        {
            let mut inner = self.inner.lock();
            // 同一 relay 的断线重连保留任务映射，便于继续关闭旧任务；
            // 切换到别的 relay 时清空，避免把旧任务 ID 带到新服务端。
            let same_relay = inner.host.eq_ignore_ascii_case(&host)
                && inner.tunnel_port == tunnel_port
                && inner.org_id == org_id;
            if !same_relay {
                inner.relay_jobs.clear();
            }
            let mut jobs: Vec<RelayJobInfo> = inner.relay_jobs.values().cloned().collect();
            jobs.sort_by_key(|item| item.created_at);
            inner.app = app;
            inner.org_id = org_id.clone();
            inner.host = host.clone();
            inner.tunnel_port = tunnel_port;
            inner.use_tls = use_tls;
            inner.fingerprint = payload
                .fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string);
            inner.status = RelayStatus {
                state: "connecting".to_string(),
                org_id: Some(org_id.clone()),
                jobs,
                ..Default::default()
            };
        }
        self.emit_status();

        let result = self
            .start_connection(ConnectTarget {
                host: &host,
                port,
                use_tls,
                fingerprint: payload.fingerprint.as_deref(),
                name: payload.name.as_deref(),
                org_id: &org_id,
                org_auth: &org_auth,
            })
            .await;
        match result {
            Ok(()) => {
                self.update_status(|status| {
                    status.state = "connected".to_string();
                    status.org_id = Some(org_id.clone());
                    status.role = Some("owner".to_string());
                    status.connected_at = Some(now_ms());
                    status.last_error = None;
                });
                Ok(self.status())
            }
            Err(error) => {
                self.shutdown(false).await;
                self.update_status(|status| {
                    status.state = "error".to_string();
                    status.last_error = Some(error.clone());
                });
                Err(error)
            }
        }
    }

    pub async fn disconnect(&self) -> RelayStatus {
        self.shutdown(true).await
    }

    /// 拉取设备池。
    pub async fn pool_list(&self) -> Result<Vec<PoolDevice>, String> {
        let value = self.request("agents.list", json!({})).await?;
        let devices = value
            .get("devices")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let list: Vec<PoolDevice> =
            serde_json::from_value(devices).map_err(|error| format!("解析设备池失败：{error}"))?;
        self.update_status(|status| status.device_count = list.len());
        Ok(list)
    }

    pub async fn ticket_create(
        &self,
        count: u32,
        ttl_sec: i64,
        max_uses: u32,
    ) -> Result<Vec<RelayTicket>, String> {
        let value = self
            .request(
                "org.ticket.create",
                json!({ "count": count, "ttlSec": ttl_sec, "maxUses": max_uses }),
            )
            .await?;
        self.parse_tickets(&value)
    }

    pub async fn ticket_list(&self) -> Result<Vec<RelayTicket>, String> {
        let value = self.request("org.ticket.list", json!({})).await?;
        self.parse_tickets(&value)
    }

    pub async fn ticket_revoke(&self, ticket_id: &str) -> Result<(), String> {
        self.request("org.ticket.revoke", json!({ "ticketId": ticket_id }))
            .await
            .map(|_| ())
    }

    /// 当前主控在 relay 上的任务映射。
    pub fn jobs(&self) -> Vec<RelayJobInfo> {
        let mut jobs: Vec<RelayJobInfo> = self.inner.lock().relay_jobs.values().cloned().collect();
        jobs.sort_by_key(|job| job.created_at);
        jobs
    }

    /// 在 relay 上创建任务，并记录本地主控任务与监听端口。
    pub async fn job_create(
        &self,
        local_job_id: i64,
        local_port: u16,
        previous_auto_accept: bool,
        summary: Value,
    ) -> Result<RelayJobInfo, String> {
        let value = self
            .request("job.create", json!({ "summary": summary }))
            .await?;
        let relay_job_id = value
            .get("jobId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "relay 未返回 jobId".to_string())?
            .to_string();
        let job = RelayJobInfo {
            relay_job_id: relay_job_id.clone(),
            local_job_id,
            local_port,
            name: summary
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            target: summary
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            concurrency: summary
                .get("concurrency")
                .and_then(Value::as_u64)
                .unwrap_or_default() as u32,
            duration_sec: summary.get("durationSec").and_then(Value::as_i64),
            created_at: now_ms(),
            previous_auto_accept,
        };
        {
            let mut inner = self.inner.lock();
            inner.relay_jobs.insert(relay_job_id, job.clone());
            let mut jobs: Vec<RelayJobInfo> = inner.relay_jobs.values().cloned().collect();
            jobs.sort_by_key(|item| item.created_at);
            inner.status.jobs = jobs;
        }
        self.emit_status();
        Ok(job)
    }

    /// 邀请设备加入 relay 任务；返回逐台结果。
    pub async fn job_invite(
        &self,
        relay_job_id: &str,
        device_ids: Vec<String>,
    ) -> Result<Vec<RelayInviteOutcome>, String> {
        let value = self
            .request(
                "job.invite",
                json!({ "jobId": relay_job_id, "deviceIds": device_ids }),
            )
            .await?;
        let results = value
            .get("results")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        serde_json::from_value(results).map_err(|error| format!("解析邀请结果失败：{error}"))
    }

    /// 取消该任务下所有待处理邀请。
    pub async fn job_cancel_invites(&self, relay_job_id: &str) -> Result<(), String> {
        self.request("job.cancel_invites", json!({ "jobId": relay_job_id }))
            .await
            .map(|_| ())
    }

    /// 生成一次性任务码：临时设备用短码登记并自动加入该任务（跑完即退）
    pub async fn job_task_code_create(
        &self,
        relay_job_id: &str,
        ttl_sec: u32,
        max_uses: u32,
    ) -> Result<RelayTaskCode, String> {
        let value = self
            .request(
                "job.code.create",
                json!({
                    "jobId": relay_job_id,
                    "ttlSec": ttl_sec.clamp(60, 3600),
                    "maxUses": max_uses.clamp(1, 10),
                }),
            )
            .await?;
        let code = value
            .get("code")
            .and_then(Value::as_str)
            .filter(|item| !item.is_empty())
            .ok_or_else(|| "relay 未返回任务码".to_string())?
            .to_string();
        Ok(RelayTaskCode {
            job_id: value
                .get("jobId")
                .and_then(Value::as_str)
                .unwrap_or(relay_job_id)
                .to_string(),
            code,
            expires_at: value.get("expiresAt").and_then(Value::as_i64).unwrap_or(0),
            max_uses: value.get("maxUses").and_then(Value::as_u64).unwrap_or(1) as u32,
        })
    }

    /// 撤销任务码（code 为空时撤销该任务下全部任务码）
    pub async fn job_task_code_revoke(
        &self,
        relay_job_id: &str,
        code: Option<&str>,
    ) -> Result<u32, String> {
        let mut payload = json!({ "jobId": relay_job_id });
        if let Some(code) = code.map(str::trim).filter(|value| !value.is_empty()) {
            payload["code"] = json!(code);
        }
        let value = self.request("job.code.revoke", payload).await?;
        Ok(value.get("revoked").and_then(Value::as_u64).unwrap_or(0) as u32)
    }

    /// 关闭 relay 任务：取消邀请并断开相关隧道。
    ///
    /// relay 重启后旧任务可能已不存在；`E_NOT_FOUND` 视为已关闭并清理本地映射。
    pub async fn job_close(&self, relay_job_id: &str) -> Result<(), String> {
        if let Err(error) = self
            .request("job.close", json!({ "jobId": relay_job_id }))
            .await
        {
            if !error.contains("E_NOT_FOUND") {
                return Err(error);
            }
        }
        {
            let mut inner = self.inner.lock();
            inner.relay_jobs.remove(relay_job_id);
            let mut jobs: Vec<RelayJobInfo> = inner.relay_jobs.values().cloned().collect();
            jobs.sort_by_key(|item| item.created_at);
            inner.status.jobs = jobs;
        }
        self.emit_status();
        Ok(())
    }

    fn parse_tickets(&self, value: &Value) -> Result<Vec<RelayTicket>, String> {
        let tickets = value
            .get("tickets")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        let list: Vec<RelayTicket> =
            serde_json::from_value(tickets).map_err(|error| format!("解析票据失败：{error}"))?;
        self.update_status(|status| status.ticket_count = list.len());
        Ok(list)
    }

    async fn start_connection(&self, target: ConnectTarget<'_>) -> Result<(), String> {
        if target.use_tls {
            let stream = tls::connect(target.host, target.port, target.fingerprint).await?;
            self.start_io(stream, target.org_id, target.org_auth, target.name)
                .await
        } else {
            let stream = tokio::time::timeout(
                CONNECT_TIMEOUT,
                TcpStream::connect((target.host, target.port)),
            )
            .await
            .map_err(|_| format!("连接 relay {}:{} 超时", target.host, target.port))?
            .map_err(|error| format!("连接 relay {}:{} 失败：{error}", target.host, target.port))?;
            self.start_io(stream, target.org_id, target.org_auth, target.name)
                .await
        }
    }

    async fn start_io<S>(
        &self,
        stream: S,
        org_id: &str,
        org_auth: &str,
        name: Option<&str>,
    ) -> Result<(), String>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (read_half, write_half) = tokio::io::split(stream);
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
        let ping_task = crate::spawn_task(ping_loop(tx.clone(), stop.clone()));
        {
            let mut inner = self.inner.lock();
            inner.tasks.push(writer_task);
            inner.tasks.push(reader_task);
            inner.tasks.push(ping_task);
        }

        send_line(
            &tx,
            &json!({
                "type": "hello",
                "v": 1,
                "role": "master",
                "token": "",
                "orgId": org_id,
                "deviceId": "",
                "ts": now_ms(),
            }),
        )
        .await?;

        let response = self
            .request(
                "org.register",
                json!({
                    "orgId": org_id,
                    "orgAuth": org_auth,
                    "masterName": name.unwrap_or("astroman-master"),
                }),
            )
            .await?;
        let token = response
            .get("masterToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if token.is_empty() {
            return Err("relay 未返回 masterToken，组织注册未完成".to_string());
        }
        let role = response
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("owner")
            .to_string();
        {
            let mut inner = self.inner.lock();
            inner.master_token = token;
            inner.status.role = Some(role);
        }
        Ok(())
    }

    async fn shutdown(&self, reset_status: bool) -> RelayStatus {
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
        if reset_status {
            self.inner.lock().relay_jobs.clear();
            self.update_status(|status| {
                *status = RelayStatus {
                    state: "disconnected".to_string(),
                    ..Default::default()
                };
            });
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
            let req_id = format!("r-{}", inner.next_id);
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

    fn update_status(&self, update: impl FnOnce(&mut RelayStatus)) {
        let (status, app) = {
            let mut inner = self.inner.lock();
            update(&mut inner.status);
            (inner.status.clone(), inner.app.clone())
        };
        if let Some(app) = app {
            app.emit_relay_event(
                EVENT_RELAY,
                serde_json::to_value(&status).unwrap_or_default(),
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
                EVENT_RELAY,
                serde_json::to_value(&status).unwrap_or_default(),
            );
        }
    }
}

pub(super) async fn send_line(
    writer: &mpsc::Sender<String>,
    message: &Value,
) -> Result<(), String> {
    let mut line = serde_json::to_string(message)
        .map_err(|error| format!("序列化 relay 消息失败：{error}"))?;
    line.push('\n');
    writer
        .send(line)
        .await
        .map_err(|_| "relay 写入通道已关闭".to_string())
}

async fn writer_loop<W>(mut writer: WriteHalf<W>, mut rx: mpsc::Receiver<String>)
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

async fn reader_loop<R>(inner: Arc<Mutex<Inner>>, mut read: ReadHalf<R>)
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
        // 单行超过上限时停止继续读取，避免被对端撑爆内存
        if oversize || pending_bytes.len() > MAX_LINE_BYTES {
            oversize = true;
            break;
        }
    }

    // 连接结束：立即让所有挂起请求失败，避免调用方白等 10 秒
    let pending = {
        let mut inner = inner.lock();
        std::mem::take(&mut inner.pending)
    };
    for (_, sender) in pending {
        let _ = sender.send(Err("relay 连接已断开".to_string()));
    }

    let (status, app) = {
        let mut inner = inner.lock();
        // disconnect 已经主动清理时不覆盖状态
        if inner.writer.is_some() {
            inner.writer = None;
            inner.status.state = "error".to_string();
            inner.status.last_error = Some(if oversize {
                "relay 消息超过大小限制，连接已断开".to_string()
            } else {
                "relay 连接已断开".to_string()
            });
            inner.status.device_count = 0;
        }
        (inner.status.clone(), inner.app.clone())
    };
    if let Some(app) = app {
        app.emit_relay_event(
            EVENT_RELAY,
            serde_json::to_value(&status).unwrap_or_default(),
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
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "welcome" => {
            let mut state = inner.lock();
            state.status.relay_id = value
                .get("relayId")
                .and_then(Value::as_str)
                .map(str::to_string);
            // 隧道端口：本机仍是默认端口时跟随服务端下发值，避免手填端口与服务端不一致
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
            state.status.max_nodes_per_job = value
                .get("limits")
                .and_then(|limits| limits.get("maxNodesPerJob"))
                .and_then(Value::as_u64)
                .map(|value| value as u32);
        }
        "relay.draining" => {
            let mut state = inner.lock();
            state.status.last_error = Some("relay 正在 draining，连接即将断开".to_string());
        }
        "error" => {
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
                    EVENT_RELAY,
                    serde_json::to_value(&status).unwrap_or_default(),
                );
            }
        }
        "master.events" | "job.tunnel.ticket" => {
            // 任务码认领：relay 先推 inviteAccepted 再推隧道票据；主控必须先把设备加入
            // relay 白名单（add_relay_invited），否则隧道回到 127.0.0.1 会被拒绝
            if kind == "master.events"
                && value.get("event").and_then(Value::as_str) == Some("inviteAccepted")
            {
                let app = inner.lock().app.clone();
                if let (Some(app), Some(job_id), Some(device_id)) = (
                    app.as_ref(),
                    value.get("jobId").and_then(Value::as_str),
                    value.get("deviceId").and_then(Value::as_str),
                ) {
                    if let Some(state) = app.try_state() {
                        if let Some(info) = state
                            .relay()
                            .jobs()
                            .into_iter()
                            .find(|item| item.relay_job_id == job_id)
                        {
                            let _ = state.master().set_auto_accept(info.local_job_id, true);
                            let _ = state
                                .master()
                                .add_relay_invited(info.local_job_id, &[device_id.to_string()]);
                        }
                    }
                }
            }
            // 事件统一推给前端，设备池 / 任务卡片据此刷新
            let app = inner.lock().app.clone();
            if let Some(app) = app {
                app.emit_relay_event(EVENT_RELAY_EVENT, value.clone());
            }
            if kind == "master.events"
                && value.get("event").and_then(Value::as_str) == Some("jobClosed")
            {
                // relay 侧任务被关闭/过期时同步移除本地映射
                if let Some(job_id) = value.get("jobId").and_then(Value::as_str) {
                    let (status, app, closed) = {
                        let mut state = inner.lock();
                        let closed = state.relay_jobs.remove(job_id);
                        let mut jobs: Vec<RelayJobInfo> =
                            state.relay_jobs.values().cloned().collect();
                        jobs.sort_by_key(|item| item.created_at);
                        state.status.jobs = jobs;
                        (state.status.clone(), state.app.clone(), closed)
                    };
                    // relay 侧关闭/过期后，本地主控必须退出 relay 模式并恢复原自动接受开关，
                    // 否则新加入的局域网节点会被当成公网节点，断线还会享受 relay 宽限。
                    if let Some(info) = closed {
                        if let Some(app) = app.as_ref() {
                            if let Some(app_state) = app.try_state() {
                                let _ = app_state.master().set_auto_accept(
                                    info.local_job_id,
                                    info.previous_auto_accept,
                                );
                                let _ =
                                    app_state.master().clear_relay_invited(info.local_job_id);
                                let _ = app_state.master().detach_relay(info.local_job_id);
                            }
                        }
                    }
                    if let Some(app) = app {
                        app.emit_relay_event(
                            EVENT_RELAY,
                            serde_json::to_value(&status).unwrap_or_default(),
                        );
                    }
                }
            }
            if kind == "job.tunnel.ticket"
                && value.get("role").and_then(Value::as_str) == Some("master")
            {
                spawn_master_bridge(inner, value);
            }
        }
        _ => {}
    }
}

/// 主控侧收到隧道票据后，把 relay 隧道拼接回本地主控监听端口。
fn spawn_master_bridge(inner: &Arc<Mutex<Inner>>, value: &Value) {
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
    let relay_job_id = value
        .get("jobId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if tunnel_id.is_empty() || ticket.is_empty() || relay_job_id.is_empty() {
        log::warn!("relay 隧道票据缺少字段，已忽略");
        return;
    }
    let target = {
        let state = inner.lock();
        let Some(job) = state.relay_jobs.get(&relay_job_id) else {
            log::warn!("relay 隧道对应本地任务不存在：{relay_job_id}");
            return;
        };
        (
            state.host.clone(),
            state.tunnel_port,
            state.use_tls,
            state.fingerprint.clone(),
            job.local_port,
            state.app.clone(),
        )
    };
    let (host, port, use_tls, fingerprint, local_port, app) = target;
    crate::spawn_task(async move {
        let result = bridge_master_tunnel(
            &host,
            port,
            use_tls,
            fingerprint.as_deref(),
            &tunnel_id,
            &ticket,
            local_port,
        )
        .await;
        if let Err(error) = result {
            log::warn!("relay 主控隧道 {tunnel_id} 结束：{error}");
            if let Some(app) = app {
                app.emit_relay_event(
                    EVENT_RELAY_EVENT,
                    json!({
                        "type": "tunnel.error",
                        "tunnelId": tunnel_id,
                        "jobId": relay_job_id,
                        "message": error,
                    }),
                );
            }
        }
    });
}

async fn bridge_master_tunnel(
    host: &str,
    port: u16,
    use_tls: bool,
    fingerprint: Option<&str>,
    tunnel_id: &str,
    ticket: &str,
    local_port: u16,
) -> Result<(), String> {
    let local = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect(("127.0.0.1", local_port)),
    )
    .await
    .map_err(|_| "连接本地主控端口超时".to_string())?
    .map_err(|error| format!("连接本地主控端口失败：{error}"))?;
    if use_tls {
        let stream = tls::connect(host, port, fingerprint).await?;
        run_master_bridge(stream, local, tunnel_id, ticket).await
    } else {
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
            .await
            .map_err(|_| "连接 relay 隧道端口超时".to_string())?
            .map_err(|error| format!("连接 relay 隧道端口失败：{error}"))?;
        run_master_bridge(stream, local, tunnel_id, ticket).await
    }
}

async fn run_master_bridge<S>(
    mut stream: S,
    mut local: TcpStream,
    tunnel_id: &str,
    ticket: &str,
) -> Result<(), String>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let header = tunnel_header("master", tunnel_id, ticket);
    stream
        .write_all(header.as_bytes())
        .await
        .map_err(|error| format!("发送隧道握手失败：{error}"))?;
    stream
        .flush()
        .await
        .map_err(|error| format!("发送隧道握手失败：{error}"))?;
    tokio::io::copy_bidirectional(&mut stream, &mut local)
        .await
        .map_err(|error| format!("隧道转发结束：{error}"))?;
    Ok(())
}

/// 隧道握手头：固定 4 行、CRLF 结束；不额外发送空行，避免空行被 relay 当作隧道载荷。
pub(crate) fn tunnel_header(role: &str, tunnel_id: &str, ticket: &str) -> String {
    format!("ASTROMAN-RELAY/1\r\nrole: {role}\r\ntunnel: {tunnel_id}\r\nticket: {ticket}\r\n")
}

async fn ping_loop(writer: mpsc::Sender<String>, stop: Arc<AtomicBool>) {
    loop {
        tokio::time::sleep(PING_INTERVAL).await;
        if stop.load(Ordering::SeqCst) {
            break;
        }
        if send_line(&writer, &json!({ "type": "ping", "ts": now_ms() }))
            .await
            .is_err()
        {
            break;
        }
    }
}

pub(super) fn parse_relay_url(raw: &str) -> Result<(String, u16), String> {
    let mut value = raw.trim();
    if value.is_empty() {
        return Err("relay 地址不能为空".to_string());
    }
    let lower = value.to_ascii_lowercase();
    for prefix in ["https://", "http://", "wss://", "ws://"] {
        if lower.starts_with(prefix) {
            value = &value[prefix.len()..];
            break;
        }
    }
    let value = value.trim_end_matches('/');
    if value.is_empty() {
        return Err("relay 地址为空".to_string());
    }
    if value.contains('/') {
        return Err("relay 地址只需 host:port，不要包含路径".to_string());
    }
    if value.starts_with('[') {
        let end = value
            .find(']')
            .ok_or_else(|| "IPv6 地址缺少右括号".to_string())?;
        let host = value[1..end].to_string();
        let tail = &value[end + 1..];
        let port = if tail.is_empty() {
            443
        } else if let Some(port) = tail.strip_prefix(':') {
            parse_port(port)?
        } else {
            return Err("relay 地址格式不正确".to_string());
        };
        return Ok((host, port));
    }
    match value.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && !port.is_empty() => {
            Ok((host.to_string(), parse_port(port)?))
        }
        Some(_) => Err("relay 地址格式不正确".to_string()),
        None => Ok((value.to_string(), 443)),
    }
}

fn parse_port(text: &str) -> Result<u16, String> {
    text.parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| format!("端口不合法：{text}"))
}

pub(super) fn is_loopback(host: &str) -> bool {
    host == "127.0.0.1" || host == "::1" || host.eq_ignore_ascii_case("localhost")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    #[test]
    fn parses_relay_url() {
        assert_eq!(
            parse_relay_url("relay.example.com").unwrap(),
            ("relay.example.com".to_string(), 443)
        );
        assert_eq!(
            parse_relay_url("https://relay.example.com:8443/").unwrap(),
            ("relay.example.com".to_string(), 8443)
        );
        assert_eq!(
            parse_relay_url("127.0.0.1:18443").unwrap(),
            ("127.0.0.1".to_string(), 18443)
        );
        assert_eq!(
            parse_relay_url("wss://relay.example.com:8443").unwrap(),
            ("relay.example.com".to_string(), 8443)
        );
        assert_eq!(
            parse_relay_url("ws://relay.example.com").unwrap(),
            ("relay.example.com".to_string(), 443)
        );
        assert_eq!(
            parse_relay_url("HTTPS://relay.example.com:8443").unwrap(),
            ("relay.example.com".to_string(), 8443)
        );
        assert!(parse_relay_url("relay.example.com/path").is_err());
    }

    /// 用无 TLS 的本地 mock relay 验证请求/响应关联与设备池解析。
    #[tokio::test]
    async fn connects_registers_and_lists_pool() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        crate::spawn_task(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = socket.split();
            let mut reader = BufReader::new(read_half);
            let mut line = String::new();
            loop {
                line.clear();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let value: Value = serde_json::from_str(line.trim()).unwrap();
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                let req_id = value.get("reqId").and_then(Value::as_str).unwrap_or("");
                let reply = match kind {
                    "hello" => json!({"type":"welcome","v":1,"relayId":"mock-relay"}),
                    "org.register" => json!({
                        "type":"org.registered","reqId":req_id,
                        "orgId":value["orgId"],"masterToken":"mock-token",
                        "role":"owner","expiresAt":now_ms()+1000
                    }),
                    "agents.list" => json!({
                        "type":"agents.list.result","reqId":req_id,
                        "orgId":value["orgId"],
                        "devices":[{
                            "deviceId":"dev-1","name":"agent-1","labels":["lab"],
                            "os":"linux","arch":"x86_64","cores":8,"memGb":16.0,
                            "budget":1000,"state":"idle","allowInvite":true,
                            "online":true,"lastSeen":now_ms(),"rttMs":12,"version":"1.1.9"
                        }]
                    }),
                    "job.create" => json!({
                        "type":"job.created","reqId":req_id,"jobId":"job-1"
                    }),
                    "ping" => json!({"type":"pong","ts":value["ts"]}),
                    _ => json!({"type":"error","reqId":req_id,"code":"E_NOT_FOUND"}),
                };
                let mut text = serde_json::to_string(&reply).unwrap();
                text.push('\n');
                write_half.write_all(text.as_bytes()).await.unwrap();
                write_half.flush().await.unwrap();
            }
        });

        let client = RelayClient::default();
        let status = client
            .connect(
                None,
                RelayConnectPayload {
                    url: format!("127.0.0.1:{}", addr.port()),
                    org_key: "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"
                        .to_string(),
                    fingerprint: None,
                    name: Some("test-master".to_string()),
                    tls: Some(false),
                    tunnel_port: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(status.state, "connected");
        let pool = client.pool_list().await.unwrap();
        assert_eq!(pool.len(), 1);
        assert_eq!(pool[0].device_id, "dev-1");
        assert_eq!(pool[0].state, "idle");
        let job = client
            .job_create(
                7,
                17801,
                false,
                json!({"name":"relay-job","target":"https://example.com","concurrency":100}),
            )
            .await
            .unwrap();
        assert_eq!(job.relay_job_id, "job-1");
        assert_eq!(job.local_job_id, 7);
        let jobs = client.jobs();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].local_port, 17801);
        client.disconnect().await;
        assert!(client.jobs().is_empty());
    }

    #[test]
    fn tunnel_header_matches_relay_contract() {
        let header = tunnel_header("master", "tn-1", "tk-1");
        assert_eq!(
            header,
            "ASTROMAN-RELAY/1\r\nrole: master\r\ntunnel: tn-1\r\nticket: tk-1\r\n"
        );
    }

    /// 主控隧道：先连本地主控端口，再连 relay 并发握手头，随后双向搬运字节。
    #[tokio::test]
    async fn master_bridge_relays_bytes_and_sends_header() {
        let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let relay_port = relay.local_addr().unwrap().port();
        let (header_tx, header_rx) = tokio::sync::oneshot::channel::<String>();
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
            let mut data = [0u8; 4];
            socket.read_exact(&mut data).await.unwrap();
            assert_eq!(&data, b"ping");
            socket.write_all(b"pong").await.unwrap();
            socket.flush().await.unwrap();
        });

        let local = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let local_port = local.local_addr().unwrap().port();
        crate::spawn_task(async move {
            let (mut socket, _) = local.accept().await.unwrap();
            socket.write_all(b"ping").await.unwrap();
            socket.flush().await.unwrap();
            let mut data = [0u8; 4];
            socket.read_exact(&mut data).await.unwrap();
            assert_eq!(&data, b"pong");
        });

        bridge_master_tunnel(
            "127.0.0.1",
            relay_port,
            false,
            None,
            "tn-1",
            "tk-1",
            local_port,
        )
        .await
        .unwrap();
        let header = header_rx.await.unwrap();
        assert_eq!(
            header,
            "ASTROMAN-RELAY/1\r\nrole: master\r\ntunnel: tn-1\r\nticket: tk-1\r\n"
        );
    }

    /// 真实 relay 联调：默认忽略，手动设置环境变量后运行。
    #[tokio::test]
    #[ignore = "需要本地 relay：ASTROMAN_RELAY_TEST_URL / FINGERPRINT / ORG_KEY"]
    async fn connects_to_real_relay_over_tls() {
        let url = std::env::var("ASTROMAN_RELAY_TEST_URL").expect("缺少 RELAY_TEST_URL");
        let fingerprint = std::env::var("ASTROMAN_RELAY_TEST_FINGERPRINT").ok();
        let org_key = std::env::var("ASTROMAN_RELAY_TEST_ORG_KEY").expect("缺少 ORG_KEY");
        let client = RelayClient::default();
        let status = client
            .connect(
                None,
                RelayConnectPayload {
                    url,
                    org_key,
                    fingerprint,
                    name: Some("rust-relay-test".to_string()),
                    tls: Some(true),
                    tunnel_port: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(status.state, "connected");
        let pool = client.pool_list().await.unwrap();
        println!("真实 relay 设备池数量：{}", pool.len());
        client.disconnect().await;
    }
}
