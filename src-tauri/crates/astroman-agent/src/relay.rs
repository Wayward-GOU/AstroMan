//! relay 接入：一次性登记（enroll）与常驻运行（run）。
//!
//! 仅公网或跨网段场景使用；复用现有 `RelayAgentClient` / `ClusterSlave` / 引擎。

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;

use super::config::{self, AgentConfig, AgentPaths, DeviceTokenRecord};
use super::control::{self, RuntimeStatus};
use super::host::HeadlessHost;
use astroman_cluster::host::ClusterApp;
use astroman_cluster::relay::{RelayAgentClient, RelayAgentConnectPayload, RelayAgentStatus};

/// 解析节点名：命令行优先，其次配置，最后主机名
fn resolve_name(cli: Option<&str>, config: &AgentConfig) -> String {
    if let Some(value) = cli.map(str::trim).filter(|value| !value.is_empty()) {
        return value.to_string();
    }
    config.effective_name()
}

/// 解析标签：命令行 `a,b` 优先，其次配置
fn resolve_labels(cli: &[String], config: &AgentConfig) -> Vec<String> {
    if !cli.is_empty() {
        let mut out = Vec::new();
        for item in cli {
            for part in item.split(',') {
                let part = part.trim();
                if !part.is_empty() && !out.iter().any(|existing| existing == part) {
                    out.push(part.to_string());
                }
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    config.device.labels.clone()
}

/// 登记参数
pub struct EnrollParams<'a> {
    pub config_path: &'a Path,
    pub join_string: &'a str,
    pub name: Option<&'a str>,
    pub labels: &'a [String],
    pub auto_accept: bool,
    pub max_concurrency: u32,
    pub trust: Option<&'a str>,
    pub data_dir_override: Option<&'a str>,
}

/// 用加入串完成首次登记，写配置与令牌（不保持常驻）
pub async fn enroll(params: EnrollParams<'_>) -> Result<i32, String> {
    let EnrollParams {
        config_path,
        join_string,
        name,
        labels,
        auto_accept,
        max_concurrency,
        trust,
        data_dir_override,
    } = params;
    let join = config::parse_relay_join(join_string)?;
    let mut config = AgentConfig::load_or_default(config_path)?;
    let paths = config.resolve_paths(config_path, data_dir_override);
    let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
    let host_dyn: Arc<dyn ClusterApp> = host.clone();
    let local_budget = host.state().budget().machine_limit;
    let node_name = resolve_name(name, &config);
    let resolved_labels = resolve_labels(labels, &config);
    let effective_max = if max_concurrency > 0 {
        max_concurrency
    } else {
        config.device.max_concurrency
    };
    let trust_level = trust
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| config.device.trust_or_default().to_string());
    host.set_meta(astroman_cluster::host::NodeMeta {
        runtime: "headless".to_string(),
        trust_level: trust_level.clone(),
        alias: node_name.clone(),
        labels: resolved_labels.clone(),
        max_concurrency: effective_max,
        auto_accept,
        ..Default::default()
    });
    let device_id = astroman_cluster::presence::device_id_for(&paths.data_dir);
    let device = config::relay_device(
        device_id.clone(),
        node_name.clone(),
        resolved_labels.clone(),
        local_budget,
        effective_max,
        &trust_level,
    );
    let payload = RelayAgentConnectPayload {
        url: join.url.clone(),
        org_id: join.org_id.clone(),
        ticket: join.ticket.clone(),
        fingerprint: if join.fingerprint.is_empty() {
            None
        } else {
            Some(join.fingerprint.clone())
        },
        name: Some(node_name.clone()),
        tls: Some(true),
        tunnel_port: Some(join.tunnel_port),
    };
    let client = RelayAgentClient::default();
    let status = client.connect(Some(host_dyn), payload, device).await?;
    let device_token = client.device_token();
    let registered_id = status.device_id.clone().unwrap_or(device_id);
    if device_token.trim().is_empty() {
        return Err("relay 未返回设备令牌，登记失败".to_string());
    }

    config.transport = "relay".to_string();
    config.relay.url = join.url.clone();
    config.relay.tunnel_port = join.tunnel_port;
    config.relay.fingerprint = join.fingerprint.clone();
    config.relay.org_id = join.org_id.clone();
    config.relay.tls = true;
    config.device.name = node_name.clone();
    config.device.labels = resolved_labels;
    config.device.max_concurrency = effective_max;
    config.device.trust_level = trust_level;
    config.policy.auto_accept = auto_accept;
    config.token_file = paths.token_path.display().to_string();
    config.data_dir = paths.data_dir.display().to_string();
    config.save(config_path)?;
    config::save_token(
        &paths.token_path,
        &DeviceTokenRecord {
            device_id: registered_id.clone(),
            device_token,
        },
    )?;

    println!("已登记到 relay 设备池");
    println!("  节点名  ：{node_name}");
    println!("  设备号  ：{registered_id}");
    println!("  中转地址：{}", join.url);
    println!("  组织    ：{}", join.org_id);
    println!("  配置    ：{}", paths.config_path.display());
    println!("  令牌    ：已保存（0600）");
    println!(
        "  邀请策略：{}",
        if auto_accept {
            "自动接受"
        } else {
            "人工确认"
        }
    );
    let _ = client.disconnect().await;
    Ok(0)
}

/// 一次性任务码参数
pub struct ClaimTaskParams<'a> {
    pub config_path: &'a Path,
    pub task_code: &'a str,
    pub relay_url: Option<&'a str>,
    pub tunnel_port: Option<u16>,
    pub fingerprint: Option<&'a str>,
    pub name: Option<&'a str>,
    pub labels: &'a [String],
    pub max_concurrency: u32,
    pub trust: Option<&'a str>,
    pub data_dir_override: Option<&'a str>,
}

/// 用一次性任务码加入公网任务：跑完即退，不写常驻服务、不长期保留设备
pub async fn claim_task(params: ClaimTaskParams<'_>) -> Result<i32, String> {
    let ClaimTaskParams {
        config_path,
        task_code,
        relay_url,
        tunnel_port,
        fingerprint,
        name,
        labels,
        max_concurrency,
        trust,
        data_dir_override,
    } = params;
    let config = AgentConfig::load_or_default(config_path)?;
    let paths = config.resolve_paths(config_path, data_dir_override);
    let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
    let relay_url = relay_url
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let value = config.relay.url.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        })
        .ok_or_else(|| "任务码模式需要 --relay-url <host:port> 或配置中的 relay.url".to_string())?;
    let tunnel_port = tunnel_port.unwrap_or(if config.relay.tunnel_port > 0 {
        config.relay.tunnel_port
    } else {
        8443
    });
    let fingerprint = fingerprint
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let value = config.relay.fingerprint.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        });
    let node_name = resolve_name(name, &config);
    let resolved_labels = resolve_labels(labels, &config);
    let effective_max = if max_concurrency > 0 {
        max_concurrency
    } else {
        config.device.max_concurrency
    };
    let trust_level = trust
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| config.device.trust_or_default().to_string());
    host.set_meta(astroman_cluster::host::NodeMeta {
        runtime: "headless".to_string(),
        trust_level: trust_level.clone(),
        alias: node_name.clone(),
        labels: resolved_labels.clone(),
        max_concurrency: effective_max,
        auto_accept: true,
        ..Default::default()
    });
    let host_dyn: Arc<dyn ClusterApp> = host.clone();
    let local_budget = host.state().budget().machine_limit;
    let device_id = astroman_cluster::presence::device_id_for(&paths.data_dir);
    let device = config::relay_device(
        device_id,
        node_name.clone(),
        resolved_labels,
        local_budget,
        effective_max,
        &trust_level,
    );
    let client = RelayAgentClient::default();
    let payload = RelayAgentConnectPayload {
        url: relay_url,
        org_id: String::new(),
        ticket: String::new(),
        fingerprint,
        name: Some(node_name.clone()),
        tls: Some(true),
        tunnel_port: Some(tunnel_port),
    };
    let status = client
        .connect_with_task_code(Some(host_dyn.clone()), payload, device, task_code)
        .await?;
    let job_id = status
        .active_job_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "relay 未返回任务 ID".to_string())?;
    println!("任务码校验通过，正在加入任务 {job_id}...");
    client
        .join_claimed(
            host_dyn.clone(),
            host.state().pool.clone(),
            host.state().cluster_slave.clone(),
            &job_id,
            node_name,
        )
        .await?;
    let slave = host.state().cluster_slave.clone();
    let mut last_status = String::new();
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                let _ = slave.disconnect();
                let _ = client.disconnect().await;
                println!("\n已中止本次任务");
                return Ok(0);
            }
            _ = tokio::time::sleep(Duration::from_millis(300)) => {}
        }
        let snapshot = slave.snapshot();
        if snapshot.status != last_status {
            last_status = snapshot.status.clone();
            print_slave_status(&snapshot);
        }
        match snapshot.status.as_str() {
            "done" => {
                let _ = client.disconnect().await;
                println!("任务完成，临时节点已退出");
                return Ok(0);
            }
            "left" => {
                let _ = client.disconnect().await;
                return Ok(0);
            }
            "rejected" => {
                let reason = snapshot
                    .error
                    .unwrap_or_else(|| "主节点拒绝加入".to_string());
                let _ = client.disconnect().await;
                eprintln!("加入被拒绝：{reason}");
                return Ok(1);
            }
            "lost" => {
                let reason = snapshot
                    .error
                    .unwrap_or_else(|| "与主节点连接断开".to_string());
                let _ = client.disconnect().await;
                eprintln!("连接已断开：{reason}");
                return Ok(1);
            }
            _ => {}
        }
    }
}

/// 常驻运行 relay 模式：使用已保存的设备令牌重连，处理邀请并复用从节点会话
pub async fn run_relay(
    host: Arc<HeadlessHost>,
    config: &AgentConfig,
    paths: &AgentPaths,
    auto_accept_override: Option<bool>,
) -> Result<i32, String> {
    if config.relay.url.trim().is_empty() || config.relay.org_id.trim().is_empty() {
        return Err("relay 配置不完整：请先执行 enroll 或检查配置文件".to_string());
    }
    let token = config::load_token(&paths.token_path)?.ok_or_else(|| {
        format!(
            "未找到设备令牌（{}）：请先执行 enroll 使用加入串登记",
            paths.token_path.display()
        )
    })?;
    let node_name = config.effective_name();
    let device_id = if token.device_id.trim().is_empty() {
        astroman_cluster::presence::device_id_for(&paths.data_dir)
    } else {
        token.device_id.clone()
    };
    let local_budget = host.state().budget().machine_limit;
    let runtime_budget =
        control::budget_snapshot(&host.state().budget(), config.device.max_concurrency);
    let device = config::relay_device(
        device_id,
        node_name.clone(),
        config.device.labels.clone(),
        local_budget,
        config.device.max_concurrency,
        config.device.trust_or_default(),
    );
    let auto_accept = auto_accept_override.unwrap_or(config.policy.auto_accept);
    host.apply_config(config, Some(auto_accept));
    let client = RelayAgentClient::default();
    client.restore_device(&token.device_id, &token.device_token);
    let host_dyn: Arc<dyn ClusterApp> = host.clone();
    let payload = config.relay_payload("");

    if let Err(error) =
        connect_with_retry(&client, host_dyn.clone(), payload.clone(), &device).await
    {
        eprintln!("连接 relay 失败：{error}");
    } else {
        print_connected(&client.status(), &node_name);
    }
    println!(
        "已启动 relay 模式；邀请策略：{}（命令：accept <id> | reject <id> | pause | resume | status | quit）",
        if auto_accept {
            "自动接受"
        } else {
            "人工确认"
        }
    );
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
    let mut seen_invites: HashSet<String> = HashSet::new();
    let mut handled: HashSet<String> = HashSet::new();
    let mut last_state = String::new();
    let mut last_slave_status = String::new();
    let slave = host.state().cluster_slave.clone();

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("\n正在停止...");
                let _ = client.disconnect().await;
                if slave.snapshot().status != "idle" {
                    let _ = slave.disconnect();
                }
                return Ok(0);
            }
            line = stdin_rx.recv(), if stdin_open => {
                match line {
                    Some(line) => {
                        if let Some(code) = handle_command(
                            line.trim(),
                            &client,
                            &host,
                            host_dyn.clone(),
                            &node_name,
                            &mut handled,
                        ).await {
                            let _ = client.disconnect().await;
                            if slave.snapshot().status != "idle" {
                                let _ = slave.disconnect();
                            }
                            return Ok(code);
                        }
                    }
                    None => stdin_open = false,
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(400)) => {}
        }

        let status = client.status();
        if status.state != last_state {
            last_state = status.state.clone();
            print_connected(&status, &node_name);
        }
        // 处理待确认邀请：默认自动接受，关闭 autoAccept 时打印一次提示等待人工确认
        for invite in status.invites.iter() {
            if invite.status != "pending" || handled.contains(&invite.invite_id) {
                continue;
            }
            if auto_accept {
                handled.insert(invite.invite_id.clone());
                match client
                    .accept_and_join(
                        host_dyn.clone(),
                        host.state().pool.clone(),
                        slave.clone(),
                        &invite.invite_id,
                        node_name.clone(),
                    )
                    .await
                {
                    Ok(_) => println!(
                        "已自动接受邀请 {}（任务：{}）",
                        invite.invite_id, invite.name
                    ),
                    Err(error) => eprintln!("自动接受邀请 {} 失败：{error}", invite.invite_id),
                }
            } else if seen_invites.insert(invite.invite_id.clone()) {
                println!(
                    "[邀请] 主节点「{}」请求加入任务「{}」，邀请ID：{}（{} 秒内有效）",
                    invite.master_name,
                    invite.name,
                    invite.invite_id,
                    (invite.expires_at - astroman_proto::util::now_ms()).max(0) / 1000
                );
                println!(
                    "  执行 accept {} 接受，或 reject {} 拒绝",
                    invite.invite_id, invite.invite_id
                );
            }
        }
        let slave_snapshot = slave.snapshot();
        if slave_snapshot.status != last_slave_status {
            last_slave_status = slave_snapshot.status.clone();
            print_slave_status(&slave_snapshot);
        }
        let latest = client.status();
        let pending_invites: Vec<serde_json::Value> = latest
            .invites
            .iter()
            .filter(|item| item.status == "pending")
            .map(|item| {
                json!({
                    "inviteId": item.invite_id,
                    "jobId": item.job_id,
                    "masterName": item.master_name,
                    "jobName": item.name,
                    "target": item.target,
                    "concurrency": item.concurrency,
                    "expiresAt": item.expires_at,
                })
            })
            .collect();
        control::write_status(
            paths,
            &RuntimeStatus {
                state: latest.state.clone(),
                transport: "relay".to_string(),
                node_name: node_name.clone(),
                device_id: latest
                    .device_id
                    .clone()
                    .unwrap_or_else(|| token.device_id.clone()),
                updated_at: astroman_proto::util::now_ms(),
                invites: pending_invites,
                slave_status: Some(slave_snapshot.status.clone()),
                active_job_id: latest.active_job_id.clone(),
                allow_invite: latest.allow_invite,
                last_error: latest.last_error.clone(),
                budget: Some(runtime_budget.clone()),
            },
        );
        for command in control::drain_commands(paths) {
            if let Some(code) = handle_command(
                command.trim(),
                &client,
                &host,
                host_dyn.clone(),
                &node_name,
                &mut handled,
            )
            .await
            {
                let _ = client.disconnect().await;
                if slave.snapshot().status != "idle" {
                    let _ = slave.disconnect();
                }
                let _ = std::fs::remove_file(control::status_path(paths));
                return Ok(code);
            }
        }
        // 控制面断开：自动重连（复用同进程已登记令牌，不消耗新票据）
        if status.state == "error" || status.state == "disconnected" {
            eprintln!("relay 控制连接已断开，3 秒后重连...");
            tokio::time::sleep(Duration::from_secs(3)).await;
            match connect_with_retry(&client, host_dyn.clone(), payload.clone(), &device).await {
                Ok(_) => {
                    last_state.clear();
                    println!("已恢复与 relay 的连接");
                }
                Err(error) => eprintln!("重连 relay 失败：{error}"),
            }
        }
    }
}

async fn connect_with_retry(
    client: &RelayAgentClient,
    host: Arc<dyn ClusterApp>,
    payload: RelayAgentConnectPayload,
    device: &astroman_cluster::relay::AgentDevice,
) -> Result<(), String> {
    let mut last_error = String::new();
    for attempt in 1..=3 {
        match client
            .connect(Some(host.clone()), payload.clone(), device.clone())
            .await
        {
            Ok(_) => return Ok(()),
            Err(error) => {
                last_error = error;
                if attempt < 3 {
                    eprintln!("连接 relay 失败（第 {attempt} 次）：{last_error}，2 秒后重试...");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    }
    Err(last_error)
}

fn print_connected(status: &RelayAgentStatus, node_name: &str) {
    match status.state.as_str() {
        "connected" => {
            println!(
                "已连接 relay（节点 {node_name}，设备号 {}）",
                status.device_id.as_deref().unwrap_or("-")
            );
            if status.active_job_id.is_some() {
                println!(
                    "  当前任务：{}",
                    status.active_job_id.as_deref().unwrap_or("-")
                );
            }
        }
        "connecting" => println!("正在连接 relay..."),
        "error" => {
            if let Some(error) = status.last_error.as_deref() {
                eprintln!("relay 连接异常：{error}");
            }
        }
        "disconnected" => println!("relay 连接已断开"),
        other => println!("relay 状态：{other}"),
    }
}

fn print_slave_status(snapshot: &astroman_cluster::protocol::ClusterSlaveSnapshot) {
    if snapshot.status == "idle" {
        return;
    }
    let mut parts = vec![format!("状态={}", snapshot.status)];
    if let Some(plan) = snapshot
        .plan_name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        parts.push(format!("任务={plan}"));
    }
    if snapshot.concurrent > 0 {
        parts.push(format!("并发={}", snapshot.concurrent));
    }
    if let Some(error) = snapshot
        .error
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        parts.push(format!("错误={error}"));
    }
    println!("[节点] {}", parts.join("  "));
}

async fn handle_command(
    line: &str,
    client: &RelayAgentClient,
    host: &Arc<HeadlessHost>,
    host_dyn: Arc<dyn ClusterApp>,
    node_name: &str,
    handled: &mut HashSet<String>,
) -> Option<i32> {
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    match parts.next().unwrap_or("") {
        "accept" => {
            let Some(id) = parts.next() else {
                eprintln!("用法：accept <邀请ID>");
                return None;
            };
            let id = id.to_string();
            if handled.contains(&id) {
                eprintln!("邀请已处理：{id}");
                return None;
            }
            handled.insert(id.clone());
            let slave = host.state().cluster_slave.clone();
            match client
                .accept_and_join(
                    host_dyn,
                    host.state().pool.clone(),
                    slave,
                    &id,
                    node_name.to_string(),
                )
                .await
            {
                Ok(_) => println!("已接受邀请 {id}"),
                Err(error) => {
                    eprintln!("接受邀请失败：{error}");
                    handled.remove(&id);
                }
            }
        }
        "reject" => {
            let Some(id) = parts.next() else {
                eprintln!("用法：reject <邀请ID>");
                return None;
            };
            match client.reject_invite(id).await {
                Ok(_) => println!("已拒绝邀请 {id}"),
                Err(error) => eprintln!("拒绝邀请失败：{error}"),
            }
        }
        "status" => {
            let status = client.status();
            print_connected(&status, node_name);
            for invite in status.invites.iter() {
                println!(
                    "  邀请 {}：{} [{}]",
                    invite.invite_id, invite.name, invite.status
                );
            }
            let snapshot = host.state().cluster_slave.snapshot();
            print_slave_status(&snapshot);
        }
        "pause" => {
            client.set_allow_invite(false);
            println!("已暂停接受邀请");
        }
        "resume" => {
            client.set_allow_invite(true);
            println!("已恢复接受邀请");
        }
        "quit" | "exit" => return Some(0),
        other => {
            eprintln!("未知命令：{other}（可用：accept / reject / pause / resume / status / quit）")
        }
    }
    None
}
