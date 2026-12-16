//! 公网调度审计、信任 relay 与任务 journal
//!
//! 设计口径（docs/design/distributed-relay-enterprise-plan.md §5.7 / §5.9 / §7.7）：
//! - 主控侧留痕：任务创建、准备、开跑、中止、关闭、邀请、白名单变更；
//! - 信任 relay：首次连接记录证书指纹，后续指纹变化直接拒绝，需显式重置；
//! - journal：定期保存任务与节点游标，主控异常退出后仍能看到收到多少数据。

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use astroman_proto::util::err;
use astroman_proto::DbPool;

/// 一条调度审计
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterAuditEntry {
    pub id: i64,
    pub at: i64,
    pub job_id: Option<i64>,
    pub node_id: Option<String>,
    pub device_id: Option<String>,
    pub kind: String,
    pub detail: Option<String>,
}

/// 已信任的 relay
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrustedRelay {
    pub url: String,
    pub relay_id: Option<String>,
    pub fingerprint: String,
    pub org_id: Option<String>,
    pub trusted_at: i64,
    pub last_seen_at: Option<i64>,
}

/// 任务 journal
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobJournal {
    pub job_id: i64,
    pub status: String,
    pub relay_id: Option<String>,
    pub started_at: Option<i64>,
    pub updated_at: i64,
    /// 节点游标：name / role / status / concurrent / receivedSamples / lastSampleMs
    pub nodes: serde_json::Value,
}

/// 写一条审计；失败只记日志，不影响主流程
pub fn record(
    db: &DbPool,
    job_id: Option<i64>,
    node_id: Option<&str>,
    device_id: Option<&str>,
    kind: &str,
    detail: Option<String>,
) {
    let result = (|| -> Result<(), String> {
        let conn = db.get().map_err(err)?;
        conn.execute(
            "INSERT INTO cluster_audit (at, job_id, node_id, device_id, kind, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                astroman_proto::util::now_ms(),
                job_id,
                node_id,
                device_id,
                kind,
                detail
            ],
        )
        .map_err(err)?;
        Ok(())
    })();
    if let Err(error) = result {
        log::warn!("写入集群审计失败：{error}");
    }
}

/// 读取审计，按时间倒序；job_id 为空时返回全局最近记录
pub fn list(
    db: &DbPool,
    job_id: Option<i64>,
    limit: usize,
) -> Result<Vec<ClusterAuditEntry>, String> {
    let conn = db.get().map_err(err)?;
    let limit = limit.clamp(1, 500) as i64;
    let mut out = Vec::new();
    if let Some(job_id) = job_id {
        let mut stmt = conn
            .prepare(
                "SELECT id, at, job_id, node_id, device_id, kind, detail FROM cluster_audit
                 WHERE job_id = ?1 ORDER BY id DESC LIMIT ?2",
            )
            .map_err(err)?;
        let rows = stmt
            .query_map(params![job_id, limit], map_entry)
            .map_err(err)?;
        for row in rows {
            out.push(row.map_err(err)?);
        }
    } else {
        let mut stmt = conn
            .prepare(
                "SELECT id, at, job_id, node_id, device_id, kind, detail FROM cluster_audit
                 ORDER BY id DESC LIMIT ?1",
            )
            .map_err(err)?;
        let rows = stmt.query_map(params![limit], map_entry).map_err(err)?;
        for row in rows {
            out.push(row.map_err(err)?);
        }
    }
    Ok(out)
}

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClusterAuditEntry> {
    Ok(ClusterAuditEntry {
        id: row.get(0)?,
        at: row.get(1)?,
        job_id: row.get(2)?,
        node_id: row.get(3)?,
        device_id: row.get(4)?,
        kind: row.get(5)?,
        detail: row.get(6)?,
    })
}

/// 指纹归一化：去掉冒号、转大写，避免 "AA:BB" 与 "aabb" 被当成不同证书
pub fn normalize_fingerprint(raw: &str) -> String {
    raw.chars()
        .filter(|ch| ch.is_ascii_hexdigit())
        .collect::<String>()
        .to_ascii_uppercase()
}

pub fn same_fingerprint(left: &str, right: &str) -> bool {
    !left.trim().is_empty() && normalize_fingerprint(left) == normalize_fingerprint(right)
}

/// 读取已信任的 relay
pub fn relay_trust(db: &DbPool, url: &str) -> Option<TrustedRelay> {
    let conn = db.get().ok()?;
    conn.query_row(
        "SELECT url, relay_id, fingerprint, org_id, trusted_at, last_seen_at
         FROM cluster_trusted_relays WHERE url = ?1",
        params![url],
        |row| {
            Ok(TrustedRelay {
                url: row.get(0)?,
                relay_id: row.get(1)?,
                fingerprint: row.get(2)?,
                org_id: row.get(3)?,
                trusted_at: row.get(4)?,
                last_seen_at: row.get(5)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

/// 列出已信任的 relay（按最近使用排序）
pub fn relay_trusted_list(db: &DbPool) -> Vec<TrustedRelay> {
    let Ok(conn) = db.get() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT url, relay_id, fingerprint, org_id, trusted_at, last_seen_at
         FROM cluster_trusted_relays ORDER BY last_seen_at DESC, url",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |row| {
        Ok(TrustedRelay {
            url: row.get(0)?,
            relay_id: row.get(1)?,
            fingerprint: row.get(2)?,
            org_id: row.get(3)?,
            trusted_at: row.get(4)?,
            last_seen_at: row.get(5)?,
        })
    });
    match rows {
        Ok(rows) => rows.filter_map(Result::ok).collect(),
        Err(_) => Vec::new(),
    }
}

/// 记录/更新信任的 relay；首次写入时返回 true
pub fn trust_relay(
    db: &DbPool,
    url: &str,
    relay_id: Option<&str>,
    fingerprint: &str,
    org_id: Option<&str>,
) -> Result<bool, String> {
    let conn = db.get().map_err(err)?;
    let now = astroman_proto::util::now_ms();
    let existed: bool = conn
        .query_row(
            "SELECT 1 FROM cluster_trusted_relays WHERE url = ?1",
            params![url],
            |_| Ok(true),
        )
        .optional()
        .map_err(err)?
        .unwrap_or(false);
    conn.execute(
        "INSERT INTO cluster_trusted_relays (url, relay_id, fingerprint, org_id, trusted_at, last_seen_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT(url) DO UPDATE SET
            relay_id = excluded.relay_id,
            fingerprint = excluded.fingerprint,
            org_id = excluded.org_id,
            last_seen_at = excluded.last_seen_at",
        params![url, relay_id, normalize_fingerprint(fingerprint), org_id, now],
    )
    .map_err(err)?;
    Ok(!existed)
}

/// 清除某个 relay 的信任记录（证书轮换后由运维显式重置）
pub fn reset_relay_trust(db: &DbPool, url: &str) -> Result<(), String> {
    let conn = db.get().map_err(err)?;
    conn.execute(
        "DELETE FROM cluster_trusted_relays WHERE url = ?1",
        params![url],
    )
    .map_err(err)?;
    Ok(())
}

/// 写入/更新任务 journal
pub fn save_journal(
    db: &DbPool,
    job_id: i64,
    status: &str,
    relay_id: Option<&str>,
    started_at: Option<i64>,
    nodes_json: &str,
) -> Result<(), String> {
    let conn = db.get().map_err(err)?;
    conn.execute(
        "INSERT INTO cluster_job_journal (job_id, status, relay_id, started_at, updated_at, nodes_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(job_id) DO UPDATE SET
            status = excluded.status,
            relay_id = excluded.relay_id,
            started_at = excluded.started_at,
            updated_at = excluded.updated_at,
            nodes_json = excluded.nodes_json",
        params![
            job_id,
            status,
            relay_id,
            started_at,
            astroman_proto::util::now_ms(),
            nodes_json
        ],
    )
    .map_err(err)?;
    Ok(())
}

/// 启动时把上次遗留的 journal 标记为 interrupted，保留已收到的游标
pub fn mark_journal_interrupted(db: &DbPool) -> Result<usize, String> {
    let conn = db.get().map_err(err)?;
    let changed = conn
        .execute(
            "UPDATE cluster_job_journal SET status = 'interrupted', updated_at = ?1
             WHERE status IN ('pairing', 'preparing', 'ready', 'running', 'reconnecting')",
            params![astroman_proto::util::now_ms()],
        )
        .map_err(err)?;
    Ok(changed)
}

/// 读取任务 journal
pub fn journal(db: &DbPool, job_id: i64) -> Option<JobJournal> {
    let conn = db.get().ok()?;
    conn.query_row(
        "SELECT job_id, status, relay_id, started_at, updated_at, nodes_json
         FROM cluster_job_journal WHERE job_id = ?1",
        params![job_id],
        |row| {
            let nodes: String = row.get(5)?;
            Ok(JobJournal {
                job_id: row.get(0)?,
                status: row.get(1)?,
                relay_id: row.get(2)?,
                started_at: row.get(3)?,
                updated_at: row.get(4)?,
                nodes: serde_json::from_str(&nodes).unwrap_or(serde_json::Value::Array(Vec::new())),
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_normalization_ignores_separators_and_case() {
        assert!(same_fingerprint("AB:CD:EF", "abcdef"));
        assert!(same_fingerprint("ab cd ef", "ABCDEF"));
        assert!(!same_fingerprint("ABCDEF", "ABCDEE"));
        assert!(!same_fingerprint("", ""));
    }
}
