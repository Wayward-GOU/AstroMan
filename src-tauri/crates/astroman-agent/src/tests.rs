//! 通用包无界面宿主与本机从节点链路测试。

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use astroman_cluster::client::ClusterSlaveConnectPayload;
use astroman_cluster::host::ClusterApp;
use astroman_cluster::server::{ClusterMasterStartPayload, ClusterNodeWeight};

use super::host::HeadlessHost;
use crate::state::AgentState;

struct TestTarget {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl TestTarget {
    fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("绑定目标端口");
        let port = listener.local_addr().expect("读取目标端口").port();
        listener.set_nonblocking(true).expect("非阻塞目标端口");
        let stop = Arc::new(AtomicBool::new(false));
        let accept_stop = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !accept_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let conn_stop = Arc::clone(&accept_stop);
                        std::thread::spawn(move || {
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                            let mut buffer = [0u8; 2048];
                            let mut pending: Vec<u8> = Vec::new();
                            while !conn_stop.load(Ordering::SeqCst) {
                                match std::io::Read::read(&mut stream, &mut buffer) {
                                    Ok(0) => break,
                                    Ok(count) => {
                                        pending.extend_from_slice(&buffer[..count]);
                                        while let Some(position) =
                                            pending.windows(4).position(|w| w == b"\r\n\r\n")
                                        {
                                            pending.drain(..position + 4);
                                            let response = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok";
                                            if std::io::Write::write_all(
                                                &mut stream,
                                                response.as_bytes(),
                                            )
                                            .is_err()
                                            {
                                                return;
                                            }
                                        }
                                    }
                                    Err(error)
                                        if matches!(
                                            error.kind(),
                                            std::io::ErrorKind::WouldBlock
                                                | std::io::ErrorKind::TimedOut
                                        ) => {}
                                    Err(_) => break,
                                }
                            }
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            stop,
            handle: Some(handle),
        }
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }
}

impl Drop for TestTarget {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct MockMaster {
    host: Arc<HeadlessHost>,
    dir: PathBuf,
}

impl MockMaster {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let index = SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "astroman-agent-test-{}-{}",
            std::process::id(),
            index
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let host = Arc::new(
            HeadlessHost::new(&dir.join("data"), &dir.join("config")).expect("初始化主节点状态"),
        );
        Self { host, dir }
    }

    fn state(&self) -> &AgentState {
        self.host.state()
    }

    fn host(&self) -> Arc<dyn ClusterApp> {
        self.host.clone()
    }

    fn cleanup(self) {
        let dir = self.dir.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(dir);
    }
}

async fn wait_until<F>(timeout: Duration, mut check: F) -> bool
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + timeout;
    loop {
        if check() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// 无界面宿主作为从节点直连主控：配对 → 下发 → 预检 → 开跑 → 合并报告
#[tokio::test]
async fn headless_host_completes_lan_job() {
    let target = TestTarget::start();
    let master = MockMaster::new();
    let slave_dir = std::env::temp_dir().join(format!(
        "astroman-agent-slave-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let slave = Arc::new(
        HeadlessHost::new(&slave_dir.join("data"), &slave_dir.join("config"))
            .expect("初始化无界面宿主"),
    );
    let slave_host: Arc<dyn ClusterApp> = slave.clone();
    let config: astroman_proto::models::StressConfig = serde_json::from_value(serde_json::json!({
        "name": "通用包验收",
        "method": "GET",
        "url": target.url(),
        "concurrent": 2,
        "durationSec": 2,
        "timeoutMs": 5000,
        "ignoreOverlap": true
    }))
    .expect("构造压测配置");
    let payload = ClusterMasterStartPayload {
        plan_id: None,
        plan_name: Some("通用包验收".to_string()),
        config,
        env_name: None,
        port: Some(0),
        pair_code_ttl_sec: None,
        master_name: Some("主-验收".to_string()),
        master_participates: None,
        wan_grace_sec: Some(0),
    };
    let snapshot = master
        .state()
        .cluster
        .create_with(master.state().pool.clone(), master.host(), payload)
        .await
        .expect("主控创建任务");
    let job_id = snapshot.job_id;
    let pair_code = snapshot.pair_code.clone().expect("配对码");
    slave
        .state()
        .cluster_slave
        .connect_with(
            slave.state().pool.clone(),
            slave_host.clone(),
            ClusterSlaveConnectPayload {
                master_addr: format!("127.0.0.1:{}", snapshot.port),
                pair_code,
                join_mode: Some("code".to_string()),
                invite_token: None,
                node_name: Some("无界面节点".to_string()),
            },
        )
        .expect("从节点发起连接");

    let mut slave_id: Option<String> = None;
    let paired = wait_until(Duration::from_secs(10), || {
        let snapshot = master.state().cluster.snapshot(job_id).expect("主控快照");
        slave_id = snapshot
            .nodes
            .iter()
            .find(|node| node.role == "slave" && node.status == "pairReady")
            .map(|node| node.id.clone());
        slave_id.is_some()
    })
    .await;
    assert!(paired, "无界面节点 10 秒内未完成配对");
    let slave_id = slave_id.expect("从节点 id");

    master
        .state()
        .cluster
        .prepare(
            job_id,
            None,
            vec![
                ClusterNodeWeight {
                    node_id: "master".to_string(),
                    weight: 1.0,
                    min_concurrent: None,
                    max_concurrent: None,
                },
                ClusterNodeWeight {
                    node_id: slave_id,
                    weight: 1.0,
                    min_concurrent: None,
                    max_concurrent: None,
                },
            ],
        )
        .await
        .expect("下发配置并预检");
    master.state().cluster.launch(job_id).expect("启动任务");

    let finished = wait_until(Duration::from_secs(30), || {
        master
            .state()
            .cluster
            .snapshot(job_id)
            .map(|snapshot| {
                snapshot.status == "failed"
                    || (snapshot.status == "finished" && snapshot.report_id.is_some())
            })
            .unwrap_or(false)
    })
    .await;
    assert!(finished, "任务 30 秒内未结束");
    let final_snapshot = master.state().cluster.snapshot(job_id).expect("最终快照");
    assert_eq!(
        final_snapshot.status,
        "finished",
        "{}",
        final_snapshot.message.clone().unwrap_or_default()
    );
    assert!(final_snapshot.report_id.is_some(), "应生成合并报告");

    let _ = master.state().cluster.close(job_id);
    let _ = slave.state().cluster_slave.disconnect();
    master.cleanup();
    let _ = std::fs::remove_dir_all(slave_dir);
}

#[test]
fn cli_overrides_are_persisted_into_agent_config() {
    let options = super::CliOptions {
        name: Some("portable-node".to_string()),
        labels: vec!["web,prod".to_string()],
        auto_accept: Some(true),
        max_concurrency: Some(256),
        trust: Some("borrowed".to_string()),
        ..Default::default()
    };
    let mut config = super::AgentConfig::default();
    super::apply_cli_overrides(&options, &mut config);
    assert_eq!(config.device.name, "portable-node");
    assert_eq!(config.device.labels, vec!["web", "prod"]);
    assert!(config.policy.auto_accept);
    assert_eq!(config.device.max_concurrency, 256);
    assert_eq!(config.device.trust_level, "borrowed");
}

#[test]
fn budget_flags_parse_and_normalize() {
    let args = vec![
        "--budget-mode".to_string(),
        "MANUAL".to_string(),
        "--budget-max".to_string(),
        "8000".to_string(),
    ];
    let options = super::parse_options(&args).expect("预算参数应可解析");
    assert_eq!(options.budget_mode.as_deref(), Some("manual"));
    assert_eq!(options.budget_max_concurrent, Some(8_000));

    let invalid = vec!["--budget-mode".to_string(), "fast".to_string()];
    assert!(super::parse_options(&invalid).is_err());
    let invalid = vec!["--budget-max".to_string(), "0".to_string()];
    assert!(super::parse_options(&invalid).is_err());
}
