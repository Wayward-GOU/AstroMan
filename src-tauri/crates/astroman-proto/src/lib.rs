//! AstroMan 共享底层：数据模型、协议、工具、数据库结构与密钥存储。
//!
//! 不依赖 Tauri / WebView，桌面端、压测引擎、集群客户端与无界面通用包共用。

pub mod db;
pub mod faker;
pub mod logging;
pub mod models;
pub mod netinfo;
pub mod policy;
pub mod pool;
pub mod protocol;
pub mod secret;
pub mod util;

/// 数据库连接池别名（桌面端与无界面通用包共用）
pub type DbPool = r2d2::Pool<r2d2_sqlite::SqliteConnectionManager>;
