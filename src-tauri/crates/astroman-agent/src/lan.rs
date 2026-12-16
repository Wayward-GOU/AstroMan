//! 局域网直连：任务加入（配对码 / 审批）与在线池（UDP/TCP 17803）。
//!
//! 在线池协议与桌面端 `services::cluster::presence` 保持一致：
//! - 每 3 秒向 UDP 17803 多播与广播 `PeerBeacon`；
//! - 监听 TCP 17803 接收主节点邀请，校验来源为私网、主节点在已发现的在线设备中、
//!   同一 IP 5 分钟最多 3 次邀请、同一时间仅保留 1 条待处理邀请；
//! - 默认自动接受（`policy.autoAccept=true`）；配置关闭后改为人工确认；
//! - 接受后以 `joinMode=invite` + 邀请令牌直连主控，集群协议完全复用。

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::Mutex;

use super::config::{self, AgentConfig};
use super::control::{self, RuntimeStatus};
use super::host::HeadlessHost;
use astroman_cluster::client::ClusterSlaveConnectPayload;
use astroman_cluster::presence::{PeerBeacon, PRESENCE_PORT};
use astroman_cluster::protocol::DEFAULT_PORT;
use astroman_proto::util::now_ms;

const PRESENCE_VERSION: u32 = 1;
const BEACON_SEC: u64 = 3;
const PRESENCE_TTL_MS: i64 = 10_000;
const INVITE_TTL_MS: i64 = 120_000;
const INVITE_WINDOW_MS: i64 = 5 * 60_000;
const INVITE_PER_WINDOW: usize = 3;
const MAX_INVITE_BYTES: usize = 16 * 1024;
const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 89);

/* ---------- 任务加入（一次性直连） ---------- */

pub async fn join_lan(
    host: Arc<HeadlessHost>,
    master_addr: String,
    pair_code: String,
    request_mode: bool,
    node_name: Option<String>,
) -> Result<i32, String> {
    let pool = host.state().pool.clone();
    let slave = host.state().cluster_slave.clone();
    let payload = ClusterSlaveConnectPayload {
        master_addr: master_addr.clone(),
        pair_code: if request_mode {
            String::new()
        } else {
            pair_code
        },
        join_mode: Some(if request_mode { "request" } else { "code" }.to_string()),
        invite_token: None,
        node_name,
    };
    slave.connect_with(pool, host.clone(), payload)?;
    println!("正在连接主节点 {master_addr}，等待配对与下发配置...");
    let mut last_status = String::new();
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                let _ = slave.disconnect();
                println!("\n已断开从节点会话");
                return Ok(0);
            }
            _ = tokio::time::sleep(Duration::from_millis(300)) => {}
        }
        let snapshot = slave.snapshot();
        if snapshot.status != last_status {
            last_status = snapshot.status.clone();
            print_slave_transition(&snapshot);
        }
        match snapshot.status.as_str() {
            "done" => {
                println!("任务完成，采样已回传主节点");
                return Ok(0);
            }
            "left" => return Ok(0),
            "rejected" => {
                let reason = snapshot
                    .error
                    .unwrap_or_else(|| "主节点拒绝加入".to_string());
                eprintln!("加入被拒绝：{reason}");
                return Ok(1);
            }
            "lost" => {
                let reason = snapshot
                    .error
                    .unwrap_or_else(|| "与主节点连接断开".to_string());
                eprintln!("连接已断开：{reason}");
                return Ok(1);
            }
            _ => {}
        }
    }
}

fn print_slave_transition(snapshot: &astroman_cluster::protocol::ClusterSlaveSnapshot) {
    let mut parts = vec![format!("状态={}", snapshot.status)];
    if let Some(plan) = snapshot
        .plan_name
        .as_deref()
        .filter(|v| !v.trim().is_empty())
    {
        parts.push(format!("任务={plan}"));
    }
    if let Some(target) = snapshot.target.as_deref().filter(|v| !v.trim().is_empty()) {
        parts.push(format!("目标={target}"));
    }
    if snapshot.concurrent > 0 {
        parts.push(format!("并发={}", snapshot.concurrent));
    }
    if let Some(error) = snapshot.error.as_deref().filter(|v| !v.trim().is_empty()) {
        parts.push(format!("错误={error}"));
    }
    println!("[节点] {}", parts.join("  "));
}

/* ---------- 在线池（UDP/TCP 17803） ---------- */

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InviteRequestWire {
    v: u32,
    #[serde(rename = "type")]
    kind: String,
    request_id: String,
    master_device_id: String,
    master_name: String,
    master_addr: String,
    job_name: String,
    expected_concurrency: u32,
    expires_at: i64,
    token: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InviteReplyWire {
    ok: bool,
    status: String,
    #[serde(default)]
    request_id: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    peer_name: Option<String>,
}

#[derive(Debug, Clone)]
struct PendingInvite {
    request_id: String,
    master_name: String,
    master_addr: String,
    job_name: String,
    expected_concurrency: u32,
    expires_at: i64,
    token: String,
}

struct SharedPresence {
    pending: Mutex<HashMap<String, PendingInvite>>,
    peers: Mutex<HashMap<String, i64>>,
    invite_hits: Mutex<HashMap<String, Vec<i64>>>,
    allow_invite: AtomicBool,
}

/// 启动局域网在线池常驻；阻塞直到 Ctrl-C / quit。
pub async fn run_lan_pool(
    host: Arc<HeadlessHost>,
    config: &AgentConfig,
    paths: &config::AgentPaths,
    node_name: String,
    auto_accept: bool,
) -> Result<i32, String> {
    let device_id = astroman_cluster::presence::device_id_for(&paths.data_dir);
    let runtime_budget =
        control::budget_snapshot(&host.state().budget(), config.device.max_concurrency);
    let udp = UdpSocket::bind(("0.0.0.0", PRESENCE_PORT))
        .await
        .map_err(|error| format!("监听 UDP {PRESENCE_PORT} 失败：{error}"))?;
    let tcp = TcpListener::bind(("0.0.0.0", PRESENCE_PORT))
        .await
        .map_err(|error| format!("监听 TCP {PRESENCE_PORT} 失败：{error}"))?;
    let sender = UdpSocket::bind(("0.0.0.0", 0))
        .await
        .map_err(|error| format!("创建发现广播套接字失败：{error}"))?;
    let _ = sender.set_broadcast(true);

    let shared = Arc::new(SharedPresence {
        pending: Mutex::new(HashMap::new()),
        peers: Mutex::new(HashMap::new()),
        invite_hits: Mutex::new(HashMap::new()),
        allow_invite: AtomicBool::new(true),
    });

    let beacon_host = Arc::clone(&host);
    let beacon_shared = Arc::clone(&shared);
    let beacon_device_id = device_id.clone();
    let beacon_name = node_name.clone();
    let beacon_config = config.clone();
    let beacon_task = tokio::spawn(async move {
        beacon_loop(
            beacon_host,
            sender,
            beacon_shared,
            beacon_device_id,
            beacon_name,
            beacon_config,
        )
        .await;
    });

    let udp_shared = Arc::clone(&shared);
    let udp_task = tokio::spawn(async move {
        udp_listener_loop(udp, udp_shared).await;
    });

    let invite_host = Arc::clone(&host);
    let invite_shared = Arc::clone(&shared);
    let invite_name = node_name.clone();
    let invite_task = tokio::spawn(async move {
        invite_listen_loop(invite_host, tcp, invite_shared, invite_name, auto_accept).await;
    });

    println!("局域网在线池已启动：端口 UDP/TCP {PRESENCE_PORT}");
    println!("  设备号  ：{device_id}");
    println!("  节点名  ：{node_name}");
    println!(
        "  邀请策略：{}",
        if auto_accept {
            "自动接受"
        } else {
            "人工确认"
        }
    );
    println!("  等待主控「在线设备」发现并邀请；命令：accept <id> | reject <id> | pause | resume | status | quit");

    control::clear_commands(paths);
    let (stdin_tx, mut stdin_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    tokio::spawn(async move {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if stdin_tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut stdin_open = true;
    let slave = host.state().cluster_slave.clone();
    let mut last_status = String::new();
    let exit_code;
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("\n正在停止在线池...");
                exit_code = 0;
                break;
            }
            line = stdin_rx.recv(), if stdin_open => {
                match line {
                    Some(line) => {
                        if let Some(code) = handle_input_line(
                            line.trim(),
                            &host,
                            &shared,
                            &node_name,
                            &slave,
                        ).await {
                            exit_code = code;
                            break;
                        }
                    }
                    None => stdin_open = false,
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(400)) => {}
        }
        // 本机管理命令（CLI 通过控制文件提交）
        let mut quit_requested = None;
        for command in control::drain_commands(paths) {
            if let Some(code) =
                handle_input_line(&command, &host, &shared, &node_name, &slave).await
            {
                quit_requested = Some(code);
                break;
            }
        }
        if let Some(code) = quit_requested {
            exit_code = code;
            break;
        }
        let snapshot = slave.snapshot();
        if snapshot.status != last_status {
            last_status = snapshot.status.clone();
            print_slave_transition(&snapshot);
        }
        let pending_list: Vec<serde_json::Value> = shared
            .pending
            .lock()
            .await
            .values()
            .map(|item| {
                json!({
                    "inviteId": item.request_id,
                    "masterName": item.master_name,
                    "masterAddr": item.master_addr,
                    "jobName": item.job_name,
                    "expectedConcurrency": item.expected_concurrency,
                    "expiresAt": item.expires_at,
                })
            })
            .collect();
        control::write_status(
            paths,
            &RuntimeStatus {
                state: if snapshot.status == "idle" {
                    "idle".to_string()
                } else {
                    snapshot.status.clone()
                },
                transport: "lan".to_string(),
                node_name: node_name.clone(),
                device_id: device_id.clone(),
                updated_at: now_ms(),
                invites: pending_list,
                slave_status: Some(snapshot.status.clone()),
                active_job_id: None,
                allow_invite: shared.allow_invite.load(Ordering::SeqCst),
                last_error: snapshot.error.clone(),
                budget: Some(runtime_budget.clone()),
            },
        );
    }
    let _ = std::fs::remove_file(control::status_path(paths));
    beacon_task.abort();
    udp_task.abort();
    invite_task.abort();
    if slave.snapshot().status != "idle" {
        let _ = slave.disconnect();
    }
    Ok(exit_code)
}

async fn handle_input_line(
    line: &str,
    host: &Arc<HeadlessHost>,
    shared: &Arc<SharedPresence>,
    node_name: &str,
    slave: &astroman_cluster::client::ClusterSlave,
) -> Option<i32> {
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    let command = parts.next().unwrap_or("");
    match command {
        "accept" => {
            if let Some(id) = parts.next() {
                match accept_pending(host, shared, id, node_name).await {
                    Ok(()) => println!("已接受邀请 {id}"),
                    Err(error) => eprintln!("接受邀请失败：{error}"),
                }
            } else {
                eprintln!("用法：accept <邀请ID>");
            }
        }
        "reject" => {
            if let Some(id) = parts.next() {
                let removed = shared.pending.lock().await.remove(id);
                if removed.is_some() {
                    println!("已拒绝邀请 {id}");
                } else {
                    eprintln!("邀请不存在或已处理：{id}");
                }
            } else {
                eprintln!("用法：reject <邀请ID>");
            }
        }
        "status" => {
            let pending = shared.pending.lock().await;
            let snapshot = slave.snapshot();
            println!("节点状态={}  待处理邀请={}", snapshot.status, pending.len());
            for item in pending.values() {
                println!(
                    "  邀请 {}：主节点 {}（{}），任务 {}，预计并发 {}",
                    item.request_id,
                    item.master_name,
                    item.master_addr,
                    item.job_name,
                    item.expected_concurrency
                );
            }
        }
        "pause" => {
            shared.allow_invite.store(false, Ordering::SeqCst);
            println!("已暂停接受邀请（心跳/广播同步标记）");
        }
        "resume" => {
            shared.allow_invite.store(true, Ordering::SeqCst);
            println!("已恢复接受邀请");
        }
        "quit" | "exit" => return Some(0),
        _ => {
            eprintln!("未知命令：{line}（可用：accept / reject / pause / resume / status / quit）");
        }
    }
    None
}

async fn accept_pending(
    host: &Arc<HeadlessHost>,
    shared: &Arc<SharedPresence>,
    invite_id: &str,
    node_name: &str,
) -> Result<(), String> {
    let pending = {
        let mut guard = shared.pending.lock().await;
        guard.remove(invite_id)
    };
    let Some(pending) = pending else {
        return Err("邀请不存在或已处理".to_string());
    };
    if pending.expires_at <= now_ms() {
        return Err("邀请已过期（120 秒），请让主节点重新邀请".to_string());
    }
    let pool = host.state().pool.clone();
    let slave = host.state().cluster_slave.clone();
    slave.connect_with(
        pool,
        host.clone(),
        ClusterSlaveConnectPayload {
            master_addr: pending.master_addr.clone(),
            pair_code: String::new(),
            join_mode: Some("invite".to_string()),
            invite_token: Some(pending.token.clone()),
            node_name: Some(node_name.to_string()),
        },
    )?;
    println!(
        "正在加入主节点「{}」的任务「{}」（地址 {}）",
        pending.master_name, pending.job_name, pending.master_addr
    );
    Ok(())
}

async fn beacon_loop(
    host: Arc<HeadlessHost>,
    sender: UdpSocket,
    shared: Arc<SharedPresence>,
    device_id: String,
    node_name: String,
    config: AgentConfig,
) {
    let local_budget = host.state().budget();
    let budget = if config.device.max_concurrency == 0 {
        local_budget.machine_limit
    } else {
        local_budget
            .machine_limit
            .min(config.device.max_concurrency)
    };
    let host_ip = primary_host();
    let slave = host.state().cluster_slave.clone();
    loop {
        let snapshot = slave.snapshot();
        let busy = matches!(
            snapshot.status.as_str(),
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
        let allow_invite = shared.allow_invite.load(Ordering::SeqCst) && !busy;
        let beacon = PeerBeacon {
            v: PRESENCE_VERSION,
            kind: "peer".to_string(),
            app: "AstroMan".to_string(),
            device_id: device_id.clone(),
            name: node_name.clone(),
            host: host_ip.clone(),
            invite_port: PRESENCE_PORT,
            version: env!("CARGO_PKG_VERSION").to_string(),
            os: sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.to_string()),
            arch: std::env::consts::ARCH.to_string(),
            cores: local_budget.sources.cores,
            mem_gb: local_budget.sources.mem_gb,
            budget,
            state: if busy { "running" } else { "idle" }.to_string(),
            joinable: !busy && allow_invite,
            allow_invite,
            sent_at: now_ms(),
        };
        if let Ok(payload) = serde_json::to_vec(&beacon) {
            let _ = sender
                .send_to(
                    &payload,
                    SocketAddr::V4(SocketAddrV4::new(MULTICAST_ADDR, PRESENCE_PORT)),
                )
                .await;
            let _ = sender
                .send_to(
                    &payload,
                    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, PRESENCE_PORT)),
                )
                .await;
            if let Ok(ip) = host_ip.parse::<Ipv4Addr>() {
                if !ip.is_loopback() {
                    let octets = ip.octets();
                    let directed = SocketAddr::V4(SocketAddrV4::new(
                        Ipv4Addr::new(octets[0], octets[1], octets[2], 255),
                        PRESENCE_PORT,
                    ));
                    let _ = sender.send_to(&payload, directed).await;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(BEACON_SEC)).await;
    }
}

async fn udp_listener_loop(socket: UdpSocket, shared: Arc<SharedPresence>) {
    let mut buffer = [0u8; 4096];
    loop {
        let Ok((size, peer)) = socket.recv_from(&mut buffer).await else {
            continue;
        };
        if !astroman_cluster::is_private(peer.ip()) {
            continue;
        }
        let Ok(beacon) = serde_json::from_slice::<PeerBeacon>(&buffer[..size]) else {
            continue;
        };
        if beacon.app != "AstroMan" || beacon.v != PRESENCE_VERSION || beacon.kind != "peer" {
            continue;
        }
        if beacon.device_id.trim().is_empty() {
            continue;
        }
        shared.peers.lock().await.insert(beacon.device_id, now_ms());
    }
}

async fn invite_listen_loop(
    host: Arc<HeadlessHost>,
    listener: TcpListener,
    shared: Arc<SharedPresence>,
    node_name: String,
    auto_accept: bool,
) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let host = Arc::clone(&host);
        let shared = Arc::clone(&shared);
        let node_name = node_name.clone();
        tokio::spawn(async move {
            let _ =
                handle_invite_connection(host, stream, peer, shared, node_name, auto_accept).await;
        });
    }
}

async fn handle_invite_connection(
    host: Arc<HeadlessHost>,
    stream: TcpStream,
    peer: SocketAddr,
    shared: Arc<SharedPresence>,
    node_name: String,
    auto_accept: bool,
) -> Result<(), String> {
    if !astroman_cluster::is_private(peer.ip()) {
        let (_, mut write_half) = stream.into_split();
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("只允许局域网邀请"),
            None,
        )
        .await;
        return Ok(());
    }
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(5), reader.read_line(&mut line)).await;
    if !matches!(read, Ok(Ok(size)) if size > 0) {
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("读取邀请失败"),
            None,
        )
        .await;
        return Ok(());
    }
    if line.len() > MAX_INVITE_BYTES {
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("邀请报文过大"),
            None,
        )
        .await;
        return Ok(());
    }
    let request: InviteRequestWire = match serde_json::from_str(line.trim()) {
        Ok(value) => value,
        Err(_) => {
            let _ = write_reply(
                &mut write_half,
                false,
                "rejected",
                None,
                Some("邀请格式不正确"),
                None,
            )
            .await;
            return Ok(());
        }
    };
    if request.v != PRESENCE_VERSION || request.kind != "invite" {
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("邀请协议版本不一致"),
            None,
        )
        .await;
        return Ok(());
    }
    if request.expires_at <= now_ms() {
        let _ = write_reply(
            &mut write_half,
            false,
            "expired",
            Some(request.request_id),
            Some("邀请已过期"),
            None,
        )
        .await;
        return Ok(());
    }
    let ip = peer.ip().to_string();
    let now = now_ms();
    {
        let mut hits = shared.invite_hits.lock().await;
        hits.retain(|_, list| {
            list.retain(|at| now - *at <= INVITE_WINDOW_MS);
            !list.is_empty()
        });
        let count = hits.get(&ip).map(Vec::len).unwrap_or(0);
        if count >= INVITE_PER_WINDOW {
            drop(hits);
            let _ = write_reply(
                &mut write_half,
                false,
                "rejected",
                None,
                Some("邀请过于频繁，请稍后再试"),
                None,
            )
            .await;
            return Ok(());
        }
    }
    let snapshot = host.state().cluster_slave.snapshot();
    if matches!(
        snapshot.status.as_str(),
        "connecting"
            | "pending"
            | "pairing"
            | "pairReady"
            | "preparing"
            | "preflight"
            | "ready"
            | "running"
            | "reconnecting"
    ) {
        let _ = write_reply(
            &mut write_half,
            false,
            "busy",
            None,
            Some("本机正在执行压测任务，暂不能加入"),
            None,
        )
        .await;
        return Ok(());
    }
    if !shared.allow_invite.load(Ordering::SeqCst) {
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("本机未开启接收邀请"),
            None,
        )
        .await;
        return Ok(());
    }
    // 只接受在线设备列表里确实见过的主节点，防止任意局域网程序弹窗/拉机
    let seen_master = {
        let mut peers = shared.peers.lock().await;
        peers.retain(|_, at| now - *at <= PRESENCE_TTL_MS);
        peers.contains_key(&request.master_device_id)
    };
    if !seen_master {
        let _ = write_reply(
            &mut write_half,
            false,
            "rejected",
            None,
            Some("邀请来源不在在线设备列表中"),
            None,
        )
        .await;
        return Ok(());
    }
    let master_port = request
        .master_addr
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse::<u16>().ok())
        .unwrap_or(DEFAULT_PORT);
    let master_addr = SocketAddr::new(peer.ip(), master_port).to_string();
    let request_id = request.request_id.clone();
    {
        let mut pending = shared.pending.lock().await;
        pending.retain(|_, item| item.expires_at > now);
        if !pending.is_empty() {
            drop(pending);
            let _ = write_reply(
                &mut write_half,
                false,
                "busy",
                None,
                Some("本机还有未处理的邀请"),
                None,
            )
            .await;
            return Ok(());
        }
        shared
            .invite_hits
            .lock()
            .await
            .entry(ip.clone())
            .or_default()
            .push(now);
        pending.insert(
            request_id.clone(),
            PendingInvite {
                request_id: request_id.clone(),
                master_name: request.master_name.clone(),
                master_addr: master_addr.clone(),
                job_name: request.job_name.clone(),
                expected_concurrency: request.expected_concurrency,
                expires_at: request.expires_at,
                token: request.token.clone(),
            },
        );
    }
    let _ = write_reply(
        &mut write_half,
        true,
        "pending",
        Some(request_id.clone()),
        Some("已通知本机，等待确认"),
        Some(&node_name),
    )
    .await;
    println!(
        "[邀请] 主节点「{}」({}) 请求加入任务「{}」，预计并发 {}",
        request.master_name, request.master_addr, request.job_name, request.expected_concurrency
    );
    println!(
        "  邀请ID：{request_id}（{} 秒内有效）",
        INVITE_TTL_MS / 1000
    );
    if auto_accept {
        let host = Arc::clone(&host);
        let shared = Arc::clone(&shared);
        let node_name = node_name.clone();
        tokio::spawn(async move {
            match accept_pending(&host, &shared, &request_id, &node_name).await {
                Ok(()) => println!("已自动接受邀请 {request_id}"),
                Err(error) => eprintln!("自动接受邀请失败：{error}"),
            }
        });
    } else {
        println!("  执行 accept {request_id} 接受，或 reject {request_id} 拒绝");
    }
    Ok(())
}

async fn write_reply(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    ok: bool,
    status: &str,
    request_id: Option<String>,
    message: Option<&str>,
    peer_name: Option<&str>,
) -> std::io::Result<()> {
    let payload = InviteReplyWire {
        ok,
        status: status.to_string(),
        request_id,
        message: message.map(str::to_string),
        peer_name: peer_name.map(str::to_string),
    };
    let mut text = serde_json::to_string(&payload).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    text.push('\n');
    writer.write_all(text.as_bytes()).await?;
    writer.flush().await
}

fn primary_host() -> String {
    astroman_cluster::local_addresses()
        .into_iter()
        .find(|item| item != "127.0.0.1")
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

/// 供 `run` 命令在 LAN 模式中发现配置里的主节点地址（保留扩展点）
#[allow(dead_code)]
pub fn parse_lan_master(raw: &str) -> Result<(String, u16), String> {
    let value = raw.trim().trim_start_matches("ws://").trim_end_matches('/');
    if value.is_empty() {
        return Err("主节点地址不能为空".to_string());
    }
    match value.rsplit_once(':') {
        Some((host, port)) => {
            let port: u16 = port
                .parse()
                .map_err(|_| format!("主节点端口不合法：{port}"))?;
            Ok((host.to_string(), port))
        }
        None => Ok((value.to_string(), DEFAULT_PORT)),
    }
}
