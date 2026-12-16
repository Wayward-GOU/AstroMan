//! 主节点会话的单元测试：分配、状态机、持久化、清理策略

use super::*;

#[test]
fn master_node_reports_capacity_and_facts() {
    let facts = crate::protocol::NodeFacts {
        cores: 8,
        mem_gb: 16.0,
        budget: 4_000,
        ..Default::default()
    };
    let node = NodeState::master(
        "m".to_string(),
        "127.0.0.1:17801".to_string(),
        1,
        Some(facts),
        1_000,
    );
    let capacity = node.capacity.as_ref().expect("主节点能力必须回填");
    assert_eq!(capacity.cores, 8);
    assert!((capacity.mem_gb - 16.0).abs() < f64::EPSILON);
    // facts 自带预算时以 facts 为准，不再显示「未上报」
    assert_eq!(capacity.machine_limit, 4_000);
    assert!(node.facts.is_some());
}

#[test]
fn pool_slice_size_limit_rejects_oversized() {
    assert!(ensure_pool_slice_bytes(MAX_POOL_SLICE_BYTES, "从机A").is_ok());
    let message = ensure_pool_slice_bytes(MAX_POOL_SLICE_BYTES + 1, "从机A").unwrap_err();
    assert!(message.starts_with(astroman_proto::pool::E_POOL_SLICE_TOO_LARGE));
    assert!(message.contains("从机A"));
    assert!(message.contains("16 MB"));
    assert!(message.contains("缩小池条目或增加节点"));
}

/// 构造一条运行期采样：桶里只放一个 10ms 桶，便于校验合并口径
fn live_sample(sec: u64, success: u64, errors: u64, qps: f64, avg_rt: f64) -> SamplePayload {
    SamplePayload {
        elapsed_sec: sec,
        concurrent: 3,
        qps,
        avg_rt,
        ttfb_avg: avg_rt / 2.0,
        body_avg: avg_rt / 2.0,
        bytes: 100,
        success_count: success,
        error_count: errors,
        response_count: success,
        sum_rt_ms: (avg_rt as u64) * success,
        sum_ttfb_ms: (avg_rt as u64) * success / 2,
        sum_body_ms: (avg_rt as u64) * success / 2,
        latency_buckets: vec![(10, success)],
        body_buckets: Vec::new(),
        interfaces: Vec::new(),
        host: None,
        error_types: Vec::new(),
    }
}

/// 超过上限后合并最旧两秒：总量与直方图相加、QPS 取均值、平均耗时按请求数加权
#[test]
fn live_samples_compact_oldest_pair() {
    let first = live_sample(1, 2, 0, 100.0, 5.0);
    let second = live_sample(2, 8, 2, 300.0, 10.0);
    let mut samples = vec![first, second];

    compact_oldest_samples(&mut samples);

    assert_eq!(samples.len(), 1);
    let merged = &samples[0];
    assert_eq!(merged.elapsed_sec, 1);
    assert_eq!(merged.success_count, 10);
    assert_eq!(merged.error_count, 2);
    assert_eq!(merged.response_count, 10);
    assert!((merged.qps - 200.0).abs() < 1e-9);
    // (5 × 2 + 10 × 10) / 12 = 9.166…
    assert!((merged.avg_rt - 110.0 / 12.0).abs() < 1e-9);
    assert_eq!(merged.sum_rt_ms, 10 + 80);
    assert_eq!(merged.latency_buckets, vec![(10, 10)]);
}

/// 合并后条数不随秒数增长：上限内按 1 秒保留，到达上限后每条新采样只做一次合并
#[test]
fn live_samples_stay_within_cap() {
    let mut samples: Vec<SamplePayload> = Vec::new();
    for sec in 0..(MAX_LIVE_SAMPLES as u64 * 3) {
        if samples.len() >= MAX_LIVE_SAMPLES {
            compact_oldest_samples(&mut samples);
        }
        samples.push(live_sample(sec, 1, 0, 1.0, 10.0));
        assert!(samples.len() <= MAX_LIVE_SAMPLES);
    }
    // 总量不丢：合并只改变分辨率
    assert_eq!(
        samples
            .iter()
            .map(|sample| sample.success_count)
            .sum::<u64>(),
        MAX_LIVE_SAMPLES as u64 * 3
    );
}

fn pool_items(range: std::ops::RangeInclusive<i64>) -> Vec<PoolItem> {
    range
        .map(|id| PoolItem {
            id,
            value: format!("v{id}"),
            account: None,
            weight: 1.0,
            expires_at: 0,
            data: std::collections::HashMap::new(),
        })
        .collect()
}

/// per_vu + 条目充足：按全局 VU 区间切连续窗口，节点之间不重叠且拼起来正好覆盖 0..total
#[test]
fn per_vu_slices_contiguous_windows_when_items_enough() {
    let pool = pool_items(1..=100);
    // (node_index, vu_start, vu_count)，共 10 个 VU、3 个节点
    let layout = [(0usize, 0u32, 3u32), (1, 3, 4), (2, 7, 3)];
    let mut seen = Vec::new();
    for (node_index, vu_start, vu_count) in layout {
        let (slice, start_index) = slice_pool_items(
            &pool,
            "per_vu",
            node_index,
            layout.len(),
            vu_start,
            vu_count,
            10,
        );
        assert_eq!(start_index, 0);
        assert_eq!(slice.len(), vu_count as usize);
        assert_eq!(slice.first().unwrap().id, vu_start as i64 + 1);
        seen.extend(slice.into_iter().map(|item| item.id));
    }
    assert_eq!(seen, (1..=10).collect::<Vec<_>>());
}

/// per_vu + 条目不足：只下发本节点会用到的窗口，同一全局 VU 仍命中同一条
#[test]
fn per_vu_keeps_global_identity_when_items_short() {
    let pool = pool_items(1..=5);
    let layout = [(0usize, 0u32, 3u32), (1, 3, 4), (2, 7, 3)];
    for (node_index, vu_start, vu_count) in layout {
        let (slice, offset) = slice_pool_items(
            &pool,
            "per_vu",
            node_index,
            layout.len(),
            vu_start,
            vu_count,
            10,
        );
        // 窗口长度 = min(本节点并发, 条目数)，不再整池下发
        assert_eq!(offset, 0);
        assert_eq!(slice.len(), (vu_count as usize).min(pool.len()));
        for local_vu in 0..vu_count {
            let picked = &slice[local_vu as usize];
            let global_vu = vu_start + local_vu;
            assert_eq!(picked.id, (global_vu as usize % 5) as i64 + 1);
        }
    }

    // 单节点并发大于池条目数时仍需整池，按全局偏移取模
    let (slice, offset) = slice_pool_items(&pool, "per_vu", 0, 1, 7, 5, 10);
    assert_eq!(slice.len(), 5);
    assert_eq!(offset, 7 % 5);
    for local_vu in 0..5u32 {
        let picked = &slice[(local_vu as usize + offset) % slice.len()];
        assert_eq!(picked.id, ((7 + local_vu) as usize % 5) as i64 + 1);
    }
}

/// 边界：条目数恰好等于总 VU、以及单节点时，切片仍完整覆盖且不重复
#[test]
fn pool_slices_cover_exactly_at_boundary() {
    let pool = pool_items(1..=10);
    let layout = [(0usize, 0u32, 3u32), (1, 3, 4), (2, 7, 3)];
    let mut seen = Vec::new();
    for (node_index, vu_start, vu_count) in layout {
        let (slice, offset) = slice_pool_items(
            &pool,
            "per_vu",
            node_index,
            layout.len(),
            vu_start,
            vu_count,
            10,
        );
        assert_eq!(offset, 0);
        assert_eq!(slice.len(), vu_count as usize);
        seen.extend(slice.into_iter().map(|item| item.id));
    }
    assert_eq!(seen, (1..=10).collect::<Vec<_>>());

    // 单节点：per_vu 与 per_request 都应拿到整池
    let (single, offset) = slice_pool_items(&pool, "per_vu", 0, 1, 0, 10, 10);
    assert_eq!(offset, 0);
    assert_eq!(single.len(), 10);

    let (single, offset) = slice_pool_items(&pool, "per_request", 0, 1, 0, 10, 10);
    assert_eq!(offset, 0);
    assert_eq!(single.len(), 10);
}

/// per_request / random 按节点序号分片：互不重叠，合起来正好覆盖整池（主节点也参与分片）
#[test]
fn per_request_shards_partition_the_pool() {
    let pool = pool_items(1..=10);
    let mut seen = Vec::new();
    for node_index in 0..3 {
        let (slice, offset) = slice_pool_items(&pool, "per_request", node_index, 3, 0, 0, 10);
        assert_eq!(offset, 0);
        seen.extend(slice.into_iter().map(|item| item.id));
    }
    seen.sort_unstable();
    assert_eq!(seen, (1..=10).collect::<Vec<_>>());

    let random = (0..3)
        .flat_map(|node_index| {
            slice_pool_items(&pool, "random", node_index, 3, 0, 0, 10)
                .0
                .into_iter()
                .map(|item| item.id)
        })
        .collect::<Vec<_>>();
    let mut random = random;
    random.sort_unstable();
    assert_eq!(random, (1..=10).collect::<Vec<_>>());
}

#[test]
fn pair_code_is_fixed_width_digits() {
    for _ in 0..20 {
        let code = new_pair_code();
        assert_eq!(code.len(), PAIR_CODE_DIGITS);
        assert!(code.chars().all(|ch| ch.is_ascii_digit()));
    }
}

#[test]
fn pair_code_ttl_defaults_and_bounds() {
    assert_eq!(resolve_pair_code_ttl(None).unwrap(), PAIR_CODE_TTL_SEC);
    assert_eq!(resolve_pair_code_ttl(Some(900)).unwrap(), 900);
    assert!(resolve_pair_code_ttl(Some(30)).is_err());
    assert!(resolve_pair_code_ttl(Some(7200)).is_err());
    assert_eq!(resolve_pair_code_ttl(Some(60)).unwrap(), 60);
    assert_eq!(resolve_pair_code_ttl(Some(3600)).unwrap(), 3600);
}

#[test]
fn clock_metrics_follow_ntp_single_sample() {
    // 从节点比主节点快 5 分钟，RTT 40ms
    let (offset, uncertainty) = clock_metrics(1_000, 301_020, 1_040);
    assert!((offset - 300_000.0).abs() < 0.01);
    assert!((uncertainty - 20.0).abs() < 0.01);
}

#[test]
fn allocation_sums_to_total_and_keeps_minimum_one() {
    let participants = vec![
        ("master".to_string(), 1.0),
        ("a".to_string(), 1.0),
        ("b".to_string(), 1.0),
    ];
    let weights = participants.clone();
    let caps = participants
        .iter()
        .map(|(id, _)| (id.clone(), 100u32))
        .collect::<Vec<_>>();
    let limits = participants
        .iter()
        .map(|(id, _)| (id.clone(), 1u32, 100u32))
        .collect::<Vec<_>>();
    let allocation =
        allocate_concurrency_capped(16, &participants, &weights, &caps, &limits).unwrap();
    assert_eq!(allocation.iter().map(|(_, count)| count).sum::<u32>(), 16);
    assert!(allocation.iter().all(|(_, count)| *count >= 1));
    assert_eq!(allocation.len(), 3);

    let two = vec![("master".to_string(), 1.0), ("a".to_string(), 1.0)];
    let two_caps = vec![("master".to_string(), 100u32), ("a".to_string(), 100u32)];
    let two_limits = vec![
        ("master".to_string(), 1u32, 100u32),
        ("a".to_string(), 1u32, 100u32),
    ];
    let allocation = allocate_concurrency_capped(16, &two, &two, &two_caps, &two_limits).unwrap();
    assert_eq!(
        allocation,
        vec![("master".to_string(), 8), ("a".to_string(), 8)]
    );

    let skewed = vec![
        ("master".to_string(), 2.0),
        ("a".to_string(), 1.0),
        ("b".to_string(), 1.0),
    ];
    let skewed_caps = skewed
        .iter()
        .map(|(id, _)| (id.clone(), 100u32))
        .collect::<Vec<_>>();
    let skewed_limits = skewed
        .iter()
        .map(|(id, _)| (id.clone(), 1u32, 100u32))
        .collect::<Vec<_>>();
    let allocation =
        allocate_concurrency_capped(10, &skewed, &skewed, &skewed_caps, &skewed_limits).unwrap();
    assert_eq!(allocation.iter().map(|(_, count)| count).sum::<u32>(), 10);
    assert_eq!(allocation[0].1, 4);
}

#[test]
fn allocation_rejects_more_nodes_than_concurrency() {
    let participants = vec![("a".to_string(), 1.0), ("b".to_string(), 1.0)];
    let caps = vec![("a".to_string(), 100u32), ("b".to_string(), 100u32)];
    let limits = vec![
        ("a".to_string(), 1u32, 100u32),
        ("b".to_string(), 1u32, 100u32),
    ];
    assert!(allocate_concurrency_capped(1, &participants, &participants, &caps, &limits).is_err());
}

#[test]
fn even_mode_splits_with_remainder() {
    let participants = vec![
        ("master".to_string(), 8.0),
        ("a".to_string(), 4.0),
        ("b".to_string(), 2.0),
    ];
    let weights = resolve_weights(&participants, &[], "even").unwrap();
    assert!(weights
        .iter()
        .all(|(_, weight)| (*weight - 1.0).abs() < f64::EPSILON));
    let caps = vec![
        ("master".to_string(), 100),
        ("a".to_string(), 100),
        ("b".to_string(), 100),
    ];
    let limits = vec![
        ("master".to_string(), 1, 100),
        ("a".to_string(), 1, 100),
        ("b".to_string(), 1, 100),
    ];
    let allocation =
        allocate_concurrency_capped(10, &participants, &weights, &caps, &limits).unwrap();
    assert_eq!(allocation.iter().map(|(_, count)| count).sum::<u32>(), 10);
    assert_eq!(
        allocation,
        vec![
            ("master".to_string(), 4),
            ("a".to_string(), 3),
            ("b".to_string(), 3),
        ]
    );
}

#[test]
fn allocation_respects_node_max_and_reports_cap_shortage() {
    let participants = vec![("a".to_string(), 1.0), ("b".to_string(), 1.0)];
    let weights = resolve_weights(&participants, &[], "even").unwrap();
    let caps = vec![("a".to_string(), 8), ("b".to_string(), 8)];
    let limits = vec![("a".to_string(), 1, 2), ("b".to_string(), 1, 8)];
    let allocation =
        allocate_concurrency_capped(10, &participants, &weights, &caps, &limits).unwrap();
    assert_eq!(allocation, vec![("a".to_string(), 2), ("b".to_string(), 8)]);

    let tight = vec![("a".to_string(), 1, 2), ("b".to_string(), 1, 3)];
    let error =
        allocate_concurrency_capped(10, &participants, &weights, &caps, &tight).unwrap_err();
    assert!(error.contains("上限之和"), "错误应说明上限不足：{error}");
}

#[test]
fn allocation_rejects_min_above_total() {
    let participants = vec![("a".to_string(), 1.0), ("b".to_string(), 1.0)];
    let weights = resolve_weights(&participants, &[], "even").unwrap();
    let caps = vec![("a".to_string(), 32), ("b".to_string(), 32)];
    let limits = vec![("a".to_string(), 6, 8), ("b".to_string(), 6, 8)];
    let error =
        allocate_concurrency_capped(8, &participants, &weights, &caps, &limits).unwrap_err();
    assert!(
        error.contains("最小并发之和"),
        "错误应说明下限过高：{error}"
    );
}

#[test]
fn allocation_mode_defaults_and_rejects_unknown() {
    assert_eq!(normalize_allocation_mode(None, false).unwrap(), "auto");
    assert_eq!(normalize_allocation_mode(None, true).unwrap(), "custom");
    assert_eq!(
        normalize_allocation_mode(Some(" EVEN "), false).unwrap(),
        "even"
    );
    assert!(normalize_allocation_mode(Some("random"), false).is_err());
}

#[test]
fn required_vars_cover_headers_body_auth_and_skip_disabled() {
    let config: StressConfig = serde_json::from_str(
        r#"{
            "url":"{{base_url}}/api/{{id}}",
            "headers":[
                {"key":"X-Token","value":"{{token}}","enabled":true},
                {"key":"X-Off","value":"{{hidden}}","enabled":false}
            ],
            "body":"{\"user\":\"{{user}}\"}",
            "auth":{"kind":"bearer","token":"{{token}}"}
        }"#,
    )
    .unwrap();
    let names = collect_required_vars(&config);
    assert!(names.contains(&"base_url".to_string()));
    assert!(names.contains(&"id".to_string()));
    assert!(names.contains(&"token".to_string()));
    assert!(names.contains(&"user".to_string()));
    assert!(!names.contains(&"hidden".to_string()));
    assert_eq!(names.iter().filter(|name| *name == "token").count(), 1);
}

#[test]
fn shared_config_rejects_phase_one_gaps() {
    let mut config: StressConfig = serde_json::from_str(r#"{"url":"http://127.0.0.1/x"}"#).unwrap();
    config.vars.insert("token".to_string(), "abc".to_string());
    assert!(shared_config(&config).unwrap_err().contains("运行期变量"));

    let mut config: StressConfig = serde_json::from_str(r#"{"url":"http://127.0.0.1/x"}"#).unwrap();
    config.stages = vec![serde_json::from_str(r#"{"concurrent":1,"durationSec":5}"#).unwrap()];
    assert!(shared_config(&config).unwrap_err().contains("阶梯"));

    let config: StressConfig =
        serde_json::from_str(r#"{"url":"http://127.0.0.1/x","autoSaturation":true}"#).unwrap();
    assert!(shared_config(&config).unwrap_err().contains("自动饱和"));

    let mut config: StressConfig = serde_json::from_str(
        r#"{"url":"http://127.0.0.1/x","auth":{"kind":"bearer","token":"plain-secret"}}"#,
    )
    .unwrap();
    assert!(shared_config(&config).unwrap_err().contains("明文"));

    config.auth.as_mut().unwrap().token = "{{token}}".to_string();
    let (value, _) = shared_config(&config).unwrap();
    assert!(value.get("auth").is_some());
}

#[test]
fn shared_config_clears_env_and_keeps_template() {
    let config: StressConfig = serde_json::from_str(
        r#"{"url":"{{base_url}}/x","envId":7,"headers":[{"key":"A","value":"{{token}}","enabled":true}]}"#,
    )
    .unwrap();
    let (value, names) = shared_config(&config).unwrap();
    assert!(value.get("envId").is_none() || value["envId"].is_null());
    assert_eq!(value["url"], "{{base_url}}/x");
    assert!(names.contains(&"base_url".to_string()));
    assert!(names.contains(&"token".to_string()));
}

#[test]
fn finished_job_records_report_and_incomplete_flag() {
    let (dir, pool) = crate::test_pool("cluster-job-finish");
    let job_id = insert_job(
        &pool,
        1_000,
        "master",
        Some(7),
        "计划",
        17801,
        "{}",
        2_000,
        16,
    )
    .unwrap();
    update_job_finished(&pool, job_id, "合并报告 #9 已生成", true, Some(9)).unwrap();
    let conn = pool.get().unwrap();
    let (status, report_id, incomplete, message, finished): (
        String,
        Option<i64>,
        i64,
        String,
        Option<i64>,
    ) = conn
        .query_row(
            "SELECT status, report_id, incomplete, message, finished_at
             FROM cluster_jobs WHERE id = ?1",
            params![job_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(status, "finished");
    assert_eq!(report_id, Some(9));
    assert_eq!(incomplete, 1);
    assert_eq!(message, "合并报告 #9 已生成");
    assert!(finished.is_some());
    drop(conn);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nodes_settled_requires_master_done() {
    let mut state = SessionState {
        status: "running".to_string(),
        start_at_ms: None,
        report_id: None,
        incomplete: false,
        message: None,
        pair_code: None,
        nodes: vec![NodeState::master(
            "m".to_string(),
            String::new(),
            1,
            None,
            0,
        )],
        next_node: 1,
        join_requests: HashMap::new(),
        pair_failures: HashMap::new(),
        pair_fail_total: 0,
        master_participates: true,
        auto_stage: String::new(),
        auto_deadline_ms: None,
        auto_signature: String::new(),
    };
    assert!(!nodes_settled(&state));
    state.nodes[0].status = "done".to_string();
    assert!(nodes_settled(&state));
    state.nodes.push(NodeState::master(
        "s".to_string(),
        String::new(),
        1,
        None,
        0,
    ));
    state.nodes[1].status = "lost".to_string();
    assert!(nodes_settled(&state));
}

/// 构造任意角色 / 状态的节点，用于状态机判定测试
fn node_with_status(name: &str, role: &str, status: &str) -> NodeState {
    let mut node = NodeState::master(name.to_string(), String::new(), 1, None, 0);
    node.role = role.to_string();
    node.status = status.to_string();
    node
}

#[test]
fn setup_ready_ignores_lost_and_rejected_slaves() {
    let mut state = SessionState {
        status: "preparing".to_string(),
        start_at_ms: None,
        report_id: None,
        incomplete: false,
        message: None,
        pair_code: None,
        nodes: vec![
            node_with_status("master", "master", "ready"),
            node_with_status("slave-a", "slave", "ready"),
            node_with_status("slave-b", "slave", "lost"),
            node_with_status("slave-c", "slave", "rejected"),
        ],
        next_node: 4,
        join_requests: HashMap::new(),
        pair_failures: HashMap::new(),
        pair_fail_total: 0,
        master_participates: true,
        auto_stage: String::new(),
        auto_deadline_ms: None,
        auto_signature: String::new(),
    };
    // 配对阶段掉线 / 被拒的节点不会收到 Prepare，不能阻塞就绪判定
    assert!(setup_ready(&state));

    // 仍有参与者未就绪时不能置为 ready
    state.nodes[1].status = "preparing".to_string();
    assert!(!setup_ready(&state));

    // 没有可用参与者时也不能置为 ready
    state.nodes[1].status = "lost".to_string();
    assert!(!setup_ready(&state));
}

#[test]
fn health_accounts_for_decimated_sample_step() {
    let mut node = NodeState::master("m".to_string(), String::new(), 1, None, 0);
    node.status = "running".to_string();
    // 3 小时任务按 2s 降频：应收到约 5400 条，而不是 10800 条
    node.received_samples = 5_400;
    node.sample_step_sec = 2;
    node.first_sample_ms = Some(0);
    // 降频后 3s 没有新采样属于正常区间，不能报「没有新采样」
    node.last_sample_ms = Some(10_797_000);
    let health = node.health(Some(0), 10_800_000);
    assert_eq!(health.expected, 5_400);
    assert_eq!(health.state, "ok");
}

#[test]
fn only_allocated_nodes_participate_in_report() {
    // 配对阶段掉线 / 被拒：没有分配并发与数据，不进报告
    let lost_before_prepare = node_with_status("lost-before", "slave", "lost");
    assert!(!lost_before_prepare.participates());

    // 已分配到并发后失联：仍属于参与者，报告要标记不完整
    let mut lost_after_allocate = node_with_status("lost-after", "slave", "lost");
    lost_after_allocate.vu_count = 100;
    assert!(lost_after_allocate.participates());
}

#[test]
fn master_only_scheduling_settles_without_master_done() {
    let mut state = SessionState {
        status: "running".to_string(),
        start_at_ms: None,
        report_id: None,
        incomplete: false,
        message: None,
        pair_code: None,
        nodes: vec![NodeState::master(
            "m".to_string(),
            String::new(),
            1,
            None,
            0,
        )],
        next_node: 1,
        join_requests: HashMap::new(),
        pair_failures: HashMap::new(),
        pair_fail_total: 0,
        // 仅调度：主节点永远停在 ready，不能让任务等它
        master_participates: false,
        auto_stage: String::new(),
        auto_deadline_ms: None,
        auto_signature: String::new(),
    };
    assert!(nodes_settled(&state), "仅调度时主节点不应阻塞结算");
    state.master_participates = true;
    assert!(!nodes_settled(&state), "参与施压时主节点必须结算");
}

#[test]
fn relay_join_requires_invited_device() {
    use std::collections::HashSet;

    let mut invited = HashSet::new();
    invited.insert("dev-1".to_string());
    assert!(relay_join_authorized(&invited, Some("dev-1")).is_ok());

    let error = relay_join_authorized(&invited, Some("dev-2")).unwrap_err();
    assert!(error.contains("邀请列表"), "{error}");

    let error = relay_join_authorized(&invited, None).unwrap_err();
    assert!(error.contains("缺少设备号"), "{error}");

    // 没有登记任何邀请时一律拒绝，避免公网任务被未邀请设备混入
    let error = relay_join_authorized(&HashSet::new(), Some("dev-1")).unwrap_err();
    assert!(error.contains("邀请列表"), "{error}");
}

#[test]
fn pair_failures_rate_limit_and_rotate_code() {
    let now = 1_700_000_000_000;
    let mut state = SessionState {
        status: "pairing".to_string(),
        start_at_ms: None,
        report_id: None,
        incomplete: false,
        message: None,
        pair_code: Some(PairCode {
            code: "123456".to_string(),
            expires_at: now + 300_000,
        }),
        nodes: Vec::new(),
        next_node: 1,
        join_requests: HashMap::new(),
        pair_failures: HashMap::new(),
        pair_fail_total: 0,
        master_participates: true,
        auto_stage: String::new(),
        auto_deadline_ms: None,
        auto_signature: String::new(),
    };
    // 同一来源连续失败：前 4 次正常提示，第 5 次触发窗口限速
    for _ in 0..4 {
        let message = register_pair_failure(&mut state, "10.0.0.2", now, 300);
        assert_eq!(message, "配对码不正确");
    }
    let message = register_pair_failure(&mut state, "10.0.0.2", now, 300);
    assert_eq!(message, "配对尝试过于频繁，请稍后再试");
    // 换个来源继续试：累计达到上限后当前码作废并换新
    for _ in 0..4 {
        let message = register_pair_failure(&mut state, "10.0.0.3", now, 300);
        assert_eq!(message, "配对码不正确");
    }
    let message = register_pair_failure(&mut state, "10.0.0.3", now, 300);
    assert!(message.contains("已刷新"), "{message}");
    let code = state.pair_code.as_ref().unwrap().code.clone();
    assert_ne!(code, "123456");
    assert_eq!(state.pair_fail_total, 0);
    assert!(state.pair_failures.is_empty());
}

#[test]
fn resolve_weights_uses_default_and_rejects_unknown() {
    let participants = vec![("master".to_string(), 1.0), ("a".to_string(), 1.0)];
    let resolved = resolve_weights(
        &participants,
        &[ClusterNodeWeight {
            node_id: "a".to_string(),
            weight: 2.0,
            min_concurrent: None,
            max_concurrent: None,
        }],
        "custom",
    )
    .unwrap();
    assert_eq!(resolved[0].1, 1.0);
    assert_eq!(resolved[1].1, 2.0);

    assert!(resolve_weights(
        &participants,
        &[ClusterNodeWeight {
            node_id: "ghost".to_string(),
            weight: 1.0,
            min_concurrent: None,
            max_concurrent: None,
        }],
        "custom",
    )
    .is_err());
}

#[test]
fn clock_recheck_records_drift_without_touching_offset() {
    let mut node = NodeState::master("s".to_string(), String::new(), 1, None, 0);
    node.clock_offset_ms = Some(120.0);
    // 60 秒后再测，偏移变成 180ms：漂移 60ms，但配对偏移必须保持不动
    apply_clock_recheck(&mut node, 180.0, 1_700_000_060_000);
    assert_eq!(node.clock_offset_ms, Some(120.0), "复测不能改配对偏移");
    assert!((node.clock_drift_ms - 60.0).abs() < 1e-9);
    assert_eq!(node.clock_recheck_at, Some(1_700_000_060_000));
}

#[test]
fn clock_recheck_without_baseline_keeps_zero_drift() {
    let mut node = NodeState::master("s".to_string(), String::new(), 1, None, 0);
    apply_clock_recheck(&mut node, 50.0, 1_700_000_000_000);
    assert_eq!(node.clock_drift_ms, 0.0, "没配对过就没有基准，不能当成漂移");
    assert!(node.clock_recheck_at.is_some());
}

#[test]
fn node_events_dedupe_repeat_and_keep_recent_window() {
    let mut node = NodeState::master("s".to_string(), String::new(), 1, None, 0);
    node.push_event("running", None, 1_000);
    // 同一状态重复触发（例如重复脉冲）不重复写入
    node.push_event("running", None, 1_500);
    assert_eq!(node.events.len(), 1);
    for index in 0..30 {
        node.push_event(&format!("step{index}"), None, 2_000 + index);
    }
    // 只保留最近 24 条，旧事件被丢弃，避免快照无限膨胀
    assert_eq!(node.events.len(), 24);
    assert_eq!(node.events.last().unwrap().kind, "step29");
}

/// 12.5 性能验收（手动执行，默认测试集跳过）
///
/// `cargo test --lib perf_save_cluster_samples -- --ignored --nocapture`
#[cfg(test)]
mod perf_tests {
    use super::*;
    use r2d2_sqlite::SqliteConnectionManager;
    use std::time::Instant;

    #[test]
    #[ignore = "性能验收，需手动执行"]
    fn perf_save_cluster_samples_24h_16_nodes() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "astroman-perf-series-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let manager = SqliteConnectionManager::file(dir.join("series.db")).with_init(|conn| {
            conn.execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
            )
        });
        let db: astroman_proto::DbPool = r2d2::Pool::builder().max_size(2).build(manager).unwrap();
        {
            let conn = db.get().unwrap();
            conn.execute_batch(
                "CREATE TABLE test_reports (id INTEGER PRIMARY KEY);
             INSERT INTO test_reports (id) VALUES (1);
             CREATE TABLE cluster_report_samples (
                 id          INTEGER PRIMARY KEY AUTOINCREMENT,
                 report_id   INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
                 node        TEXT    NOT NULL,
                 role        TEXT    NOT NULL DEFAULT 'slave',
                 elapsed_sec INTEGER NOT NULL,
                 concurrent  INTEGER DEFAULT 0,
                 qps         REAL    DEFAULT 0,
                 p95_rt      REAL    DEFAULT 0,
                 error_count INTEGER DEFAULT 0
             );
             CREATE INDEX idx_cluster_samples_report
                 ON cluster_report_samples(report_id, node, elapsed_sec);",
            )
            .unwrap();
        }

        // 24h 抽稀后的上限：16 节点 × 1800 点 = 28,800 行
        let series = (0..16u32)
            .map(|index| crate::protocol::NodeSeries {
                node: format!("node-{index:02}"),
                role: if index == 0 {
                    "master".into()
                } else {
                    "slave".into()
                },
                points: (0..1_800u64)
                    .map(|point| crate::protocol::SeriesPoint {
                        sec: point * 48,
                        qps: 100.0,
                        concurrent: 100,
                        p95: 20.0,
                        errors: 0,
                        ..Default::default()
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();

        let started = Instant::now();
        save_cluster_samples(&db, 1, &series).unwrap();
        let elapsed = started.elapsed();
        let rows: usize = series.iter().map(|node| node.points.len()).sum();
        println!("perf_save_cluster_samples: {rows} rows in {elapsed:?}");
        assert!(rows <= 50_000, "节点序列 {rows} 行超过 50k 目标");
        assert!(
            elapsed < std::time::Duration::from_millis(2_000),
            "写入 {rows} 行耗时 {elapsed:?}，超过 2s 目标"
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn resource_peak_only_goes_up() {
    let mut cpu = None;
    // 首个样本建立基线
    bump_peak(&mut cpu, 42.6);
    assert_eq!(cpu, Some(42.6));
    // 回落不覆盖峰值，卡片上要能看出「最吃紧到过多少」
    bump_peak(&mut cpu, 18.0);
    assert_eq!(cpu, Some(42.6));
    // 更高的值刷新
    bump_peak(&mut cpu, 78.2);
    assert_eq!(cpu, Some(78.2));
    // 采集异常（NaN / inf）不能污染峰值
    bump_peak(&mut cpu, f64::NAN);
    bump_peak(&mut cpu, f64::INFINITY);
    assert_eq!(cpu, Some(78.2));
}

#[test]
fn health_uses_received_count_and_stops_growing_after_done() {
    let start = 1_000_000;
    let mut node = NodeState::master("m".to_string(), "127.0.0.1".to_string(), start, None, 0);
    node.status = "done".to_string();
    // 运行 1 小时：累计计数是 3600，但结束后的快照只保留最近 300 条
    node.received_samples = 3_600;
    node.last_sample_ms = Some(start + 3_600_000);
    node.samples = Vec::new();

    // 结束一分钟后再次取快照：expected 不能继续按 now 增长
    let health = node.health(Some(start), start + 3_660_000);
    assert_eq!(health.expected, 3_600);
    assert_eq!(health.received, 3_600);
    assert_eq!(health.lost, 0);
    assert_eq!(health.state, "done");
    assert_eq!(health.gap_sec, 0);
}

#[test]
fn var_node_state_only_marks_reported_missing_names() {
    let mut node = NodeState::master("s".to_string(), String::new(), 1, None, 0);
    node.prepare_ok = Some(false);
    node.error = Some("目标不可达".to_string());
    node.missing_vars.clear();
    // 准备因非变量原因失败时，不能把所有变量都标成缺失
    let state = super::var_node_state(&node, &["TOKEN".to_string()]);
    assert_eq!(state.state, "unknown");
    assert!(state.detail.unwrap_or_default().contains("目标不可达"));

    // 只有回执里明确列出的变量才算缺失
    node.missing_vars = vec!["TOKEN".to_string()];
    let state = super::var_node_state(&node, &["TOKEN".to_string()]);
    assert_eq!(state.state, "missing");

    // 回执缺的是别的变量时，TOKEN 仍然是未知，而不是缺失
    node.missing_vars = vec!["OTHER".to_string()];
    let state = super::var_node_state(&node, &["TOKEN".to_string()]);
    assert_eq!(state.state, "unknown");
}

#[test]
fn try_send_drops_instead_of_queueing_forever() {
    let (tx, rx) = mpsc::channel::<ClusterMessage>(1);
    assert!(try_send(
        &tx,
        ClusterMessage::Ping(PingPayload {
            at_ms: 1,
            stats: None,
        })
    ));
    // 队列已满：必须立刻返回 false，既不能阻塞也不能继续堆积
    assert!(!try_send(
        &tx,
        ClusterMessage::Ping(PingPayload {
            at_ms: 2,
            stats: None,
        })
    ));
    // 连接关闭后同样返回 false
    drop(rx);
    assert!(!try_send(
        &tx,
        ClusterMessage::Ping(PingPayload {
            at_ms: 3,
            stats: None,
        })
    ));
}
