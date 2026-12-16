//! Done 帧裁剪
//!
//! 从节点发送前与主控落库前共用同一套规则：
//! 1. 先做字段级硬上限，防止异常节点用超大数组放大内存 / CPU；
//! 2. 再按单消息预算裁剪「可重建」数据（错误样例 → URL 统计 → 池统计），
//!    核心计数与直方图在第 1 步只做异常上限，正常数据不受影响。

use astroman_proto::protocol::{
    DonePayload, DONE_KEEP_ERROR_SAMPLES, DONE_PAYLOAD_BUDGET_BYTES, MAX_ERROR_SAMPLES_PER_NODE,
};

/// 正常场景远低于这些上限；超过只可能是异常节点或损坏数据
const MAX_DONE_URL_STATS: usize = 5_000;
const MAX_DONE_INTERFACES: usize = 2_048;
const MAX_DONE_STATUS_CODES: usize = 512;
const MAX_DONE_ERROR_TYPES: usize = 128;
const MAX_DONE_BUCKETS: usize = 4_096;
const MAX_DONE_POOLS: usize = 64;

/// 裁剪 Done：字段级硬上限 + 单消息预算
pub(crate) fn fit_done_payload(payload: &mut DonePayload) {
    cap_fields(payload);
    truncate_to_budget(payload);
}

/// 无条件字段上限：只裁剪异常超大数组，正常节点不会命中
fn cap_fields(payload: &mut DonePayload) {
    if payload.error_samples.len() > MAX_ERROR_SAMPLES_PER_NODE {
        let dropped = payload.error_samples.len() - MAX_ERROR_SAMPLES_PER_NODE;
        payload.error_samples.truncate(MAX_ERROR_SAMPLES_PER_NODE);
        payload.errors_omitted = payload.errors_omitted.saturating_add(dropped as u64);
        log::warn!("done 错误样例超过 {MAX_ERROR_SAMPLES_PER_NODE} 条，已裁剪 {dropped} 条");
    }
    if payload.url_stats.len() > MAX_DONE_URL_STATS {
        sort_url_stats(payload);
        let dropped = payload.url_stats.len() - MAX_DONE_URL_STATS;
        payload.url_stats.truncate(MAX_DONE_URL_STATS);
        payload.url_stats_complete = false;
        log::warn!("done URL 统计超过 {MAX_DONE_URL_STATS} 行，已裁剪 {dropped} 行");
    }
    if payload.interface_stats.len() > MAX_DONE_INTERFACES {
        let dropped = payload.interface_stats.len() - MAX_DONE_INTERFACES;
        // 接口下标对应配置里的请求顺序，截断后必须显式标记不完整
        payload.interface_stats.truncate(MAX_DONE_INTERFACES);
        payload.interface_stats_complete = false;
        log::warn!("done 接口统计超过 {MAX_DONE_INTERFACES} 条，已裁剪 {dropped} 条");
    }
    if payload.status_codes.len() > MAX_DONE_STATUS_CODES {
        payload.status_codes.truncate(MAX_DONE_STATUS_CODES);
    }
    if payload.error_types.len() > MAX_DONE_ERROR_TYPES {
        // 保留出现次数最多的错误类型，避免尾部噪声挤掉主要错误
        payload
            .error_types
            .sort_by_key(|item| std::cmp::Reverse(item.1));
        payload.error_types.truncate(MAX_DONE_ERROR_TYPES);
    }
    if payload.latency_buckets.len() > MAX_DONE_BUCKETS {
        payload.latency_buckets.truncate(MAX_DONE_BUCKETS);
    }
    if payload.ttfb_buckets.len() > MAX_DONE_BUCKETS {
        payload.ttfb_buckets.truncate(MAX_DONE_BUCKETS);
    }
    if payload.body_buckets.len() > MAX_DONE_BUCKETS {
        payload.body_buckets.truncate(MAX_DONE_BUCKETS);
    }
    if payload.pools.len() > MAX_DONE_POOLS {
        payload.pools.truncate(MAX_DONE_POOLS);
    }
}

/// 按单消息预算继续裁剪：错误明细 → URL 统计（标记不完整）→ 池统计
fn truncate_to_budget(payload: &mut DonePayload) {
    let mut current = size_of(payload);
    if current == 0 || current <= DONE_PAYLOAD_BUDGET_BYTES {
        return;
    }
    // 1) 错误样例：保留前 N 条，其余计入 errorsOmitted，错误类型分布不受影响
    if payload.error_samples.len() > DONE_KEEP_ERROR_SAMPLES {
        let dropped = payload.error_samples.len() - DONE_KEEP_ERROR_SAMPLES;
        payload.error_samples.truncate(DONE_KEEP_ERROR_SAMPLES);
        payload.errors_omitted = payload.errors_omitted.saturating_add(dropped as u64);
        current = size_of(payload);
        log::warn!(
            "done 帧超过 {DONE_PAYLOAD_BUDGET_BYTES} 字节，错误样例裁剪至 {DONE_KEEP_ERROR_SAMPLES} 条（省略 {dropped} 条）"
        );
        if current <= DONE_PAYLOAD_BUDGET_BYTES {
            return;
        }
    }
    // 2) URL 统计：按请求量保留头部，其余丢弃并标记不完整
    if !payload.url_stats.is_empty() {
        sort_url_stats(payload);
        let mut excess = current.saturating_sub(DONE_PAYLOAD_BUDGET_BYTES);
        let mut keep = payload.url_stats.len();
        while keep > 0 && excess > 0 {
            let row_size = serde_json::to_vec(&payload.url_stats[keep - 1])
                .map(|buf| buf.len() + 1)
                .unwrap_or(256);
            excess = excess.saturating_sub(row_size);
            keep -= 1;
        }
        let dropped = payload.url_stats.len() - keep;
        if dropped > 0 {
            payload.url_stats.truncate(keep);
            payload.url_stats_complete = false;
            current = size_of(payload);
            log::warn!("done 帧超过预算，裁剪 {dropped} 行 URL 统计并标记统计不完整");
            if current <= DONE_PAYLOAD_BUDGET_BYTES {
                return;
            }
        }
    }
    // 3) 池统计：只用于展示，可整段丢弃
    if !payload.pools.is_empty() {
        payload.pools.clear();
        current = size_of(payload);
        if current <= DONE_PAYLOAD_BUDGET_BYTES {
            return;
        }
    }
    log::error!("done 帧裁剪后仍为 {current} 字节，超过单消息预算，报告可能不完整");
}

fn sort_url_stats(payload: &mut DonePayload) {
    payload.url_stats.sort_by(|a, b| {
        b.requests
            .cmp(&a.requests)
            .then_with(|| b.sum_ms.total_cmp(&a.sum_ms))
    });
}

fn size_of(payload: &DonePayload) -> usize {
    serde_json::to_vec(payload)
        .map(|buf| buf.len())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_payload() -> DonePayload {
        DonePayload {
            start_ms: 1,
            end_ms: 2,
            total: 100,
            success: 90,
            errors: 10,
            responses: 100,
            bytes: 1,
            bytes_sent: 1,
            sum_rt_ms: 10,
            sum_ttfb_ms: 5,
            sum_body_ms: 2,
            metrics_version: 2,
            apdex_satisfied: 90,
            apdex_tolerating: 10,
            min_rt: 1.0,
            max_rt: 20.0,
            latency_buckets: Vec::new(),
            ttfb_buckets: Vec::new(),
            body_buckets: Vec::new(),
            status_codes: Vec::new(),
            error_types: Vec::new(),
            cpu_peak: 1.0,
            mem_peak_mb: 128,
            stopped: false,
            errors_dropped: 0,
            records_dropped: 0,
            dropped_samples: 0,
            pools: Vec::new(),
            url_stats: Vec::new(),
            url_stats_complete: true,
            interface_stats: Vec::new(),
            interface_stats_complete: true,
            error_samples: Vec::new(),
            errors_omitted: 0,
        }
    }

    #[test]
    fn caps_abnormal_field_sizes() {
        let mut payload = base_payload();
        payload.error_samples = (0..(MAX_ERROR_SAMPLES_PER_NODE + 5))
            .map(|index| astroman_proto::models::ReportError {
                elapsed_sec: index as i64,
                error_type: format!("e{index}"),
                error_message: String::new(),
                request_url: String::new(),
                response_status: None,
                response_body: String::new(),
                node: None,
            })
            .collect();
        payload.interface_stats = (0..(MAX_DONE_INTERFACES + 3))
            .map(|index| astroman_proto::models::InterfaceStat {
                index: index as u32,
                ..Default::default()
            })
            .collect();
        payload.status_codes = (0..(MAX_DONE_STATUS_CODES + 2))
            .map(|index| (index as u16, 1))
            .collect();
        payload.error_types = (0..(MAX_DONE_ERROR_TYPES + 2))
            .map(|index| (format!("e{index}"), index as i64))
            .collect();
        payload.latency_buckets = (0..(MAX_DONE_BUCKETS + 2))
            .map(|index| (index as u32, 1))
            .collect();
        payload.pools = (0..(MAX_DONE_POOLS + 2))
            .map(|index| serde_json::json!({ "index": index }))
            .collect();

        fit_done_payload(&mut payload);

        assert_eq!(payload.error_samples.len(), MAX_ERROR_SAMPLES_PER_NODE);
        assert_eq!(payload.errors_omitted, 5);
        assert_eq!(payload.interface_stats.len(), MAX_DONE_INTERFACES);
        assert!(!payload.interface_stats_complete);
        assert_eq!(payload.status_codes.len(), MAX_DONE_STATUS_CODES);
        assert_eq!(payload.error_types.len(), MAX_DONE_ERROR_TYPES);
        // 保留出现次数最多的错误类型
        assert_eq!(payload.error_types[0].1, MAX_DONE_ERROR_TYPES as i64 + 1);
        assert_eq!(payload.latency_buckets.len(), MAX_DONE_BUCKETS);
        assert_eq!(payload.pools.len(), MAX_DONE_POOLS);
    }
}
