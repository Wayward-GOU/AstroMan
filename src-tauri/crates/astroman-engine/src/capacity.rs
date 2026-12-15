//! 机器能力检测结果读取（压测准备与预算计算共用）。

use rusqlite::OptionalExtension;

use astroman_proto::models::{CapacityResult, CapacitySample};
use astroman_proto::util::err;

/// 读取最近一次检测结果
pub fn latest_result(conn: &rusqlite::Connection) -> Result<Option<CapacityResult>, String> {
    let row = conn
        .query_row(
            "SELECT probed_at, max_qps, saturation_concurrent, cpu_peak, mem_peak, cores, os,
                    reached_limit, samples_json
             FROM machine_capacity ORDER BY probed_at DESC, id DESC LIMIT 1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, f64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()
        .map_err(err)?;
    let Some((
        probed_at,
        max_qps,
        saturation_concurrent,
        cpu_peak,
        mem_peak,
        cores,
        os,
        reached_limit,
        samples_json,
    )) = row
    else {
        return Ok(None);
    };
    Ok(Some(CapacityResult {
        probed_at,
        max_qps,
        saturation_concurrent: saturation_concurrent.max(0) as u32,
        cpu_peak: cpu_peak as f32,
        mem_peak: mem_peak.max(0) as u64,
        cores: cores.max(0) as u32,
        os,
        reached_limit: reached_limit != 0,
        samples: serde_json::from_str::<Vec<CapacitySample>>(&samples_json).unwrap_or_default(),
    }))
}
