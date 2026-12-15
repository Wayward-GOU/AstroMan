//! 数据库结构（已迁移到 `astroman-proto`，此处保留旧路径导出与桌面端维护操作）

use crate::state::AppState;
use astroman_proto::util::err;

pub use astroman_proto::db::*;

/// 主库与 WAL 的合计字节数，用来计算"这次清理到底释放了多少空间"
pub fn total_size(state: &AppState) -> u64 {
    let db = std::fs::metadata(&state.db_path)
        .map(|meta| meta.len())
        .unwrap_or(0);
    let wal = std::fs::metadata(state.db_path.with_extension("db-wal"))
        .map(|meta| meta.len())
        .unwrap_or(0);
    db + wal
}

/// 删除数据后回收磁盘空间
pub fn reclaim_space(state: &AppState) -> Result<(u64, u64), String> {
    let before = total_size(state);
    let conn = state.pool.get().map_err(err)?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|error| format!("截断 WAL 失败：{error}"))?;
    conn.execute_batch("VACUUM;")
        .map_err(|error| format!("压缩数据库失败：{error}"))?;
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|error| format!("压缩后截断 WAL 失败：{error}"))?;
    Ok((before, total_size(state)))
}

/// 清理命令统一用这个：压测运行中跳过压缩，其余情况拿重任务锁后回收空间
pub fn compact_after_delete(state: &AppState) -> (u64, Option<String>) {
    if !state.stress_jobs.is_empty() {
        return (
            0,
            Some("压测正在运行，已跳过压缩；请压测结束后重新清理".into()),
        );
    }
    let _guard = state.heavy_ops.lock();
    match reclaim_space(state) {
        Ok((before, after)) => (before.saturating_sub(after), None),
        Err(error) => (0, Some(error)),
    }
}

/// 启动整理阈值：空闲页少于该值（约 8MB）时回收有限，跳过 VACUUM 缩短启动
const STARTUP_COMPACT_FREE_PAGES: i64 = 2048;

/// 启动阶段按需整理数据库
pub fn compact_if_fragmented(state: &AppState) {
    if !state.stress_jobs.is_empty() {
        return;
    }
    let free_pages = {
        let Ok(conn) = state.pool.get() else {
            return;
        };
        conn.query_row("PRAGMA freelist_count", [], |row| row.get::<_, i64>(0))
            .unwrap_or(0)
    };
    if free_pages < STARTUP_COMPACT_FREE_PAGES {
        return;
    }
    match compact_after_delete(state) {
        (0, None) => {}
        (freed, None) => log::info!(
            "启动整理完成：空闲页 {free_pages}，回收 {:.1} MB",
            freed as f64 / 1_048_576.0
        ),
        (_, Some(error)) => log::warn!("启动整理跳过：{error}"),
    }
}
