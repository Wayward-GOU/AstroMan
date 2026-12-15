//! 分布式压测（v1.1.1 一期）
//!
//! 主节点负责配对、调度、时钟对齐、采样合并与报告落库，同时作为施压节点参与压测；
//! 从节点反向连接主节点，复用本机单机压测引擎执行分到的并发。
//!
//! 一期边界：手动 IP + 配对码、单场景同步启动、固定/阶梯并发按权重分摊、
//! 每秒采样汇总、合并报告、失联处理。mDNS、断线重连、跨网段、故障后并发重分配不在本期。

use std::net::{IpAddr, UdpSocket};
use std::sync::OnceLock;

pub mod audit;
pub mod client;
pub mod discovery;
pub(crate) mod done_trim;
pub mod env_bundle;
pub mod history;
pub mod host;
pub mod identity;
pub mod merge;
pub mod pool_refresh;
pub mod presence;
pub use astroman_proto::protocol;
pub mod relay;
pub mod server;
pub mod target;

static RUNTIME_HANDLE: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// 注册宿主 Tokio 运行时句柄，供同步命令或标准线程等无运行时上下文的调用方派生任务。
pub fn install_runtime_handle(handle: tokio::runtime::Handle) {
    let _ = RUNTIME_HANDLE.set(handle);
}

/// 在任意线程安全派生 Tokio 任务：优先使用当前运行时，其次回退到宿主注册句柄。
pub(crate) fn spawn_task<F>(future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        return handle.spawn(future);
    }
    if let Some(handle) = RUNTIME_HANDLE.get() {
        return handle.spawn(future);
    }
    static FALLBACK: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    FALLBACK
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("astroman-cluster")
                .build()
                .expect("创建分布式压测运行时失败")
        })
        .spawn(future)
}

/// 本机可用于配对的地址：优先默认出口网卡的私网地址，再补 127.0.0.1
///
/// UDP `connect` 不发送报文，只让系统选出口地址；拿不到时退回回环，
/// 保证同机自测仍能复制到一个可用地址。
pub fn local_addresses() -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    if let Some(ip) = primary_lan_ip() {
        if is_private(ip) {
            items.push(ip.to_string());
        }
    }
    let loopback = "127.0.0.1".to_string();
    if !items.iter().any(|item| item == &loopback) {
        items.push(loopback);
    }
    items
}

fn primary_lan_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    socket.connect(("223.5.5.5", 80)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// 只接受私网 / 回环 / 链路本地地址：集群端口不对公网开放
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                // 双栈环境里 relay 回环 / 局域网地址常以 IPv4-mapped 形式出现
                || v6.to_ipv4_mapped().is_some_and(|v4| {
                    v4.is_private() || v4.is_loopback() || v4.is_link_local()
                })
        }
    }
}

/// 池绑定会在运行期注入的变量名
///
/// `column == "*"` 展开为该池的全部列名，否则取 `binding.target`。
/// `columns_of` 由调用方提供：主节点查本机库，从节点读下发的池切片列定义。
/// 这些名字由池在运行期填充，不能算作「需要环境提供」的缺失变量——
/// 否则从节点准备阶段会误报 `本机环境缺少变量：keyword、pageSize…`。
pub(crate) fn pool_injected_names(
    bindings: &[astroman_proto::models::PoolBinding],
    columns_of: impl Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for binding in bindings {
        let pool = binding.pool.trim();
        if pool.is_empty() {
            continue;
        }
        if binding.column.trim() == "*" {
            for column in columns_of(pool) {
                push_unique_name(&mut names, &column);
            }
        } else {
            push_unique_name(&mut names, &binding.target);
        }
    }
    names
}

fn push_unique_name(names: &mut Vec<String>, name: &str) {
    let name = name.trim();
    if name.is_empty() || names.iter().any(|item| item == name) {
        return;
    }
    names.push(name.to_string());
}

#[cfg(test)]
pub(crate) fn test_pool(tag: &str) -> (std::path::PathBuf, astroman_proto::DbPool) {
    use r2d2_sqlite::SqliteConnectionManager;
    use std::time::{SystemTime, UNIX_EPOCH};
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!("{tag}-{}-{stamp}", std::process::id());
    let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let local = std::fs::canonicalize(&base)
        .unwrap_or(base)
        .join("target")
        .join("test-tmp")
        .join(&name);
    let dir = if std::fs::create_dir_all(&local).is_ok() {
        local
    } else {
        let fallback = std::env::temp_dir().join(name);
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    };
    let path = dir.join("notes.db");
    let manager = SqliteConnectionManager::file(&path).with_init(|conn| {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
    });
    let pool = r2d2::Pool::builder()
        .max_size(4)
        .build(manager)
        .expect("build pool");
    astroman_proto::db::init(&pool).expect("init db");
    (dir, pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_address_filter_matches_lan_scope() {
        assert!(is_private("192.168.1.10".parse().unwrap()));
        assert!(is_private("10.0.0.8".parse().unwrap()));
        assert!(is_private("172.16.3.4".parse().unwrap()));
        assert!(is_private("127.0.0.1".parse().unwrap()));
        assert!(is_private("169.254.1.2".parse().unwrap()));
        assert!(is_private("::1".parse().unwrap()));
        // 双栈下 relay / 局域网地址常以 IPv4-mapped 形式出现
        assert!(is_private("::ffff:127.0.0.1".parse().unwrap()));
        assert!(is_private("::ffff:192.168.1.10".parse().unwrap()));
        assert!(!is_private("8.8.8.8".parse().unwrap()));
        assert!(!is_private("::ffff:8.8.8.8".parse().unwrap()));
        assert!(!is_private("2001:4860:4860::8888".parse().unwrap()));
    }

    #[test]
    fn local_addresses_always_include_loopback() {
        let items = local_addresses();
        assert!(items.iter().any(|item| item == "127.0.0.1"));
        assert!(!items.is_empty());
    }

    #[test]
    fn spawn_task_works_from_thread_without_runtime_context() {
        static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
        let runtime = RUNTIME.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("创建测试运行时")
        });
        install_runtime_handle(runtime.handle().clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let handle = spawn_task(async { 42 });
            tx.send(runtime.block_on(handle).expect("任务执行成功"))
                .unwrap();
        })
        .join()
        .unwrap();
        assert_eq!(rx.recv().unwrap(), 42);
    }

    #[test]
    fn pool_injected_names_expand_star_and_targets() {
        use astroman_proto::models::PoolBinding;
        let bindings = vec![
            PoolBinding {
                pool: "accounts".to_string(),
                column: "*".to_string(),
                ..Default::default()
            },
            PoolBinding {
                pool: "tokens".to_string(),
                column: "token".to_string(),
                target: "TOKEN".to_string(),
                ..Default::default()
            },
            PoolBinding {
                pool: "tokens".to_string(),
                column: "token".to_string(),
                target: "TOKEN".to_string(),
                ..Default::default()
            },
        ];
        let names = pool_injected_names(&bindings, |name| {
            if name == "accounts" {
                vec!["keyword".to_string(), "pageSize".to_string()]
            } else {
                Vec::new()
            }
        });
        assert_eq!(names, vec!["keyword", "pageSize", "TOKEN"]);
    }

    #[test]
    fn pool_injected_names_skip_unknown_pool_and_empty_target() {
        use astroman_proto::models::PoolBinding;
        let bindings = vec![PoolBinding {
            pool: "missing".to_string(),
            column: "*".to_string(),
            ..Default::default()
        }];
        assert!(pool_injected_names(&bindings, |_| Vec::new()).is_empty());
        let bindings = vec![PoolBinding {
            pool: "p".to_string(),
            column: "value".to_string(),
            target: "  ".to_string(),
            ..Default::default()
        }];
        assert!(pool_injected_names(&bindings, |_| vec!["value".to_string()]).is_empty());
    }
}
