//! 通用压测包 `astroman-agent`：无界面接入、待命与应用内任务执行。
//!
//! 复用桌面端同一套压测引擎、集群协议、relay 客户端与在线发现协议；
//! 默认走局域网直连（无需 relay），公网 / 跨网段可选 relay。

pub mod config;
pub mod control;
pub mod host;
pub mod lan;
pub mod relay;
pub mod state;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use config::{AgentConfig, AgentPaths};

use self::host::HeadlessHost;

#[derive(Debug, Default)]
struct CliOptions {
    config: Option<String>,
    data_dir: Option<String>,
    master: Option<String>,
    code: Option<String>,
    relay: Option<String>,
    relay_url: Option<String>,
    tunnel_port: Option<u16>,
    fingerprint: Option<String>,
    task: Option<String>,
    name: Option<String>,
    labels: Vec<String>,
    trust: Option<String>,
    max_concurrency: Option<u32>,
    budget_mode: Option<String>,
    budget_max_concurrent: Option<i64>,
    request_mode: bool,
    lan_pool: bool,
    auto_accept: Option<bool>,
    json: bool,
    quiet: bool,
}

fn next_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("{flag} 缺少参数"))
}

fn parse_options(args: &[String]) -> Result<CliOptions, String> {
    let mut options = CliOptions::default();
    let mut index = 0;
    while index < args.len() {
        let token = args[index].as_str();
        match token {
            "--config" => options.config = Some(next_value(args, &mut index, "--config")?),
            "--data-dir" => options.data_dir = Some(next_value(args, &mut index, "--data-dir")?),
            "--master" => options.master = Some(next_value(args, &mut index, "--master")?),
            "--code" => options.code = Some(next_value(args, &mut index, "--code")?),
            "--relay" | "--join-string" => {
                options.relay = Some(next_value(args, &mut index, "--relay")?)
            }
            "--task" => options.task = Some(next_value(args, &mut index, "--task")?),
            "--relay-url" => options.relay_url = Some(next_value(args, &mut index, "--relay-url")?),
            "--tunnel-port" => {
                let raw = next_value(args, &mut index, "--tunnel-port")?;
                let value: u16 = raw
                    .parse()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or_else(|| format!("--tunnel-port 不合法：{raw}"))?;
                options.tunnel_port = Some(value);
            }
            "--fingerprint" => {
                options.fingerprint = Some(next_value(args, &mut index, "--fingerprint")?)
            }
            "--name" => options.name = Some(next_value(args, &mut index, "--name")?),
            "--labels" => options
                .labels
                .push(next_value(args, &mut index, "--labels")?),
            "--trust" => options.trust = Some(next_value(args, &mut index, "--trust")?),
            "--max-concurrency" => {
                let raw = next_value(args, &mut index, "--max-concurrency")?;
                let value: u32 = raw
                    .parse()
                    .ok()
                    .filter(|value| *value > 0 && *value <= 100_000)
                    .ok_or_else(|| format!("--max-concurrency 需为 1..100000 的整数：{raw}"))?;
                options.max_concurrency = Some(value);
            }
            "--budget-mode" => {
                let raw = next_value(args, &mut index, "--budget-mode")?;
                let mode = raw.trim().to_ascii_lowercase();
                if mode != "auto" && mode != "manual" {
                    return Err(format!("--budget-mode 需要 auto 或 manual：{raw}"));
                }
                options.budget_mode = Some(mode);
            }
            "--budget-max" => {
                let raw = next_value(args, &mut index, "--budget-max")?;
                let value: i64 = raw
                    .parse()
                    .ok()
                    .filter(|value| (1..=100_000).contains(value))
                    .ok_or_else(|| format!("--budget-max 需为 1..100000 的整数：{raw}"))?;
                options.budget_max_concurrent = Some(value);
            }
            "--request" => options.request_mode = true,
            "--lan" => options.lan_pool = true,
            "--auto-accept" => options.auto_accept = Some(true),
            "--no-auto-accept" | "--manual-accept" => options.auto_accept = Some(false),
            "--json" => options.json = true,
            "--quiet" | "-q" => options.quiet = true,
            other => return Err(format!("未知参数：{other}")),
        }
        index += 1;
    }
    Ok(options)
}

/// 日志过滤级别：RUST_LOG 优先，其次配置文件 logLevel，默认 warn
fn configured_log_filter(args: &[String]) -> String {
    if let Ok(value) = std::env::var("RUST_LOG") {
        if !value.trim().is_empty() {
            return value;
        }
    }
    let explicit = args
        .iter()
        .position(|item| item == "--config")
        .and_then(|index| args.get(index + 1))
        .map(String::as_str);
    let path = config::resolve_config_path(explicit);
    let level = AgentConfig::load_or_default(&path)
        .map(|item| item.log_level)
        .unwrap_or_default();
    let level = level.trim().to_ascii_lowercase();
    if level.is_empty() {
        "warn".to_string()
    } else {
        level
    }
}

fn init_logging(args: &[String]) {
    let filter = configured_log_filter(args);
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(filter))
        .format_timestamp_millis()
        .try_init();
}

fn print_usage() {
    println!(
        "AstroMan 通用压测包（astroman-agent）{version}\n\
\n\
用法：\n\
  astroman-agent up [--lan] [--auto-accept] [--name <节点名>] [--labels a,b]\n\
  astroman-agent up --master <IP:端口> --code <配对码> [--request]   # 加入指定局域网任务\n\
  astroman-agent up --relay <astroman://relay?...>                     # 公网 / 跨网段常驻\n\
  astroman-agent up --task <任务码> --relay-url <host:port> [--tunnel-port <端口>] [--fingerprint <fp>]\n\
  astroman-agent join --master <IP:端口> --code <配对码> [--request] [--name <节点名>]\n\
  astroman-agent join --lan [--auto-accept] [--name <节点名>] [--max-concurrency <N>] [--config <配置>]\n\
  astroman-agent join --relay <astroman://relay?...> [--auto-accept] [--name <节点名>] [--labels a,b]\n\
  astroman-agent join --task <任务码> --relay-url <host:port> [--tunnel-port <端口>] [--fingerprint <fp>]\n\
  astroman-agent enroll --relay <astroman://relay?...> [--auto-accept] [--name] [--labels] [--max-concurrency] [--trust owned|borrowed]\n\
  astroman-agent run [--config <配置>] [--auto-accept]\n\
  astroman-agent status [--config <配置>] [--json]\n\
  astroman-agent invites | accept <邀请ID> | reject <邀请ID> | pause | resume\n\
  astroman-agent start | stop | restart | logs | uninstall [--purge]\n\
  astroman-agent --version | --help\n\
\n\
说明：\n\
  - 便携包解压后直接执行 ./start.sh（Windows 为 start.bat），内部调用 up 自动初始化配置并启动；\n\
  - 局域网直连是默认方式，不需要部署 relay；\n\
  - 公网 / 跨网段才需要 relay（--relay 使用主控生成的 astroman://relay?... 加入串）；\n\
  - 默认自动接受邀请；加 --no-auto-accept 或在配置中设 policy.autoAccept=false 可改回人工确认。\n\
  - 无头节点可加 --budget-mode manual --budget-max <N> 手动放宽本机并发预算；\n\
    也可用环境变量 ASTROMAN_STRESS_BUDGET_MODE / ASTROMAN_STRESS_MAX_CONCURRENT；\n\
    --max-concurrency 只是对外的节点并发硬上限，不会抬高本机预算。\n\
  - 长期后台运行：Linux 用 deploy/agent/install.sh，macOS 用 install-mac.sh，Windows 用 install.ps1 注册系统服务。",
        version = env!("CARGO_PKG_VERSION")
    );
}

/// 把并发预算参数落到进程环境，AgentState 初始化时统一读取（覆盖所有接入路径）
fn apply_budget_options(options: &CliOptions) {
    if let Some(mode) = options.budget_mode.as_deref() {
        std::env::set_var("ASTROMAN_STRESS_BUDGET_MODE", mode);
    } else if options.budget_max_concurrent.is_some() {
        std::env::set_var("ASTROMAN_STRESS_BUDGET_MODE", "manual");
    }
    if let Some(max) = options.budget_max_concurrent {
        std::env::set_var("ASTROMAN_STRESS_MAX_CONCURRENT", max.to_string());
    }
}

fn resolve_paths_and_config(
    options: &CliOptions,
    require_config: bool,
) -> Result<(PathBuf, AgentConfig, AgentPaths), String> {
    let config_path = config::resolve_config_path(options.config.as_deref());
    let config = if require_config {
        AgentConfig::load_required(&config_path)?
    } else {
        AgentConfig::load_or_default(&config_path)?
    };
    let paths = config.resolve_paths(&config_path, options.data_dir.as_deref());
    Ok((config_path, config, paths))
}

fn resolve_name_and_labels(options: &CliOptions, config: &AgentConfig) -> (String, Vec<String>) {
    let name = options
        .name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| config.effective_name());
    let labels = if options.labels.is_empty() {
        config.device.labels.clone()
    } else {
        options
            .labels
            .iter()
            .flat_map(|item| item.split(','))
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    };
    (name, labels)
}

async fn cmd_join(options: &CliOptions) -> Result<i32, String> {
    apply_budget_options(options);
    let env_task = env_string("ASTROMAN_TASK_CODE");
    let effective_task = options.task.clone().or(env_task);
    if let Some(task_code) = effective_task.as_deref() {
        let relay_url = options
            .relay_url
            .clone()
            .or_else(|| env_string("ASTROMAN_RELAY_URL"));
        let config_path = config::resolve_config_path(options.config.as_deref());
        let fingerprint = options
            .fingerprint
            .clone()
            .or_else(|| env_string("ASTROMAN_FINGERPRINT"));
        let env_labels = env_string("ASTROMAN_LABELS")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let labels = if options.labels.is_empty() {
            env_labels
        } else {
            options.labels.clone()
        };
        let env_name = env_string("ASTROMAN_NAME");
        let env_max = env_string("ASTROMAN_MAX_CONCURRENCY")
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(0);
        let env_trust = env_string("ASTROMAN_TRUST");
        let env_port =
            env_string("ASTROMAN_TUNNEL_PORT").and_then(|value| value.parse::<u16>().ok());
        return relay::claim_task(relay::ClaimTaskParams {
            config_path: &config_path,
            task_code,
            relay_url: relay_url.as_deref(),
            tunnel_port: options.tunnel_port.or(env_port),
            fingerprint: fingerprint.as_deref(),
            name: options.name.as_deref().or(env_name.as_deref()),
            labels: &labels,
            max_concurrency: if options.max_concurrency.unwrap_or(0) > 0 {
                options.max_concurrency.unwrap_or(0)
            } else {
                env_max
            },
            trust: options.trust.as_deref().or(env_trust.as_deref()),
            data_dir_override: options.data_dir.as_deref(),
        })
        .await;
    }
    if let Some(master) = options.master.as_deref() {
        let (_config_path, mut config, paths) = resolve_paths_and_config(options, false)?;
        let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
        if let Some(cap) = options.max_concurrency {
            config.device.max_concurrency = cap;
        }
        // 一次性配对也要把 --max-concurrency / 配置里的并发上限带给主节点
        host.apply_config(
            &config,
            Some(options.auto_accept.unwrap_or(config.policy.auto_accept)),
        );
        let node_name = options
            .name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        return lan::join_lan(
            host,
            master.to_string(),
            options.code.clone().unwrap_or_default(),
            options.request_mode,
            node_name,
        )
        .await;
    }
    if let Some(join_string) = options.relay.as_deref() {
        // 先登记并保存配置/令牌，再以同一进程进入常驻运行
        let config_path = config::resolve_config_path(options.config.as_deref());
        relay::enroll(relay::EnrollParams {
            config_path: &config_path,
            join_string,
            name: options.name.as_deref(),
            labels: &options.labels,
            auto_accept: options.auto_accept.unwrap_or(true),
            max_concurrency: options.max_concurrency.unwrap_or(0),
            trust: options.trust.as_deref(),
            data_dir_override: options.data_dir.as_deref(),
        })
        .await?;
        let (config, paths) = {
            let config = AgentConfig::load_required(&config_path)?;
            let paths = config.resolve_paths(&config_path, options.data_dir.as_deref());
            (config, paths)
        };
        let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
        return relay::run_relay(host, &config, &paths, options.auto_accept).await;
    }
    // 默认 / --lan：局域网在线池常驻
    let (_config_path, config, paths) = resolve_paths_and_config(options, false)?;
    let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
    let (name, _labels) = resolve_name_and_labels(options, &config);
    let auto_accept = options.auto_accept.unwrap_or(config.policy.auto_accept);
    let mut effective_config = config;
    if let Some(cap) = options.max_concurrency {
        effective_config.device.max_concurrency = cap;
    }
    if let Some(name_override) = options.name.as_deref() {
        effective_config.device.name = name_override.trim().to_string();
    }
    host.apply_config(&effective_config, Some(auto_accept));
    lan::run_lan_pool(host, &effective_config, &paths, name, auto_accept).await
}

async fn cmd_enroll(options: &CliOptions) -> Result<i32, String> {
    apply_budget_options(options);
    let Some(join_string) = options.relay.as_deref() else {
        return Err("enroll 需要 --relay '<astroman://relay?...>' 加入串".to_string());
    };
    let config_path = config::resolve_config_path(options.config.as_deref());
    relay::enroll(relay::EnrollParams {
        config_path: &config_path,
        join_string,
        name: options.name.as_deref(),
        labels: &options.labels,
        auto_accept: options.auto_accept.unwrap_or(true),
        max_concurrency: options.max_concurrency.unwrap_or(0),
        trust: options.trust.as_deref(),
        data_dir_override: options.data_dir.as_deref(),
    })
    .await
}

fn env_string(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// 容器便捷模式：环境变量初始化配置（ASTROMAN_LAN / ASTROMAN_RELAY_STRING 等）
async fn bootstrap_env_config(options: &CliOptions) -> Result<(), String> {
    let config_path = config::resolve_config_path(options.config.as_deref());
    if config_path.exists() {
        return Ok(());
    }
    let name = env_string("ASTROMAN_NAME");
    let labels = env_string("ASTROMAN_LABELS")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let auto_accept = env_string("ASTROMAN_AUTO_ACCEPT")
        .map(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes"))
        .unwrap_or(true);
    let max_concurrency = env_string("ASTROMAN_MAX_CONCURRENCY")
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    let trust = env_string("ASTROMAN_TRUST");
    if let Some(join_string) = env_string("ASTROMAN_RELAY_STRING") {
        relay::enroll(relay::EnrollParams {
            config_path: &config_path,
            join_string: &join_string,
            name: name.as_deref(),
            labels: &labels,
            auto_accept,
            max_concurrency,
            trust: trust.as_deref(),
            data_dir_override: None,
        })
        .await?;
        return Ok(());
    }
    let mut config = AgentConfig::load_or_default(&config_path)?;
    config.transport = "lan".to_string();
    if let Some(name) = name {
        config.device.name = name;
    }
    if !labels.is_empty() {
        config.device.labels = labels;
    }
    if max_concurrency > 0 {
        config.device.max_concurrency = max_concurrency;
    }
    if let Some(trust) = trust {
        config.device.trust_level = trust;
    }
    config.policy.auto_accept = auto_accept || config.policy.auto_accept;
    config.save(&config_path)?;
    Ok(())
}

async fn cmd_run(options: &CliOptions) -> Result<i32, String> {
    apply_budget_options(options);
    bootstrap_env_config(options).await?;
    let (_config_path, config, paths) = resolve_paths_and_config(options, true)?;
    let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
    host.apply_config(&config, options.auto_accept);
    match config.transport.trim() {
        "relay" => relay::run_relay(host, &config, &paths, options.auto_accept).await,
        "lan" | "" => {
            let (name, _labels) = resolve_name_and_labels(options, &config);
            let auto_accept = options.auto_accept.unwrap_or(config.policy.auto_accept);
            lan::run_lan_pool(host, &config, &paths, name, auto_accept).await
        }
        other => Err(format!("不支持的传输模式：{other}（可用 lan / relay）")),
    }
}

/// 把一次性命令行参数合并进配置（init-config 与便携包 up 共用）
fn apply_cli_overrides(options: &CliOptions, config: &mut AgentConfig) {
    if let Some(name) = options.name.as_deref() {
        config.device.name = name.trim().to_string();
    }
    if !options.labels.is_empty() {
        let labels: Vec<String> = options
            .labels
            .iter()
            .flat_map(|item| item.split(','))
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect();
        if !labels.is_empty() {
            config.device.labels = labels;
        }
    }
    if let Some(cap) = options.max_concurrency {
        config.device.max_concurrency = cap;
    }
    if let Some(trust) = options.trust.as_deref() {
        config.device.trust_level = trust.trim().to_string();
    }
    if let Some(auto) = options.auto_accept {
        config.policy.auto_accept = auto;
    }
    if let Some(url) = options.relay_url.as_deref() {
        config.relay.url = url.trim().to_string();
    }
    if let Some(port) = options.tunnel_port {
        config.relay.tunnel_port = port;
    }
    if let Some(fingerprint) = options.fingerprint.as_deref() {
        config.relay.fingerprint = fingerprint.trim().to_string();
    }
    if let Some(data_dir) = options.data_dir.as_deref() {
        config.data_dir = data_dir.trim().to_string();
    }
}

fn cmd_init_config(options: &CliOptions) -> Result<i32, String> {
    let config_path = config::resolve_config_path(options.config.as_deref());
    let mut config = AgentConfig::load_or_default(&config_path)?;
    config.transport = if options.relay_url.is_some() || options.relay.is_some() {
        "relay".to_string()
    } else {
        "lan".to_string()
    };
    apply_cli_overrides(options, &mut config);
    config.save(&config_path)?;
    Ok(0)
}

/// 便携包一键启动：首次运行自动生成配置，按参数/配置选择直连、任务加入或 relay
async fn cmd_up(options: &CliOptions) -> Result<i32, String> {
    apply_budget_options(options);
    // 显式连接参数沿用 join 的既有语义：一次性任务、审批加入、relay 登记
    if options.task.is_some()
        || options.relay_url.is_some()
        || options.master.is_some()
        || options.relay.is_some()
    {
        return cmd_join(options).await;
    }
    let config_path = config::resolve_config_path(options.config.as_deref());
    let existed = config_path.exists();
    let mut config = AgentConfig::load_or_default(&config_path)?;
    if !existed || config.transport.trim().is_empty() {
        config.transport = "lan".to_string();
    }
    if options.lan_pool {
        config.transport = "lan".to_string();
    }
    apply_cli_overrides(options, &mut config);
    config.save(&config_path)?;
    let paths = config.resolve_paths(&config_path, options.data_dir.as_deref());
    let host = Arc::new(HeadlessHost::new(&paths.data_dir, &paths.config_dir)?);
    let auto_accept = options.auto_accept.unwrap_or(config.policy.auto_accept);
    host.apply_config(&config, Some(auto_accept));
    let (name, _labels) = resolve_name_and_labels(options, &config);
    println!(
        "AstroMan 通用压测包 {version} 启动（Ctrl+C 停止；另开终端执行 ./astroman-agent status 查看状态）",
        version = env!("CARGO_PKG_VERSION")
    );
    println!("  配置    ：{}", paths.config_path.display());
    println!("  数据目录：{}", paths.data_dir.display());
    match config.transport.trim() {
        "relay" => relay::run_relay(host, &config, &paths, options.auto_accept).await,
        "lan" | "" => lan::run_lan_pool(host, &config, &paths, name, auto_accept).await,
        other => Err(format!("不支持的传输模式：{other}（可用 lan / relay）")),
    }
}

fn budget_limit_text(value: &str) -> String {
    match value.trim() {
        "cpu" => "CPU".to_string(),
        "mem" => "内存".to_string(),
        "fd" => "文件句柄".to_string(),
        "probe" => "能力检测".to_string(),
        "manual" => "手动设置".to_string(),
        "config" => "节点配置".to_string(),
        "" => "未上报".to_string(),
        other => other.to_string(),
    }
}

fn cmd_status(options: &CliOptions) -> Result<i32, String> {
    let (_config_path, config, paths) = resolve_paths_and_config(options, false)?;
    let token = config::load_token(&paths.token_path)?;
    let runtime = control::read_status(&paths).filter(control::is_fresh);
    if options.quiet {
        return Ok(if runtime.is_some() { 0 } else { 1 });
    }
    let (name, labels) = resolve_name_and_labels(options, &config);
    let data_dir = paths.data_dir.display().to_string();
    let device_id = token
        .as_ref()
        .map(|item| item.device_id.clone())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "-".to_string());
    if options.json {
        let value = serde_json::json!({
            "configPath": paths.config_path.display().to_string(),
            "transport": if config.transport.trim().is_empty() { "lan" } else { config.transport.trim() },
            "relayUrl": config.relay.url,
            "orgId": config.relay.org_id,
            "tunnelPort": config.relay.tunnel_port,
            "hasFingerprint": !config.relay.fingerprint.trim().is_empty(),
            "name": name,
            "labels": labels,
            "deviceId": device_id,
            "tokenSaved": token.is_some(),
            "autoAccept": config.policy.auto_accept,
            "trustLevel": config.device.trust_or_default(),
            "maxConcurrency": config.device.max_concurrency,
            "dataDir": data_dir,
            "running": runtime.is_some(),
            "runtime": runtime.clone(),
            "version": env!("CARGO_PKG_VERSION"),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else {
        println!(
            "AstroMan 通用压测包 {version}",
            version = env!("CARGO_PKG_VERSION")
        );
        println!("  配置      ：{}", paths.config_path.display());
        println!(
            "  传输模式  ：{}",
            if config.transport.trim().is_empty() {
                "lan"
            } else {
                config.transport.trim()
            }
        );
        if !config.relay.url.trim().is_empty() {
            println!("  relay 地址：{}", config.relay.url);
            println!("  组织      ：{}", config.relay.org_id);
        }
        println!("  节点名    ：{name}");
        println!("  设备号    ：{device_id}");
        println!(
            "  设备令牌  ：{}",
            if token.is_some() {
                "已保存"
            } else {
                "未保存"
            }
        );
        println!(
            "  邀请策略  ：{}",
            if config.policy.auto_accept {
                "自动接受"
            } else {
                "人工确认"
            }
        );
        println!("  信任级别  ：{}", config.device.trust_or_default());
        println!(
            "  并发上限  ：{}",
            if config.device.max_concurrency == 0 {
                "本机预算".to_string()
            } else {
                config.device.max_concurrency.to_string()
            }
        );
        println!("  数据目录  ：{data_dir}");
        if let Some(runtime) = runtime {
            println!(
                "  运行状态  ：{}（{}，待处理邀请 {}）",
                runtime.state,
                runtime.transport,
                runtime.invites.len()
            );
            if let Some(budget) = runtime.budget.as_ref() {
                println!(
                    "  本机预算  ：{}（{}，受限：{}；句柄上限 {}）",
                    budget.effective_limit,
                    budget.mode,
                    budget_limit_text(&budget.limited_by),
                    budget.fd_limit
                );
                if budget.effective_limit < budget.machine_limit {
                    println!(
                        "  预算说明  ：节点配置上限 {} 低于本机预算 {}",
                        budget.effective_limit, budget.machine_limit
                    );
                }
                println!(
                    "  预算来源  ：CPU {} · 句柄 {} · 内存 {}",
                    budget.by_cpu, budget.by_fd, budget.by_mem
                );
            }
            if let Some(slave) = runtime.slave_status.as_deref() {
                if slave != "idle" {
                    println!("  任务状态  ：{slave}");
                }
            }
            for invite in &runtime.invites {
                let id = invite
                    .get("inviteId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("-");
                let job = invite
                    .get("jobName")
                    .or_else(|| invite.get("jobId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("-");
                println!("  待处理邀请：{id}（{job}）");
            }
        } else {
            println!("  运行状态  ：未运行");
        }
    }
    Ok(0)
}

fn parse_config_only(args: &[String]) -> Result<(String, AgentPaths), String> {
    let options = parse_options(args)?;
    let (config_path, _config, paths) = resolve_paths_and_config(&options, false)?;
    Ok((config_path.display().to_string(), paths))
}

fn cmd_invites(args: &[String]) -> Result<i32, String> {
    let (_config_path, paths) = parse_config_only(args)?;
    let Some(status) = control::read_status(&paths) else {
        println!("守护进程未运行（未找到状态文件）");
        return Ok(1);
    };
    if !control::is_fresh(&status) {
        println!("守护进程未运行或状态已过期");
        return Ok(1);
    }
    if status.invites.is_empty() {
        println!("没有待处理邀请");
        return Ok(0);
    }
    for invite in &status.invites {
        let id = invite
            .get("inviteId")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let master = invite
            .get("masterName")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let job = invite
            .get("jobName")
            .or_else(|| invite.get("jobId"))
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        println!("邀请 {id}：主节点 {master}，任务 {job}");
    }
    Ok(0)
}

fn cmd_control(args: &[String], action: &str) -> Result<i32, String> {
    // 允许 `accept <id> --config path` 与 `--config path accept <id>` 两种写法
    let mut config_args: Vec<String> = Vec::new();
    let mut target: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--config" | "--data-dir" => {
                config_args.push(args[index].clone());
                if let Some(value) = args.get(index + 1) {
                    config_args.push(value.clone());
                }
                index += 2;
            }
            token if token.starts_with("--") => index += 1,
            token => {
                if target.is_none() {
                    target = Some(token.to_string());
                }
                index += 1;
            }
        }
    }
    let (_config_path, paths) = parse_config_only(&config_args)?;
    let command = if action == "accept" || action == "reject" {
        let id = target
            .ok_or_else(|| format!("{action} 需要邀请 ID：astroman-agent {action} <邀请ID>"))?;
        format!("{action} {id}")
    } else {
        action.to_string()
    };
    control::submit_command(&paths, &command)?;
    println!("已提交管理命令：{command}");
    Ok(0)
}

fn run_tool(program: &str, args: &[&str]) -> Result<i32, String> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .map_err(|error| format!("执行 {program} 失败：{error}"))?;
    Ok(status.code().unwrap_or(1))
}

fn cmd_service(action: &str, args: &[String]) -> Result<i32, String> {
    let purge = args.iter().any(|item| item == "--purge");
    #[cfg(target_os = "linux")]
    {
        const UNIT: &str = "astroman-agent";
        match action {
            "start" => run_tool("systemctl", &["start", UNIT]),
            "stop" => run_tool("systemctl", &["stop", UNIT]),
            "restart" => run_tool("systemctl", &["restart", UNIT]),
            "logs" => run_tool("journalctl", &["-u", UNIT, "-n", "200", "--no-pager"]),
            "uninstall" => {
                let _ = run_tool("systemctl", &["disable", "--now", UNIT]);
                let _ = std::fs::remove_file("/etc/systemd/system/astroman-agent.service");
                let _ = run_tool("systemctl", &["daemon-reload"]);
                let _ = std::fs::remove_file("/usr/local/bin/astroman-agent");
                let _ = std::fs::remove_file("/opt/astroman-agent/astroman-agent");
                if purge {
                    let _ = std::fs::remove_dir_all("/etc/astroman-agent");
                    let _ = std::fs::remove_dir_all("/var/lib/astroman-agent");
                    println!("已卸载并清理配置、令牌与数据");
                } else {
                    println!("已卸载服务与二进制（保留配置与数据）");
                }
                Ok(0)
            }
            other => Err(format!("不支持的服务操作：{other}")),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let system_plist = "/Library/LaunchDaemons/com.astroman.agent.plist";
        let user_plist = format!(
            "{}/Library/LaunchAgents/com.astroman.agent.plist",
            std::env::var("HOME").unwrap_or_else(|_| ".".to_string())
        );
        let use_system = std::path::Path::new(system_plist).exists();
        let plist = if use_system {
            system_plist.to_string()
        } else {
            user_plist.clone()
        };
        let domain = if use_system {
            "system".to_string()
        } else {
            format!("gui/{}", run_uid())
        };
        match action {
            "start" => {
                let _ = run_tool("launchctl", &["bootstrap", &domain, &plist]);
                run_tool(
                    "launchctl",
                    &["kickstart", "-k", &format!("{domain}/com.astroman.agent")],
                )
            }
            "stop" => run_tool(
                "launchctl",
                &["bootout", &format!("{domain}/com.astroman.agent")],
            ),
            "restart" => {
                let _ = run_tool(
                    "launchctl",
                    &["bootout", &format!("{domain}/com.astroman.agent")],
                );
                let _ = run_tool("launchctl", &["bootstrap", &domain, &plist]);
                run_tool(
                    "launchctl",
                    &["kickstart", "-k", &format!("{domain}/com.astroman.agent")],
                )
            }
            "logs" => {
                let home_log = format!(
                    "{}/Library/Logs/AstroManAgent/agent.out.log",
                    std::env::var("HOME").unwrap_or_else(|_| ".".to_string())
                );
                let log =
                    if std::path::Path::new("/Library/Logs/AstroManAgent/agent.out.log").exists() {
                        "/Library/Logs/AstroManAgent/agent.out.log"
                    } else {
                        home_log.as_str()
                    };
                run_tool("tail", &["-n", "200", log])
            }
            "uninstall" => {
                let _ = run_tool(
                    "launchctl",
                    &["bootout", &format!("{domain}/com.astroman.agent")],
                );
                let _ = std::fs::remove_file(&plist);
                let _ = std::fs::remove_file("/usr/local/bin/astroman-agent");
                if purge {
                    let _ = std::fs::remove_dir_all("/Library/Application Support/AstroManAgent");
                    if let Ok(home) = std::env::var("HOME") {
                        let _ = std::fs::remove_dir_all(format!(
                            "{home}/Library/Application Support/AstroManAgent"
                        ));
                    }
                    println!("已卸载并清理配置、令牌与数据");
                } else {
                    println!("已卸载服务与二进制（保留配置与数据）");
                }
                Ok(0)
            }
            other => Err(format!("不支持的服务操作：{other}")),
        }
    }
    #[cfg(windows)]
    {
        const TASK: &str = "AstroManAgent";
        match action {
            "start" => run_tool("schtasks", &["/Run", "/TN", TASK]),
            "stop" => run_tool("schtasks", &["/End", "/TN", TASK]),
            "restart" => {
                let _ = run_tool("schtasks", &["/End", "/TN", TASK]);
                std::thread::sleep(std::time::Duration::from_secs(2));
                run_tool("schtasks", &["/Run", "/TN", TASK])
            }
            "logs" => {
                let path = r"C:\ProgramData\AstroMan\Agent\logs\agent.log";
                run_tool(
                    "powershell",
                    &[
                        "-NoProfile",
                        "-Command",
                        &format!("Get-Content -Tail 200 '{}'", path),
                    ],
                )
            }
            "uninstall" => {
                let _ = run_tool("schtasks", &["/End", "/TN", TASK]);
                let _ = run_tool("schtasks", &["/Delete", "/TN", TASK, "/F"]);
                let _ = std::fs::remove_file(r"C:\Program Files\AstroMan Agent\astroman-agent.exe");
                if purge {
                    let _ = std::fs::remove_dir_all(r"C:\ProgramData\AstroMan\Agent");
                    println!("已卸载并清理配置、令牌与数据");
                } else {
                    println!("已卸载服务与二进制（保留配置与数据）");
                }
                Ok(0)
            }
            other => Err(format!("不支持的服务操作：{other}")),
        }
    }
    #[cfg(all(not(target_os = "linux"), not(target_os = "macos"), not(windows)))]
    {
        let _ = (action, purge);
        Err("当前平台暂不支持服务管理命令".to_string())
    }
}

#[cfg(target_os = "macos")]
fn run_uid() -> u32 {
    let output = std::process::Command::new("id").arg("-u").output();
    output
        .ok()
        .and_then(|item| String::from_utf8_lossy(&item.stdout).trim().parse().ok())
        .unwrap_or(501)
}

/// 顶层异步命令使用独立多线程运行时（不依赖 Tauri 运行时）
fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("创建 tokio runtime");
    astroman_cluster::install_runtime_handle(runtime.handle().clone());
    runtime.block_on(future)
}

/// 二进制入口：返回退出码
pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    init_logging(&args);
    // 与桌面端 / CLI 一致：预算按 fd 软上限折算，服务环境常是 1024（macOS 甚至 256），
    // 不先抬会把整机并发预算压到几百，表现为 CPU 很闲、QPS 上不去
    astroman_engine::config::raise_fd_limit();
    if args.is_empty() {
        print_usage();
        return 0;
    }
    let command = args[0].as_str();
    match command {
        "--version" | "-V" | "version" => {
            println!("astroman-agent {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        "--help" | "-h" | "help" => {
            print_usage();
            return 0;
        }
        _ => {}
    }
    let mut normalized = args[1..].to_vec();
    // 容器一次性任务码：未传参数时从 ASTROMAN_TASK_CODE 读取
    if command == "join" && normalized.is_empty() && env_string("ASTROMAN_TASK_CODE").is_some() {
        normalized.push("--task".to_string());
        normalized.push(env_string("ASTROMAN_TASK_CODE").unwrap_or_default());
    }
    let rest: &[String] = &normalized;
    if rest.iter().any(|item| item == "-h" || item == "--help") {
        print_usage();
        return 0;
    }
    let result = match command {
        "invites" => cmd_invites(rest),
        "accept" | "reject" | "pause" | "resume" => cmd_control(rest, command),
        "start" | "stop" | "restart" | "logs" | "uninstall" => cmd_service(command, rest),
        _ => {
            let options = match parse_options(rest) {
                Ok(options) => options,
                Err(error) => {
                    eprintln!("参数错误：{error}");
                    print_usage();
                    return 2;
                }
            };
            match command {
                "up" => block_on(cmd_up(&options)),
                "join" => block_on(cmd_join(&options)),
                "enroll" => block_on(cmd_enroll(&options)),
                "init-config" => cmd_init_config(&options),
                "run" => block_on(cmd_run(&options)),
                "status" => cmd_status(&options),
                other => Err(format!("未知命令：{other}（执行 --help 查看用法）")),
            }
        }
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("错误：{error}");
            1
        }
    }
}
