PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

-- 应用元信息（键值）：密钥来源、加密版本、上次备份/自检时间等
CREATE TABLE IF NOT EXISTS app_meta (
    key   TEXT PRIMARY KEY,
    value TEXT
);

-- 项目
CREATE TABLE IF NOT EXISTS projects (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT NOT NULL,
    description TEXT,
    color       TEXT,
    sort_order  INTEGER DEFAULT 0,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

-- 集合（文件夹，可无限嵌套）
CREATE TABLE IF NOT EXISTS collections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    parent_id   INTEGER REFERENCES collections(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    sort_order  INTEGER DEFAULT 0,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

-- 请求
CREATE TABLE IF NOT EXISTS requests (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    method        TEXT NOT NULL DEFAULT 'GET',
    -- 请求类型：http | graphql | sse | websocket（v12）
    protocol      TEXT NOT NULL DEFAULT 'http',
    url           TEXT NOT NULL,
    headers       TEXT,
    params        TEXT,
    body_type     TEXT DEFAULT 'none',
    body          TEXT,
    body_meta     TEXT,
    pre_script    TEXT,
    post_script   TEXT,
    assertions    TEXT,
    auth          TEXT,
    sort_order    INTEGER DEFAULT 0,
    net_json      TEXT,
    request_entity  TEXT,
    response_entity TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

-- 环境
CREATE TABLE IF NOT EXISTS environments (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    is_active   INTEGER DEFAULT 0,
    script      TEXT,
    is_prod     INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);

-- 环境变量
CREATE TABLE IF NOT EXISTS env_variables (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    env_id     INTEGER NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
    "key"      TEXT NOT NULL,
    value      TEXT,
    is_secret  INTEGER DEFAULT 0,
    sort_order INTEGER DEFAULT 0
);

-- 压测计划
-- request_id 可空：接口被删除后计划保留，界面回退展示 URL 模板（v15）
CREATE TABLE IF NOT EXISTS test_plans (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id      INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    request_id      INTEGER REFERENCES requests(id) ON DELETE SET NULL,
    name            TEXT NOT NULL,
    concurrent      INTEGER DEFAULT 10,
    duration_sec    INTEGER DEFAULT 60,
    ramp_up_sec     INTEGER DEFAULT 10,
    think_time_ms   INTEGER DEFAULT 0,
    timeout_ms      INTEGER DEFAULT 30000,
    params_config   TEXT,
    config_json     TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL DEFAULT 0
);

-- 压测报告
CREATE TABLE IF NOT EXISTS test_reports (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    plan_id        INTEGER,
    plan_name      TEXT NOT NULL,
    request_id     INTEGER,
    total_requests INTEGER DEFAULT 0,
    success_count  INTEGER DEFAULT 0,
    error_count    INTEGER DEFAULT 0,
    avg_rt         REAL DEFAULT 0,
    min_rt         REAL DEFAULT 0,
    max_rt         REAL DEFAULT 0,
    p50_rt         REAL DEFAULT 0,
    p75_rt         REAL DEFAULT 0,
    p90_rt         REAL DEFAULT 0,
    p95_rt         REAL DEFAULT 0,
    p99_rt         REAL DEFAULT 0,
    p999_rt        REAL DEFAULT 0,
    stddev_rt      REAL DEFAULT 0,
    ttfb_avg       REAL DEFAULT 0,
    ttfb_p95       REAL DEFAULT 0,
    apdex          REAL DEFAULT 0,
    bytes_total    INTEGER DEFAULT 0,
    max_qps        REAL DEFAULT 0,
    avg_qps        REAL DEFAULT 0,
    target_rps     REAL DEFAULT 0,
    error_rate     REAL DEFAULT 0,
    concurrency    INTEGER DEFAULT 0,
    status         TEXT DEFAULT 'completed',
    config_json    TEXT,
    stages_json    TEXT,
    codes_json     TEXT,
    histogram_json TEXT,
    error_types_json TEXT,
    scenario_text  TEXT,
    summary_text   TEXT,
    -- 同一次运行产生的多份报告（多窗口 / 套件）共用一个分组号（v15）
    run_group_id   INTEGER,
    -- 响应体耗时（body = latency - ttfb）直方图（v15）
    body_histogram_json TEXT,
    -- TopN 慢请求快照，JSON 数组（v15）
    slow_requests_json  TEXT,
    -- v22：列表页汇总标记。物化后列表查询不再读取整个 config_json
    is_cluster     INTEGER DEFAULT 0,
    peak_qps       REAL DEFAULT 0,
    -- v23：用户可编辑的报告标题；为空时回退到 plan_name
    report_title   TEXT,
    start_time     INTEGER,
    end_time       INTEGER,
    created_at     INTEGER NOT NULL
);

-- 报告采样（每秒一条）
CREATE TABLE IF NOT EXISTS report_samples (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id     INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    elapsed_sec   INTEGER NOT NULL,
    concurrent    INTEGER DEFAULT 0,
    qps           REAL DEFAULT 0,
    avg_rt        REAL DEFAULT 0,
    p50_rt        REAL DEFAULT 0,
    p95_rt        REAL DEFAULT 0,
    p99_rt        REAL DEFAULT 0,
    ttfb_avg      REAL DEFAULT 0,
    -- 响应体耗时（latency - ttfb），v15
    body_avg      REAL DEFAULT 0,
    body_p95      REAL DEFAULT 0,
    bytes         INTEGER DEFAULT 0,
    success_count INTEGER DEFAULT 0,
    error_count   INTEGER DEFAULT 0,
    -- 有响应的请求数：Body / TTFB 均值权重，v16
    response_count INTEGER DEFAULT 0
);

-- 报告错误明细（最多保留前 500 条）
CREATE TABLE IF NOT EXISTS report_errors (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id       INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    elapsed_sec     INTEGER,
    error_type      TEXT,
    error_message   TEXT,
    request_url     TEXT,
    response_status INTEGER,
    response_body   TEXT,
    node            TEXT
);

-- 报告请求明细（每次请求一条，最多保留前 50000 条）
CREATE TABLE IF NOT EXISTS report_requests (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id     INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    elapsed_ms    INTEGER DEFAULT 0,
    time_ms       INTEGER DEFAULT 0,
    method        TEXT,
    url           TEXT,
    status        INTEGER DEFAULT 0,
    latency_ms    INTEGER DEFAULT 0,
    ttfb_ms       INTEGER DEFAULT 0,
    bytes         INTEGER DEFAULT 0,
    success       INTEGER DEFAULT 1,
    body          TEXT,
    params        TEXT,
    req_headers   TEXT,
    res_headers   TEXT,
    res_body      TEXT,
    error_type    TEXT,
    error_message TEXT
);

CREATE INDEX IF NOT EXISTS idx_report_requests_report ON report_requests(report_id, id);

-- 按 URL 聚合的请求统计（v23）：与是否记录请求明细无关
CREATE TABLE IF NOT EXISTS report_url_stats (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id      INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    method         TEXT    NOT NULL DEFAULT 'GET',
    url            TEXT    NOT NULL,
    status_code    INTEGER NOT NULL DEFAULT 0,
    requests       INTEGER NOT NULL DEFAULT 0,
    success_count  INTEGER NOT NULL DEFAULT 0,
    error_count    INTEGER NOT NULL DEFAULT 0,
    sum_ms         REAL    NOT NULL DEFAULT 0,
    max_ms         REAL    NOT NULL DEFAULT 0,
    max_at_ms      INTEGER,
    bytes          INTEGER NOT NULL DEFAULT 0,
    error_message  TEXT,
    max_request_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_url_stats_report
    ON report_url_stats(report_id, status_code);

-- 按接口的每秒 QPS 曲线（v24）：interface_index 对应配置快照 requests 下标
CREATE TABLE IF NOT EXISTS report_interface_samples (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id        INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    elapsed_sec      INTEGER NOT NULL,
    interface_index  INTEGER NOT NULL,
    qps              REAL    NOT NULL DEFAULT 0,
    success_count    INTEGER NOT NULL DEFAULT 0,
    error_count      INTEGER NOT NULL DEFAULT 0,
    avg_rt           REAL    NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_interface_samples_report
    ON report_interface_samples(report_id, interface_index, elapsed_sec);

-- 本机容量探测结果（v15）：分级加压测出的吞吐上限，保留最近 10 次
CREATE TABLE IF NOT EXISTS machine_capacity (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    probed_at             INTEGER NOT NULL,
    max_qps               REAL NOT NULL DEFAULT 0,
    saturation_concurrent INTEGER NOT NULL DEFAULT 0,
    cpu_peak              REAL NOT NULL DEFAULT 0,
    mem_peak              INTEGER NOT NULL DEFAULT 0,
    cores                 INTEGER NOT NULL DEFAULT 0,
    os                    TEXT NOT NULL DEFAULT '',
    reached_limit         INTEGER NOT NULL DEFAULT 0,
    samples_json          TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS idx_machine_capacity_probed ON machine_capacity(probed_at DESC);

-- 分布式压测任务（v16）：主节点视角一条任务，合并结果仍写 test_reports
CREATE TABLE IF NOT EXISTS cluster_jobs (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at           INTEGER NOT NULL,
    status               TEXT NOT NULL DEFAULT 'pairing',
    master_node          TEXT NOT NULL DEFAULT '',
    plan_id              INTEGER,
    plan_name            TEXT NOT NULL DEFAULT '',
    port                 INTEGER NOT NULL DEFAULT 17801,
    config_json          TEXT NOT NULL DEFAULT '{}',
    start_at_ms          INTEGER,
    pair_code_expires_at INTEGER,
    total_concurrent     INTEGER NOT NULL DEFAULT 0,
    report_id            INTEGER,
    incomplete           INTEGER NOT NULL DEFAULT 0,
    message              TEXT,
    finished_at          INTEGER
);
CREATE INDEX IF NOT EXISTS idx_cluster_jobs_created ON cluster_jobs(created_at DESC);

-- 集群节点（v16）：每个任务下每个从节点一条，主节点自身也记一条 role=master
CREATE TABLE IF NOT EXISTS cluster_workers (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id               INTEGER NOT NULL REFERENCES cluster_jobs(id) ON DELETE CASCADE,
    node_name            TEXT NOT NULL,
    addr                 TEXT NOT NULL DEFAULT '',
    role                 TEXT NOT NULL DEFAULT 'slave',
    device_id            TEXT,
    facts_json           TEXT,
    transport            TEXT NOT NULL DEFAULT 'lan',
    relay_id             TEXT,
    weight               REAL NOT NULL DEFAULT 1,
    concurrent           INTEGER NOT NULL DEFAULT 0,
    status               TEXT NOT NULL DEFAULT 'pairing',
    qps                  REAL NOT NULL DEFAULT 0,
    cpu                  REAL NOT NULL DEFAULT 0,
    mem                  INTEGER NOT NULL DEFAULT 0,
    clock_offset_ms      REAL NOT NULL DEFAULT 0,
    clock_uncertainty_ms REAL NOT NULL DEFAULT 0,
    dropped_samples      INTEGER NOT NULL DEFAULT 0,
    joined_at            INTEGER NOT NULL,
    last_seen_at         INTEGER,
    error                TEXT,
    UNIQUE(job_id, node_name)
);
CREATE INDEX IF NOT EXISTS idx_cluster_workers_job ON cluster_workers(job_id, id);

-- 请求历史（本地，最多保留最近 100000 条）
CREATE TABLE IF NOT EXISTS request_history (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id   INTEGER,
    request_name TEXT,
    method       TEXT,
    url          TEXT,
    status_code  INTEGER,
    duration_ms  INTEGER,
    created_at   INTEGER NOT NULL
);

-- 单接口运行记录（每次发送的完整快照，最多保留最近 200 条/接口）
CREATE TABLE IF NOT EXISTS request_runs (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id        INTEGER NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
    method            TEXT NOT NULL,
    url               TEXT NOT NULL,
    headers           TEXT,
    params            TEXT,
    body_type         TEXT DEFAULT 'none',
    body              TEXT,
    response_status   INTEGER DEFAULT 0,
    response_status_text TEXT,
    response_headers  TEXT,
    response_body     TEXT,
    request_body_size INTEGER NOT NULL DEFAULT 0,
    response_body_size INTEGER NOT NULL DEFAULT 0,
    request_body_truncated INTEGER NOT NULL DEFAULT 0,
    response_body_truncated INTEGER NOT NULL DEFAULT 0,
    duration_ms       INTEGER DEFAULT 0,
    size_bytes        INTEGER DEFAULT 0,
    error             TEXT,
    created_at        INTEGER NOT NULL
);

-- 请求版本历史（每次保存追加一条快照；保留 50 条 / 180 天，见 commands/revision.rs）
CREATE TABLE IF NOT EXISTS request_revisions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    request_id    INTEGER NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
    revision      INTEGER NOT NULL,
    snapshot_json TEXT NOT NULL,
    source        TEXT NOT NULL DEFAULT 'save',
    truncated     INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    trace_id      TEXT
);

-- 契约快照（项目级 OpenAPI 基线；按节点中的实体树生成 schema）
CREATE TABLE IF NOT EXISTS contract_snapshots (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id    INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    label         TEXT NOT NULL DEFAULT '',
    spec_json     TEXT NOT NULL,
    request_count INTEGER NOT NULL DEFAULT 0,
    source        TEXT NOT NULL DEFAULT 'project',
    digest        TEXT NOT NULL DEFAULT '',
    created_at    INTEGER NOT NULL
);

-- 测试套件（v1.0.8 自动化测试场景）
CREATE TABLE IF NOT EXISTS test_suites (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id      INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    description     TEXT,
    env_id          INTEGER REFERENCES environments(id) ON DELETE SET NULL,
    tags            TEXT,
    python_path     TEXT,
    config_json     TEXT,
    setup_script    TEXT,
    teardown_script TEXT,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL DEFAULT 0
);

-- 测试用例（request / python / stress）
CREATE TABLE IF NOT EXISTS test_cases (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    suite_id            INTEGER NOT NULL REFERENCES test_suites(id) ON DELETE CASCADE,
    name                TEXT NOT NULL,
    kind                TEXT NOT NULL DEFAULT 'request',
    request_id          INTEGER REFERENCES requests(id) ON DELETE SET NULL,
    plan_id             INTEGER REFERENCES test_plans(id) ON DELETE SET NULL,
    dataset_id          INTEGER REFERENCES test_datasets(id) ON DELETE SET NULL,
    depends_on          TEXT,
    sort_order          INTEGER DEFAULT 0,
    enabled             INTEGER DEFAULT 1,
    timeout_ms          INTEGER DEFAULT 30000,
    retries             INTEGER DEFAULT 0,
    retry_on_failure    INTEGER DEFAULT 0,
    continue_on_failure INTEGER DEFAULT 0,
    tags                TEXT,
    variables_json      TEXT,
    assertions_json     TEXT,
    pre_script          TEXT,
    post_script         TEXT,
    main_script         TEXT,
    stress_json         TEXT,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL DEFAULT 0
);

-- 数据集（CSV / JSON，path 相对 data_dir，内联时 content 优先）
CREATE TABLE IF NOT EXISTS test_datasets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    suite_id    INTEGER NOT NULL REFERENCES test_suites(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    format      TEXT NOT NULL DEFAULT 'csv',
    path        TEXT,
    content     TEXT,
    row_count   INTEGER DEFAULT 0,
    sha256      TEXT,
    created_at  INTEGER NOT NULL
);

-- 套件运行
CREATE TABLE IF NOT EXISTS test_runs (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    suite_id       INTEGER NOT NULL REFERENCES test_suites(id) ON DELETE CASCADE,
    env_id         INTEGER,
    env_name       TEXT,
    trigger        TEXT NOT NULL DEFAULT 'ui',
    status         TEXT NOT NULL DEFAULT 'queued',
    total          INTEGER DEFAULT 0,
    passed         INTEGER DEFAULT 0,
    failed         INTEGER DEFAULT 0,
    skipped        INTEGER DEFAULT 0,
    errored        INTEGER DEFAULT 0,
    duration_ms    INTEGER DEFAULT 0,
    config_json    TEXT,
    summary_json   TEXT,
    app_version    TEXT,
    python_version TEXT,
    report_dir     TEXT,
    started_at     INTEGER,
    finished_at    INTEGER,
    created_at     INTEGER NOT NULL
);

-- 运行内用例结果
CREATE TABLE IF NOT EXISTS test_run_cases (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id              INTEGER NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    case_id             INTEGER,
    name                TEXT NOT NULL,
    kind                TEXT NOT NULL,
    status              TEXT NOT NULL,
    attempts            INTEGER DEFAULT 1,
    duration_ms         INTEGER DEFAULT 0,
    http_duration_ms    INTEGER DEFAULT 0,
    python_duration_ms  INTEGER DEFAULT 0,
    request_snapshot    TEXT,
    response_snapshot   TEXT,
    assertions_total    INTEGER DEFAULT 0,
    assertions_failed   INTEGER DEFAULT 0,
    error               TEXT,
    logs                TEXT,
    python_version      TEXT,
    script_hash         TEXT,
    report_id           INTEGER,
    started_at          INTEGER,
    finished_at         INTEGER
);

-- 断言明细
CREATE TABLE IF NOT EXISTS test_run_assertions (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    run_case_id  INTEGER NOT NULL REFERENCES test_run_cases(id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    passed       INTEGER NOT NULL,
    message      TEXT,
    duration_ms  INTEGER DEFAULT 0
);

-- 附件与产物（报告 / 日志 / 脚本输出文件）
CREATE TABLE IF NOT EXISTS test_artifacts (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id       INTEGER NOT NULL REFERENCES test_runs(id) ON DELETE CASCADE,
    run_case_id  INTEGER REFERENCES test_run_cases(id) ON DELETE CASCADE,
    kind         TEXT NOT NULL,
    name         TEXT NOT NULL,
    path         TEXT NOT NULL,
    size_bytes   INTEGER DEFAULT 0,
    created_at   INTEGER NOT NULL
);

-- 工具箱 · 记事本
CREATE TABLE IF NOT EXISTS notes (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id      INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    ref_type        TEXT NOT NULL DEFAULT '',
    ref_id          INTEGER,
    title           TEXT NOT NULL DEFAULT '',
    content         TEXT NOT NULL DEFAULT '',
    kind            TEXT NOT NULL DEFAULT 'todo',
    status          TEXT NOT NULL DEFAULT 'open',
    priority        INTEGER NOT NULL DEFAULT 1,
    tags            TEXT NOT NULL DEFAULT '',
    due_at          INTEGER,
    remind_at       INTEGER,
    remind_lead_min INTEGER NOT NULL DEFAULT 0,
    remind_repeat   TEXT NOT NULL DEFAULT 'none',
    snooze_until    INTEGER,
    notified_at     INTEGER,
    pinned          INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    done_at         INTEGER,
    deleted_at      INTEGER,
    deleted_from_status TEXT
);

-- 记事本图片：按内容去重，多条待办通过关联表共享
CREATE TABLE IF NOT EXISTS note_files (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    sha256     TEXT NOT NULL,
    file_name  TEXT NOT NULL DEFAULT '',
    mime       TEXT NOT NULL,
    size       INTEGER NOT NULL,
    data       BLOB NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS note_file_links (
    note_id    INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    file_id    INTEGER NOT NULL REFERENCES note_files(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (note_id, file_id)
);

-- AI Provider（api_key_enc 为 AES-GCM 密文，见 commands/ai.rs）
CREATE TABLE IF NOT EXISTS ai_providers (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT NOT NULL,
    kind          TEXT NOT NULL DEFAULT 'openai',
    base_url      TEXT NOT NULL,
    model         TEXT NOT NULL,
    api_key_enc   TEXT,
    extra_headers TEXT,
    temperature   REAL DEFAULT 0.3,
    max_tokens    INTEGER DEFAULT 0,
    timeout_secs  INTEGER DEFAULT 300,
    is_default    INTEGER DEFAULT 0,
    enabled       INTEGER DEFAULT 1,
    supports_vision INTEGER NOT NULL DEFAULT 0,
    -- 上下文窗口覆盖（token）；0 = 前端按模型名自动识别
    context_window INTEGER NOT NULL DEFAULT 0,
    -- 原生 function calling：-1 自动（按协议默认）、0 关闭、1 开启（AI-04）
    native_tools  INTEGER NOT NULL DEFAULT -1,
    -- 单价覆盖（每百万 token）；0 = 使用内置价格表（AI-06）
    input_price   REAL NOT NULL DEFAULT 0,
    output_price  REAL NOT NULL DEFAULT 0,
    -- 计价币种：USD（默认）/ CNY
    currency      TEXT NOT NULL DEFAULT 'USD',
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

-- AI 会话
CREATE TABLE IF NOT EXISTS ai_conversations (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    provider_id  INTEGER,
    scene        TEXT,
    prompt       TEXT,
    response     TEXT,
    token_input  INTEGER DEFAULT 0,
    token_output INTEGER DEFAULT 0,
    created_at   INTEGER NOT NULL
);

-- AI 会话（一次对话 = 一条会话，消息按 id 顺序追加）
CREATE TABLE IF NOT EXISTS ai_sessions (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    title         TEXT NOT NULL,
    provider_id   INTEGER,
    pinned        INTEGER NOT NULL DEFAULT 0,
    summary       TEXT,
    summary_until INTEGER DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS ai_messages (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL,
    role       TEXT NOT NULL,
    content    TEXT NOT NULL,
    reasoning  TEXT,
    token_count INTEGER DEFAULT 0,
    created_at INTEGER NOT NULL
);

-- AI 工具调用流水（每次执行单独记录，供用户在界面上回看）
CREATE TABLE IF NOT EXISTS ai_tool_logs (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id    INTEGER,
    tool          TEXT NOT NULL,
    args          TEXT,
    ok            INTEGER NOT NULL DEFAULT 1,
    duration_ms   INTEGER NOT NULL DEFAULT 0,
    result_preview TEXT,
    round         INTEGER DEFAULT 0,
    trace_id      TEXT,
    timeout       INTEGER DEFAULT 0,
    created_at    INTEGER NOT NULL
);

-- AI 模型调用用量（每次对话一行，用于 token / 成功率统计）
CREATE TABLE IF NOT EXISTS ai_usage_logs (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    provider_id       INTEGER,
    provider_name     TEXT,
    model             TEXT,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    ok                INTEGER NOT NULL DEFAULT 1,
    latency_ms        INTEGER NOT NULL DEFAULT 0,
    error             TEXT,
    request_preview   TEXT,
    created_at        INTEGER NOT NULL
);

-- 本机 Cookie（响应 Set-Cookie 自动写入，发送请求时按域自动携带）
CREATE TABLE IF NOT EXISTS cookies (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    domain     TEXT NOT NULL,
    path       TEXT NOT NULL DEFAULT '/',
    name       TEXT NOT NULL,
    value      TEXT NOT NULL,
    secure     INTEGER DEFAULT 0,
    http_only  INTEGER DEFAULT 0,
    expires_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(domain, path, name)
);

-- 索引
CREATE INDEX IF NOT EXISTS idx_collections_project ON collections(project_id, parent_id);
CREATE INDEX IF NOT EXISTS idx_requests_collection ON requests(collection_id);
CREATE INDEX IF NOT EXISTS idx_env_variables_env ON env_variables(env_id);
CREATE INDEX IF NOT EXISTS idx_samples_report ON report_samples(report_id, elapsed_sec);

-- 集群节点级每秒采样（v19）：支持跨报告按节点查询曲线
CREATE TABLE IF NOT EXISTS cluster_report_samples (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    report_id     INTEGER NOT NULL REFERENCES test_reports(id) ON DELETE CASCADE,
    node          TEXT    NOT NULL,
    role          TEXT    NOT NULL DEFAULT 'slave',
    elapsed_sec   INTEGER NOT NULL,
    concurrent    INTEGER DEFAULT 0,
    qps           REAL    DEFAULT 0,
    p95_rt        REAL    DEFAULT 0,
    error_count   INTEGER DEFAULT 0,
    cpu           REAL    DEFAULT 0,
    host_cpu_percent REAL DEFAULT 0,
    mem_mb        INTEGER DEFAULT 0,
    net_rx_kbps   REAL    DEFAULT 0,
    net_tx_kbps   REAL    DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_cluster_samples_report
    ON cluster_report_samples(report_id, node, elapsed_sec);
CREATE INDEX IF NOT EXISTS idx_cluster_samples_node
    ON cluster_report_samples(node, elapsed_sec);

-- 从节点配对 / 执行历史（v21）：从机视角记录连过哪些主节点、跑过哪些任务
CREATE TABLE IF NOT EXISTS cluster_slave_history (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at        INTEGER NOT NULL,
    master_addr       TEXT NOT NULL DEFAULT '',
    master_node       TEXT NOT NULL DEFAULT '',
    master_job_id     INTEGER,
    node_name         TEXT NOT NULL DEFAULT '',
    plan_name         TEXT NOT NULL DEFAULT '',
    join_mode         TEXT NOT NULL DEFAULT 'code',
    concurrent        INTEGER NOT NULL DEFAULT 0,
    total_concurrent  INTEGER NOT NULL DEFAULT 0,
    status            TEXT NOT NULL DEFAULT 'connecting',
    qps_avg           REAL NOT NULL DEFAULT 0,
    cpu_peak          REAL NOT NULL DEFAULT 0,
    mem_peak_mb       INTEGER NOT NULL DEFAULT 0,
    host_cpu_peak     REAL NOT NULL DEFAULT 0,
    net_peak_kbps     REAL NOT NULL DEFAULT 0,
    started_at        INTEGER,
    ended_at          INTEGER,
    message           TEXT
);
CREATE INDEX IF NOT EXISTS idx_cluster_slave_history_created
    ON cluster_slave_history(created_at DESC);

CREATE INDEX IF NOT EXISTS idx_errors_report ON report_errors(report_id);
CREATE INDEX IF NOT EXISTS idx_history_created ON request_history(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_runs_request ON request_runs(request_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_reports_created ON test_reports(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_cookies_domain ON cookies(domain);
CREATE INDEX IF NOT EXISTS idx_ai_messages_session ON ai_messages(session_id, id);
CREATE INDEX IF NOT EXISTS idx_ai_tool_logs_session ON ai_tool_logs(session_id, id);
CREATE INDEX IF NOT EXISTS idx_ai_usage_provider ON ai_usage_logs(provider_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_test_cases_suite ON test_cases(suite_id, sort_order);
CREATE INDEX IF NOT EXISTS idx_suites_project ON test_suites(project_id);
CREATE INDEX IF NOT EXISTS idx_datasets_suite ON test_datasets(suite_id);
CREATE INDEX IF NOT EXISTS idx_runs_suite ON test_runs(suite_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_run_cases_run ON test_run_cases(run_id, id);
CREATE INDEX IF NOT EXISTS idx_run_assertions_case ON test_run_assertions(run_case_id, id);
CREATE INDEX IF NOT EXISTS idx_artifacts_run ON test_artifacts(run_id);
CREATE INDEX IF NOT EXISTS idx_notes_due ON notes(status, remind_at);
CREATE INDEX IF NOT EXISTS idx_notes_ref ON notes(ref_type, ref_id);
CREATE INDEX IF NOT EXISTS idx_notes_project ON notes(project_id, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_notes_status_due ON notes(status, due_at);
CREATE INDEX IF NOT EXISTS idx_revisions_request ON request_revisions(request_id, revision DESC);
CREATE UNIQUE INDEX IF NOT EXISTS idx_revisions_request_rev ON request_revisions(request_id, revision);
-- 老库 trace_id 列由 COLUMN_MIGRATIONS 补齐，索引放在 migrate() 中创建

CREATE INDEX IF NOT EXISTS idx_contract_snapshots_project ON contract_snapshots(project_id, id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS idx_note_files_sha ON note_files(sha256);
CREATE INDEX IF NOT EXISTS idx_note_file_links_file ON note_file_links(file_id);
-- idx_plans_project 依赖 updated_at 列，老库需先补列，因此放在 migrate() 中创建

-- 审计日志（P-07 / AI-01）：只追加，默认保留 90 天
CREATE TABLE IF NOT EXISTS audit_logs (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at INTEGER NOT NULL,
    action     TEXT NOT NULL,
    target     TEXT,
    result     TEXT NOT NULL DEFAULT 'ok',
    detail     TEXT,
    trace_id   TEXT,
    actor      TEXT NOT NULL DEFAULT 'local'
);
CREATE INDEX IF NOT EXISTS idx_audit_action ON audit_logs(action, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_audit_trace ON audit_logs(trace_id);

-- Mock 路由（G-04）：随项目删除；body_type = 'auto' 时回放运行记录 / 实体骨架
CREATE TABLE IF NOT EXISTS mock_routes (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    request_id  INTEGER REFERENCES requests(id) ON DELETE CASCADE,
    name        TEXT    NOT NULL,
    method      TEXT    NOT NULL,
    path        TEXT    NOT NULL,
    status_code INTEGER NOT NULL DEFAULT 200,
    headers_json TEXT   NOT NULL DEFAULT '[]',
    body_type   TEXT    NOT NULL DEFAULT 'auto',
    body        TEXT    NOT NULL DEFAULT '',
    delay_ms    INTEGER NOT NULL DEFAULT 0,
    enabled     INTEGER NOT NULL DEFAULT 1,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_mock_project ON mock_routes(project_id, enabled);

-- 异地备份目标（G-06）：口令不落库，WebDAV 密码复用 secrets 模块加密
CREATE TABLE IF NOT EXISTS backup_targets (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT    NOT NULL,
    kind          TEXT    NOT NULL,
    url           TEXT    NOT NULL DEFAULT '',
    username      TEXT    NOT NULL DEFAULT '',
    password_enc  TEXT    NOT NULL DEFAULT '',
    dir           TEXT    NOT NULL DEFAULT '',
    enabled       INTEGER NOT NULL DEFAULT 1,
    last_run_at   INTEGER,
    last_status   TEXT,
    created_at    INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_backup_target_name ON backup_targets(name);

-- OpenAPI URL 来源（G-07）：保存拉取地址以便后续刷新
CREATE TABLE IF NOT EXISTS openapi_sources (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id   INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    url          TEXT    NOT NULL,
    headers_json TEXT    NOT NULL DEFAULT '[]',
    updated_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_openapi_sources_project ON openapi_sources(project_id, id DESC);

-- GraphQL introspection 结果（G-10）：敏感 Header 不入库，只保存 schema 原文
CREATE TABLE IF NOT EXISTS graphql_schemas (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id  INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    endpoint    TEXT    NOT NULL,
    schema_json TEXT    NOT NULL,
    fetched_at  INTEGER NOT NULL,
    UNIQUE(project_id, endpoint)
);
CREATE INDEX IF NOT EXISTS idx_graphql_schemas_project ON graphql_schemas(project_id, fetched_at DESC);

-- 参数 / Token 池（v1.1.2 W6）：批量导入、按 VU 粘性、逐请求轮换
CREATE TABLE IF NOT EXISTS data_pools (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    kind        TEXT    NOT NULL DEFAULT 'parameter',
    sensitive   INTEGER NOT NULL DEFAULT 0,
    description TEXT    NOT NULL DEFAULT '',
    -- Token 刷新（v19）：none / http，配置以 JSON 存放，运行期按池单飞刷新
    refresh_mode TEXT   NOT NULL DEFAULT 'none',
    refresh_json TEXT   NOT NULL DEFAULT '{}',
    -- 自定义列（v20）：按顺序保存列名数组，如 ["phone","password","token"]
    columns_json TEXT   NOT NULL DEFAULT '[]',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_data_pools_name ON data_pools(name);

CREATE TABLE IF NOT EXISTS data_pool_items (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    pool_id       INTEGER NOT NULL REFERENCES data_pools(id) ON DELETE CASCADE,
    value         TEXT    NOT NULL,
    account       TEXT,
    weight        REAL    NOT NULL DEFAULT 1,
    enabled       INTEGER NOT NULL DEFAULT 1,
    created_at    INTEGER NOT NULL,
    -- 健康度相关（v18）：过期时间、冷却截止、连续失败次数、最近使用时间
    expires_at    INTEGER NOT NULL DEFAULT 0,
    cooldown_until INTEGER NOT NULL DEFAULT 0,
    fail_count    INTEGER NOT NULL DEFAULT 0,
    last_used_at  INTEGER NOT NULL DEFAULT 0,
    -- 整行数据（v20）：{"phone":"...","password":"..."}；value/account 为兼容镜像
    data_json     TEXT    NOT NULL DEFAULT '{}'
);
CREATE INDEX IF NOT EXISTS idx_data_pool_items_pool ON data_pool_items(pool_id, id);

-- v26：公网调度审计、信任 relay 与任务 journal
CREATE TABLE IF NOT EXISTS cluster_audit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         INTEGER NOT NULL,
    job_id     INTEGER,
    node_id    TEXT,
    device_id  TEXT,
    kind       TEXT NOT NULL,
    detail     TEXT
);
CREATE INDEX IF NOT EXISTS idx_cluster_audit_job ON cluster_audit(job_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_cluster_audit_at ON cluster_audit(at DESC);

CREATE TABLE IF NOT EXISTS cluster_trusted_relays (
    url          TEXT PRIMARY KEY,
    relay_id     TEXT,
    fingerprint  TEXT NOT NULL,
    org_id       TEXT,
    trusted_at   INTEGER NOT NULL,
    last_seen_at INTEGER
);

CREATE TABLE IF NOT EXISTS cluster_job_journal (
    job_id     INTEGER PRIMARY KEY,
    status     TEXT NOT NULL,
    relay_id   TEXT,
    started_at INTEGER,
    updated_at INTEGER NOT NULL,
    nodes_json TEXT NOT NULL DEFAULT '[]'
);
