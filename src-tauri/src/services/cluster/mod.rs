//! 分布式压测集群与 relay（实现位于 `astroman-cluster`，此处保留旧路径导出与桌面端宿主适配）

use std::sync::Arc;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub use astroman_cluster::*;

use crate::state::AppState;

/// 桌面端宿主适配：把 `AppHandle` 的事件派发与 `AppState` 接到集群会话接口
pub struct TauriHost<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> TauriHost<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> host::ClusterApp for TauriHost<R> {
    fn emit_master(&self, snapshot: protocol::ClusterMasterSnapshot) {
        let _ = self.app.emit(server::EVENT_MASTER, snapshot);
    }

    fn emit_sample_frame(&self, frame: protocol::ClusterSampleFrame) {
        let _ = self.app.emit(server::EVENT_SAMPLE_FRAME, frame);
    }

    fn emit_slave(&self, snapshot: protocol::ClusterSlaveSnapshot) {
        let _ = self.app.emit(client::EVENT_SLAVE, snapshot);
    }

    fn try_state(&self) -> Option<&dyn host::ClusterState> {
        self.app
            .try_state::<AppState>()
            .map(|state| state.inner() as &dyn host::ClusterState)
    }

    fn emit_relay_event(&self, event: &str, payload: Value) {
        let _ = self.app.emit(event, payload);
    }
}

/// 为一次调用构造桌面宿主句柄
pub fn tauri_host<R: Runtime>(app: &AppHandle<R>) -> Arc<dyn host::ClusterApp> {
    Arc::new(TauriHost::new(app.clone()))
}

#[cfg(test)]
mod acceptance;
