//! AstroMan 压测引擎：HTTP 压测、指标聚合、报告落库与无界面宿主抽象。
//!
//! 不依赖 Tauri / WebView，桌面端与无界面通用包共用同一套引擎。

pub mod capacity;
pub mod config;
pub mod cookies;
pub mod host;
pub mod net_probe;
pub mod stress;
pub mod vars;
