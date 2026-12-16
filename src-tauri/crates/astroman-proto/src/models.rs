use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub color: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionNode {
    pub id: i64,
    pub project_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub sort_order: i64,
    pub children: Vec<CollectionNode>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSummary {
    pub id: i64,
    pub collection_id: i64,
    pub name: String,
    pub method: String,
    pub url: String,
    pub sort_order: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSearchHit {
    pub id: i64,
    pub collection_id: i64,
    pub collection_name: String,
    pub name: String,
    pub method: String,
    pub url: String,
    pub updated_at: i64,
}

fn default_true() -> bool {
    true
}

fn default_method() -> String {
    "GET".to_string()
}

fn default_body_type() -> String {
    "none".to_string()
}

fn default_protocol() -> String {
    "http".to_string()
}

fn default_timeout() -> u64 {
    30_000
}

fn default_connect_timeout() -> u64 {
    10_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyValueItem {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 认证配置（Bearer / Basic / API Key），随请求保存
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RequestAuth {
    /// none / bearer / basic / apikey / oauth2
    pub kind: String,
    pub token: String,
    pub username: String,
    pub password: String,
    pub key: String,
    pub value: String,
    /// header / query
    pub add_to: String,
    /// OAuth2 Client Credentials
    #[serde(default)]
    pub token_url: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub client_secret: String,
    #[serde(default)]
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpRequestDetail {
    #[serde(default)]
    pub id: Option<i64>,
    pub collection_id: i64,
    pub name: String,
    #[serde(default = "default_method")]
    pub method: String,
    /// 请求类型：http | graphql | sse | websocket（与发送时的 HTTP 版本无关）
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub params: Vec<KeyValueItem>,
    #[serde(default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub body: String,
    /// 各 Body 类型的草稿（JSON：{"json":"...","form":"...","raw":"..."}）
    #[serde(default)]
    pub body_meta: String,
    #[serde(default)]
    pub pre_script: String,
    #[serde(default)]
    pub post_script: String,
    #[serde(default)]
    pub assertions: String,
    #[serde(default)]
    pub auth: RequestAuth,
    /// 请求实体（字段结构 JSON）；None 表示本次保存不修改该列
    #[serde(default)]
    pub request_entity: Option<String>,
    /// 返回实体（字段结构 JSON）；None 表示本次保存不修改该列
    #[serde(default)]
    pub response_entity: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendRequestPayload {
    #[serde(default)]
    pub request_id: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub params: Vec<KeyValueItem>,
    #[serde(default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub env_id: Option<i64>,
    #[serde(default)]
    pub insecure: bool,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// 认证配置，为空表示不使用
    #[serde(default)]
    pub auth: Option<RequestAuth>,
    /// 是否自动携带本机 Cookie，默认开启
    #[serde(default)]
    pub cookie_enabled: Option<bool>,
    /// 执行来源：manual（默认）/ batch / suite / cli
    #[serde(default)]
    pub origin: Option<String>,
    /// 前端生成的请求标识，用于「停止」按钮定位在途请求
    #[serde(default)]
    pub request_key: Option<String>,
    /// 协议偏好：auto（默认）/ http1 / http2
    #[serde(default)]
    pub protocol: Option<String>,
    /// 是否跟随重定向；为空时沿用默认（跟随）
    #[serde(default)]
    pub follow_redirects: Option<bool>,
    /// 按请求覆盖连接超时
    #[serde(default)]
    pub connect_timeout_ms: Option<u64>,
    /// 重试配置
    #[serde(default)]
    pub retry: Option<RetryConfig>,
}

/// 幂等重试配置（4.6）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryConfig {
    #[serde(default)]
    pub enabled: bool,
    /// 最多尝试次数（含首次），上限 4
    #[serde(default = "default_retry_attempts")]
    pub max_attempts: u32,
    /// 允许对非幂等方法重试（默认关闭）
    #[serde(default)]
    pub allow_non_idempotent: bool,
}

fn default_retry_attempts() -> u32 {
    3
}

/// multipart/form-data 的表单字段
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FormField {
    pub key: String,
    pub value: String,
    pub enabled: bool,
    /// text / file
    pub kind: String,
}

/// 本机保存的 Cookie
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieItem {
    pub id: i64,
    pub domain: String,
    pub path: String,
    pub name: String,
    pub value: String,
    pub secure: bool,
    pub http_only: bool,
    pub expires_at: Option<i64>,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpResult {
    pub status: u16,
    pub status_text: String,
    pub duration_ms: u64,
    /// 解压后的正文长度（与 `body_bytes` 保持一致）
    pub size_bytes: usize,
    pub headers: HashMap<String, String>,
    pub body: String,
    pub truncated: bool,
    pub error: Option<String>,
    /// text | json | binary | stream（二进制与超大响应落盘）
    #[serde(default)]
    pub body_kind: String,
    /// 落盘后的相对路径（相对数据目录），前端用 `response_file_path` 换成绝对路径
    #[serde(default)]
    pub body_file: Option<String>,
    /// 正文实际字节数（解压后）
    #[serde(default)]
    pub body_bytes: u64,
    /// 压缩态字节数（来自 Content-Length；gzip/br 时与 body_bytes 不同）
    #[serde(default)]
    pub raw_bytes: u64,
    /// 小片段 Base64（图片 / PDF 首页），供 `asset:` 不可用时兜底
    #[serde(default)]
    pub preview_base64: Option<String>,
    /// 耗时分解
    #[serde(default)]
    pub timings: Option<RequestTimings>,
    /// 实际协商到的协议：HTTP/1.1 / HTTP/2
    #[serde(default)]
    pub http_version: String,
    /// 手工跟随的重定向链
    #[serde(default)]
    pub redirects: Vec<RedirectHop>,
    /// 重试记录（含被放弃的尝试）
    #[serde(default)]
    pub retries: Vec<RetryAttempt>,
    /// 因 HTTP/2 被剔除的请求头
    #[serde(default)]
    pub ignored_headers: Vec<String>,
    /// 用户主动取消
    #[serde(default)]
    pub cancelled: bool,
}

/// 耗时分解（口径见技术方案 4.5）
///
/// `connectMs` 只统计「新建 TCP（含 TLS）」；复用连接时为 0 且 `reusedConnection = true`，
/// 不代表「连接极快」。代理场景下不含代理握手，UI 必须标注。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestTimings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_ms: Option<f64>,
    pub connect_ms: f64,
    pub ttfb_ms: f64,
    pub download_ms: f64,
    pub total_ms: f64,
    pub reused_connection: bool,
    pub proxy: bool,
}

/// 重定向链上的一跳
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedirectHop {
    pub status: u16,
    pub location: String,
    pub host: String,
    pub duration_ms: f64,
}

/// 一次重试尝试
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryAttempt {
    pub attempt: u32,
    pub status: u16,
    pub delay_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Environment {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub is_active: bool,
    #[serde(default)]
    pub script: String,
    /// 生产环境：AI 无论哪种权限模式都强制确认（AI-01）
    #[serde(default)]
    pub is_prod: bool,
    pub variables: Vec<EnvVariable>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvVariable {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub key: String,
    /// 敏感值只返回掩码；`has_value` 表示库里确实有值（用于提示「已设置」）
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub is_secret: bool,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub has_value: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: i64,
    pub request_id: Option<i64>,
    pub project_id: Option<i64>,
    pub request_name: Option<String>,
    pub method: String,
    pub url: String,
    pub status_code: Option<i64>,
    pub duration_ms: Option<i64>,
    /// 执行来源：manual / batch / suite / cli
    pub origin: String,
    pub created_at: i64,
    /// 耗时分解（JSON 字符串，前端解析后画瀑布）
    #[serde(default)]
    pub timings_json: Option<String>,
    /// text | json | binary | stream
    #[serde(default)]
    pub body_kind: Option<String>,
    /// 响应文件相对路径（二进制或超大响应）
    #[serde(default)]
    pub body_file: Option<String>,
}

/// 请求历史统计（用于清理前预览数据规模）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryStats {
    pub total: i64,
    pub oldest_at: Option<i64>,
    pub newest_at: Option<i64>,
    pub runs_total: i64,
}

/// 历史数据清理结果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub history: u32,
    pub runs: u32,
    /// 压缩后实际释放的字节（主库 + WAL）
    pub freed_bytes: u64,
    /// 压缩失败原因；数据删除已提交，不影响删除结果
    pub compact_error: Option<String>,
}

/// 删除报告 / 明细后的空间回收结果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReclaimResult {
    /// 删除的行数
    pub removed: u64,
    /// 压缩后实际释放的字节（主库 + WAL）
    pub freed_bytes: u64,
    /// 压缩失败原因；数据删除已提交，不影响删除结果
    pub compact_error: Option<String>,
}

/// 运行记录列表摘要：只带 2KB 预览与体积信息。
///
/// 列表一次最多返回 200 条，如果每条都带完整请求 / 响应正文，IPC 会卡住界面。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestRunSummary {
    pub id: i64,
    pub request_id: i64,
    pub method: String,
    pub url: String,
    pub body_type: String,
    pub response_status: i64,
    pub response_status_text: String,
    pub duration_ms: i64,
    pub size_bytes: i64,
    pub error: Option<String>,
    pub origin: String,
    pub created_at: i64,
    pub request_body_size: i64,
    pub response_body_size: i64,
    pub request_body_truncated: bool,
    pub response_body_truncated: bool,
    pub request_body_preview: String,
    pub response_body_preview: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestRun {
    pub id: i64,
    pub request_id: i64,
    pub method: String,
    pub url: String,
    pub headers: Vec<KeyValueItem>,
    pub params: Vec<KeyValueItem>,
    pub body_type: String,
    pub body: String,
    pub response_status: i64,
    pub response_status_text: String,
    pub response_headers: HashMap<String, String>,
    pub response_body: String,
    pub duration_ms: i64,
    pub size_bytes: i64,
    pub error: Option<String>,
    /// 执行来源：manual / batch / suite / cli
    pub origin: String,
    pub created_at: i64,
    /// 原始请求 / 响应体大小（不是入库截断后的长度）
    pub request_body_size: i64,
    pub response_body_size: i64,
    /// 入库时是否因超过 256KB 被截断
    pub request_body_truncated: bool,
    pub response_body_truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub data_dir: String,
    pub db_path: String,
    /// WebView2 / WebKit 版本（诊断与兼容性排查用）
    pub webview_version: Option<String>,
    /// 数据目录风险提示（同步盘 / 网络共享 / 剩余空间 / FAT32）
    pub data_dir_risks: Vec<String>,
}

/// 工作台总览统计
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStats {
    pub project_count: i64,
    pub collection_count: i64,
    pub request_count: i64,
    pub environment_count: i64,
    pub history_count: i64,
    pub report_count: i64,
    pub report_request_total: i64,
    pub report_success_total: i64,
    pub recent_history: i64,
    pub recent_reports: i64,
}

/// 数据大屏：按日请求趋势
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyPoint {
    pub date: String,
    pub total: i64,
    pub success: i64,
    pub avg_rt: f64,
}

/// 数据大屏：状态码分组
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeBucket {
    pub label: String,
    pub count: i64,
}

/// 数据大屏：调用最频繁的接口
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopRequest {
    pub name: String,
    pub method: String,
    pub url: String,
    pub count: i64,
    pub avg_rt: f64,
    pub success_rate: f64,
}

/// 数据大屏：最近压测报告走势
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportPoint {
    pub id: i64,
    pub name: String,
    pub p95_rt: f64,
    pub error_rate: f64,
    pub total_requests: i64,
    pub created_at: i64,
}

/// 数据大屏：按小时请求量
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HourPoint {
    pub hour: i64,
    pub count: i64,
}

/// 数据大屏：项目维度的调用量
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPoint {
    pub name: String,
    pub count: i64,
    pub avg_rt: f64,
    pub success_rate: f64,
}

/// 数据大屏聚合结果
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardMetrics {
    pub days: Vec<DailyPoint>,
    pub code_buckets: Vec<CodeBucket>,
    pub top_requests: Vec<TopRequest>,
    pub report_points: Vec<ReportPoint>,
    pub method_buckets: Vec<CodeBucket>,
    pub hour_buckets: Vec<HourPoint>,
    pub latency_buckets: Vec<CodeBucket>,
    pub top_projects: Vec<ProjectPoint>,
}

fn default_concurrent() -> u32 {
    10
}

fn default_duration() -> u32 {
    60
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressStage {
    pub concurrent: u32,
    #[serde(default = "default_duration")]
    pub duration_sec: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SlaTargets {
    #[serde(default)]
    pub p95_ms: Option<f64>,
    #[serde(default)]
    pub p99_ms: Option<f64>,
    #[serde(default)]
    pub error_rate: Option<f64>,
    #[serde(default)]
    pub min_rps: Option<f64>,
}

/// 逐请求明细的采集策略
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordDetailMode {
    /// 每请求都记录明细
    Full,
    /// 按比例采样记录
    Sample,
    /// 完全不记录明细（同时关闭响应体读取）
    Off,
    /// 由引擎按预估/实测 QPS 自动定档，只降不升
    #[default]
    Auto,
}

impl RecordDetailMode {
    pub fn label(&self) -> &'static str {
        match self {
            RecordDetailMode::Full => "full",
            RecordDetailMode::Sample => "sample",
            RecordDetailMode::Off => "off",
            RecordDetailMode::Auto => "auto",
        }
    }
}

/// 采集模式预设（v1.1.1）：把已有自动降档能力显式化
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CapturePreset {
    /// 容量优先：明细按 QPS 自动降档，保证压测本身稳定
    Capacity,
    /// 定位优先：默认全量明细 + TopN 慢请求
    Locate,
    /// 沿用 `recordDetail` 的显式设置
    #[default]
    Auto,
}

impl CapturePreset {
    pub fn label(&self) -> &'static str {
        match self {
            CapturePreset::Capacity => "capacity",
            CapturePreset::Locate => "locate",
            CapturePreset::Auto => "auto",
        }
    }
}

/// 多接口压测中的单个接口定义
///
/// 同一轮压测里每个接口保留自己的 method / headers / params / body / auth，
/// 但共享计划级的 Token 池与参数池（`StressConfig.pool_bindings`）。
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressRequestDef {
    #[serde(default)]
    pub request_id: Option<i64>,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_method")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub params: Vec<KeyValueItem>,
    #[serde(default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub body: Option<String>,
    /// 认证配置，与手工请求一致
    #[serde(default)]
    pub auth: Option<RequestAuth>,
    /// 流量权重：按占比分配请求数，缺省或全部为 0 时平均分配
    #[serde(default)]
    pub weight: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressConfig {
    #[serde(default)]
    pub request_id: Option<i64>,
    /// 多接口压测：非空时按权重在接口间分发请求，共享下方池绑定
    #[serde(default)]
    pub requests: Vec<StressRequestDef>,
    /// 所属项目：环境变量回退与计划保存用
    #[serde(default)]
    pub project_id: Option<i64>,
    /// 来源计划：写入报告，便于按计划聚合
    #[serde(default)]
    pub plan_id: Option<i64>,
    /// 同批多计划报告分组号（1.3.3）：可选，缺省不归组
    #[serde(default)]
    pub run_group_id: Option<i64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default = "default_method")]
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub params: Vec<KeyValueItem>,
    #[serde(default = "default_body_type")]
    pub body_type: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub env_id: Option<i64>,
    /// 集群变量策略：master_wins（主节点优先，默认）/ local_wins（本机优先）
    #[serde(default)]
    pub var_policy: Option<String>,
    /// 是否允许借用设备（trustLevel=borrowed）接收敏感环境变量 / Cookie / 数据池；默认禁止
    #[serde(default)]
    pub allow_borrowed_sensitive: Option<bool>,
    /// 运行期变量：优先级高于环境变量，不落库
    #[serde(default)]
    pub vars: HashMap<String, String>,
    /// 认证配置，与手工请求一致（Bearer / Basic / API Key）
    #[serde(default)]
    pub auth: Option<RequestAuth>,
    /// 是否自动携带本机 Cookie，默认开启
    #[serde(default)]
    pub cookie_enabled: Option<bool>,
    #[serde(default)]
    pub insecure: bool,
    /// 压测协议偏好：auto（默认，按 ALPN 协商）/ http1（强制 HTTP/1.1）/ http2（强制 HTTP/2）
    #[serde(default)]
    pub protocol: Option<String>,
    /// 自动饱和：阶梯压测中 QPS 增幅连续两档不足阈值或单档错误率过高时自动停止
    #[serde(default)]
    pub auto_saturation: bool,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// 建立连接的超时（毫秒）
    #[serde(default = "default_connect_timeout")]
    pub connect_timeout_ms: u64,
    /// 是否跟随 3xx 重定向
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    /// 自动停止：错误率阈值（%），需同时满足最少请求数
    #[serde(default)]
    pub stop_error_rate: Option<f64>,
    /// 自动停止：触发判定的最少请求数
    #[serde(default)]
    pub stop_min_requests: Option<u32>,
    #[serde(default = "default_concurrent")]
    pub concurrent: u32,
    #[serde(default = "default_duration")]
    pub duration_sec: u32,
    #[serde(default)]
    pub ramp_up_sec: u32,
    #[serde(default)]
    pub think_time_ms: u64,
    /// 思考时间分布（8.7）：fixed（默认，沿用 think_time_ms）/ uniform / normal / lognormal
    #[serde(default)]
    pub think_time_mode: String,
    /// uniform 下限（毫秒）；0 时退回 think_time_ms
    #[serde(default)]
    pub think_time_min_ms: u64,
    /// uniform 上限（毫秒）；0 时退回 think_time_ms
    #[serde(default)]
    pub think_time_max_ms: u64,
    /// normal / lognormal 均值（毫秒）；0 时退回 think_time_ms
    #[serde(default)]
    pub think_time_mean_ms: u64,
    /// normal / lognormal 标准差（毫秒）；0 时取均值的 30%
    #[serde(default)]
    pub think_time_std_ms: u64,
    /// 预热曲线：linear（默认）/ step / spike
    #[serde(default)]
    pub ramp_up_mode: String,
    /// 每个 VU 起始相位随机抖动上限（毫秒），0 = 不抖动
    #[serde(default)]
    pub vu_start_jitter_ms: u64,
    /// 阶梯加压阶段，非空时忽略 concurrent / duration_sec
    #[serde(default)]
    pub stages: Vec<StressStage>,
    /// 全局限速（每秒请求数），0 或空表示不限速
    #[serde(default)]
    pub target_rps: Option<f64>,
    #[serde(default)]
    pub sla: Option<SlaTargets>,
    /// 逐请求明细采集策略，默认 auto
    #[serde(default)]
    pub record_detail: RecordDetailMode,
    /// 采集模式预设：capacity / locate / auto（默认 auto，沿用 record_detail）
    #[serde(default)]
    pub capture_mode: CapturePreset,
    /// 定位模式保留的慢请求条数（默认 200，0 = 不保留）
    #[serde(default)]
    pub top_n: Option<u32>,
    /// 只记录慢于该阈值的请求（毫秒），0 或空 = 不设阈值
    #[serde(default)]
    pub slow_threshold_ms: Option<u64>,
    /// 同目标冲突时忽略并继续（报告会留痕）
    #[serde(default)]
    pub ignore_overlap: bool,
    /// 手动计划选择的历史报告基线（3.4.4），随报告配置快照保存
    #[serde(default)]
    pub baseline_report_id: Option<i64>,
    /// 超过 2 小时的长稳启动确认（未确认时拒绝启动）
    #[serde(default)]
    pub long_run_ack: bool,
    /// 参数/Token 池绑定：把池值注入到同名占位符
    #[serde(default)]
    pub pool_bindings: Vec<PoolBinding>,
    /// 集群模式由主节点切片下发；不参与序列化，避免 token 明文进入报告
    #[serde(default, skip_serializing)]
    pub pool_slices: Vec<crate::protocol::PoolSlice>,
    /// 集群模式由主节点下发的每接口 Cookie 头（按生效接口顺序）；
    /// 不参与序列化，避免会话 Cookie 进入报告或再次下发
    #[serde(default, skip_serializing)]
    pub cookie_headers: Vec<String>,
}

/// 池绑定：`{{TOKEN}}` 这类占位符在运行期从哪个池取值、如何轮换
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolBinding {
    /// 池名
    pub pool: String,
    /// 占位符变量名（不含花括号），例如 TOKEN
    ///
    /// 同一个变量只允许由一个池注入：多个池绑到同名变量会在开跑前报
    /// `POOL_VAR_CONFLICT`，避免运行期后写入者静默覆盖先写入者。
    pub target: String,
    /// per_vu（每 VU 固定）/ per_request（逐请求轮换）/ random（随机）
    #[serde(default)]
    pub mode: String,
    /// 401 时切换到下一条并重试一次（Token 池）
    #[serde(default)]
    pub refresh_on_401: bool,
    /// 列选择（v20）："" = 旧行为取 value；"*" = 自动同名注入全部列；其他 = 指定列名
    #[serde(default)]
    pub column: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportSample {
    pub elapsed_sec: u64,
    pub concurrent: u32,
    pub qps: f64,
    pub avg_rt: f64,
    pub p50_rt: f64,
    pub p95_rt: f64,
    pub p99_rt: f64,
    pub ttfb_avg: f64,
    /// 响应体读取耗时（latency - ttfb）均值
    #[serde(default)]
    pub body_avg: f64,
    /// 响应体读取耗时 P95（来自独立直方图，不能用两个分位数相减）
    #[serde(default)]
    pub body_p95: f64,
    pub bytes: u64,
    pub success_count: u64,
    pub error_count: u64,
    /// 本采样区间有响应的请求数：Body / TTFB 均值的精确权重
    #[serde(default)]
    pub response_count: u64,
}

/// 单个接口在某次采样区间（通常是 1 秒）内的增量
///
/// `index` 对应配置快照 `requests` 数组的下标：集群各节点拿到同一份配置，
/// 主节点合并时按 `(elapsed_sec, index)` 相加即可还原全局接口曲线。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterfaceSample {
    pub index: u32,
    /// 本区间 QPS（请求数 ÷ 真实采样间隔）
    pub qps: f64,
    pub success_count: u64,
    pub error_count: u64,
    /// 本区间响应该接口的耗时累加（毫秒）
    pub sum_rt_ms: u64,
    #[serde(default)]
    pub avg_rt: f64,
}

/// 落库的接口采样点：比外送结构多一个时间轴
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterfaceSamplePoint {
    pub elapsed_sec: u64,
    pub index: u32,
    pub qps: f64,
    pub success_count: u64,
    pub error_count: u64,
    pub avg_rt: f64,
}

/// 按接口（配置 requests 下标）的累计统计
///
/// 「按接口汇总」的权威来源：同一路径不同查询串的接口不会被 URL 统计混在一起，
/// 集群下由各节点上报后累加，平均耗时 = sumMs / requests。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InterfaceStat {
    pub index: u32,
    pub requests: u64,
    pub success_count: u64,
    pub error_count: u64,
    /// 该接口全部请求的耗时累加（毫秒）
    pub sum_ms: f64,
    /// 该接口单请求最长耗时（毫秒）
    pub max_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportError {
    pub elapsed_sec: i64,
    pub error_type: String,
    pub error_message: String,
    pub request_url: String,
    pub response_status: Option<i64>,
    pub response_body: String,
    /// 产生该错误的施压节点：单机报告为空，集群报告由主节点合并时写入
    #[serde(default)]
    pub node: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequestRecord {
    pub elapsed_ms: i64,
    pub time_ms: i64,
    pub method: String,
    pub url: String,
    pub status: i64,
    pub latency_ms: i64,
    pub ttfb_ms: i64,
    pub bytes: i64,
    pub success: bool,
    pub body: Option<String>,
    /// 查询参数（原始 query string）
    pub params: Option<String>,
    /// 请求头（JSON 数组 [[key, value], ...]）
    pub headers: Option<String>,
    /// 响应头（JSON 数组 [[key, value], ...]）
    pub response_headers: Option<String>,
    /// 响应体（截断保留）
    pub response_body: Option<String>,
    pub error_type: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRequestsPage {
    pub total: i64,
    pub items: Vec<ReportRequestRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCount {
    pub code: i64,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorTypeCount {
    pub error_type: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistogramBucket {
    pub label: String,
    pub min_ms: f64,
    pub max_ms: f64,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageSummary {
    pub index: i64,
    pub concurrent: i64,
    pub duration_sec: i64,
    pub requests: i64,
    pub errors: i64,
    pub avg_qps: f64,
    pub avg_rt: f64,
    pub p95_rt: f64,
}

/// 按 URL 聚合的原始统计：引擎采集、集群上报与入库共用
///
/// 与 `report_url_stats` 表字段一一对应（不含 report_id）。集群上报时按
/// `(method, url, statusCode)` 合并，因此 `requests / successCount / errorCount`
/// 可直接相加，`maxMs` 取较大值。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UrlStatRow {
    pub method: String,
    pub url: String,
    /// HTTP 状态码；0 表示连接失败 / 超时等无响应错误
    pub status_code: i64,
    pub requests: i64,
    pub success_count: i64,
    pub error_count: i64,
    /// 总耗时（毫秒），用于计算平均耗时与总耗时
    pub sum_ms: f64,
    pub max_ms: f64,
    /// 最长耗时发生时刻（相对压测开始的毫秒）
    pub max_at_ms: Option<i64>,
    pub bytes: i64,
    /// 该 URL 的第一条错误样例（已脱敏、截断）
    pub error_message: Option<String>,
    /// 最长耗时请求标识；取不到时为 None，导出显示「—」
    pub max_request_id: Option<String>,
}

/// 报告详情中的 URL 统计：在原始计数上补派生字段，前端直接渲染
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlStat {
    pub method: String,
    pub url: String,
    pub status_code: i64,
    pub requests: i64,
    pub success_count: i64,
    pub error_count: i64,
    pub avg_ms: f64,
    pub max_ms: f64,
    pub max_at_ms: Option<i64>,
    /// 总耗时（小时）
    pub total_hours: f64,
    /// 平均响应包（KB）
    pub avg_kb: f64,
    /// 总流量（MB）
    pub total_mb: f64,
    pub error_message: Option<String>,
    /// 状态码汇总，如 `200×100, 500×2`
    pub status_summary: String,
}

/// TopN 慢请求快照（v1.1.1）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlowRequest {
    pub elapsed_ms: i64,
    pub method: String,
    pub url: String,
    pub status: i64,
    pub latency_ms: i64,
    pub ttfb_ms: i64,
    /// body = latency - ttfb
    pub body_ms: i64,
}

/// 本机施压能力检测的逐档采样
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapacitySample {
    pub concurrent: u32,
    pub qps: f64,
    pub avg_rt: f64,
    pub p95_rt: f64,
    /// 错误率（%）
    pub error_rate: f64,
    /// AstroMan 进程占用核数（不是整机 CPU 百分比）
    pub cpu: f32,
    pub mem_mb: u64,
}

/// 本机施压能力检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapacityResult {
    pub probed_at: i64,
    pub max_qps: f64,
    pub saturation_concurrent: u32,
    pub cpu_peak: f32,
    pub mem_peak: u64,
    pub cores: u32,
    pub os: String,
    /// true 表示已找到饱和点；false 表示 1024 并发仍未触顶
    pub reached_limit: bool,
    pub samples: Vec<CapacitySample>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressReport {
    pub id: i64,
    pub plan_id: Option<i64>,
    /// 同批多报告分组号
    pub run_group_id: Option<i64>,
    pub plan_name: String,
    /// 用户可编辑的报告标题；为空时展示回退到 plan_name
    #[serde(default)]
    pub title: Option<String>,
    pub request_id: Option<i64>,
    pub total_requests: i64,
    pub success_count: i64,
    pub error_count: i64,
    pub avg_rt: f64,
    pub min_rt: f64,
    pub max_rt: f64,
    pub p50_rt: f64,
    pub p75_rt: f64,
    pub p90_rt: f64,
    pub p95_rt: f64,
    pub p99_rt: f64,
    pub p999_rt: f64,
    pub stddev_rt: f64,
    pub ttfb_avg: f64,
    pub ttfb_p95: f64,
    pub apdex: f64,
    pub bytes_total: i64,
    pub max_qps: f64,
    pub avg_qps: f64,
    pub target_rps: f64,
    pub error_rate: f64,
    pub concurrency: i64,
    pub status: String,
    /// 是否来自集群压测（报告列表徽标用）
    pub is_cluster: bool,
    /// 峰值 QPS：集群取 config.cluster.peaks，单机取 config.metricsPeaks
    pub peak_qps: f64,
    pub start_time: Option<i64>,
    pub end_time: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDetail {
    pub report: StressReport,
    pub samples: Vec<ReportSample>,
    pub errors: Vec<ReportError>,
    pub status_codes: Vec<StatusCount>,
    pub error_types: Vec<ErrorTypeCount>,
    pub histogram: Vec<HistogramBucket>,
    /// 响应体读取耗时直方图（v15）
    #[serde(default)]
    pub body_histogram: Vec<HistogramBucket>,
    pub stages: Vec<StageSummary>,
    /// TopN 慢请求（定位模式）
    #[serde(default)]
    pub slow_requests: Vec<SlowRequest>,
    /// 按 URL 聚合的统计（与是否记录请求明细无关）
    #[serde(default)]
    pub url_stats: Vec<UrlStat>,
    /// URL 统计是否完整：键溢出或从节点未上报时为 false
    #[serde(default)]
    pub url_stats_complete: bool,
    /// 按接口（配置 requests 下标）的每秒 QPS 曲线；旧报告为空
    #[serde(default)]
    pub interface_samples: Vec<InterfaceSamplePoint>,
    /// 接口曲线是否覆盖全部施压节点：有旧节点未上报时为 false
    #[serde(default)]
    pub interface_samples_complete: bool,
    /// 施压机明细：集群为各节点，单机为本机 1 行；旧报告为空
    #[serde(default)]
    pub load_generators: Vec<crate::protocol::ClusterReportNode>,
    pub config: Option<serde_json::Value>,
    /// 用户可编辑的测试场景描述
    pub scenario_text: Option<String>,
    /// 用户可编辑的报告总结
    pub summary_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressProgress {
    /// 任务号：多窗口 / 多任务下前端按它过滤事件
    pub job_id: u64,
    pub name: String,
    pub running: bool,
    pub elapsed_sec: u64,
    pub total: u64,
    pub success: u64,
    pub errors: u64,
    pub rps: f64,
    pub avg_rt: f64,
    pub p95_rt: f64,
    pub p99_rt: f64,
    pub concurrent: u32,
    pub stage_index: i64,
    pub active_concurrent: u32,
    pub status_codes: Vec<StatusCount>,
    /// 本次新增的采样点（增量，非全量）
    pub samples: Vec<ReportSample>,
    /// 当前生效的明细采集模式：full / sample / off
    pub record_mode: String,
    /// 一次性提示（如自动降档），前端 toast 后即丢弃
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StressDone {
    pub job_id: u64,
    pub report_id: Option<i64>,
    pub name: String,
    pub status: String,
    pub total: u64,
    pub success: u64,
    pub errors: u64,
    pub elapsed_sec: u64,
    pub message: Option<String>,
}

fn default_ai_kind() -> String {
    "openai".to_string()
}

/// AI 服务商配置，kind 决定协议：openai / anthropic / gemini
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProvider {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    #[serde(default = "default_ai_kind")]
    pub kind: String,
    pub base_url: String,
    pub model: String,
    /// 明文只在内存与传输层出现，落库前统一加密；列表接口不再返回明文
    #[serde(default)]
    pub api_key: String,
    /// 列表回显用掩码（sk-****abcd），由 Rust 侧即时计算
    #[serde(default)]
    pub api_key_masked: String,
    /// 是否已配置 Key：编辑时留空表示沿用原 Key
    #[serde(default)]
    pub has_key: bool,
    #[serde(default)]
    pub temperature: Option<f64>,
    /// 单次生成最大 token，0 = 按协议默认
    #[serde(default)]
    pub max_tokens: Option<i64>,
    /// 单次请求超时秒数，0 = 默认 300
    #[serde(default)]
    pub timeout_secs: Option<i64>,
    #[serde(default)]
    pub is_default: bool,
    /// 是否支持图片输入（截图识别用）；默认 false
    #[serde(default)]
    pub supports_vision: bool,
    /// 上下文窗口覆盖（token）；0 / 空 = 前端按模型名自动识别
    #[serde(default)]
    pub context_window: Option<i64>,
    /// 原生 function calling：-1 / 空 = 按协议默认，0 = 关闭，1 = 开启（AI-04）
    #[serde(default)]
    pub native_tools: Option<i64>,
    /// 输入单价覆盖（每百万 token）；0 / 空 = 使用内置价格表（AI-06）
    #[serde(default)]
    pub input_price: Option<f64>,
    /// 输出单价覆盖（每百万 token）；0 / 空 = 使用内置价格表
    #[serde(default)]
    pub output_price: Option<f64>,
    /// 计价币种：USD / CNY，空按 USD
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMessage {
    pub role: String,
    pub content: String,
    /// 原生 function calling：assistant 消息携带的工具调用（AI-04）
    #[serde(default)]
    pub tool_calls: Vec<AiToolCall>,
    /// 工具结果消息对应的调用 id（OpenAI tool_call_id）
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// 工具结果消息对应的工具名（Anthropic / Gemini 需要）
    #[serde(default)]
    pub name: Option<String>,
}

/// 原生工具定义：前端由单一 JSON Schema 源派生（AI-11）
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AiToolDef {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: serde_json::Value,
}

/// assistant 消息里的一次原生工具调用
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AiToolCall {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// JSON 文本，保持与 OpenAI arguments 一致
    #[serde(default)]
    pub arguments: String,
}

/// 视觉输入（AI-03）：只随当前轮发送，不落库
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiImage {
    /// image/jpeg、image/png、image/webp
    pub mime: String,
    /// base64（不含 data: 前缀）
    pub data: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiChatPayload {
    pub provider_id: i64,
    pub messages: Vec<AiMessage>,
    #[serde(default)]
    pub temperature: Option<f64>,
    /// 在途请求标识：前端用同一个 id 调用 ai_chat_cancel 停止生成
    #[serde(default)]
    pub request_id: Option<String>,
    /// 调用场景：agent（主对话，注入全局提示词）/ analysis（页面分析）/ summary（会话摘要）；
    /// 旧前端不传时按 agent 处理
    #[serde(default)]
    pub scene: Option<String>,
    /// 本次请求按哪个上下文窗口预留输出；由前端传入，后端据此收紧 max_tokens
    #[serde(default)]
    pub context_window: Option<i64>,
    /// 当前轮图片（最多 3 张，单张 base64 ≤ 约 1.4MB）
    #[serde(default)]
    pub images: Vec<AiImage>,
    /// 原生工具定义；为空时走文本 fbin-tool 协议
    #[serde(default)]
    pub tools: Vec<AiToolDef>,
}

/// 流式事件：delta 增量文本 / reasoning 思考 / done 结束 / cancelled 已停止 / error 错误
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStreamEvent {
    pub kind: String,
    pub text: String,
}

/// AI 会话：一次连续对话
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSession {
    pub id: i64,
    pub title: String,
    pub provider_id: Option<i64>,
    pub message_count: i64,
    #[serde(default)]
    pub pinned: bool,
    /// 较早对话压缩后的结构化摘要，从下一轮开始替代原文进入上下文
    #[serde(default)]
    pub summary: Option<String>,
    /// 摘要覆盖到的消息时间（毫秒），早于它的消息不再逐条发送
    #[serde(default)]
    pub summary_until: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStoredMessage {
    pub id: i64,
    pub session_id: i64,
    pub role: String,
    pub content: String,
    /// 模型思考过程（仅助手消息），用于 Agent 行为回溯
    pub reasoning: Option<String>,
    pub created_at: i64,
}

/// AI 工具调用流水
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolLog {
    pub id: i64,
    pub session_id: Option<i64>,
    pub tool: String,
    pub args: String,
    pub ok: bool,
    pub duration_ms: i64,
    pub result_preview: String,
    /// 第几轮工具调用（1 起），用于复盘时间线
    #[serde(default)]
    pub round: i64,
    /// 同一轮任务的链路标识
    #[serde(default)]
    pub trace_id: Option<String>,
    /// 前端等待超时（工具仍在后台执行）
    #[serde(default)]
    pub timeout: bool,
    pub created_at: i64,
}

/// 工具流水分页结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolLogPage {
    pub items: Vec<AiToolLog>,
    pub total: i64,
}

/// 工具流水按天汇总
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolDayStat {
    /// 形如 2026-10-27
    pub date: String,
    pub total: i64,
    pub failed: i64,
}

/// 工具流水按工具汇总
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolUsageStat {
    pub tool: String,
    pub total: i64,
    pub failed: i64,
    pub avg_duration_ms: i64,
}

/// 工具流水看板
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiToolLogStats {
    pub total: i64,
    pub ok: i64,
    pub failed: i64,
    pub avg_duration_ms: i64,
    pub last_24h: i64,
    pub days: Vec<AiToolDayStat>,
    pub tools: Vec<AiToolUsageStat>,
}

/// 单个模型（服务商）的用量与准确率
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageStat {
    pub provider_id: Option<i64>,
    pub provider_name: String,
    pub model: String,
    pub calls: i64,
    pub ok_calls: i64,
    /// 成功调用占比 0~1
    pub success_rate: f64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub avg_latency_ms: i64,
    /// 该模型所在会话产生的工具调用数
    pub tool_calls: i64,
    pub tool_ok: i64,
    pub tool_success_rate: f64,
    pub last_used_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageDay {
    pub day: String,
    pub calls: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
}

/// 单次模型调用记录（调一次记一条，用于分页查看）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageLog {
    pub id: i64,
    pub provider_name: String,
    pub model: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub ok: bool,
    pub latency_ms: i64,
    pub error: String,
    /// 这轮实际发给模型的内容（本轮用户消息，工具续跑时附带首问）
    pub request_preview: String,
    pub created_at: i64,
}

/// 用量明细分页结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsagePage {
    pub items: Vec<AiUsageLog>,
    pub total: i64,
}

/// 模型用量看板
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiUsageStats {
    pub days: i64,
    pub total_calls: i64,
    pub ok_calls: i64,
    pub success_rate: f64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub total_tokens: i64,
    pub avg_latency_ms: i64,
    pub tool_calls: i64,
    pub tool_ok: i64,
    pub tool_success_rate: f64,
    pub items: Vec<AiUsageStat>,
    pub daily: Vec<AiUsageDay>,
}

// ---------- v1.0.8 自动化测试场景 ----------

fn default_case_kind() -> String {
    "request".to_string()
}

fn default_case_timeout() -> i64 {
    30_000
}

fn default_dataset_format() -> String {
    "csv".to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestSuite {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub env_id: Option<i64>,
    pub tags: Option<String>,
    pub python_path: Option<String>,
    pub config_json: Option<String>,
    pub setup_script: Option<String>,
    pub teardown_script: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuiteSummary {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub description: Option<String>,
    pub env_id: Option<i64>,
    pub env_name: Option<String>,
    pub tags: Option<String>,
    pub python_path: Option<String>,
    pub config_json: Option<String>,
    pub case_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCase {
    pub id: i64,
    pub suite_id: i64,
    pub name: String,
    pub kind: String,
    pub request_id: Option<i64>,
    pub plan_id: Option<i64>,
    pub dataset_id: Option<i64>,
    pub depends_on: Option<String>,
    pub sort_order: i64,
    pub enabled: bool,
    pub timeout_ms: i64,
    pub retries: i64,
    pub retry_on_failure: bool,
    pub continue_on_failure: bool,
    pub tags: Option<String>,
    pub variables_json: Option<String>,
    pub assertions_json: Option<String>,
    pub pre_script: Option<String>,
    pub post_script: Option<String>,
    pub main_script: Option<String>,
    pub stress_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestDataset {
    pub id: i64,
    pub suite_id: i64,
    pub name: String,
    pub format: String,
    pub path: Option<String>,
    /// 列表接口不返回内容，按 id 单独取
    pub content: Option<String>,
    pub row_count: i64,
    pub sha256: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuiteDetail {
    pub suite: TestSuite,
    pub cases: Vec<TestCase>,
    pub datasets: Vec<TestDataset>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestSuitePayload {
    #[serde(default)]
    pub id: Option<i64>,
    pub project_id: i64,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub env_id: Option<i64>,
    #[serde(default)]
    pub tags: Option<String>,
    #[serde(default)]
    pub python_path: Option<String>,
    #[serde(default)]
    pub config_json: Option<String>,
    #[serde(default)]
    pub setup_script: Option<String>,
    #[serde(default)]
    pub teardown_script: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCasePayload {
    #[serde(default)]
    pub id: Option<i64>,
    pub suite_id: i64,
    pub name: String,
    #[serde(default = "default_case_kind")]
    pub kind: String,
    #[serde(default)]
    pub request_id: Option<i64>,
    #[serde(default)]
    pub plan_id: Option<i64>,
    #[serde(default)]
    pub dataset_id: Option<i64>,
    #[serde(default)]
    pub depends_on: Option<String>,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_case_timeout")]
    pub timeout_ms: i64,
    #[serde(default)]
    pub retries: i64,
    #[serde(default)]
    pub retry_on_failure: bool,
    #[serde(default)]
    pub continue_on_failure: bool,
    #[serde(default)]
    pub tags: Option<String>,
    #[serde(default)]
    pub variables_json: Option<String>,
    #[serde(default)]
    pub assertions_json: Option<String>,
    #[serde(default)]
    pub pre_script: Option<String>,
    #[serde(default)]
    pub post_script: Option<String>,
    #[serde(default)]
    pub main_script: Option<String>,
    #[serde(default)]
    pub stress_json: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestDatasetPayload {
    #[serde(default)]
    pub id: Option<i64>,
    pub suite_id: i64,
    pub name: String,
    #[serde(default = "default_dataset_format")]
    pub format: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

// ---------- v1.0.8 套件运行 ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRun {
    pub id: i64,
    pub suite_id: i64,
    pub env_id: Option<i64>,
    pub env_name: Option<String>,
    pub trigger: String,
    pub status: String,
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub skipped: i64,
    pub errored: i64,
    pub duration_ms: i64,
    pub config_json: Option<String>,
    pub summary_json: Option<String>,
    pub app_version: Option<String>,
    pub python_version: Option<String>,
    pub report_dir: Option<String>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunCase {
    pub id: i64,
    pub run_id: i64,
    pub case_id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub attempts: i64,
    pub duration_ms: i64,
    pub http_duration_ms: i64,
    pub python_duration_ms: i64,
    pub request_snapshot: Option<String>,
    pub response_snapshot: Option<String>,
    pub assertions_total: i64,
    pub assertions_failed: i64,
    pub error: Option<String>,
    pub logs: Option<String>,
    pub python_version: Option<String>,
    pub script_hash: Option<String>,
    pub report_id: Option<i64>,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunAssertion {
    pub id: i64,
    pub run_case_id: i64,
    pub name: String,
    pub passed: bool,
    pub message: Option<String>,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDetail {
    pub run: TestRun,
    pub cases: Vec<TestRunCase>,
    pub assertions: Vec<TestRunAssertion>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub id: i64,
    pub suite_id: i64,
    pub suite_name: Option<String>,
    pub env_name: Option<String>,
    pub trigger: String,
    pub status: String,
    pub total: i64,
    pub passed: i64,
    pub failed: i64,
    pub skipped: i64,
    pub errored: i64,
    pub duration_ms: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub created_at: i64,
}

/// 启动运行时允许覆盖的配置（CLI / AI / UI 共用）
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunOverrides {
    pub vars: Option<HashMap<String, String>>,
    pub fail_fast: Option<bool>,
    pub env_id: Option<i64>,
    /// 仅本次运行生效的额外密钥（套件包 / --env-file 注入）
    pub secrets: Option<HashMap<String, String>>,
}

/// 预检单条结果
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightItem {
    /// error（阻止运行）/ warning（可运行但需注意）
    pub level: String,
    /// 机器可读的检查项编码，如 MISSING_VARIABLE / JS_HOOK_SKIPPED
    pub code: String,
    pub message: String,
    pub case_id: Option<i64>,
    pub case_name: Option<String>,
    pub hint: Option<String>,
}

/// 套件运行前预检报告
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub suite_id: i64,
    pub suite_name: String,
    pub env_id: Option<i64>,
    pub env_name: Option<String>,
    pub cookie_mode: String,
    pub strict_scripts: bool,
    pub total_cases: i64,
    pub enabled_cases: i64,
    pub errors: i64,
    pub warnings: i64,
    /// 无 error 时可直接运行；strictScripts 会把跳过项升级为 error
    pub runnable: bool,
    pub items: Vec<PreflightItem>,
}

/// 审计日志（P-07 / AI-01）：只追加，默认保留 90 天
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLog {
    pub id: i64,
    pub created_at: i64,
    /// docs_export / ca_install / ai_write_confirm ...
    pub action: String,
    pub target: Option<String>,
    /// ok / failed / denied
    pub result: String,
    pub detail: Option<serde_json::Value>,
    pub trace_id: Option<String>,
    /// 固定 local：当前版本只有本机操作
    pub actor: String,
}
