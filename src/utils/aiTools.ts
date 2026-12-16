import {
  aiExecute,
  aiToolLogAdd,
  apiImport,
  appInfo,
  collectionCreate,
  collectionDelete,
  collectionRename,
  collectionTree,
  cookieList,
  curlParse,
  clusterDiscoveryList,
  clusterDiscoveryStatus,
  clusterInviteSend,
  clusterJoinDiscovered,
  clusterMasterAbort,
  clusterJobDetail,
  clusterJobsList,
  clusterMasterApprove,
  clusterMasterAutoAccept,
  clusterMasterClose,
  clusterMasterCreate,
  clusterMasterLaunch,
  clusterMasterPrepare,
  clusterMasterReject,
  clusterMasterSetTotal,
  clusterMasterSessions,
  clusterMasterSnapshot,
  clusterNodeSamples,
  clusterPresenceList,
  clusterPresenceStatus,
  clusterSlaveConnect,
  clusterSlaveHistoryList,
  clusterVarAudit,
  dashboardMetrics,
  envActivate,
  envCreate,
  envDelete,
  envList,
  envPlainVars,
  envScriptSave,
  envVarSave,
  fileWriteText,
  historyList,
  historyStats,
  openapiExport,
  openapiImport,
  planList,
  planGet,
  planDelete,
  planDuplicate,
  planExport,
  planSave,
  planTemplates,
  poolColumnsSet,
  poolCreate,
  poolDelete,
  poolGet,
  poolHealthRefresh,
  poolImport,
  poolItemToggle,
  poolList,
  poolPreview,
  projectCreate,
  projectDelete,
  projectExport,
  projectImport,
  projectList,
  projectUpdate,
  reportExportXlsx,
  reportGet,
  reportList,
  reportDelete,
  reportNodeSeries,
  reportRequests,
  reportWriteFile,
  requestDelete,
  requestGet,
  requestList,
  requestOptions,
  requestRevisionSnapshot,
  requestSave,
  requestSearch,
  runGet,
  runList,
  stressStart,
  stressStop,
  stressStopAll,
  stressBudgetGet,
  stressBudgetSet,
  stressJobs,
  stressVarSources,
  testArtifactExport,
  testArtifactList,
  testCaseDelete,
  testCaseGet,
  testCaseSave,
  testDatasetDelete,
  testDatasetGet,
  testDatasetList,
  testDatasetSave,
  testPreflight,
  testReportGenerate,
  testRunGet,
  testRunList,
  testRunStart,
  testRunStop,
  testSuiteDelete,
  testSuiteExport,
  testSuiteGet,
  testSuiteImport,
  testSuiteList,
  testSuiteSave,
  toolHash,
  toolHmac,
  winstatsProcesses,
  winstatsSnapshot,
  workspaceStats,
} from '@/api'
import {
  captureAutoGet,
  captureAutoSet,
  captureExportHar,
  captureExportZip,
  captureFlowDetail,
  captureFlows,
  captureRepeat,
  captureStart,
  captureStatus,
  captureStop,
} from '@/api/capture'
import { tokenUsageClients, tokenUsageScan } from '@/api/tokenUsage'
import { TOKEN_SOURCE_LABEL, type TokenSourceId } from '@/types/tokenUsage'
import { notesCounts, notesSnooze, notesTags } from '@/api/notes'
import type {
  CookieItem,
  DashboardMetrics,
  EnvVariable,
  HistoryStats,
  HttpRequestDetail,
  HttpResult,
  KeyValueItem,
  PoolBinding,
  ReportDetail,
  ReportRequestRecord,
  ReportRequestsPage,
  RequestAuth,
  RequestRunSummary,
  SlaTargets,
  StressConfig,
  StressReport,
  StressRequestDef,
  StressStage,
  TestCase,
  TestCasePayload,
  TestDatasetPayload,
  VarSourceItem,
} from '@/types/models'
import type {
  ClusterJobSummary,
  ClusterMasterSnapshot,
  ClusterNodeInfo,
  ClusterSlaveHistoryItem,
  ClusterWorkerRow,
  NodeFacts,
  ReportPeaks,
  SampleHealth,
} from '@/types/cluster'
import type {
  CaptureBody,
  CaptureFlow,
  CaptureHeader,
  CaptureRepeatPayload,
  CaptureStartOptions,
  CaptureStatus,
} from '@/types/capture'
import { runScriptJob } from '@/utils/scriptHost'
import { reportPeaks } from '@/utils/reportAnalytics'
import {
  clearRuntimeVars,
  listRuntimeVars,
  renderRuntimeVars,
  setRuntimeVars,
  type ScriptAssertion,
  type ScriptLog,
  type ScriptRequest,
} from '@/utils/scriptRunner'
import { diffAsText, diffLines } from '@/tools/analysis'
import { timestampInfo, uuidV4 } from '@/tools/calc'
import {
  csvToJson,
  jsonToCsv,
  jsonToMarkdown,
  jsonToQuery,
  jsonToSql,
  jsonToXml,
  jsonToYaml,
  parseJson,
  queryToJson,
  stringifyJson,
  xmlToJson,
  yamlToJson,
} from '@/tools/converters'
import { decodeJwt, runRegex } from '@/tools/crypto'
import { jsonToEntity, type EntityTarget } from '@/tools/entity'
import { urlInfo } from '@/tools/network'
import {
  base64Decode,
  base64Encode,
  base64UrlDecode,
  base64UrlEncode,
} from '@/tools/transforms'

/** 工具参数：模型输出的 JSON 对象 */
export type ToolArgs = Record<string, unknown>

/** 调度器传给工具的上下文：确认标记只在这里流转，不写进模型可见参数 */
export interface ToolContext {
  confirmed?: boolean
  traceId?: string | null
  /** 在途 HTTP 请求的取消键（与 traceId 对齐） */
  requestKey?: string | null
  /** 用户已点停止；长任务在每个子步骤前自检 */
  isCancelled?: () => boolean
}

export interface ToolResult {
  ok: boolean
  /** 回灌给模型 / 展示给用户的文本 */
  output: string
  raw?: unknown
  durationMs: number
  /** 一句话摘要：界面卡片先展示摘要，详情里再看全文 */
  summary?: string
  /** 列表类结果的总条数（模型直接引用，不要逐条数） */
  total?: number
  /** 结果是否被截断（true 时 total 仍然准确） */
  truncated?: boolean
  /** 本次结果起始下标（从 0 开始；AI-08） */
  offset?: number
  /** 下一页的 offset；为空表示已取完（AI-08） */
  nextCursor?: string | null
  /** ok=false 时进一步区分：普通失败 / 等待超时 / 结果未知 */
  outcome?: 'ok' | 'error' | 'timeout' | 'unknown'
  /** 写工具超时后的结果可能已经落库，禁止自动重试 */
  retryable?: boolean
}

interface ToolSpec {
  name: string
  desc: string
  handler: (args: ToolArgs, ctx?: ToolContext) => Promise<unknown>
  format?: (value: unknown) => string
  /** 会修改 / 删除数据或启动压测，必须由用户确认后再执行 */
  danger?: boolean
}

/* ---------------- 参数 JSON Schema 强校验（调度器硬规则） ---------------- */

type ArgKind = 'string' | 'number' | 'boolean' | 'object' | 'array' | 'any'

interface ArgRule {
  kind: ArgKind
  required?: boolean
  /** 枚举范围 */
  enum?: readonly string[]
  /** 正则约束 */
  pattern?: RegExp
  /** 数字大小 / 数组长度下限 */
  min?: number
  /** 数字大小 / 数组长度上限 */
  max?: number
  /** 数组元素类型 */
  item?: 'string' | 'number'
}

const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'] as const
const BODY_TYPES = ['none', 'json', 'raw', 'form', 'multipart', 'binary', 'graphql'] as const
/** 必须是本机绝对路径：C:\ / C:/ / \\server / /root */
const ABS_PATH = /^(?:[A-Za-z]:[\\/]|\\\\|\/)/

/** 每个工具的入参约束；未声明 kind 的字段一律按 any 处理，缺失即非法 */
const SCHEMAS: Record<string, Record<string, ArgRule>> = {
  project_list: {},
  project_request_counts: {},
  project_create: {
    name: { kind: 'string', required: true },
    description: { kind: 'string' },
  },
  project_update: {
    id: { kind: 'number', required: true },
    name: { kind: 'string' },
    description: { kind: 'string' },
  },
  project_delete: { id: { kind: 'number', required: true } },
  collection_tree: { projectId: { kind: 'number', required: true } },
  collection_create: {
    projectId: { kind: 'number', required: true },
    parentId: { kind: 'number' },
    name: { kind: 'string', required: true },
  },
  collection_rename: {
    id: { kind: 'number', required: true },
    name: { kind: 'string', required: true },
  },
  collection_delete: { id: { kind: 'number', required: true } },
  request_list: {
    collectionId: { kind: 'number', required: true },
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 19999 },
  },
  request_get: { id: { kind: 'number', required: true } },
  request_search: {
    projectId: { kind: 'number', required: true },
    keyword: { kind: 'string', required: true },
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 19999 },
  },
  request_options: {
    projectId: { kind: 'number', required: true },
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 19999 },
  },
  request_create: {
    collectionId: { kind: 'number', required: true },
    name: { kind: 'string', required: true },
    method: { kind: 'string', required: true, enum: METHODS },
    url: { kind: 'string', required: true },
    headers: { kind: 'any' },
    params: { kind: 'any' },
    bodyType: { kind: 'string', enum: BODY_TYPES },
    body: { kind: 'any' },
    preScript: { kind: 'string' },
    postScript: { kind: 'string' },
    assertions: { kind: 'string' },
    auth: { kind: 'any' },
  },
  send_request: {
    // 传 requestId 时加载已保存请求的脚本与断言；不传则按裸请求发送
    requestId: { kind: 'number' },
    method: { kind: 'string', enum: METHODS },
    url: { kind: 'string' },
    headers: { kind: 'any' },
    params: { kind: 'any' },
    bodyType: { kind: 'string', enum: BODY_TYPES },
    body: { kind: 'any' },
    envId: { kind: 'number' },
    // 硬规则 5：普通 HTTP 调试最长 30 秒
    timeoutMs: { kind: 'number', min: 1000, max: 30000 },
    cookieEnabled: { kind: 'boolean' },
  },
  curl_import: {
    curl: { kind: 'string', required: true },
    collectionId: { kind: 'number' },
    name: { kind: 'string' },
  },
  request_update: {
    id: { kind: 'number', required: true },
    name: { kind: 'string' },
    method: { kind: 'string', enum: METHODS },
    url: { kind: 'string' },
    headers: { kind: 'any' },
    params: { kind: 'any' },
    bodyType: { kind: 'string', enum: BODY_TYPES },
    body: { kind: 'any' },
    preScript: { kind: 'string' },
    postScript: { kind: 'string' },
    assertions: { kind: 'string' },
    auth: { kind: 'any' },
  },
  request_script_save: {
    id: { kind: 'number', required: true },
    preScript: { kind: 'string' },
    postScript: { kind: 'string' },
    assertions: { kind: 'string' },
  },
  request_delete: { id: { kind: 'number', required: true } },
  env_list: { projectId: { kind: 'number', required: true } },
  history_list: {
    limit: { kind: 'number', min: 1, max: 20000 },
    offset: { kind: 'number', min: 0, max: 19999 },
    requestId: { kind: 'number' },
    projectId: { kind: 'number' },
  },
  history_export: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    requestId: { kind: 'number' },
    projectId: { kind: 'number' },
    limit: { kind: 'number', min: 1, max: 20000 },
    format: { kind: 'string', enum: ['csv', 'json'] },
  },
  report_list: {
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 1999 },
  },
  report_get: { id: { kind: 'number', required: true } },
  // v1.1.2 分布式压测只读工具
  cluster_status: {},
  cluster_session_get: { jobId: { kind: 'number', required: true } },
  cluster_nodes: { jobId: { kind: 'number', required: true } },
  cluster_samples: {
    jobId: { kind: 'number', required: true },
    nodeId: { kind: 'string', required: true },
    limit: { kind: 'number', min: 1, max: 300 },
  },
  cluster_diagnostics: { jobId: { kind: 'number', required: true } },
  cluster_discovered_masters: {},
  cluster_pending_joins: {},
  // 局域网在线设备（17803）与邀请
  cluster_presence_get: {},
  cluster_invite_device: {
    jobId: { kind: 'number', required: true },
    host: { kind: 'string', required: true },
    port: { kind: 'number', required: true, min: 1, max: 65535 },
    deviceId: { kind: 'string' },
  },
  // 压测任务与预算
  stress_jobs: {},
  stress_job_get: { jobId: { kind: 'number', required: true } },
  stress_budget_get: {},
  stress_budget_set: {
    mode: { kind: 'string', required: true, enum: ['auto', 'manual'] },
    manualLimit: { kind: 'number', min: 1000, max: 100000 },
  },
  stress_stop_all: {},
  // 参数池 / Token 池（默认脱敏，不提供明文接口）
  pool_list: {},
  pool_get: {
    pool: { kind: 'string', required: true },
    limit: { kind: 'number', min: 1, max: 200 },
  },
  pool_preview: {
    pool: { kind: 'string', required: true },
    target: { kind: 'string' },
    /** '' 取首列 / '*' 全部列自动注入 / 具体列名 */
    column: { kind: 'string' },
    mode: { kind: 'string', enum: ['per_vu', 'per_request', 'random'] },
    vuCount: { kind: 'number', min: 0, max: 100000 },
  },
  pool_columns_set: {
    pool: { kind: 'string', required: true },
    columns: { kind: 'array', required: true, min: 1, max: 24 },
  },
  pool_item_toggle: {
    itemId: { kind: 'number', required: true },
    enabled: { kind: 'boolean', required: true },
  },
  pool_health_refresh: { pool: { kind: 'string', required: true } },
  // 写操作：必须经用户确认
  cluster_start: {
    planId: { kind: 'number', required: true },
    port: { kind: 'number', min: 1024, max: 65535 },
    pairCodeTtlSec: { kind: 'number', min: 60, max: 3600 },
    masterName: { kind: 'string' },
    longRunAck: { kind: 'boolean' },
    poolBindings: { kind: 'array' },
    /** 集群变量策略：主节点优先或本机优先 */
    varPolicy: { kind: 'string', enum: ['master_wins', 'local_wins'] },
  },
  cluster_prepare: {
    jobId: { kind: 'number', required: true },
    allocationMode: { kind: 'string', enum: ['auto', 'even', 'custom'] },
    weights: { kind: 'array' },
  },
  cluster_set_total: {
    jobId: { kind: 'number', required: true },
    totalConcurrent: { kind: 'number', min: 1, max: 100000 },
    perNodeConcurrent: { kind: 'number', min: 1, max: 100000 },
  },
  cluster_launch: { jobId: { kind: 'number', required: true } },
  cluster_var_audit: { jobId: { kind: 'number', required: true } },
  cluster_stop: {
    jobId: { kind: 'number', required: true },
    reason: { kind: 'string' },
  },
  cluster_close: { jobId: { kind: 'number', required: true } },
  cluster_approve_join: {
    jobId: { kind: 'number', required: true },
    nodeId: { kind: 'string', required: true },
  },
  cluster_reject_join: {
    jobId: { kind: 'number', required: true },
    nodeId: { kind: 'string', required: true },
    reason: { kind: 'string' },
  },
  cluster_auto_accept: {
    jobId: { kind: 'number', required: true },
    enabled: { kind: 'boolean', required: true },
  },
  cluster_join_master: {
    masterAddr: { kind: 'string', required: true },
    pairCode: { kind: 'string' },
    nodeName: { kind: 'string' },
  },
  pool_create: {
    name: { kind: 'string', required: true },
    kind: { kind: 'string', enum: ['parameter', 'token'] },
    sensitive: { kind: 'boolean' },
    description: { kind: 'string' },
    /** 自定义列名，如 phone / password；首列必填 */
    columns: { kind: 'array', item: 'string' },
  },
  pool_import: {
    pool: { kind: 'string', required: true },
    text: { kind: 'string', required: true },
  },
  pool_delete: { pool: { kind: 'string', required: true } },
  pool_bind_plan: {
    planId: { kind: 'number', required: true },
    bindings: { kind: 'array', required: true },
  },
  env_create: {
    projectId: { kind: 'number', required: true },
    name: { kind: 'string', required: true },
  },
  env_var_save: {
    projectId: { kind: 'number', required: true },
    envId: { kind: 'number', required: true },
    variables: { kind: 'array' },
    removeKeys: { kind: 'array', item: 'string' },
  },
  env_activate: {
    projectId: { kind: 'number', required: true },
    id: { kind: 'number', required: true },
  },
  plan_list: { projectId: { kind: 'number' } },
  plan_get: { id: { kind: 'number', required: true } },
  plan_delete: { id: { kind: 'number', required: true } },
  plan_duplicate: { id: { kind: 'number', required: true } },
  plan_templates: {},
  plan_export: {
    planIds: { kind: 'array', required: true, item: 'number', min: 1, max: 20 },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    includeSensitive: { kind: 'boolean' },
  },
  plan_save: {
    projectId: { kind: 'number', required: true },
    requestId: { kind: 'number' },
    requestIds: { kind: 'array', item: 'number', min: 1 },
    requestWeights: { kind: 'array' },
    name: { kind: 'string', required: true },
    mode: { kind: 'string', enum: ['fixed', 'stages'] },
    concurrent: { kind: 'number', min: 1, max: 5000 },
    durationSec: { kind: 'number', min: 1, max: 86400 },
    rampUpSec: { kind: 'number', min: 0, max: 3600 },
    thinkTimeMs: { kind: 'number', min: 0, max: 600000 },
    targetRps: { kind: 'number', min: 1, max: 100000 },
    protocol: { kind: 'string', enum: ['auto', 'http1', 'http2'] },
    autoSaturation: { kind: 'boolean' },
    stages: { kind: 'any' },
    slaP95: { kind: 'number', min: 1 },
    slaP99: { kind: 'number', min: 1 },
    slaErrorRate: { kind: 'number', min: 0 },
    slaMinRps: { kind: 'number', min: 0 },
    envId: { kind: 'number' },
    captureMode: { kind: 'string', enum: ['auto', 'capacity', 'locate'] },
    topN: { kind: 'number', min: 0, max: 5000 },
    slowThresholdMs: { kind: 'number', min: 0 },
    baselineReportId: { kind: 'number' },
    poolBindings: { kind: 'array' },
  },
  stress_start: {
    requestId: { kind: 'number' },
    requestIds: { kind: 'array', item: 'number', min: 1 },
    requestWeights: { kind: 'array' },
    url: { kind: 'string' },
    method: { kind: 'string', enum: METHODS },
    name: { kind: 'string' },
    headers: { kind: 'any' },
    params: { kind: 'any' },
    bodyType: { kind: 'string', enum: BODY_TYPES },
    body: { kind: 'any' },
    envId: { kind: 'number' },
    concurrent: { kind: 'number', min: 1, max: 5000 },
    durationSec: { kind: 'number', min: 1, max: 86400 },
    rampUpSec: { kind: 'number', min: 0, max: 3600 },
    thinkTimeMs: { kind: 'number', min: 0, max: 600000 },
    targetRps: { kind: 'number', min: 1, max: 100000 },
    protocol: { kind: 'string', enum: ['auto', 'http1', 'http2'] },
    autoSaturation: { kind: 'boolean' },
    stages: { kind: 'any' },
    slaP95: { kind: 'number', min: 1 },
    slaP99: { kind: 'number', min: 1 },
    slaErrorRate: { kind: 'number', min: 0 },
    slaMinRps: { kind: 'number', min: 0 },
    captureMode: { kind: 'string', enum: ['auto', 'capacity', 'locate'] },
    topN: { kind: 'number', min: 0, max: 5000 },
    slowThresholdMs: { kind: 'number', min: 0 },
    baselineReportId: { kind: 'number' },
    runGroupId: { kind: 'number' },
    longRunAck: { kind: 'boolean' },
    poolBindings: { kind: 'array' },
  },
  stress_stop: {},
  run_batch: {
    requestIds: { kind: 'array', required: true, item: 'number', min: 1 },
    rounds: { kind: 'number', min: 1, max: 100 },
    envId: { kind: 'number' },
    stopOnError: { kind: 'boolean' },
    // 硬规则 5：批量执行同样按 30 秒单请求超时
    timeoutMs: { kind: 'number', min: 1000, max: 30000 },
  },
  project_import: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  project_export: {
    projectId: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  api_import: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    projectId: { kind: 'number' },
  },
  openapi_import: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    projectId: { kind: 'number' },
  },
  openapi_export: {
    projectId: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  report_export: {
    id: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    format: { kind: 'string', enum: ['html', 'classic'] },
  },
  report_export_xlsx: {
    id: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  report_node_series: {
    reportIds: { kind: 'array', item: 'number', max: 20 },
    node: { kind: 'string' },
  },
  report_interface_series: {
    id: { kind: 'number', required: true },
    index: { kind: 'number', min: 0, max: 19 },
    points: { kind: 'boolean' },
    limit: { kind: 'number', min: 10, max: 300 },
  },
  workspace_stats: {},
  dashboard_metrics: {},
  /* ---------------- 阶段四：业务工具补齐 ---------------- */
  env_delete: { id: { kind: 'number', required: true } },
  env_script_save: {
    id: { kind: 'number', required: true },
    script: { kind: 'string' },
  },
  report_delete: { id: { kind: 'number', required: true } },
  report_requests: {
    id: { kind: 'number', required: true },
    page: { kind: 'number', min: 1 },
    pageSize: { kind: 'number', min: 1, max: 200 },
    success: { kind: 'boolean' },
  },
  history_stats: {},
  run_list: {
    requestId: { kind: 'number', required: true },
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 199 },
  },
  run_get: { id: { kind: 'number', required: true } },
  system_snapshot: {},
  system_process_list: {
    keyword: { kind: 'string' },
    limit: { kind: 'number', min: 1, max: 50 },
    byMemory: { kind: 'boolean' },
  },
  app_info: {},
  notes_counts: {},
  notes_tags: {},
  notes_snooze: {
    id: { kind: 'number', required: true },
    minutes: { kind: 'number', required: true, min: 1, max: 10_080 },
  },
  cookie_list: {},
  /* ---------------- 阶段四：工具箱（复用 src/tools/*） ---------------- */
  toolbox_json_format: {
    text: { kind: 'string', required: true },
    indent: { kind: 'number', min: 0, max: 8 },
  },
  toolbox_json_to_entity: {
    text: { kind: 'string', required: true },
    target: { kind: 'string', required: true, enum: ['java', 'csharp', 'go', 'ts'] },
    rootName: { kind: 'string' },
    packageName: { kind: 'string' },
    lombok: { kind: 'boolean' },
    comments: { kind: 'boolean' },
  },
  toolbox_json_to_sql: {
    text: { kind: 'string', required: true },
    table: { kind: 'string', required: true },
    mode: { kind: 'string', enum: ['single', 'batch'] },
  },
  toolbox_convert: {
    text: { kind: 'string', required: true },
    kind: {
      kind: 'string',
      required: true,
      enum: [
        'json2yaml',
        'yaml2json',
        'json2xml',
        'xml2json',
        'csv2json',
        'json2csv',
        'json2markdown',
        'json2query',
        'query2json',
      ],
    },
    delimiter: { kind: 'string' },
    rootName: { kind: 'string' },
  },
  toolbox_timestamp: { input: { kind: 'string' } },
  toolbox_base64: {
    text: { kind: 'string', required: true },
    action: { kind: 'string', required: true, enum: ['encode', 'decode', 'urlEncode', 'urlDecode'] },
  },
  toolbox_hash: {
    text: { kind: 'string', required: true },
    algorithm: { kind: 'string', required: true, enum: ['MD5', 'SHA1', 'SHA256', 'SHA512'] },
    hmacKey: { kind: 'string' },
  },
  toolbox_url: { text: { kind: 'string', required: true } },
  toolbox_regex: {
    pattern: { kind: 'string', required: true },
    text: { kind: 'string', required: true },
    flags: { kind: 'string' },
  },
  toolbox_jwt: { token: { kind: 'string', required: true } },
  toolbox_diff: {
    left: { kind: 'string', required: true },
    right: { kind: 'string', required: true },
    format: { kind: 'string', enum: ['text', 'json'] },
  },
  toolbox_uuid: { count: { kind: 'number', min: 1, max: 20 } },
  /* ---------------- 阶段四：工具目录检索 ---------------- */
  tool_search: { keyword: { kind: 'string', required: true } },
  /* ---------------- 自动化测试域 ---------------- */
  test_suite_list: {
    projectId: { kind: 'number' },
    keyword: { kind: 'string' },
    tag: { kind: 'string' },
  },
  test_suite_get: { id: { kind: 'number', required: true } },
  test_suite_create: {
    projectId: { kind: 'number', required: true },
    name: { kind: 'string', required: true },
    description: { kind: 'string' },
    envId: { kind: 'number' },
    tags: { kind: 'array', item: 'string' },
    config: { kind: 'object' },
    setupScript: { kind: 'string' },
    teardownScript: { kind: 'string' },
  },
  test_suite_update: {
    id: { kind: 'number', required: true },
    name: { kind: 'string' },
    description: { kind: 'string' },
    envId: { kind: 'number' },
    tags: { kind: 'array', item: 'string' },
    config: { kind: 'object' },
    setupScript: { kind: 'string' },
    teardownScript: { kind: 'string' },
  },
  test_suite_delete: { id: { kind: 'number', required: true } },
  test_case_create: {
    suiteId: { kind: 'number', required: true },
    name: { kind: 'string', required: true },
    kind: { kind: 'string', required: true, enum: ['request', 'python', 'stress'] },
    requestId: { kind: 'number' },
    datasetId: { kind: 'number' },
    dependsOn: { kind: 'array', item: 'string' },
    assertions: { kind: 'array' },
    variables: { kind: 'object' },
    preScript: { kind: 'string' },
    postScript: { kind: 'string' },
    mainScript: { kind: 'string' },
    stress: { kind: 'object' },
    timeoutMs: { kind: 'number', min: 500, max: 600000 },
    retries: { kind: 'number', min: 0, max: 3 },
  },
  test_case_update: {
    id: { kind: 'number', required: true },
    name: { kind: 'string' },
    kind: { kind: 'string', enum: ['request', 'python', 'stress'] },
    requestId: { kind: 'number' },
    datasetId: { kind: 'number' },
    dependsOn: { kind: 'array', item: 'string' },
    assertions: { kind: 'array' },
    variables: { kind: 'object' },
    preScript: { kind: 'string' },
    postScript: { kind: 'string' },
    mainScript: { kind: 'string' },
    stress: { kind: 'object' },
    timeoutMs: { kind: 'number', min: 500, max: 600000 },
    retries: { kind: 'number', min: 0, max: 3 },
  },
  test_case_delete: { id: { kind: 'number', required: true } },
  test_run_start: {
    suiteId: { kind: 'number', required: true },
    envId: { kind: 'number' },
    failFast: { kind: 'boolean' },
    vars: { kind: 'object' },
    secrets: { kind: 'object' },
  },
  test_run_stop: { runId: { kind: 'number', required: true } },
  test_run_get: { runId: { kind: 'number', required: true } },
  test_report_export: {
    runId: { kind: 'number', required: true },
    formats: { kind: 'array', item: 'string' },
  },
  /* ---------------- 抓包域 ---------------- */
  capture_status: {},
  capture_flow_list: {
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0, max: 4999 },
    method: { kind: 'string', enum: METHODS },
    host: { kind: 'string' },
    status: { kind: 'number', min: 100, max: 599 },
    keyword: { kind: 'string' },
  },
  capture_flow_get: { id: { kind: 'number', required: true } },
  capture_start: {
    port: { kind: 'number', min: 1, max: 65535 },
    bindAddr: { kind: 'string' },
    sslHosts: { kind: 'array', item: 'string' },
    ignorePatterns: { kind: 'array', item: 'string' },
    captureStatic: { kind: 'boolean' },
    upstreamProxy: { kind: 'string' },
  },
  capture_stop: {},
  capture_auto_get: {},
  capture_auto_set: {
    enabled: { kind: 'boolean', required: true },
    scope: { kind: 'string', enum: ['llm', 'all'] },
  },
  capture_repeat: {
    id: { kind: 'number', required: true },
    method: { kind: 'string', enum: METHODS },
    url: { kind: 'string' },
    headers: { kind: 'any' },
    body: { kind: 'string' },
  },
  capture_export: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    format: { kind: 'string', enum: ['har', 'zip'] },
    ids: { kind: 'array', item: 'number' },
  },
  /* ---------------- 测试域补齐 ---------------- */
  test_dataset_list: { suiteId: { kind: 'number', required: true } },
  test_dataset_get: { id: { kind: 'number', required: true } },
  test_dataset_save: {
    id: { kind: 'number' },
    suiteId: { kind: 'number' },
    name: { kind: 'string' },
    format: { kind: 'string', enum: ['json', 'csv'] },
    path: { kind: 'string' },
    content: { kind: 'string' },
  },
  test_dataset_delete: { id: { kind: 'number', required: true } },
  test_suite_import: {
    path: { kind: 'string', required: true, pattern: ABS_PATH },
    projectId: { kind: 'number' },
    onConflict: { kind: 'string', enum: ['skip', 'overwrite', 'rename'] },
  },
  test_suite_export: {
    suiteId: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  test_run_list: {
    suiteId: { kind: 'number' },
    page: { kind: 'number', min: 1 },
    size: { kind: 'number', min: 1, max: 100 },
  },
  test_artifact_list: { runId: { kind: 'number', required: true } },
  test_artifact_export: {
    artifactId: { kind: 'number', required: true },
    path: { kind: 'string', required: true, pattern: ABS_PATH },
  },
  test_preflight: {
    suiteId: { kind: 'number', required: true },
    envId: { kind: 'number' },
  },
  /* ---------------- 批量创建请求 ---------------- */
  request_batch_create: {
    collectionId: { kind: 'number', required: true },
    requests: { kind: 'array', required: true, min: 1, max: 50 },
  },
  /* ---------------- 集群历史与变量来源（只读） ---------------- */
  cluster_jobs_list: {
    page: { kind: 'number', min: 1 },
    pageSize: { kind: 'number', min: 1, max: 100 },
    status: { kind: 'string' },
    keyword: { kind: 'string' },
  },
  cluster_job_detail: { jobId: { kind: 'number', required: true } },
  cluster_slave_history: {
    limit: { kind: 'number', min: 1, max: 200 },
    offset: { kind: 'number', min: 0 },
  },
  stress_var_sources: { config: { kind: 'object', required: true } },
  /* ---------------- 本机 Token 用量看板（只读） ---------------- */
  token_usage_summary: {
    days: { kind: 'number', min: 1, max: 365 },
    top: { kind: 'number', min: 1, max: 50 },
    source: {
      kind: 'string',
      enum: ['workbuddy', 'codex', 'claude', 'chatgpt', 'ccswitch', 'capture'],
    },
  },
  token_usage_clients: {},
}

function checkRule(key: string, value: unknown, rule: ArgRule): string | null {
  if (value === undefined || value === null || value === '') {
    return rule.required ? `缺少必填参数 ${key}` : null
  }
  switch (rule.kind) {
    case 'any':
      return null
    case 'string': {
      const text =
        typeof value === 'string' ? value : typeof value === 'number' ? String(value) : ''
      if (!text) return `参数 ${key} 必须是字符串`
      if (rule.enum && !rule.enum.includes(text)) {
        return `参数 ${key} 必须是 ${rule.enum.join(' / ')} 之一`
      }
      if (rule.pattern && !rule.pattern.test(text)) {
        return `参数 ${key} 需要本机绝对路径（如 D:\\data\\api.json）`
      }
      return null
    }
    case 'number': {
      const num =
        typeof value === 'number'
          ? value
          : typeof value === 'string' && value.trim() !== ''
            ? Number(value)
            : Number.NaN
      if (!Number.isFinite(num)) return `参数 ${key} 必须是数字`
      if (rule.min !== undefined && num < rule.min) return `参数 ${key} 不能小于 ${rule.min}`
      if (rule.max !== undefined && num > rule.max) return `参数 ${key} 不能大于 ${rule.max}`
      return null
    }
    case 'boolean':
      return typeof value === 'boolean' ? null : `参数 ${key} 必须是布尔值`
    case 'object':
      return typeof value === 'object' && !Array.isArray(value)
        ? null
        : `参数 ${key} 必须是对象`
    case 'array': {
      if (!Array.isArray(value)) return `参数 ${key} 必须是数组`
      if (rule.min !== undefined && value.length < rule.min) {
        return `参数 ${key} 至少需要 ${rule.min} 项`
      }
      if (rule.max !== undefined && value.length > rule.max) {
        return `参数 ${key} 最多 ${rule.max} 项`
      }
      if (rule.item === 'number' && value.some((entry) => !Number.isFinite(Number(entry)))) {
        return `参数 ${key} 必须是数字数组`
      }
      if (rule.item === 'string' && value.some((entry) => typeof entry !== 'string')) {
        return `参数 ${key} 必须是字符串数组`
      }
      return null
    }
    default:
      return null
  }
}

/** 校验工具入参；返回中文错误（作为 Observation 回灌给模型），合法返回 null */
export function validateToolArgs(tool: string, args: ToolArgs): string | null {
  if (typeof args !== 'object' || args === null || Array.isArray(args)) {
    return '参数必须是 JSON 对象'
  }
  const schema = SCHEMAS[tool] ?? {}
  for (const [key, rule] of Object.entries(schema)) {
    const error = checkRule(key, args[key], rule)
    if (error) return error
  }
  return null
}

/* ---------------- 单一定义源（AI-11） ----------------
 * SCHEMAS 是工具参数的唯一来源：提示词参数行、原生 function calling 的
 * JSON Schema、执行前校验全部由它派生，避免多处维护时漏改。
 */

export interface NativeToolDef {
  name: string
  description: string
  parameters: Record<string, unknown>
}

const JSON_KINDS: Record<ArgKind, string | null> = {
  string: 'string',
  number: 'number',
  boolean: 'boolean',
  object: 'object',
  array: 'array',
  any: null,
}

function propertySchema(rule: ArgRule): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  const type = JSON_KINDS[rule.kind]
  if (type) out.type = type
  if (rule.enum) out.enum = [...rule.enum]
  if (rule.pattern) out.pattern = rule.pattern.source
  if (rule.kind === 'number') {
    if (rule.min !== undefined) out.minimum = rule.min
    if (rule.max !== undefined) out.maximum = rule.max
  }
  if (rule.kind === 'array') {
    if (rule.item) out.items = { type: rule.item }
    if (rule.min !== undefined) out.minItems = rule.min
    if (rule.max !== undefined) out.maxItems = rule.max
  }
  return out
}

/** 工具参数的 JSON Schema（原生 function calling 与文档共用） */
export function toolParameterSchema(tool: string): Record<string, unknown> {
  const rules = SCHEMAS[tool] ?? {}
  const properties: Record<string, unknown> = {}
  const required: string[] = []
  for (const [key, rule] of Object.entries(rules)) {
    properties[key] = propertySchema(rule)
    if (rule.required) required.push(key)
  }
  return { type: 'object', properties, required }
}

/** 从 Schema 派生给提示词看的紧凑参数签名（只标必填、枚举、范围和数组） */
export function toolArgsSignature(tool: string): string {
  const rules = SCHEMAS[tool] ?? {}
  const parts = Object.entries(rules).map(([key, rule]) => {
    let label = ''
    if (rule.pattern) label = '绝对路径'
    // 枚举过多时只标 enum，避免把整张枚举表塞进提示词；完整枚举在 JSON Schema 里
    else if (rule.enum) label = rule.enum.length <= 5 ? `enum(${rule.enum.join('|')})` : 'enum'
    else if (rule.kind === 'array') label = rule.item ? `${rule.item}[]` : 'array'
    return `${key}${rule.required ? '' : '?'}${label ? `: ${label}` : ''}`
  })
  return parts.length ? `{ ${parts.join(', ')} }` : '无'
}

/** 原生 function calling 的工具清单：由同一份 Schema 派生 */
export function nativeToolDefs(): NativeToolDef[] {
  return SPECS.map((spec) => ({
    name: spec.name,
    description: spec.desc,
    parameters: toolParameterSchema(spec.name),
  }))
}

/* ---------------- 数据脱敏（禁止明文密钥进入模型上下文） ---------------- */

function maskValue(value: string): string {
  if (!value) return value
  if (value.length <= 6) return '******'
  return `${value.slice(0, 4)}******${value.slice(-2)}`
}

/** 对 token / secret / password / Authorization 等字段做脱敏 */
export function maskSensitive(text: string): string {
  if (!text) return text
  let out = text.replace(
    /((?:Bearer|Basic)\s+)([A-Za-z0-9._~+/=-]{6,})/gi,
    (_match, head: string, value: string) => `${head}${maskValue(value)}`,
  )
  out = out.replace(
    /("[^"]*(?:api[_-]?key|token|secret|password|authorization|cookie|private[_-]?key)[^"]*"\s*:\s*)"([^"]*)"/gi,
    (_match, key: string, value: string) => `${key}"${maskValue(value)}"`,
  )
  out = out.replace(
    /((?:api[_-]?key|token|secret|password|appsecret|clientsecret|authorization|cookie)\s*[:=]\s*)(?!\*{2})([^\s,;}\]"'&]+)/gi,
    (_match, head: string, value: string) => `${head}${maskValue(value)}`,
  )
  return out
}

const SENSITIVE_KEY =
  /^(?:api[_-]?key|token|secret|password|authorization|cookie|private[_-]?key|appsecret|clientsecret)$/i

/** 递归打码参数对象；字符串里内嵌的 JSON（典型是请求 Body）也会解析后打码 */
function maskArgsDeep(value: unknown, maskEnvValue: boolean): unknown {
  if (Array.isArray(value)) return value.map((item) => maskArgsDeep(item, maskEnvValue))
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {}
    for (const [key, item] of Object.entries(value)) {
      if (SENSITIVE_KEY.test(key) || (maskEnvValue && key === 'value')) {
        out[key] = maskValue(item === null || item === undefined ? '' : String(item))
      } else {
        out[key] = maskArgsDeep(item, maskEnvValue)
      }
    }
    return out
  }
  if (typeof value === 'string') {
    const trimmed = value.trim()
    const looksJson =
      (trimmed.startsWith('{') && trimmed.endsWith('}')) ||
      (trimmed.startsWith('[') && trimmed.endsWith(']'))
    if (looksJson) {
      try {
        return JSON.stringify(maskArgsDeep(JSON.parse(trimmed), maskEnvValue))
      } catch {
        return maskSensitive(value)
      }
    }
    return maskSensitive(value)
  }
  return value
}

/**
 * 工具流水落库前的参数：先脱敏再截断。
 * 先截断会把长密钥切成半截，正则匹配不到，反而漏出明文。
 * `env_var_save` 的变量值等价于密钥，按 `value` 字段单独打码。
 */
export function maskedArgsForLog(tool: string, args: ToolArgs): string {
  const masked = maskArgsDeep(args ?? {}, tool === 'env_var_save')
  return clip(maskSensitive(pretty(masked)), 2000)
}

/* ---------------- 参数归一化 ---------------- */

function clip(text: string, limit: number): string {
  if (text.length <= limit) return text
  return `${text.slice(0, limit)}\n…（已截断，共 ${text.length} 字符）`
}

/** 列表类工具单页上限：默认 50，最大 200（AI-08） */
const LIST_PAGE_DEFAULT = 50
const LIST_PAGE_MAX = 200

function pageWindow(args?: ToolArgs): { limit: number; offset: number } {
  const limit = Math.min(
    LIST_PAGE_MAX,
    Math.max(1, Math.round(optionalNum(args?.limit) ?? LIST_PAGE_DEFAULT)),
  )
  const offset = Math.max(0, Math.round(optionalNum(args?.offset) ?? 0))
  return { limit, offset }
}

/**
 * 列表类工具统一输出结构：明确给出 total、offset 与 nextCursor。
 * 模型可以直接引用 total，需要更多明细时用 nextCursor 作为 offset 继续翻页，
 * 不会把「截断」误当成真实数量，也不用一次把全量塞进上下文。
 */
function summarizeList(list: unknown[], args?: ToolArgs): Record<string, unknown> {
  const { limit, offset } = pageWindow(args)
  return pageEnvelope(list.length, list.slice(offset, offset + limit), args)
}

/** 已按 offset / limit 切好的明细 + 全量总数 → 统一分页信封 */
function pageEnvelope(
  total: number,
  rows: unknown[],
  args?: ToolArgs,
): Record<string, unknown> {
  const offset = Math.max(0, Math.round(optionalNum(args?.offset) ?? 0))
  const next = offset + rows.length
  const nextCursor = next < total ? String(next) : null
  return {
    total,
    offset,
    shown: rows.length,
    truncated: nextCursor !== null,
    nextCursor,
    items: rows,
  }
}

/** 分页元信息：只有列表工具显式返回 offset / nextCursor 时才带出 */
function pageMeta(record: Record<string, unknown>): {
  offset?: number
  nextCursor?: string | null
} {
  const offset = record.offset
  const cursor = record.nextCursor
  return {
    ...(typeof offset === 'number' && Number.isFinite(offset) ? { offset } : {}),
    ...(typeof cursor === 'string' ? { nextCursor: cursor } : cursor === null ? { nextCursor: null } : {}),
  }
}

/** 工具结果摘要：界面卡片先展示这一行，全文收进「详情」 */
function envelopeOf(
  tool: string,
  raw: unknown,
): {
  summary: string
  total?: number
  truncated?: boolean
  offset?: number
  nextCursor?: string | null
} {
  if (Array.isArray(raw)) {
    return { summary: `共 ${raw.length} 条记录`, total: raw.length, truncated: false }
  }
  if (typeof raw === 'string') {
    const line = raw.split('\n').find((item) => item.trim()) ?? ''
    return { summary: line.length > 120 ? `${line.slice(0, 120)}…` : line || '已完成' }
  }
  if (raw && typeof raw === 'object') {
    const record = raw as Record<string, unknown>
    // 发送类工具自己算好了摘要（含断言 / 脚本结果），直接采用
    if (typeof record.summary === 'string' && record.summary) {
      const total = Number(record.total)
      return {
        summary: record.summary,
        ...(Number.isFinite(total) ? { total } : {}),
        // 摘要型结果（例如 run_get）也要把截断标记带到界面
        ...(record.truncated === true ? { truncated: true } : {}),
        ...pageMeta(record),
      }
    }
    const total = Number(record.total)
    if (Number.isFinite(total) && Array.isArray(record.items)) {
      const shown = record.items.length
      const meta = pageMeta(record)
      const nextCursor = meta.nextCursor ?? null
      const truncated = record.truncated === true || nextCursor !== null || total > shown
      const offset = Number(record.offset)
      return {
        summary: `共 ${total} 条${truncated ? `，本次 ${shown} 条${nextCursor ? `（下一页 offset=${nextCursor}）` : ''}` : ''}`,
        total,
        truncated,
        ...(Number.isFinite(offset) ? { offset } : {}),
        nextCursor,
      }
    }
    if (Number.isFinite(total) && 'total' in record) {
      return { summary: `共 ${total} 条`, total }
    }
    if ('deleted' in record) {
      return { summary: `已删除 #${str(record.deleted)}` }
    }
    if (typeof record.name === 'string' && record.name) {
      return { summary: `完成：${record.name}${record.id ? `（#${record.id}）` : ''}` }
    }
    if (record.摘要) {
      return { summary: `${str(record.算法, toolLabel(tool))}：${str(record.摘要)}` }
    }
    if (record.说明) return { summary: str(record.说明) }
  }
  return { summary: `${toolLabel(tool)}已完成` }
}

function str(value: unknown, fallback = ''): string {
  if (value === null || value === undefined) return fallback
  return typeof value === 'string' ? value : String(value)
}

/* ---------------- 中文标签：英文枚举 / 数字 ID 一律先翻译再交给模型 ---------------- */

const REPORT_STATUS_LABELS: Record<string, string> = {
  completed: '已完成',
  running: '运行中',
  stopped: '已停止',
  aborted: '已中止',
  failed: '失败',
  pending: '排队中',
  queued: '排队中',
  interrupted: '已中断',
}

const STRESS_MODE_LABELS: Record<string, string> = {
  fixed: '固定并发',
  ramp: '渐进加压',
  rampup: '渐进加压',
  stage: '分阶段加压',
  stages: '分阶段加压',
  duration: '定时长',
  count: '定次数',
}

/**
 * 自动化测试域的三个枚举。
 * kind 是写入时的机器值（request / python / stress），所以只额外给中文标签、不改原值，
 * 避免模型把「脚本用例」回填到 test_case_create 的 kind 上被 SCHEMAS 的 enum 拦下。
 */
const TEST_CASE_KIND_LABELS: Record<string, string> = {
  request: '接口用例',
  python: '脚本用例',
  stress: '压测用例',
}

/** 运行状态：queued → running → passed / failed / error / cancelled；用例级别另有 skipped */
const TEST_RUN_STATUS_LABELS: Record<string, string> = {
  queued: '排队中',
  running: '运行中',
  passed: '通过',
  failed: '失败',
  error: '错误',
  skipped: '跳过',
  cancelled: '已取消',
  stopped: '已停止',
}

const TEST_TRIGGER_LABELS: Record<string, string> = {
  ui: '界面手动',
  ai: '航仔发起',
  cli: '命令行',
  schedule: '定时计划',
}

const BODY_TYPE_LABELS: Record<string, string> = {
  none: '无请求体',
  json: 'JSON',
  form: '表单',
  formdata: '表单',
  'form-data': '表单文件上传',
  multipart: '表单文件上传',
  urlencoded: 'URL 编码表单',
  'x-www-form-urlencoded': 'URL 编码表单',
  raw: '原始文本',
  text: '纯文本',
  xml: 'XML',
  binary: '二进制',
  graphql: 'GraphQL',
}

const ERROR_TYPE_LABELS: Record<string, string> = {
  http: 'HTTP 错误状态码',
  timeout: '请求超时',
  tls: '证书 / TLS 握手失败',
  connect: '连接失败',
  dns: 'DNS 解析失败',
  network: '网络异常',
  assertion: '断言失败',
  unknown: '未知错误',
}

/** 命中映射就返回中文，否则原样返回（含空值兜底） */
function cnLabel(map: Record<string, string>, value: unknown, fallback = ''): string {
  const raw = str(value).trim()
  if (!raw) return fallback
  return map[raw.toLowerCase()] ?? raw
}

function fmtTime(ms?: number | null): string {
  if (!ms) return '—'
  const date = new Date(ms)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
}

function pct(part: number, total: number): string {
  if (!total) return '0%'
  return `${((part / total) * 100).toFixed(1)}%`
}

function fmtBytes(bytes: number): string {
  if (!bytes) return '0 B'
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

function flattenCollections(nodes: unknown[]): { id: number; name: string }[] {
  const out: { id: number; name: string }[] = []
  const walk = (list: unknown[]) => {
    for (const entry of list) {
      if (!entry || typeof entry !== 'object') continue
      const node = entry as { id?: number; name?: string; children?: unknown[] }
      if (typeof node.id === 'number') out.push({ id: node.id, name: str(node.name) })
      if (Array.isArray(node.children)) walk(node.children)
    }
  }
  walk(nodes)
  return out
}

/** 报告里只有 requestId / envId，这里换成项目名 / 请求名 / 环境名，避免回答里出现裸数字 */
async function describeReportTarget(requestId?: number | null, envId?: number | null) {
  const target = { project: '', request: '', environment: '' }
  let projectId: number | undefined

  if (requestId) {
    try {
      const detail = await requestGet(requestId)
      target.request = `${detail.method} ${detail.name}`
      const projects = await projectList().catch(() => [])
      for (const project of projects) {
        const tree = await collectionTree(project.id).catch(() => [])
        const hit = flattenCollections(tree).some((node) => node.id === detail.collectionId)
        if (hit) {
          projectId = project.id
          target.project = project.name
          break
        }
      }
    } catch {
      target.request = '请求已删除'
    }
  }

  if (envId) {
    const projects = projectId ? [{ id: projectId, name: target.project }] : await projectList().catch(() => [])
    for (const project of projects) {
      const envs = await envList(project.id).catch(() => [])
      const hit = envs.find((item) => item.id === envId)
      if (hit) {
        target.environment = hit.name
        if (!target.project) target.project = project.name
        break
      }
    }
    if (!target.environment) target.environment = '环境已删除'
  }

  return target
}

/** 执行记录：项目名替代 projectId，时间格式化，避免回答里出现裸数字 */
function historyRows(
  rows: {
    requestName?: string | null
    projectId?: number | null
    method: string
    url: string
    statusCode?: number | null
    durationMs?: number | null
    createdAt: number
  }[],
  projectNames: Map<number, string>,
) {
  return rows.map((row) => ({
    接口: row.requestName || '未命名接口',
    方法: row.method,
    URL: row.url,
    状态码: row.statusCode ?? '无响应',
    耗时:
      row.durationMs === null || row.durationMs === undefined
        ? '—'
        : `${row.durationMs} 毫秒`,
    时间: fmtTime(row.createdAt),
    所属项目: row.projectId
      ? projectNames.get(row.projectId) ?? '项目已删除'
      : '未关联项目',
  }))
}

/** 接口类列表：保留 id 供后续调用，时间换成可读格式 */
function requestRows<
  T extends {
    id: number
    name: string
    method: string
    url: string
    updatedAt: number
    collectionName?: string
  },
>(rows: T[]) {
  return rows.map((row) => ({
    id: row.id,
    name: row.name,
    method: row.method,
    url: row.url,
    ...(row.collectionName ? { 所属集合: row.collectionName } : {}),
    更新时间: fmtTime(row.updatedAt),
  }))
}

/** 工作台总览：字段名中文化，避免回答里出现 projectCount 这类 key */
function workspaceDigest(stats: {
  projectCount: number
  collectionCount: number
  requestCount: number
  environmentCount: number
  historyCount: number
  reportCount: number
  reportRequestTotal: number
  reportSuccessTotal: number
  recentHistory: number
  recentReports: number
}) {
  return {
    项目数: stats.projectCount,
    集合数: stats.collectionCount,
    接口数: stats.requestCount,
    环境数: stats.environmentCount,
    执行记录数: stats.historyCount,
    压测报告数: stats.reportCount,
    压测请求总数: stats.reportRequestTotal,
    压测成功总数: stats.reportSuccessTotal,
    压测整体成功率: pct(stats.reportSuccessTotal, stats.reportRequestTotal),
    近7天请求数: stats.recentHistory,
    近7天新增报告: stats.recentReports,
  }
}

/** 数据大屏指标：分组标签、耗时、成功率全部转中文与可读单位 */
function dashboardDigest(metrics: DashboardMetrics) {
  return {
    最近14天趋势: metrics.days.map((item) => ({
      日期: item.date,
      请求数: item.total,
      成功数: item.success,
      成功率: pct(item.success, item.total),
      平均响应: `${Math.round(item.avgRt)} 毫秒`,
    })),
    状态码分布: metrics.codeBuckets.map((item) => ({ 区间: item.label, 次数: item.count })),
    请求方法分布: metrics.methodBuckets.map((item) => ({ 方法: item.label, 次数: item.count })),
    时段分布: metrics.hourBuckets.map((item) => ({ 时段: `${item.hour} 点`, 请求数: item.count })),
    响应耗时分布: metrics.latencyBuckets.map((item) => ({ 区间: item.label, 次数: item.count })),
    热门接口: metrics.topRequests.map((item) => ({
      接口: item.name,
      方法: item.method,
      URL: item.url,
      调用次数: item.count,
      平均响应: `${Math.round(item.avgRt)} 毫秒`,
      成功率: `${item.successRate.toFixed(1)}%`,
    })),
    最活跃项目: metrics.topProjects.map((item) => ({
      项目: item.name,
      调用次数: item.count,
      平均响应: `${Math.round(item.avgRt)} 毫秒`,
      成功率: `${item.successRate.toFixed(1)}%`,
    })),
    压测报告趋势: metrics.reportPoints.map((item) => ({
      报告名称: item.name,
      请求总数: item.totalRequests,
      P95响应: `${Math.round(item.p95Rt)} 毫秒`,
      错误率: `${item.errorRate.toFixed(1)}%`,
      生成时间: fmtTime(item.createdAt),
    })),
  }
}

/** 压测报告列表：状态、时间、成功率全部转成人能直接读的中文 */
function reportRows(list: StressReport[]): Record<string, unknown>[] {
  return list.map((item) => ({
    报告编号: item.id,
    名称: item.title?.trim() || item.planName,
    状态: cnLabel(REPORT_STATUS_LABELS, item.status, '未知'),
    请求总数: item.totalRequests,
    成功数: item.successCount,
    失败数: item.errorCount,
    成功率: pct(item.successCount, item.totalRequests),
    平均响应: `${Math.round(item.avgRt)} 毫秒`,
    P95响应: `${Math.round(item.p95Rt)} 毫秒`,
    平均QPS: Number((item.avgQps ?? 0).toFixed(1)),
    并发数: item.concurrency,
    开始时间: fmtTime(item.startTime),
    创建时间: fmtTime(item.createdAt),
  }))
}

/** 压测报告详情：字段名、枚举值全部中文，且不再暴露 requestId / envId 这类裸数字 */
async function reportDigest(detail: ReportDetail) {
  const report = detail.report
  const config = detail.config
  const target = await describeReportTarget(report.requestId, config?.envId ?? null)
  const clusterMeta = (config as (StressConfig & { cluster?: unknown }) | null)?.cluster as
    | {
        mode?: string
        totalConcurrent?: number
        mergedQps?: number
        peaks?: ReportPeaks | null
        nodes?: Array<{
          name?: string
          role?: string
          qpsAvg?: number
          peakQps?: number
          share?: number
          health?: SampleHealth
          status?: string
          totalRequests?: number | null
          successCount?: number | null
          errorCount?: number | null
          avgRtMs?: number | null
          tps?: number | null
          egressAvgKbps?: number | null
        }>
        nodeSeries?: Array<{ node?: string; points?: unknown[] }>
      }
    | undefined

  // 峰值专题：单机与集群统一从 reportPeaks 读取，避免口径分叉
  const peakData = reportPeaks(detail)
  const peaksDigest = peakData
    ? {
        '最高QPS': {
          值: Number(peakData.qps.value.toFixed(1)),
          出现秒: peakData.qps.second,
          持续秒: peakData.qps.heldSec,
          峰值节点: peakData.qps.topNode || '未记录',
        },
        最高并发: {
          值: peakData.concurrent.value,
          出现秒: peakData.concurrent.second,
          持续秒: peakData.concurrent.heldSec,
        },
        'P95 最差': {
          值: `${Math.round(peakData.p95.value)} 毫秒`,
          出现秒: peakData.p95.second,
        },
        'P99 最差': {
          值: `${Math.round(peakData.p99.value)} 毫秒`,
          出现秒: peakData.p99.second,
        },
        峰值带宽: `${fmtBytes(peakData.bandwidth.value)}/s`,
        最高错误率: `${peakData.errorRate.value.toFixed(2)}%`,
      }
    : '未记录'

  const statusCodes = detail.statusCodes.map((item) => ({
    状态码: item.code,
    次数: item.count,
    占比: pct(item.count, report.totalRequests),
  }))

  const errorTypes = detail.errorTypes.map((item) => ({
    错误类型: cnLabel(ERROR_TYPE_LABELS, item.errorType, '未知错误'),
    次数: item.count,
    占比: pct(item.count, report.totalRequests),
  }))

  const histogram = detail.histogram.map((item) => ({
    区间: item.label,
    请求数: item.count,
    占比: pct(item.count, report.totalRequests),
  }))

  const stages = detail.stages.map((item) => ({
    阶段: item.index + 1,
    并发数: item.concurrent,
    时长: `${item.durationSec} 秒`,
    请求数: item.requests,
    失败数: item.errors,
    平均QPS: item.avgQps,
    平均响应: `${Math.round(item.avgRt)} 毫秒`,
    P95响应: `${Math.round(item.p95Rt)} 毫秒`,
  }))

  const urlStats = (detail.urlStats ?? []).slice(0, 20).map((item) => ({
    方法: item.method,
    地址: item.url,
    状态码: item.statusSummary || item.statusCode,
    请求数: item.requests,
    成功数: item.successCount,
    失败数: item.errorCount,
    成功率: pct(item.successCount, item.requests),
    平均响应: `${item.avgMs.toFixed(1)} 毫秒`,
    最长响应: `${item.maxMs.toFixed(1)} 毫秒`,
    最长耗时时间:
      item.maxAtMs == null ? '未记录' : `第 ${(item.maxAtMs / 1000).toFixed(2)} 秒`,
    平均包: `${item.avgKb.toFixed(2)} KB`,
    总流量: `${item.totalMb.toFixed(3)} MB`,
    错误信息: item.errorMessage || '无',
  }))
  const errorUrls = (detail.urlStats ?? [])
    .filter((item) => item.errorCount > 0)
    .slice(0, 20)
    .map((item) => ({
      方法: item.method,
      地址: item.url,
      错误数: item.errorCount,
      平均响应: `${item.avgMs.toFixed(1)} 毫秒`,
      最长响应: `${item.maxMs.toFixed(1)} 毫秒`,
      错误信息: item.errorMessage || '未记录',
    }))

  const loadGenerators = (detail.loadGenerators ?? []).map((node) => ({
    名称: node.name,
    角色: node.role === 'master' ? '主节点' : '从节点',
    地址: node.addr || '未记录',
    状态: cnLabel(NODE_STATUS_LABELS, node.status, node.status || '未知'),
    总请求: node.totalRequests ?? '未记录',
    成功数: node.successCount ?? '未记录',
    失败数: node.errorCount ?? '未记录',
    并发: node.concurrent,
    成功率:
      node.totalRequests != null && node.successCount != null
        ? pct(node.successCount, node.totalRequests)
        : '未记录',
    平均响应: node.avgRtMs == null ? '未记录' : `${node.avgRtMs.toFixed(1)} 毫秒`,
    TPS: node.tps == null ? '未记录' : Number(node.tps.toFixed(1)),
    出站带宽: node.egressAvgKbps == null ? '未记录' : `${node.egressAvgKbps.toFixed(1)} KB/s`,
    开始时间: node.startMs ? fmtTime(node.startMs) : '未记录',
  }))

  const durationSec =
    report.startTime && report.endTime
      ? Math.max(1, Math.round((report.endTime - report.startTime) / 1000))
      : 0
  const bytesSent = config?.metrics?.bytesSent ?? 0
  const bodySamples = detail.samples.filter((item) => item.bodyAvg > 0)
  // Body 只对「拿到响应」的请求有值：用 responseCount 加权，
  // 否则连接失败/超时的请求会把 Body 平均拉低
  const bodyWeight = (item: (typeof bodySamples)[number]) =>
    item.responseCount && item.responseCount > 0
      ? item.responseCount
      : item.successCount + item.errorCount
  const bodyCount = bodySamples.reduce((sum, item) => sum + bodyWeight(item), 0)
  const bodyAvg =
    bodyCount > 0
      ? bodySamples.reduce((sum, item) => sum + item.bodyAvg * bodyWeight(item), 0) / bodyCount
      : null

  const recentErrors = detail.errors.slice(0, 10).map((item) => ({
    发生时间: `第 ${item.elapsedSec} 秒`,
    错误类型: cnLabel(ERROR_TYPE_LABELS, item.errorType, '未知错误'),
    错误信息: clip(item.errorMessage || '', 300),
    请求地址: item.requestUrl,
    响应状态码: item.responseStatus ?? '无响应',
    响应内容: clip(item.responseBody || '', 300),
  }))

  const samples = detail.samples.slice(-30).map((item) => ({
    第几秒: item.elapsedSec,
    并发: item.concurrent,
    QPS: item.qps,
    平均响应: item.avgRt,
    P95响应: item.p95Rt,
    成功数: item.successCount,
    失败数: item.errorCount,
  }))

  // 多接口合并压测：优先用引擎按接口下标的终态统计；旧报告才退回 URL 归并
  const requestTargets = (config?.requests ?? []).filter(
    (item) => item && (item.url || item.name),
  )
  const multiTarget = requestTargets.length > 1
  const interfaceStats = config?.metrics?.interfaceStats
  const urlKeyOf = (method: string, url: string) => {
    try {
      const parsed = new URL(url)
      return `${(method || '').toUpperCase()} ${parsed.origin}${parsed.pathname}`
    } catch {
      return `${(method || '').toUpperCase()} ${String(url).split('?')[0]}`
    }
  }
  const interfaceSummary = multiTarget
    ? requestTargets.map((item, index) => {
        if (interfaceStats?.length) {
          const stat = interfaceStats.find((row) => row.index === index)
          const requests = stat?.requests ?? 0
          const success = stat?.successCount ?? 0
          return {
            接口: item.name || item.url || '未命名接口',
            方法: item.method ?? '',
            权重: item.weight && item.weight > 0 ? `${(item.weight * 100).toFixed(1)}%` : '平均',
            请求数: requests,
            成功数: success,
            失败数: stat?.errorCount ?? 0,
            成功率: pct(success, requests),
            平均响应: `${(requests > 0 ? (stat?.sumMs ?? 0) / requests : 0).toFixed(1)} 毫秒`,
            最长响应: `${(stat?.maxMs ?? 0).toFixed(1)} 毫秒`,
          }
        }
        const key = urlKeyOf(item.method ?? '', item.url ?? '')
        const rows = (detail.urlStats ?? []).filter(
          (row) => urlKeyOf(row.method, row.url) === key,
        )
        const requests = rows.reduce((sum, row) => sum + row.requests, 0)
        const success = rows.reduce((sum, row) => sum + row.successCount, 0)
        const sumMs = rows.reduce((sum, row) => sum + row.avgMs * row.requests, 0)
        const maxMs = rows.reduce((sum, row) => Math.max(sum, row.maxMs), 0)
        return {
          接口: item.name || item.url || '未命名接口',
          方法: item.method ?? '',
          权重: item.weight && item.weight > 0 ? `${(item.weight * 100).toFixed(1)}%` : '平均',
          请求数: requests,
          成功数: success,
          失败数: requests - success,
          成功率: pct(success, requests),
          平均响应: `${(requests > 0 ? sumMs / requests : 0).toFixed(1)} 毫秒`,
          最长响应: `${maxMs.toFixed(1)} 毫秒`,
          口径: 'URL 归并（旧报告，仅供参考）',
        }
      })
    : undefined

  // 集群限速：配置值是每节点目标，报告按「每节点 × 节点数」合计计算达成率
  const targetTotal = config?.targetRpsTotal ?? config?.targetRps ?? 0
  const targetLabel = config?.targetRps
    ? config.targetRpsScope === 'per_node'
      ? `每节点 ${config.targetRps}（${config.targetRpsNodes ?? 1} 节点，合计 ${targetTotal}）`
      : config.targetRps
    : '不限'

  return {
    报告编号: report.id,
    报告标题: report.title?.trim() || report.planName || target.request || '未命名报告',
    报告名称: report.planName || target.request || '未命名报告',
    状态: cnLabel(REPORT_STATUS_LABELS, report.status, '未知'),
    压测目标: {
      项目: target.project || '未关联项目',
      请求: multiTarget
        ? `全部接口（共 ${requestTargets.length} 个）`
        : target.request || '未关联请求',
      环境: target.environment || '未指定环境',
    },
    时间: {
      开始: fmtTime(report.startTime),
      结束: fmtTime(report.endTime),
      生成: fmtTime(report.createdAt),
    },
    配置: config
      ? {
          加压模式: cnLabel(STRESS_MODE_LABELS, config.mode, '未记录'),
          并发数: report.concurrency,
          目标QPS: targetLabel,
          爬坡时间: config.rampUpSec ? `${config.rampUpSec} 秒` : '无',
          请求体类型: cnLabel(BODY_TYPE_LABELS, config.bodyType, '未记录'),
          连接超时: config.timeoutMs ? `${config.timeoutMs} 毫秒` : '默认',
          建连超时: config.connectTimeoutMs ? `${config.connectTimeoutMs} 毫秒` : '默认',
          跟随重定向: config.followRedirects === undefined ? '未记录' : config.followRedirects ? '开启' : '关闭',
          请求间隔: config.thinkTimeMs ? `${config.thinkTimeMs} 毫秒` : '无',
          自动停止条件: config.stopErrorRate
            ? `错误率达到 ${config.stopErrorRate}%（且请求数 ≥ ${config.stopMinRequests ?? 0}）`
            : '未设置',
          请求头数量: config.headers ?? 0,
          查询参数数量: config.params ?? 0,
        }
      : '无配置快照',
    总体指标: {
      请求总数: report.totalRequests,
      成功数: report.successCount,
      失败数: report.errorCount,
      错误率: pct(report.errorCount, report.totalRequests),
      平均响应: `${Math.round(report.avgRt)} 毫秒`,
      最快响应: `${Math.round(report.minRt)} 毫秒`,
      最慢响应: `${Math.round(report.maxRt)} 毫秒`,
      P50: `${Math.round(report.p50Rt)} 毫秒`,
      P95: `${Math.round(report.p95Rt)} 毫秒`,
      P99: `${Math.round(report.p99Rt)} 毫秒`,
      平均QPS: report.avgQps,
      最高QPS: report.maxQps,
      目标QPS合计: targetTotal || '未设目标',
      目标达成率: targetTotal > 0 ? `${((report.avgQps / targetTotal) * 100).toFixed(1)}%` : '未设目标',
      Apdex: report.apdex,
      传输数据量: fmtBytes(report.bytesTotal),
    },
    响应耗时构成: {
      TTFB平均: `${report.ttfbAvg.toFixed(1)} 毫秒`,
      TTFBP95: `${report.ttfbP95.toFixed(1)} 毫秒`,
      Body平均: bodyAvg === null ? '未记录' : `${bodyAvg.toFixed(1)} 毫秒`,
      平均接收带宽:
        durationSec > 0 ? `${(report.bytesTotal / durationSec / 1024).toFixed(1)} KB/s` : '未记录',
      平均发送带宽:
        durationSec > 0 && bytesSent > 0
          ? `${(bytesSent / durationSec / 1024).toFixed(1)} KB/s`
          : '未记录',
      发送流量: bytesSent > 0 ? fmtBytes(bytesSent) : '未记录',
    },
    URL统计: urlStats.length ? urlStats : '未记录（旧报告或未采集）',
    ...(interfaceSummary ? { 按接口汇总: interfaceSummary } : {}),
    错误地址: errorUrls.length
      ? errorUrls
      : urlStats.length
        ? '没有失败请求'
        : '未记录',
    施压机明细: loadGenerators.length ? loadGenerators : '未记录',
    数据完整性: {
      明细模式: config?.recordDetail ?? config?.metrics?.recordMode ?? '未记录',
      请求明细丢弃: config?.metrics?.recordsDropped ?? 0,
      错误明细丢弃: config?.metrics?.errorsDropped ?? 0,
      URL统计: (detail.urlStats ?? []).length
        ? detail.urlStatsComplete
          ? '完整'
          : '不完整（URL 键溢出或部分节点未上报）'
        : '未记录',
      接口终态统计: interfaceSummary
        ? config?.metrics?.interfaceStatsComplete === false
          ? '不完整（旧节点或失联节点未上报）'
          : '完整'
        : '未记录',
    },
    状态码分布: statusCodes,
    错误类型分布: errorTypes,
    延迟直方图: histogram,
    阶段明细: stages.length ? stages : '单阶段压测',
    错误样本: recentErrors.length ? recentErrors : '无错误',
    采样点总数: detail.samples.length,
    最近采样: samples,
    峰值专题: peaksDigest,
    集群: clusterMeta
      ? {
          模式: clusterMeta.mode || '集群压测',
          总并发: clusterMeta.totalConcurrent ?? report.concurrency,
          节点: (clusterMeta.nodes ?? []).map((node) => ({
            名称: node.name || '未命名节点',
            角色: node.role === 'master' ? '主节点' : '从节点',
            状态: cnLabel(NODE_STATUS_LABELS, node.status, node.status || '未知'),
            平均QPS: Number((node.qpsAvg ?? 0).toFixed(1)),
            峰值QPS: Number((node.peakQps ?? 0).toFixed(1)),
            贡献占比: `${((node.share ?? 0) * 100).toFixed(1)}%`,
            总请求: node.totalRequests ?? '未记录',
            成功数: node.successCount ?? '未记录',
            失败数: node.errorCount ?? '未记录',
            平均响应: node.avgRtMs == null ? '未记录' : `${node.avgRtMs.toFixed(1)} 毫秒`,
            TPS: node.tps == null ? '未记录' : Number(node.tps.toFixed(1)),
            出站带宽: node.egressAvgKbps == null ? '未记录' : `${node.egressAvgKbps.toFixed(1)} KB/s`,
            采集健康: healthDigest(node.health),
          })),
          峰值: peaksDigest,
        }
      : '单机压测',
  }
}


/** 集群任务状态中文 */
const CLUSTER_STATUS_LABELS: Record<string, string> = {
  pairing: '待配对',
  preparing: '分发配置',
  running: '压测中',
  finished: '已完成',
  failed: '失败',
}

/** 节点状态中文 */
const NODE_STATUS_LABELS: Record<string, string> = {
  pending: '待审批',
  pairing: '配对中',
  pairReady: '配对完成',
  preparing: '准备中',
  preflight: '预检中',
  ready: '就绪',
  running: '压测中',
  done: '完成',
  lost: '失联',
  left: '已退出',
  rejected: '被拒绝',
}

/** 采集健康度中文 */
const HEALTH_LABELS: Record<string, string> = {
  ok: '正常',
  waiting: '等待首样',
  gap: '采样缺口',
  lost: '无数据',
  done: '正常结束',
}

function healthDigest(health?: SampleHealth | null): string {
  if (!health) return '未知'
  const label = cnLabel(HEALTH_LABELS, health.state, health.state)
  return health.message ? `${label}（${health.message}）` : label
}

/** 单个节点摘要：AI 读取集群状态/诊断共用 */
/** 节点身份摘要：航仔回答「节点是什么系统 / 版本 / 哪条链路」 */
function nodeFactsDigest(node: {
  facts?: NodeFacts | null
  transport?: string | null
  relayId?: string | null
  deviceId?: string | null
}) {
  const facts = node.facts
  const system = facts
    ? `${facts.os}${facts.osVersion ? ` ${facts.osVersion}` : ''} · ${facts.arch || '—'}`
    : '未上报'
  return {
    节点编号: facts?.nodeNo || '未上报',
    运行形态: facts?.runtime === 'headless' ? '通用包（无界面）' : facts?.runtime ? '桌面客户端' : '未上报',
    系统: system,
    软件版本: facts?.appVersion || '未上报',
    内网IP: facts?.ips?.length ? facts.ips.join('、') : '未上报',
    设备指纹: facts?.machineId || node.deviceId || '未上报',
    链路: node.transport === 'relay'
      ? `公网 relay${node.relayId ? ` #${node.relayId}` : ''}`
      : '局域网',
  }
}

function clusterNodeDigest(node: ClusterNodeInfo) {
  return {
    节点: node.name,
    角色: node.role === 'master' ? '主节点' : '从节点',
    状态: cnLabel(NODE_STATUS_LABELS, node.status, node.status),
    地址: node.addr,
    ...nodeFactsDigest(node),
    实时QPS: Number(node.qps.toFixed(1)),
    '峰值QPS': Number(node.peakQps.toFixed(1)),
    并发: node.concurrent,
    分配并发: node.quota,
    'VU区间': `${node.vuStart}–${node.vuStart + node.vuCount}`,
    采集健康: healthDigest(node.health),
    首样时间: node.health?.firstSampleMs ? fmtTime(node.health.firstSampleMs) : '未收到',
    丢失采样: node.health?.lost ?? 0,
    能力: node.capacity
      ? `${node.capacity.cores} 核 / ${node.capacity.memGb} GB / 预算 ${node.capacity.machineLimit}`
      : '未上报',
    池兼容: node.poolColumns ? '支持自定义列 / 自动注入' : '旧版：不支持自定义列与自动注入',
    变量下发: node.envBundle ? '加密下发（主节点优先）' : '旧版：只读本机同名环境',
    池数据: node.poolCrypto ? '加密分块下发' : '旧版：不支持加密池数据，无法接收池数据，需升级',
    池切片: node.poolSliceBytes != null ? fmtBytes(node.poolSliceBytes) : '未下发',
    池分块: (node.poolChunksTotal || 0) > 0 ? `${node.poolChunksSent || 0}/${node.poolChunksTotal} 块` : '无',
    时钟误差: node.clockUncertaintyMs != null ? `±${Math.round(node.clockUncertaintyMs)} 毫秒` : '未测量',
    错误: node.error || '无',
  }
}

/** 集群任务摘要：AI 只读工具共用 */
function clusterDigest(snapshot: ClusterMasterSnapshot) {
  const pending = snapshot.pending ?? []
  return {
    任务编号: snapshot.jobId,
    名称: snapshot.name,
    状态: cnLabel(CLUSTER_STATUS_LABELS, snapshot.status, snapshot.status),
    目标: `${snapshot.method} ${snapshot.target}`,
    端口: snapshot.port,
    本地地址: snapshot.localAddresses,
    '配对码剩余': snapshot.pairCodeExpiresAt
      ? `${Math.max(0, Math.round((snapshot.pairCodeExpiresAt - Date.now()) / 1000))} 秒`
      : '无',
    总并发: snapshot.totalConcurrent,
    分配模式: snapshot.allocationMode,
    本机预算: snapshot.budget,
    完整性: snapshot.incomplete ? '不完整（有节点失联或采样缺失）' : '完整',
    待接受节点: pending.length
      ? pending.map((item) => ({
          名称: item.name,
          申请编号: item.requestId,
          节点编号: item.nodeId,
          地址: item.addr,
          申请时间: fmtTime(item.requestedAt),
        }))
      : '无',
    自动接受: snapshot.autoAccept ? '开启' : '关闭',
    局域网发现: snapshot.discovery ? '开启' : '关闭',
    数据池体量: snapshot.poolEstimate
      ? `${fmtBytes(snapshot.poolEstimate.bytes)}（${snapshot.poolEstimate.items} 条 / ${snapshot.poolEstimate.pools} 个池，单节点切片上限 ${fmtBytes(snapshot.poolSliceLimitBytes)}）`
      : '无池绑定',
    节点数: snapshot.nodes.length,
    节点: snapshot.nodes.map(clusterNodeDigest),
    消息: snapshot.message || '',
  }
}

/** 历史任务摘要：主节点「历史」tab 与从节点「本机参与过的任务」共用 */
function clusterJobDigest(job: ClusterJobSummary) {
  return {
    任务编号: job.id,
    计划: job.planName || '未命名计划',
    状态: cnLabel(CLUSTER_STATUS_LABELS, job.status, job.status),
    开始时间: fmtTime(job.createdAt),
    结束时间: job.finishedAt ? fmtTime(job.finishedAt) : '未结束',
    主节点: job.masterNode || '—',
    节点数: job.nodeCount,
    总并发: job.totalConcurrent,
    '平均QPS': job.avgQps != null ? Number(job.avgQps.toFixed(1)) : '未采集',
    报告编号: job.reportId ?? '无报告',
    完整性: job.incomplete ? '不完整（有节点失联或采样缺失）' : '完整',
    说明: job.message || '',
  }
}

/** 历史任务里的节点行：含整机资源峰值与时钟误差 */
function clusterWorkerDigest(node: ClusterWorkerRow) {
  return {
    节点: node.nodeName || '未命名节点',
    地址: node.addr,
    角色: node.role === 'master' ? '主节点' : '从节点',
    ...nodeFactsDigest(node),
    状态: cnLabel(NODE_STATUS_LABELS, node.status, node.status),
    分配并发: node.concurrent,
    权重: node.weight,
    QPS: Number((node.qps ?? 0).toFixed(1)),
    引擎CPU: node.cpu != null ? `${node.cpu.toFixed(1)}%` : '未采集',
    引擎内存: node.memMb != null ? `${Math.round(node.memMb)} MB` : '未采集',
    时钟偏差: `${Math.round(node.clockOffsetMs)} 毫秒`,
    时钟不确定度: `${Math.round(node.clockUncertaintyMs)} 毫秒`,
    丢失采样: node.droppedSamples,
    加入时间: fmtTime(node.joinedAt),
    最后心跳: node.lastSeenAt ? fmtTime(node.lastSeenAt) : '—',
    错误: node.error || '无',
  }
}

/** 从节点本地参与记录：本机跑了多少、峰值多少 */
function clusterSlaveHistoryDigest(item: ClusterSlaveHistoryItem) {
  return {
    记录编号: item.id,
    主节点: item.masterNode || item.masterAddr,
    主节点任务: item.masterJobId ?? '未上报',
    计划: item.planName || '未命名计划',
    加入方式: item.joinMode === 'code' ? '配对码' : '审批',
    本机节点名: item.nodeName,
    分配并发: item.concurrent,
    集群总并发: item.totalConcurrent,
    状态: cnLabel(CLUSTER_STATUS_LABELS, item.status, item.status),
    '平均QPS': Number((item.qpsAvg ?? 0).toFixed(1)),
    '整机CPU峰值': `${(item.hostCpuPeak ?? 0).toFixed(1)}%`,
    '内存峰值': `${Math.round(item.memPeakMb ?? 0)} MB`,
    '网卡峰值': `${Math.round(item.netPeakKbps ?? 0)} KB/s`,
    参与时间: fmtTime(item.createdAt),
  }
}

/** 按名称找池 ID；找不到直接报错，避免 AI 猜 ID */
async function poolIdByName(name: string): Promise<number> {
  const target = name.trim()
  const pools = await poolList()
  const hit = pools.find((item) => item.name === target)
  if (!hit) {
    throw new Error(`池「${target}」不存在；可用池：${pools.map((item) => item.name).join('、') || '无'}`)
  }
  return hit.id
}

/** 从已保存的计划还原集群压测配置：集群只跑单场景，阶梯折算为峰值并发 + 累计时长 */
async function clusterConfigFromPlan(
  planId: number,
  poolBindings?: PoolBinding[],
): Promise<{
  config: StressConfig
  planName: string
  projectId: number
  envId: number | null
  skipped: string[]
  autoSaturationDisabled: boolean
}> {
  const plan = await planGet(planId)
  const raw = (plan.config ?? {}) as {
    settings?: Record<string, unknown>
    stages?: StressStage[]
    envId?: number | null
    requests?: { requestId?: number | null; weight?: number | null }[]
  }
  // 多接口计划：与集群页一致，逐个取最新接口定义；失效接口跳过并回报
  const planned = (Array.isArray(raw.requests) ? raw.requests : [])
    .map((item) => ({
      requestId: Number(item.requestId) || 0,
      weight: Number(item.weight) || 0,
    }))
    .filter((item) => item.requestId > 0)
  const targets = planned.length
    ? planned
    : plan.requestId
      ? [{ requestId: plan.requestId, weight: 0 }]
      : []
  if (!targets.length) throw new Error('该计划没有绑定接口，无法启动集群压测')
  const details: { detail: HttpRequestDetail; weight: number }[] = []
  const skipped: string[] = []
  for (const target of targets) {
    try {
      const detail = await requestGet(target.requestId)
      if (!detail.url.trim()) {
        skipped.push(detail.name || `#${target.requestId}`)
        continue
      }
      details.push({ detail, weight: target.weight })
    } catch {
      skipped.push(`#${target.requestId}`)
    }
  }
  if (!details.length) {
    throw new Error('计划里的接口都已不存在，请重新选择接口或更新计划')
  }
  const primary = details[0].detail
  const settings = raw.settings ?? {}
  // 计划里保存的池绑定：AI 未显式传参时沿用，避免漏下发 Token / 参数池
  const savedBindings = parsePoolBindings(settings.poolBindings)
  const stages = Array.isArray(raw.stages) ? raw.stages : []
  const positive = (value: unknown, fallback: number) => {
    const parsed = Number(value)
    return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback
  }
  const thinkTimeMode = (value: unknown) => {
    const mode = String(value ?? '').trim().toLowerCase()
    return ['uniform', 'normal', 'lognormal'].includes(mode) ? mode : 'fixed'
  }
  const rampUpMode = (value: unknown) => {
    const mode = String(value ?? '').trim().toLowerCase()
    return mode === 'step' || mode === 'spike' ? mode : 'linear'
  }
  const concurrent = stages.length
    ? Math.max(1, ...stages.map((item) => Math.max(1, Number(item.concurrent) || 1)))
    : Math.max(1, positive(settings.concurrent, 20))
  const durationSec = stages.length
    ? stages.reduce((sum, item) => sum + Math.max(1, Number(item.durationSec) || 1), 0)
    : positive(settings.durationSec, 60)
  const slaEnabled = settings.slaEnabled === true
  const protocol =
    settings.protocol === 'http1' || settings.protocol === 'http2'
      ? settings.protocol
      : ('auto' as const)
  const config: StressConfig = {
    requestId: primary.id,
    projectId: plan.projectId,
    planId: plan.id,
    name: plan.name,
    method: primary.method,
    url: primary.url,
    headers: primary.headers,
    params: primary.params,
    bodyType: primary.bodyType,
    body: primary.body,
    // 单接口认证不随 headers 下发，漏传会让集群压测全部 401
    auth: primary.auth && primary.auth.kind !== 'none' ? primary.auth : null,
    // 多接口：保留各接口自己的定义与权重，共享同一份池绑定
    requests:
      details.length > 1
        ? details.map(({ detail: item, weight }) => ({
            requestId: item.id ?? null,
            name: item.name,
            method: item.method,
            url: item.url,
            headers: item.headers,
            params: item.params,
            bodyType: item.bodyType,
            body: item.body,
            auth: item.auth ?? null,
            weight,
          }))
        : undefined,
    envId: raw.envId ?? null,
    insecure: settings.insecure === true,
    protocol,
    timeoutMs: positive(settings.timeoutMs, 30_000),
    connectTimeoutMs: positive(settings.connectTimeoutMs, 10_000),
    followRedirects: settings.followRedirects !== false,
    stopErrorRate: settings.stopOnErrorRate === true ? positive(settings.stopErrorRate, 5) : null,
    stopMinRequests: settings.stopOnErrorRate === true ? positive(settings.stopMinRequests, 100) : null,
    concurrent,
    durationSec,
    rampUpSec: stages.length ? 0 : Math.max(0, Number(settings.rampUpSec) || 0),
    rampUpMode: rampUpMode(settings.rampUpMode),
    vuStartJitterMs: Math.max(0, Number(settings.vuStartJitterMs) || 0),
    thinkTimeMs: Math.max(0, Number(settings.thinkTimeMs) || 0),
    // 思考时间分布与单机保持一致
    thinkTimeMode: thinkTimeMode(settings.thinkTimeMode),
    thinkTimeMinMs: Math.max(0, Number(settings.thinkTimeMinMs) || 0),
    thinkTimeMaxMs: Math.max(0, Number(settings.thinkTimeMaxMs) || 0),
    thinkTimeMeanMs: Math.max(0, Number(settings.thinkTimeMeanMs) || 0),
    thinkTimeStdMs: Math.max(0, Number(settings.thinkTimeStdMs) || 0),
    stages: [],
    autoSaturation: false,
    targetRps: positive(settings.targetRps, 0) || null,
    recordDetail: settings.recordDetail as StressConfig['recordDetail'],
    captureMode: settings.captureMode as StressConfig['captureMode'],
    topN: settings.captureMode === 'locate' ? positive(settings.topN, 200) : null,
    slowThresholdMs:
      settings.captureMode === 'locate' ? Math.max(0, Number(settings.slowThresholdMs) || 0) : null,
    ignoreOverlap: false,
    baselineReportId: optionalNum(settings.baselineReportId) ?? null,
    longRunAck: settings.longRunAck === true,
    sla: slaEnabled
      ? {
          p95Ms: optionalNum(settings.slaP95) ?? null,
          p99Ms: optionalNum(settings.slaP99) ?? null,
          errorRate: optionalNum(settings.slaErrorRate) ?? null,
          minRps: optionalNum(settings.slaMinRps) ?? null,
        }
      : null,
    poolBindings: poolBindings ?? savedBindings,
  }
  return {
    config,
    planName: plan.name,
    projectId: plan.projectId,
    envId: raw.envId ?? null,
    skipped,
    autoSaturationDisabled: settings.autoSaturation === true,
  }
}

/** 数据池自定义列：绑定可指定列 */
function parsePoolBindings(value: unknown): PoolBinding[] | undefined {
  if (!Array.isArray(value)) return undefined
  const rows: PoolBinding[] = []
  for (const entry of value) {
    if (!entry || typeof entry !== 'object') continue
    const obj = entry as ToolArgs
    const pool = str(obj.pool).trim()
    const target = str(obj.target).trim()
    // column：'' 取首列 / '*' 全部列自动注入 / 具体列名；其它类型按旧行为处理
    const column = typeof obj.column === 'string' ? obj.column.trim() : ''
    if (!pool || (!target && column !== '*')) continue
    const mode = str(obj.mode, 'per_vu')
    rows.push({
      pool,
      target,
      mode: (['per_vu', 'per_request', 'random'].includes(mode) ? mode : 'per_vu') as PoolBinding['mode'],
      refreshOn401: obj.refreshOn401 === true,
      column,
    })
  }
  return rows.length ? rows : undefined
}

function optionalNum(value: unknown): number | undefined {
  if (value === null || value === undefined || value === '') return undefined
  const parsed = typeof value === 'number' ? value : Number(value)
  return Number.isFinite(parsed) ? parsed : undefined
}

/** 压测阶段：最多 20 段，并发 1-100000（与界面/引擎上限一致），时长 1-3600 秒 */
function toStages(value: unknown): StressStage[] {
  if (!Array.isArray(value)) return []
  return value.slice(0, 20).map((item) => {
    const stage = (item ?? {}) as Record<string, unknown>
    return {
      concurrent: Math.min(
        100000,
        Math.max(1, Math.round(optionalNum(stage.concurrent) ?? 1)),
      ),
      durationSec: Math.min(3600, Math.max(1, Math.round(optionalNum(stage.durationSec) ?? 30))),
    }
  })
}

/** 自动饱和前提：至少 4 个递增阶段；避免 AI 传了开关但引擎无法判断拐点 */
function assertAutoSaturationStages(stages: StressStage[], enabled: boolean) {
  if (!enabled) return
  if (stages.length < 4) {
    throw new Error('autoSaturation 需要至少 4 个递增阶段（stages）才能判断 QPS 拐点')
  }
  if (
    stages.some(
      (stage, index) => index > 0 && stage.concurrent <= stages[index - 1].concurrent,
    )
  ) {
    throw new Error('autoSaturation 要求 stages 的并发逐档递增')
  }
}

/** 多接口压测：请求 id 列表（去重、最多 20 个） */
function toRequestIds(value: unknown): number[] {
  if (!Array.isArray(value)) return []
  const ids = value
    .map((item) => optionalNum(item))
    .filter((item): item is number => item !== undefined && item > 0)
    .map((item) => Math.round(item))
  return [...new Set(ids)].slice(0, 20)
}

/** 权重：与 requestIds 顺序对齐；缺省 / 0 交给后端按平均分配 */
function toRequestWeights(value: unknown, size: number): number[] {
  const raw = Array.isArray(value) ? value : []
  return Array.from({ length: size }, (_, index) => {
    const weight = optionalNum(raw[index])
    return weight !== undefined && weight > 0 ? weight : 0
  })
}

/** SLA 目标：一个都没给时返回 null，避免空对象被当成启用了 SLA */
function slaOf(args: ToolArgs): SlaTargets | null {
  const p95 = optionalNum(args.slaP95)
  const p99 = optionalNum(args.slaP99)
  const errorRate = optionalNum(args.slaErrorRate)
  const minRps = optionalNum(args.slaMinRps)
  if (p95 === undefined && p99 === undefined && errorRate === undefined && minRps === undefined) {
    return null
  }
  return { p95Ms: p95 ?? null, p99Ms: p99 ?? null, errorRate: errorRate ?? null, minRps: minRps ?? null }
}

function needNum(value: unknown, name: string): number {
  const parsed = optionalNum(value)
  if (parsed === undefined) throw new Error(`参数 ${name} 必须是数字`)
  return parsed
}

/** 把模型给的 headers / params 归一化成 KeyValueItem[] */
function toItems(value: unknown): KeyValueItem[] {
  if (value === null || value === undefined || value === '') return []
  if (Array.isArray(value)) {
    const items: KeyValueItem[] = []
    for (const entry of value) {
      if (entry && typeof entry === 'object') {
        const obj = entry as ToolArgs
        const key = str(obj.key ?? obj.name).trim()
        if (!key) continue
        items.push({ key, value: str(obj.value), enabled: obj.enabled !== false })
      } else {
        const text = str(entry)
        const pos = text.indexOf(':')
        if (pos > 0) {
          items.push({ key: text.slice(0, pos).trim(), value: text.slice(pos + 1).trim(), enabled: true })
        } else if (text.trim()) {
          items.push({ key: text.trim(), value: '', enabled: true })
        }
      }
    }
    return items
  }
  if (typeof value === 'object') {
    return Object.entries(value as ToolArgs).map(([key, val]) => ({
      key,
      value: str(val),
      enabled: true,
    }))
  }
  return []
}

function bodyText(body: unknown): string {
  if (body === null || body === undefined) return ''
  if (typeof body === 'string') return body
  try {
    return JSON.stringify(body, null, 2)
  } catch {
    return String(body)
  }
}

function bodyTypeOf(args: ToolArgs): string {
  const given = str(args.bodyType).trim()
  if (given) return given
  const body = args.body
  if (body === null || body === undefined || body === '') return 'none'
  return 'json'
}

function pretty(value: unknown): string {
  if (typeof value === 'string') return value
  try {
    return JSON.stringify(value, null, 2)
  } catch {
    return String(value)
  }
}

/** 常见 HTTP 状态码 → 中文含义，避免回答里只剩 200 / 404 这样的数字 */
const HTTP_STATUS_CN: Record<number, string> = {
  200: '成功',
  201: '已创建',
  202: '已接受',
  204: '无内容',
  301: '永久重定向',
  302: '临时重定向',
  304: '未修改',
  400: '请求参数错误',
  401: '未授权 / 认证失败',
  403: '禁止访问',
  404: '资源不存在',
  405: '请求方法不允许',
  408: '请求超时',
  409: '资源冲突',
  413: '请求体过大',
  415: '媒体类型不支持',
  422: '参数校验失败',
  429: '请求过于频繁',
  500: '服务端内部错误',
  502: '网关错误',
  503: '服务不可用',
  504: '网关超时',
}

function statusLabel(status: number): string {
  if (!status) return '无响应'
  const text = HTTP_STATUS_CN[status]
  return text ? `${status} ${text}` : `${status}`
}

function formatHttpResult(value: unknown): string {
  const result = value as HttpResult
  const lines = [
    `状态：${statusLabel(result.status)}`,
    `耗时：${result.durationMs} 毫秒　大小：${fmtBytes(result.sizeBytes)}${result.truncated ? '（响应体已截断）' : ''}`,
  ]
  if (result.error) lines.push(`错误：${result.error}`)
  const headers = result.headers ?? {}
  const contentType = headers['content-type'] ?? headers['Content-Type']
  if (contentType) lines.push(`Content-Type：${contentType}`)
  const body = (result.body ?? '').slice(0, 4000)
  lines.push('响应体：', body || '（空）')
  return lines.join('\n')
}

/* ---------------- 工具实现 ---------------- */

function requestDetail(args: ToolArgs): HttpRequestDetail {
  const url = str(args.url).trim()
  if (!url) throw new Error('参数 url 不能为空')
  const detail: HttpRequestDetail = {
    collectionId: needNum(args.collectionId, 'collectionId'),
    name: str(args.name, 'AI 创建的请求').trim() || 'AI 创建的请求',
    method: str(args.method, 'GET').toUpperCase(),
    url,
    headers: toItems(args.headers),
    params: toItems(args.params ?? args.query),
    bodyType: bodyTypeOf(args),
    body: bodyText(args.body),
    preScript: str(args.preScript),
    postScript: str(args.postScript),
    assertions: str(args.assertions),
  }
  if (args.auth && typeof args.auth === 'object') {
    detail.auth = args.auth as RequestAuth
  }
  return detail
}

function needPath(value: unknown): string {
  const path = str(value).trim()
  if (!path) throw new Error('参数 path 不能为空，需要用户提供本机绝对路径')
  return path
}

/** CSV 单元格转义 */
function csvCell(value: string): string {
  return /[",\n\r]/.test(value) ? `"${value.replace(/"/g, '""')}"` : value
}

/* ---------------- 发送链路：环境 / 前置 / 后置脚本 ---------------- */

interface SendOutcome {
  summary: string
  result: HttpResult
  assertions: ScriptAssertion[]
  scriptLogs: ScriptLog[]
  scriptError?: string
}

interface DetailRunOptions {
  envId: number | null
  timeoutMs: number
  cookieEnabled: boolean
  /** 用户已确认（AI-01）；命令层还会再判一次 */
  confirmed?: boolean
  traceId?: string | null
  /** 停止按钮定位在途请求（AI-02） */
  requestKey?: string | null
}

interface EnvSnapshot {
  envId: number
  script: string
  vars: Record<string, string>
  isProd: boolean
}

let envSnapshotCache: EnvSnapshot | null = null

/** 已保存请求 → 脚本可读写的请求对象 */
function toScriptRequest(detail: HttpRequestDetail): ScriptRequest {
  const enabled = (items: KeyValueItem[]) => {
    const map: Record<string, string> = {}
    for (const item of items) {
      if (item.enabled && item.key) map[item.key] = item.value
    }
    return map
  }
  return {
    method: detail.method,
    url: detail.url,
    headers: enabled(detail.headers),
    params: enabled(detail.params),
    bodyType: detail.bodyType,
    body: detail.body,
  }
}

/** 环境脚本与明文变量；同一轮批量只查一次 */
async function envSnapshot(envId: number | null): Promise<EnvSnapshot> {
  if (envId === null) return { envId: 0, script: '', vars: {}, isProd: false }
  if (envSnapshotCache?.envId === envId) return envSnapshotCache
  const vars = await envPlainVars(envId).catch(() => ({} as Record<string, string>))
  let script = ''
  let isProd = false
  const projects = await projectList().catch(() => [])
  for (const project of projects) {
    const envs = await envList(project.id).catch(() => [])
    const hit = envs.find((item) => item.id === envId)
    if (hit) {
      script = hit.script ?? ''
      isProd = hit.isProd === true
      break
    }
  }
  envSnapshotCache = { envId, script, vars, isProd }
  return envSnapshotCache
}

/* ---------------- AI 权限判定（AI-01，与后端 ai_policy 对齐） ---------------- */

export type AiPermissionMode = 'readonly' | 'confirm_write' | 'trusted'
export type SendDecision = 'allow' | 'confirm' | 'deny'

/** 只读方法：不改变服务端状态 */
export function isReadOnlyMethod(method: string): boolean {
  return ['GET', 'HEAD', 'OPTIONS'].includes(method.trim().toUpperCase())
}

export function normalizeAiPermissionMode(mode: string | null | undefined): AiPermissionMode {
  const value = (mode ?? '').trim().toLowerCase()
  if (value === 'readonly' || value === 'read_only' || value === 'read-only') return 'readonly'
  if (value === 'trusted') return 'trusted'
  return 'confirm_write'
}

/**
 * 发送判定顺序：只读方法 → 生产环境 → 权限模式。
 * 生产环境无论哪种模式都要确认；只读模式对非只读方法直接拒绝。
 */
export function decideSend(
  mode: string | null | undefined,
  method: string,
  isProd: boolean,
): SendDecision {
  const parsed = normalizeAiPermissionMode(mode)
  const readOnly = isReadOnlyMethod(method)
  if (parsed === 'readonly' && !readOnly) return 'deny'
  if (isProd) return 'confirm'
  if (readOnly) return 'allow'
  return parsed === 'trusted' ? 'allow' : 'confirm'
}

/** 写工具：只读模式拒绝，其余模式都确认 */
export function decideWrite(mode: string | null | undefined): SendDecision {
  return normalizeAiPermissionMode(mode) === 'readonly' ? 'deny' : 'confirm'
}

export interface SendRequestPreview {
  method: string
  url: string
  envId: number | null
  isProd: boolean
}

/** 确认卡 / 权限判定用的发送预览：解析 requestId 的当前方法与环境生产标记 */
export async function previewSendRequest(args: ToolArgs): Promise<SendRequestPreview> {
  const requestId = optionalNum(args.requestId)
  const envId = optionalNum(args.envId) ?? null
  let method = str(args.method, 'GET').toUpperCase()
  let url = str(args.url).trim()
  if (requestId !== undefined) {
    const detail = await requestGet(requestId)
    method = str(args.method, detail.method).trim().toUpperCase() || 'GET'
    url = str(args.url, detail.url).trim()
  }
  const snapshot = await envSnapshot(envId)
  return { method, url, envId, isProd: snapshot.isProd }
}

/** 与界面「发送 / 批量执行」同链路：环境脚本 → 前置脚本 → HTTP → 后置脚本与断言 */
async function runDetailWithScripts(
  detail: HttpRequestDetail,
  options: DetailRunOptions,
): Promise<SendOutcome> {
  const snapshot = await envSnapshot(options.envId)
  let outgoing = toScriptRequest(detail)
  const logs: ScriptLog[] = []

  if (snapshot.script.trim()) {
    const envResult = await runScriptJob({
      phase: 'env',
      code: snapshot.script,
      request: outgoing,
      env: snapshot.vars,
      vars: listRuntimeVars(),
    })
    logs.push(...envResult.logs)
    if (envResult.error) throw new Error(`环境脚本执行失败：${envResult.error}`)
    setRuntimeVars(envResult.vars)
    outgoing = envResult.request
  }

  if (detail.preScript?.trim()) {
    const preResult = await runScriptJob({
      phase: 'pre',
      code: detail.preScript,
      request: outgoing,
      env: snapshot.vars,
      vars: listRuntimeVars(),
    })
    logs.push(...preResult.logs)
    if (preResult.error) throw new Error(`前置脚本执行失败：${preResult.error}`)
    setRuntimeVars(preResult.vars)
    outgoing = preResult.request
  }

  const render = (text: string) => renderRuntimeVars(text)
  const result = await aiExecute(
    {
      requestId: detail.id ?? null,
      name: detail.name,
      method: outgoing.method,
      url: render(outgoing.url),
      headers: Object.entries(outgoing.headers).map(([key, value]) => ({
        key,
        value: render(value),
        enabled: true,
      })),
      params: Object.entries(outgoing.params).map(([key, value]) => ({
        key,
        value: render(value),
        enabled: true,
      })),
      bodyType: outgoing.bodyType,
      body: render(outgoing.body),
      envId: options.envId,
      timeoutMs: options.timeoutMs,
      auth: detail.auth ?? null,
      cookieEnabled: options.cookieEnabled,
      requestKey: options.requestKey ?? null,
    },
    options.confirmed === true,
    options.traceId ?? null,
  )

  const assertions: ScriptAssertion[] = []
  let scriptError: string | undefined
  if (detail.postScript?.trim() && !result.error) {
    const postResult = await runScriptJob({
      phase: 'post',
      code: detail.postScript,
      request: outgoing,
      response: result,
      env: snapshot.vars,
      vars: listRuntimeVars(),
    })
    logs.push(...postResult.logs)
    if (!postResult.error) setRuntimeVars(postResult.vars)
    assertions.push(...postResult.assertions)
    if (postResult.error) scriptError = `后置脚本执行失败：${postResult.error}`
  }

  const passed = assertions.filter((item) => item.passed).length
  return {
    summary: `发送完成：${statusLabel(result.status)}${
      assertions.length ? `，断言 ${passed}/${assertions.length} 通过` : ''
    }${scriptError ? '（脚本报错）' : ''}`,
    result,
    assertions,
    scriptLogs: logs,
    scriptError,
  }
}

function formatSendOutcome(value: unknown): string {
  const outcome = value as SendOutcome
  const lines = [formatHttpResult(outcome.result)]
  if (outcome.assertions.length) {
    const passed = outcome.assertions.filter((item) => item.passed).length
    lines.push(`断言：${passed} 通过 / ${outcome.assertions.length - passed} 失败`)
    for (const item of outcome.assertions.slice(0, 20)) {
      lines.push(
        `- ${item.passed ? '通过' : '失败'} ${item.name}${item.message ? `：${item.message}` : ''}`,
      )
    }
    if (outcome.assertions.length > 20) {
      lines.push(`…（其余 ${outcome.assertions.length - 20} 条断言省略）`)
    }
  }
  if (outcome.scriptError) {
    lines.push(`脚本错误：${outcome.scriptError}`)
    if (outcome.scriptLogs.length) {
      lines.push('脚本日志：')
      for (const log of outcome.scriptLogs.slice(-10)) {
        lines.push(`- [${log.level}] ${log.text}`)
      }
    }
  }
  return lines.join('\n')
}

/* ---------------- 抓包域辅助 ---------------- */

const CAPTURE_STATE_LABELS: Record<string, string> = {
  idle: '未启动',
  starting: '启动中',
  running: '抓包中',
  stopping: '停止中',
  error: '异常',
}

function captureStatusDigest(status: CaptureStatus) {
  return {
    summary: `抓包${CAPTURE_STATE_LABELS[status.state] ?? status.state}，已抓 ${status.flowCount} 条${
      status.sysproxyOn ? '，系统代理已接管' : ''
    }`,
    状态: CAPTURE_STATE_LABELS[status.state] ?? status.state,
    端口: status.port,
    监听地址: status.bindAddr,
    会话编号: status.sessionId ?? '—',
    已抓流量: status.flowCount,
    丢弃流量: status.dropped,
    CA证书已安装: status.caInstalled ? '是' : '否',
    系统代理已接管: status.sysproxyOn ? '是' : '否',
    上游代理: status.upstreamProxy || '无',
    开始时间: fmtTime(status.startedAt),
    最近错误: status.lastError || '无',
  }
}

function captureFlowRows(flows: CaptureFlow[]) {
  return flows.map((flow) => ({
    id: flow.id,
    时间: fmtTime(flow.startedAt),
    方法: flow.method,
    状态码: flow.status ?? '无响应',
    地址: `${flow.scheme}://${flow.host}${flow.path}`,
    耗时毫秒: flow.durationMs,
    请求大小: fmtBytes(flow.requestSize),
    响应大小: fmtBytes(flow.responseSize),
    类型: flow.contentType || '未知',
    客户端: flow.clientAddr || '—',
    错误: flow.error || '',
  }))
}

function captureBodyDigest(body: CaptureBody) {
  const meta = {
    大小: fmtBytes(body.size),
    截断: body.truncated ? '是' : '否',
    二进制: body.binary ? '是' : '否',
    类型: body.contentType || '未知',
  }
  if (body.text !== null && body.text !== undefined) {
    return { ...meta, 内容: clip(body.text, 6000) }
  }
  if (body.base64) return { ...meta, 内容: '（图片 / 二进制，已省略；可在抓包页预览）' }
  return { ...meta, 内容: '（空或不可读）' }
}

function toCaptureHeaders(value: unknown): CaptureHeader[] | undefined {
  if (value === null || value === undefined || value === '') return undefined
  if (Array.isArray(value)) {
    const out: CaptureHeader[] = []
    for (const entry of value) {
      if (entry && typeof entry === 'object') {
        const obj = entry as ToolArgs
        const name = str(obj.name ?? obj.key).trim()
        if (name) out.push({ name, value: str(obj.value) })
      } else {
        const text = str(entry)
        const pos = text.indexOf(':')
        if (pos > 0) {
          out.push({ name: text.slice(0, pos).trim(), value: text.slice(pos + 1).trim() })
        }
      }
    }
    return out
  }
  if (typeof value === 'object') {
    return Object.entries(value as ToolArgs).map(([name, val]) => ({ name, value: str(val) }))
  }
  return undefined
}

function formatCaptureRepeat(value: unknown): string {
  const digest = value as {
    status: number
    statusText: string
    durationMs: number
    url: string
    recorded: boolean
    headers: CaptureHeader[]
    body: { text: string | null; base64?: string | null }
  }
  const lines = [
    `状态：${statusLabel(digest.status)}${digest.statusText ? ` ${digest.statusText}` : ''}`,
    `耗时：${digest.durationMs} 毫秒`,
    `地址：${digest.url}`,
    `录制为新流量：${digest.recorded ? '是' : '否'}`,
  ]
  if (digest.headers.length) {
    lines.push('响应头：')
    for (const header of digest.headers.slice(0, 80)) {
      lines.push(`  ${header.name}: ${header.value}`)
    }
  }
  lines.push(
    '响应体：',
    digest.body.text ?? (digest.body.base64 ? '（二进制 / 图片，已省略）' : '（空）'),
  )
  return lines.join('\n')
}

/* ---------------- 自动化测试域辅助 ---------------- */

function parseJsonText(text?: string | null): unknown {
  const raw = text?.trim()
  if (!raw) return undefined
  try {
    return JSON.parse(raw)
  } catch {
    return raw
  }
}

function testTags(value: unknown): string | undefined {
  if (!Array.isArray(value)) return undefined
  const list = value.map((item) => str(item).trim()).filter(Boolean)
  return list.length ? list.join(',') : undefined
}

function jsonField(value: unknown): string | undefined {
  if (value === undefined || value === null) return undefined
  return typeof value === 'string' ? value : JSON.stringify(value)
}

function strMap(value: unknown): Record<string, string> | undefined {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined
  return Object.fromEntries(
    Object.entries(value as Record<string, unknown>).map(([key, item]) => [key, str(item)]),
  )
}

/** 组装 test_case_save 的入参；更新时以已有用例为底，只覆盖传入字段 */
function testCasePayload(args: ToolArgs, suiteId: number, existing?: TestCase): TestCasePayload {
  const payload: TestCasePayload = existing
    ? {
        id: existing.id,
        suiteId,
        name: existing.name,
        kind: existing.kind,
        requestId: existing.requestId,
        datasetId: existing.datasetId,
        dependsOn: existing.dependsOn,
        sortOrder: existing.sortOrder,
        enabled: existing.enabled,
        timeoutMs: existing.timeoutMs,
        retries: existing.retries,
        retryOnFailure: existing.retryOnFailure,
        continueOnFailure: existing.continueOnFailure,
        tags: existing.tags,
        variablesJson: existing.variablesJson,
        assertionsJson: existing.assertionsJson,
        preScript: existing.preScript,
        postScript: existing.postScript,
        mainScript: existing.mainScript,
        stressJson: existing.stressJson,
      }
    : { suiteId, name: '', kind: 'request' }

  if (args.name !== undefined) payload.name = str(args.name).trim()
  if (args.kind !== undefined) payload.kind = str(args.kind).trim()
  if (args.requestId !== undefined) payload.requestId = optionalNum(args.requestId)
  if (args.datasetId !== undefined) payload.datasetId = optionalNum(args.datasetId)
  if (args.dependsOn !== undefined) payload.dependsOn = testTags(args.dependsOn)
  if (args.assertions !== undefined) payload.assertionsJson = jsonField(args.assertions)
  if (args.variables !== undefined) payload.variablesJson = jsonField(args.variables)
  if (args.preScript !== undefined) payload.preScript = str(args.preScript)
  if (args.postScript !== undefined) payload.postScript = str(args.postScript)
  if (args.mainScript !== undefined) payload.mainScript = str(args.mainScript)
  if (args.stress !== undefined) payload.stressJson = jsonField(args.stress)
  if (args.timeoutMs !== undefined) {
    payload.timeoutMs = Math.round(optionalNum(args.timeoutMs) ?? 30000)
  }
  if (args.retries !== undefined) payload.retries = Math.round(optionalNum(args.retries) ?? 0)

  if (!payload.name.trim()) throw new Error('用例名称不能为空')
  if (!['request', 'python', 'stress'].includes(payload.kind)) {
    throw new Error('kind 只支持 request / python / stress')
  }
  if (payload.kind === 'request' && !payload.requestId) {
    throw new Error('HTTP 用例必须提供 requestId')
  }
  if (payload.kind === 'python' && !payload.mainScript?.trim()) {
    throw new Error('Python 用例必须提供 mainScript')
  }
  if (payload.kind === 'stress' && !payload.stressJson?.trim()) {
    throw new Error('压测用例必须提供 stress 配置快照')
  }
  return payload
}

/**
 * AI-09：写操作落库前把目标请求的当前状态记入版本表（source=ai, trace_id）。
 * 没有 traceId（脚本直调 / 老会话）时跳过，不阻断工具执行。
 */
async function snapshotForRollback(
  ctx: ToolContext | undefined,
  requestId: number,
): Promise<void> {
  const trace = ctx?.traceId?.trim()
  if (!trace) return
  await requestRevisionSnapshot(requestId, trace)
}

/** 秒级曲线抽稀：按固定步长取样，保留首尾点，避免长压测把上下文撑爆 */
function downsample<T>(rows: T[], limit: number): T[] {
  if (rows.length <= limit) return rows
  const step = Math.ceil(rows.length / limit)
  const out: T[] = []
  for (let i = 0; i < rows.length; i += step) out.push(rows[i])
  const last = rows[rows.length - 1]
  if (out[out.length - 1] !== last) out.push(last)
  return out
}

function localDayKey(ts: number): string {
  const date = new Date(ts)
  const pad = (value: number) => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
}

/**
 * 本机 Token 用量摘要：调用 `token_usage_scan` 的真实记录后在前端聚合。
 * 只回汇总与 TopN，不把逐条记录塞进模型上下文，也不做任何估算。
 */
async function tokenUsageDigest(args: ToolArgs): Promise<Record<string, unknown>> {
  const days = Math.min(365, Math.max(1, Math.round(optionalNum(args.days) ?? 7)))
  const top = Math.min(50, Math.max(1, Math.round(optionalNum(args.top) ?? 10)))
  const source = str(args.source).trim() as TokenSourceId | ''
  const scan = await tokenUsageScan(false)
  const since = Date.now() - days * 86_400_000
  const records = scan.records.filter(
    (item) => item.ts >= since && (!source || item.source === source),
  )

  const totals = {
    tokens: 0,
    input: 0,
    output: 0,
    cachedRead: 0,
    cacheWrite: 0,
    reasoning: 0,
    requests: records.length,
    costUsd: 0,
    unpriced: 0,
  }
  const bySource = new Map<string, { tokens: number; requests: number; costUsd: number }>()
  const byModel = new Map<string, { tokens: number; requests: number; costUsd: number }>()
  const byWorkspace = new Map<string, { tokens: number; requests: number; costUsd: number }>()
  const byDay = new Map<string, { tokens: number; requests: number; costUsd: number }>()
  const bump = (
    map: Map<string, { tokens: number; requests: number; costUsd: number }>,
    key: string,
    record: { total: number; costUsd: number },
  ) => {
    const row = map.get(key) ?? { tokens: 0, requests: 0, costUsd: 0 }
    row.tokens += record.total
    row.requests += 1
    row.costUsd += record.costUsd
    map.set(key, row)
  }

  for (const record of records) {
    totals.tokens += record.total
    totals.input += record.input
    totals.output += record.output
    totals.cachedRead += record.cachedRead
    totals.cacheWrite += record.cacheWrite
    totals.reasoning += record.reasoning
    totals.costUsd += record.costUsd
    if (record.costKind === 'none') totals.unpriced += 1
    bump(bySource, TOKEN_SOURCE_LABEL[record.source] ?? record.source, record)
    bump(byModel, record.model || '未标注模型', record)
    bump(byWorkspace, record.workspace || '未标注工作空间', record)
    bump(byDay, localDayKey(record.ts), record)
  }

  const topRows = (map: Map<string, { tokens: number; requests: number; costUsd: number }>) =>
    [...map.entries()]
      .sort((a, b) => b[1].tokens - a[1].tokens)
      .slice(0, top)
      .map(([name, row]) => ({
        名称: name,
        token: row.tokens,
        请求数: row.requests,
        费用USD: Number(row.costUsd.toFixed(4)),
      }))

  return {
    统计窗口: `近 ${days} 天${source ? `（仅 ${TOKEN_SOURCE_LABEL[source] ?? source}）` : ''}`,
    记录数: records.length,
    合计: {
      token: totals.tokens,
      输入: totals.input,
      输出: totals.output,
      缓存读: totals.cachedRead,
      缓存写: totals.cacheWrite,
      推理: totals.reasoning,
      请求数: totals.requests,
      费用USD: Number(totals.costUsd.toFixed(4)),
      未计价记录: totals.unpriced,
    },
    扫描: {
      扫描时间: fmtTime(scan.stats.scannedAt),
      耗时毫秒: scan.stats.durationMs,
      文件数: scan.stats.files,
      解析错误: scan.stats.parseErrors,
      去重条数: scan.stats.deduped,
      全量费用USD: Number(scan.stats.costUsd.toFixed(4)),
      未计价记录: scan.stats.unpriced,
    },
    按来源: topRows(bySource),
    按模型: topRows(byModel),
    按工作空间: topRows(byWorkspace),
    按天: [...byDay.entries()]
      .sort((a, b) => a[0].localeCompare(b[0]))
      .map(([day, row]) => ({
        日期: day,
        token: row.tokens,
        请求数: row.requests,
        费用USD: Number(row.costUsd.toFixed(4)),
      })),
    说明: '只统计本机 AI 客户端日志里的真实 usage；浏览器网页版、第三方中转与手机调用无法被本机日志覆盖',
  }
}

const SPECS: ToolSpec[] = [
  {
    name: 'project_list',
    desc: '列出本机全部项目（id / 名称 / 描述 / 时间）；回答里必须原样使用 name 字段',
    handler: async () => {
      const projects = await projectList()
      return projects.map((item) => ({
        id: item.id,
        name: item.name,
        description: item.description ?? '',
        创建时间: fmtTime(item.createdAt),
        更新时间: fmtTime(item.updatedAt),
      }))
    },
  },
  {
    name: 'project_request_counts',
    desc: '按项目统计请求数量，返回真实项目名称 + 请求数（数值降序）；问「各项目请求数」时必须用它',
    handler: async () => {
      const projects = await projectList()
      const rows = await Promise.all(
        projects.map(async (project) => {
          const tree = await collectionTree(project.id).catch(() => [])
          const ids: number[] = []
          const walk = (nodes: { id: number; children?: unknown[] }[]) => {
            for (const node of nodes) {
              ids.push(node.id)
              walk((node.children ?? []) as { id: number; children?: unknown[] }[])
            }
          }
          walk(tree as { id: number; children?: unknown[] }[])
          const lists = await Promise.all(ids.map((id) => requestList(id).catch(() => [])))
          return {
            id: project.id,
            name: project.name,
            请求数: lists.reduce((sum, list) => sum + list.length, 0),
          }
        }),
      )
      return rows.sort((a, b) => b.请求数 - a.请求数)
    },
  },
  {
    name: 'project_create',
    desc: '新建项目',
    handler: (args) => projectCreate(str(args.name, '新项目').trim() || '新项目', str(args.description)),
  },
  {
    name: 'project_update',
    desc: '修改项目名称或描述（只传需要改的字段）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const current = (await projectList()).find((item) => item.id === id)
      if (!current) throw new Error('所选项目不存在，请先查询项目列表后再试')
      const name = str(args.name, current.name).trim() || current.name
      const description =
        args.description === undefined ? current.description : str(args.description)
      await projectUpdate(id, name, description ?? undefined)
      return { id, name, description }
    },
  },
  {
    name: 'project_delete',
    desc: '删除项目及其中全部集合与请求（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const current = (await projectList()).find((item) => item.id === id)
      await projectDelete(id)
      return { deleted: id, name: current?.name ?? `#${id}` }
    },
  },
  {
    name: 'collection_tree',
    desc: '读取某项目下的集合树',
    handler: (args) => collectionTree(needNum(args.projectId, 'projectId')),
  },
  {
    name: 'collection_create',
    desc: '在项目下新建集合（parentId 为空表示顶级）',
    handler: (args) =>
      collectionCreate(
        needNum(args.projectId, 'projectId'),
        optionalNum(args.parentId) ?? null,
        str(args.name, '新集合').trim() || '新集合',
      ),
  },
  {
    name: 'collection_rename',
    desc: '重命名集合',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const name = str(args.name).trim()
      if (!name) throw new Error('参数 name 不能为空')
      await collectionRename(id, name)
      return { id, name }
    },
  },
  {
    name: 'collection_delete',
    desc: '删除集合及其下全部请求（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await collectionDelete(id)
      return { deleted: id }
    },
  },
  {
    name: 'request_list',
    desc: '列出某集合下的请求（默认 50 条；用 offset 翻页）',
    handler: async (args) =>
      summarizeList(
        requestRows(await requestList(needNum(args.collectionId, 'collectionId'))),
        args,
      ),
  },
  {
    name: 'request_get',
    desc: '读取单个请求的完整定义',
    handler: (args) => requestGet(needNum(args.id, 'id')),
  },
  {
    name: 'request_search',
    desc: '在项目内按关键字搜索请求（含所属集合；用 offset 翻页）',
    handler: async (args) => {
      const hits = await requestSearch(
        needNum(args.projectId, 'projectId'),
        str(args.keyword),
      )
      const result: Record<string, unknown> = summarizeList(requestRows(hits), args)
      if (hits.length >= 100) {
        result.说明 = '搜索结果达到 100 条查询上限，实际命中可能更多，请补充关键字'
      }
      return result
    },
  },
  {
    name: 'request_options',
    desc: '列出项目内请求的 id / 名称 / 方法 / URL（用 offset 翻页）',
    handler: async (args) =>
      summarizeList(
        requestRows(await requestOptions(needNum(args.projectId, 'projectId'))),
        args,
      ),
  },
  {
    name: 'request_create',
    desc: '在集合下新建请求（自动保存到数据库）',
    handler: (args) => requestSave(requestDetail(args)),
  },
  {
    name: 'request_batch_create',
    desc: '在同一个集合下批量新建请求（最多 50 个，一次确认后全部落库，适合按接口清单快速铺量）',
    handler: async (args) => {
      const collectionId = needNum(args.collectionId, 'collectionId')
      const rawItems = Array.isArray(args.requests) ? args.requests : []
      if (!rawItems.length) throw new Error('参数 requests 不能为空')
      // 先全部构造并校验，避免写到一半才发现第 N 条缺 URL
      const details = rawItems.slice(0, 50).map((entry, index) => {
        if (!entry || typeof entry !== 'object') {
          throw new Error(`第 ${index + 1} 个请求必须是 JSON 对象`)
        }
        const item = entry as ToolArgs
        return requestDetail({
          ...item,
          collectionId,
          name: str(item.name, `批量请求 ${index + 1}`).trim() || `批量请求 ${index + 1}`,
          assertions:
            item.assertions === undefined
              ? ''
              : Array.isArray(item.assertions)
                ? JSON.stringify(item.assertions)
                : str(item.assertions),
        })
      })
      const created: Array<{ id: number; name: string; method: string; url: string }> = []
      for (const detail of details) {
        const saved = await requestSave(detail)
        created.push({
          id: saved.id ?? 0,
          name: saved.name,
          method: saved.method,
          url: saved.url,
        })
      }
      return {
        total: created.length,
        items: created,
        说明: `已在集合 #${collectionId} 批量创建 ${created.length} 个请求`,
      }
    },
  },
  {
    name: 'send_request',
    desc: '发送真实 HTTP 请求并返回状态码、耗时、响应体、断言结果与脚本日志。传 requestId 时完整执行该请求的环境 / 前置 / 后置脚本与断言（与界面发送同一条链路）；只传 method + url 时按裸请求发送',
    handler: async (args, ctx) => {
      const requestId = optionalNum(args.requestId)
      const envId = optionalNum(args.envId) ?? null
      const timeoutMs = Math.round(optionalNum(args.timeoutMs) ?? 30000)
      const cookieEnabled = args.cookieEnabled !== false

      let detail: HttpRequestDetail
      if (requestId !== undefined) {
        detail = await requestGet(requestId)
        // 允许在已保存请求上临时覆盖字段，便于「改一个参数再发一次」
        if (args.method !== undefined) detail.method = str(args.method, detail.method).toUpperCase()
        if (args.url !== undefined) detail.url = str(args.url)
        if (args.headers !== undefined) detail.headers = toItems(args.headers)
        if (args.params !== undefined) detail.params = toItems(args.params)
        if (args.bodyType !== undefined) detail.bodyType = bodyTypeOf(args)
        if (args.body !== undefined) detail.body = bodyText(args.body)
      } else {
        detail = {
          collectionId: 0,
          name: 'AI 临时请求',
          method: str(args.method, 'GET').toUpperCase(),
          url: str(args.url).trim(),
          headers: toItems(args.headers),
          params: toItems(args.params ?? args.query),
          bodyType: bodyTypeOf(args),
          body: bodyText(args.body),
          preScript: '',
          postScript: '',
          assertions: '',
        }
      }
      if (!detail.url.trim()) throw new Error('参数 url 不能为空')
      return runDetailWithScripts(detail, {
        envId,
        timeoutMs,
        cookieEnabled,
        confirmed: ctx?.confirmed === true,
        traceId: ctx?.traceId ?? null,
        requestKey: ctx?.requestKey ?? null,
      })
    },
    format: formatSendOutcome,
  },
  {
    name: 'curl_import',
    desc: '解析 cURL 命令；传入 collectionId 时直接保存为新请求，否则只返回解析结果',
    handler: async (args) => {
      const curl = str(args.curl).trim()
      if (!curl) throw new Error('参数 curl 不能为空')
      // 模型复述超长命令时可能在中间插省略号，这种命令导入必然缺参数，直接拦下
      if (/…|（已截断）|\(truncated\)|\[truncated\]/i.test(curl) || /\.\.\.\s*$/.test(curl)) {
        throw new Error(
          'cURL 参数看起来被截断了（含有省略号）。请把完整命令重新发一次，或改用「接口调试 → 从 cURL 导入」对话框直接粘贴原文。',
        )
      }
      const parsed = await curlParse(curl)
      const collectionId = optionalNum(args.collectionId)
      if (collectionId === undefined) {
        return { parsed }
      }
      const saved = await requestSave({
        collectionId,
        name: str(args.name, parsed.name).trim() || parsed.name || '导入的请求',
        method: parsed.method,
        url: parsed.url,
        headers: parsed.headers,
        params: parsed.params,
        bodyType: parsed.bodyType,
        body: parsed.body,
        preScript: '',
        postScript: '',
        assertions: '',
      })
      return {
        id: saved.id,
        name: saved.name,
        method: saved.method,
        url: saved.url,
        collectionId,
        warnings: parsed.warnings,
      }
    },
  },
  {
    name: 'request_update',
    desc: '修改已保存请求的字段（只传要改的字段，其余保留）',
    danger: true,
    handler: async (args, ctx) => {
      const id = needNum(args.id, 'id')
      const current = await requestGet(id)
      const next: HttpRequestDetail = { ...current }

      if (args.name !== undefined) next.name = str(args.name, current.name).trim() || current.name
      if (args.method !== undefined) next.method = str(args.method, current.method).toUpperCase()
      if (args.url !== undefined) {
        const url = str(args.url, current.url).trim()
        if (!url) throw new Error('参数 url 不能为空')
        next.url = url
      }
      if (args.headers !== undefined) next.headers = toItems(args.headers)
      if (args.params !== undefined || args.query !== undefined) {
        next.params = toItems(args.params ?? args.query)
      }
      if (args.bodyType !== undefined || args.body !== undefined) {
        const fallback = current.bodyType === 'none' ? 'json' : current.bodyType
        next.bodyType = args.bodyType !== undefined ? bodyTypeOf(args) : fallback
        next.body = args.body !== undefined ? bodyText(args.body) : current.body
      }
      if (args.preScript !== undefined) next.preScript = str(args.preScript)
      if (args.postScript !== undefined) next.postScript = str(args.postScript)
      if (args.assertions !== undefined) next.assertions = str(args.assertions)
      if (args.auth && typeof args.auth === 'object') {
        next.auth = args.auth as RequestAuth
      }

      // AI-09：写前快照，用户可在复盘时间线按本轮 traceId 一键回滚
      await snapshotForRollback(ctx, id)
      await requestSave(next)
      return { id: next.id ?? id, name: next.name, method: next.method, url: next.url }
    },
  },
  {
    name: 'request_script_save',
    desc: '给已保存的请求写入前置 / 后置脚本（只改脚本字段，其余保持不变），保存前会做语法检查',
    danger: true,
    handler: async (args, ctx) => {
      const id = needNum(args.id, 'id')
      const current = await requestGet(id)
      const next: HttpRequestDetail = { ...current }

      if (args.preScript !== undefined) next.preScript = str(args.preScript)
      if (args.postScript !== undefined) next.postScript = str(args.postScript)
      if (args.assertions !== undefined) next.assertions = str(args.assertions)

      for (const [field, code] of [
        ['preScript', next.preScript],
        ['postScript', next.postScript],
      ] as const) {
        if (!code.trim()) continue
        try {
          // 只构造不执行：脚本有语法错误时在这里抛出
          new Function(
            'request', 'response', 'vars', 'env', 'console', 'rsa', 'cipher', 'test', 'assert',
            code,
          )
        } catch (error) {
          throw new Error(`${field} 语法错误：${String(error)}`)
        }
      }

      await snapshotForRollback(ctx, id)
      await requestSave(next)
      return {
        id,
        name: next.name,
        preScriptLines: next.preScript.split('\n').length,
        postScriptLines: next.postScript.split('\n').length,
        note: '已保存，可在请求编辑器的「前置/后置脚本」标签页查看并试运行',
      }
    },
  },
  {
    name: 'request_delete',
    desc: '删除已保存的请求（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const current = await requestGet(id)
      await requestDelete(id)
      return { deleted: id, name: current.name }
    },
  },
  {
    name: 'env_list',
    desc: '读取项目的环境与变量（密钥类变量的值会打码，不进入模型上下文）',
    handler: async (args) => {
      const envs = await envList(needNum(args.projectId, 'projectId'))
      return envs.map((env) => ({
        id: env.id,
        环境名称: env.name,
        是否当前环境: env.isActive ? '是' : '否',
        变量数: env.variables.length,
        变量: env.variables.map((item) => ({
          变量名: item.key,
          值: item.isSecret ? '******（密钥，已隐藏）' : item.value,
          是否密钥: item.isSecret ? '是' : '否',
        })),
        环境脚本行数: env.script ? env.script.split('\n').length : 0,
      }))
    },
  },
  {
    name: 'history_list',
    desc: '请求历史，按时间倒序；可按接口（requestId）或项目（projectId）过滤，用 offset 翻页；返回接口名、项目名与本地时间',
    handler: async (args) => {
      const limit = Math.min(2000, Math.max(1, Math.round(optionalNum(args.limit) ?? 20)))
      const offset = Math.min(19999, Math.max(0, Math.round(optionalNum(args.offset) ?? 0)))
      const [rows, projects] = await Promise.all([
        historyList(
          Math.min(20000, offset + limit),
          optionalNum(args.requestId) ?? null,
          optionalNum(args.projectId) ?? null,
        ),
        projectList().catch(() => []),
      ])
      const names = new Map(projects.map((item) => [item.id, item.name]))
      const page = rows.slice(offset, offset + limit)
      const items = historyRows(page.slice(0, 50), names)
      return {
        total: rows.length,
        shown: items.length,
        offset,
        说明: `本次从第 ${offset} 条开始取 ${limit} 条；total 为扫描到的记录数，单次最多展示 50 条`,
        items,
      }
    },
  },
  {
    name: 'history_export',
    desc: '把执行记录导出成 CSV / JSON 文件：可按接口或项目过滤，例如「某个接口最近 50 条」「某个项目最近 100 条」',
    danger: true,
    handler: async (args) => {
      const path = needPath(args.path)
      const limit = Math.min(20000, Math.max(1, Math.round(optionalNum(args.limit) ?? 100)))
      const requestId = optionalNum(args.requestId) ?? null
      const projectId = optionalNum(args.projectId) ?? null
      const format = str(args.format, 'csv').toLowerCase() === 'json' ? 'json' : 'csv'

      const rows = await historyList(limit, requestId, projectId)
      if (!rows.length) throw new Error('没有符合条件的执行记录，未生成文件')

      if (format === 'json') {
        await fileWriteText(path, JSON.stringify(rows, null, 2))
      } else {
        const projects = await projectList().catch(() => [])
        const names = new Map(projects.map((item) => [item.id, item.name]))
        const header = ['接口名称', '所属项目', '方法', 'URL', '状态码', '耗时(ms)', '时间']
        const lines = rows.map((row) =>
          [
            row.requestName ?? '未命名接口',
            row.projectId ? names.get(row.projectId) ?? '项目已删除' : '未关联项目',
            row.method ?? '',
            row.url ?? '',
            row.statusCode ?? '',
            row.durationMs ?? '',
            fmtTime(row.createdAt),
          ]
            .map((cell) => csvCell(String(cell)))
            .join(','),
        )
        // BOM 让 Excel 正确识别 UTF-8
        await fileWriteText(path, `\uFEFF${header.join(',')}\n${lines.join('\n')}\n`)
      }
      return `已导出 ${rows.length} 条记录到 ${path}（${format.toUpperCase()}）`
    },
  },
  {
    name: 'report_list',
    desc: '压测报告列表（中文标签；可用 offset 翻页）',
    handler: async (args) => {
      const { limit, offset } = pageWindow(args)
      const rows = reportRows(await reportList(Math.min(200, offset + limit)))
      return pageEnvelope(rows.length, rows.slice(offset, offset + limit), args)
    },
  },
  {
    name: 'report_get',
    desc: '压测报告详情（指标、状态码、错误、阶段、URL 统计、施压机明细、TTFB/Body/带宽与数据完整性均已转中文标签；项目/请求/环境显示名称而非 ID）',
    handler: async (args) => reportDigest(await reportGet(needNum(args.id, 'id'))),
  },
  {
    name: 'report_interface_series',
    desc: '读取多接口压测报告的按接口每秒 QPS 曲线（只读）：默认返回每个接口的峰值 / 平均 QPS、成功失败与采样数，points=true 时附带抽稀后的逐秒点；旧报告或单接口返回空',
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const detail = await reportGet(id)
      const targets = detail.config?.requests ?? []
      const samples = detail.interfaceSamples ?? []
      const nameOf = (index: number) => {
        const target = targets[index]
        return target?.name || target?.url || `接口 ${index + 1}`
      }
      if (!samples.length) {
        return {
          报告编号: id,
          接口数: targets.length,
          曲线: '无',
          说明:
            targets.length > 1
              ? '该报告没有按接口 QPS 曲线（可能是旧版本报告）'
              : '单接口报告不提供接口维度曲线，直接看全局 QPS 趋势即可',
        }
      }
      const groups = new Map<number, typeof samples>()
      for (const point of samples) {
        const rows = groups.get(point.index) ?? []
        rows.push(point)
        groups.set(point.index, rows)
      }
      const limit = Math.min(300, Math.max(10, Math.round(optionalNum(args.limit) ?? 120)))
      const build = (index: number, rows: typeof samples) => {
        const totalQps = rows.reduce((sum, item) => sum + item.qps, 0)
        const requests = rows.reduce(
          (sum, item) => sum + item.successCount + item.errorCount,
          0,
        )
        const success = rows.reduce((sum, item) => sum + item.successCount, 0)
        const errors = rows.reduce((sum, item) => sum + item.errorCount, 0)
        return {
          接口下标: index,
          接口: nameOf(index),
          峰值QPS: Number(Math.max(...rows.map((item) => item.qps)).toFixed(1)),
          平均QPS: Number((totalQps / rows.length).toFixed(1)),
          成功数: success,
          失败数: errors,
          成功率: pct(success, requests),
          采样数: rows.length,
          ...(args.points === true
            ? {
                曲线: downsample(
                  rows
                    .slice()
                    .sort((a, b) => a.elapsedSec - b.elapsedSec)
                    .map((item) => ({
                      秒: item.elapsedSec,
                      QPS: Number(item.qps.toFixed(1)),
                      成功: item.successCount,
                      失败: item.errorCount,
                      平均响应: Math.round(item.avgRt),
                    })),
                  limit,
                ),
              }
            : {}),
        }
      }
      const index = optionalNum(args.index)
      if (index !== undefined) {
        const rows = groups.get(Math.round(index))
        if (!rows) throw new Error(`报告里没有接口下标 ${index} 的曲线`)
        return {
          报告编号: id,
          完整性: detail.interfaceSamplesComplete === false ? '不完整（有节点未上报）' : '完整',
          接口: build(Math.round(index), rows),
        }
      }
      return {
        报告编号: id,
        接口数: targets.length,
        完整性: detail.interfaceSamplesComplete === false ? '不完整（有节点未上报）' : '完整',
        接口: [...groups.entries()]
          .sort((a, b) => a[0] - b[0])
          .map(([groupIndex, rows]) => build(groupIndex, rows)),
      }
    },
  },
  {
    name: 'cluster_status',
    desc: '集群主节点会话总览：状态、端口、总并发、分配模式、本机预算、节点与采集健康（只读）',
    handler: async () => {
      const sessions = await clusterMasterSessions()
      return {
        会话数: sessions.length,
        会话: sessions.map((snapshot) => clusterDigest(snapshot)),
      }
    },
  },
  {
    name: 'cluster_session_get',
    desc: '按任务编号读取集群会话详情（只读）',
    handler: async (args) =>
      clusterDigest(await clusterMasterSnapshot(needNum(args.jobId, 'jobId'))),
  },
  {
    name: 'cluster_nodes',
    desc: '集群各节点：状态、分配并发、能力核验、采集健康、峰值与时钟误差（只读）',
    handler: async (args) => {
      const snapshot = await clusterMasterSnapshot(needNum(args.jobId, 'jobId'))
      return {
        任务编号: snapshot.jobId,
        状态: cnLabel(CLUSTER_STATUS_LABELS, snapshot.status, snapshot.status),
        节点数: snapshot.nodes.length,
        节点: snapshot.nodes.map(clusterNodeDigest),
      }
    },
  },
  {
    name: 'cluster_samples',
    desc: '节点最近 N 个每秒采样：QPS、并发、耗时与错误数（只读，最多 300 个）',
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const nodeId = str(args.nodeId).trim()
      if (!nodeId) throw new Error('nodeId 不能为空')
      const limit = Math.min(300, Math.max(1, optionalNum(args.limit) ?? 30))
      const samples = await clusterNodeSamples(jobId, nodeId, limit)
      return {
        节点: nodeId,
        条数: samples.length,
        采样: samples.map((sample) => ({
          秒: sample.elapsedSec,
          QPS: Number(sample.qps.toFixed(1)),
          并发: sample.concurrent,
          成功: sample.successCount,
          失败: sample.errorCount,
          平均耗时: sample.successCount + sample.errorCount
            ? Math.round(sample.sumRtMs / (sample.successCount + sample.errorCount))
            : 0,
        })),
      }
    },
  },
  {
    name: 'cluster_diagnostics',
    desc: '集群诊断：首样超时、采样缺口、失联节点、时钟误差与从节点引擎计数（只读）',
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const snapshot = await clusterMasterSnapshot(jobId)
      const problems: string[] = []
      const nodes = snapshot.nodes.map((node) => {
        const health = node.health?.state
        if (health === 'lost') problems.push(`${node.name} 无采样数据`)
        else if (health === 'gap') problems.push(`${node.name} 采样缺口 ${node.health.lost} 个`)
        else if (health === 'waiting') problems.push(`${node.name} 尚未收到首样`)
        if ((node.clockUncertaintyMs ?? 0) > 200) {
          problems.push(`${node.name} 时钟误差 ±${Math.round(node.clockUncertaintyMs ?? 0)} 毫秒，曲线已丢弃`)
        }
        return {
          ...clusterNodeDigest(node),
          引擎计数: node.engineStats
            ? {
                总请求: node.engineStats.total,
                成功: node.engineStats.success,
                失败: node.engineStats.errors,
                QPS: Number(node.engineStats.qps.toFixed(1)),
                并发: node.engineStats.concurrent,
              }
            : '未回传',
        }
      })
      return {
        任务编号: jobId,
        状态: cnLabel(CLUSTER_STATUS_LABELS, snapshot.status, snapshot.status),
        完整性: snapshot.incomplete ? '不完整' : '完整',
        问题: problems.length ? problems : '未发现异常',
        节点: nodes,
      }
    },
  },
  {
    name: 'cluster_discovered_masters',
    desc: '局域网内发现的主节点（6 秒内有 Beacon，只读）；同时返回发现监听状态，找不到时提示用户手动输入 IP:端口',
    handler: async () => {
      const [masters, status] = await Promise.all([
        clusterDiscoveryList(),
        clusterDiscoveryStatus().catch(() => null),
      ])
      return {
        发现监听: status
          ? {
              运行中: status.running ? '是' : '否',
              端口: status.port,
              TTL秒: status.ttlSec,
              错误: status.error || '无',
            }
          : '读取失败',
        数量: masters.length,
        主节点: masters.map((item) => ({
          名称: item.name,
          地址: item.addr,
          任务编号: item.jobId,
          状态: cnLabel(CLUSTER_STATUS_LABELS, item.status, item.status),
          节点数: `${item.nodeCount}/${item.maxNodes}`,
          能力: item.capacity
            ? `${item.capacity.cores} 核 / ${Math.round(item.capacity.memMb / 1024)} GB / 预算 ${item.capacity.budget}`
            : '未上报',
          发现延迟: `${item.latencyMs} 毫秒`,
        })),
      }
    },
  },
  {
    name: 'cluster_presence_get',
    desc: '局域网在线设备（UDP 17803 在场广播，只读）：设备名、地址、邀请端口、核数 / 内存 / 并发预算、忙闲、是否可邀请；同时返回本机邀请策略与当前任务已发出的邀请状态',
    handler: async () => {
      const [status, peers, sessions] = await Promise.all([
        clusterPresenceStatus(),
        clusterPresenceList(),
        clusterMasterSessions().catch(() => []),
      ])
      const invites = sessions.flatMap((snapshot) =>
        (snapshot.invites ?? []).map((item) => ({
          任务编号: snapshot.jobId,
          任务名称: snapshot.name,
          邀请编号: item.requestId,
          设备: item.peerName,
          地址: item.peerAddr,
          状态: item.status,
          发起时间: fmtTime(item.createdAt),
          过期时间: fmtTime(item.expiresAt),
          说明: item.message || '',
        })),
      )
      const stateText: Record<string, string> = {
        idle: '空闲',
        busy: '忙碌',
        running: '压测中',
      }
      return {
        本机: {
          设备名: status.deviceName,
          发现开关: status.discoverable ? '开启' : '关闭',
          邀请策略:
            status.invitePolicy === 'auto' ? '自动接受' : status.invitePolicy === 'off' ? '拒绝所有' : '弹窗询问',
          在场服务: status.running ? '运行中' : '未运行',
          UDP端口: status.udpPort,
          邀请端口: status.invitePort,
          在线设备数: status.peerCount,
          待处理邀请: status.pendingCount,
          状态: status.state,
          错误: status.error || '无',
        },
        在线设备: peers.map((peer) => ({
          设备: peer.name,
          地址: peer.addr,
          主机: peer.host,
          邀请端口: peer.invitePort,
          版本: peer.version,
          系统: `${peer.os} / ${peer.arch}`,
          能力: `${peer.cores} 核 / ${peer.memGb} GB / 预算 ${peer.budget}`,
          状态: stateText[peer.state] ?? peer.state,
          可加入: peer.joinable ? '是' : '否',
          可邀请: peer.allowInvite && !peer.isSelf ? '是' : '否',
          本机: peer.isSelf ? '是' : '否',
          延迟: `${peer.latencyMs} 毫秒`,
          最后在线: fmtTime(peer.lastSeenMs),
        })),
        已发邀请: invites,
      }
    },
  },
  {
    name: 'cluster_invite_device',
    desc: '主节点向在线设备发出加入邀请（写操作，需用户确认）：只能邀请 cluster_presence_get 里"可邀请=是"的设备；令牌一次性、绑定任务、120 秒过期',
    danger: true,
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const host = str(args.host).trim()
      const port = needNum(args.port, 'port')
      if (!host) throw new Error('host 不能为空，先调用 cluster_presence_get 读取在线设备')
      const invite = await clusterInviteSend(jobId, host, port, str(args.deviceId).trim() || null)
      return {
        邀请编号: invite.requestId,
        任务编号: invite.jobId,
        设备: invite.peerName,
        地址: invite.peerAddr,
        状态: invite.status,
        发起时间: fmtTime(invite.createdAt),
        过期时间: fmtTime(invite.expiresAt),
        说明: invite.message || '邀请已发出，等待对方在本机接受或拒绝',
      }
    },
  },
  {
    name: 'cluster_pending_joins',
    desc: '所有集群会话中的待审批加入申请（只读）；确认后可调用 cluster_approve_join',
    handler: async () => {
      const sessions = await clusterMasterSessions()
      const rows = sessions.flatMap((snapshot) =>
        snapshot.pending.map((item) => ({
          任务编号: snapshot.jobId,
          任务名称: snapshot.name,
          节点编号: item.nodeId,
          申请编号: item.requestId,
          名称: item.name,
          地址: item.addr,
          设备: item.deviceId || '未上报',
          申请时间: fmtTime(item.requestedAt),
        })),
      )
      return { 数量: rows.length, 待接受: rows }
    },
  },
  {
    name: 'stress_jobs',
    desc: '当前运行中的压测任务列表（含集群任务与实时 QPS，只读）',
    handler: async () => {
      const jobs = await stressJobs()
      return {
        数量: jobs.length,
        任务: jobs.map((job) => ({
          编号: job.id,
          名称: job.name,
          目标: job.target,
          并发: job.concurrent,
          实时QPS: job.qps ?? 0,
          已运行秒: job.elapsedSec,
          开始时间: fmtTime(job.startedAt),
          状态: job.status,
        })),
      }
    },
  },
  {
    name: 'stress_job_get',
    desc: '按任务编号读取压测任务详情（只读）',
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const job = (await stressJobs()).find((item) => item.id === jobId)
      if (!job) throw new Error(`任务 #${jobId} 不在运行中`)
      return {
        编号: job.id,
        名称: job.name,
        目标: job.target,
        并发: job.concurrent,
        实时QPS: job.qps ?? 0,
        已运行秒: job.elapsedSec,
        开始时间: fmtTime(job.startedAt),
        状态: job.status,
        计划编号: job.planId ?? '无',
        请求编号: job.requestId ?? '无',
      }
    },
  },
  {
    name: 'stress_var_sources',
    desc: '压测配置的变量来源清单（只读）：列出配置里每个 {{占位符}} 属于普通变量 / 密钥 / 系统变量，来自环境、运行期、数据池还是缺失，并标出当前是否可用；不返回变量值',
    handler: async (args) => {
      const config = args.config
      if (typeof config !== 'object' || config === null || Array.isArray(config)) {
        throw new Error('config 必须是压测配置对象')
      }
      const items = await stressVarSources(config as Partial<StressConfig>)
      const kindText: Record<VarSourceItem['kind'], string> = {
        user: '普通变量',
        secret: '密钥',
        os: '系统变量',
      }
      const sourceText: Record<VarSourceItem['source'], string> = {
        env: '环境变量',
        runtime: '运行期变量',
        pool: '数据池',
        os: '本机系统变量',
        missing: '缺失',
      }
      return {
        变量数: items.length,
        待处理: items.filter((item) => !item.ok).length,
        全部可用: items.length > 0 && items.every((item) => item.ok),
        变量: items.map((item) => ({
          写法: `{{${item.kind === 'user' ? '' : `${item.kind}:`}${item.name}}}`,
          名称: item.name,
          类型: kindText[item.kind] ?? item.kind,
          来源: sourceText[item.source] ?? item.source,
          状态: item.ok ? '可用' : '待处理',
          说明: item.detail || '',
        })),
      }
    },
  },
  {
    name: 'stress_budget_get',
    desc: '本机并发预算：自动/手动模式、机器上限、单任务上限、运行任务数与来源（只读）',    handler: async () => {
      const budget = await stressBudgetGet()
      return {
        模式: budget.mode === 'auto' ? '自动（按机器能力）' : '手动',
        机器上限: budget.machineLimit,
        单任务上限: budget.perJobLimit,
        运行中任务: budget.activeJobs,
        任务上限: budget.maxJobs === 0 ? '不限' : budget.maxJobs,
        来源: {
          核数: budget.sources.cores,
          内存GB: budget.sources.memGb,
          句柄上限: budget.sources.fdLimit,
          探测饱和并发: budget.sources.probeSaturation ?? '未探测',
          按CPU: budget.sources.byCpu,
          按句柄: budget.sources.byFd,
          按内存: budget.sources.byMem,
          受限项: budget.sources.limitedBy,
          计算时间: fmtTime(budget.sources.computedAt),
        },
      }
    },
  },
  {
    name: 'stress_budget_set',
    desc: '设置本机并发预算（写操作，需用户确认）：auto 按 CPU / 内存 / 句柄自动推导，manual 需给 1000–100000 的手动上限；只影响新任务，不改运行中的任务',
    danger: true,
    handler: async (args) => {
      const mode = str(args.mode).trim()
      if (mode !== 'auto' && mode !== 'manual') throw new Error('mode 只支持 auto / manual')
      const manualLimit = optionalNum(args.manualLimit)
      if (
        mode === 'manual' &&
        (manualLimit === undefined || manualLimit < 1000 || manualLimit > 100000)
      ) {
        throw new Error('manual 模式需要 manualLimit，范围 1000–100000')
      }
      const budget = await stressBudgetSet(
        mode as 'auto' | 'manual',
        mode === 'manual' ? (manualLimit as number) : null,
      )
      return {
        已设置: mode === 'auto' ? '自动预算' : `手动上限 ${manualLimit}`,
        模式: budget.mode === 'auto' ? '自动（按机器能力）' : '手动',
        机器上限: budget.machineLimit,
        单任务上限: budget.perJobLimit,
        运行中任务: budget.activeJobs,
        任务上限: budget.maxJobs === 0 ? '不限' : budget.maxJobs,
        受限项: budget.sources.limitedBy,
        说明: '预算只影响之后新创建的压测任务，已在运行的任务不会被中断',
      }
    },
  },
  {
    name: 'pool_list',
    desc: '参数池 / Token 池列表：名称、类型、条目数、列定义、是否敏感（只读）',
    handler: async () => {
      const pools = await poolList()
      return {
        数量: pools.length,
        池: pools.map((item) => ({
          名称: item.name,
          类型: item.kind === 'secret' ? 'Token/密钥' : item.kind,
          条目数: item.itemCount,
          列: item.columns ?? [],
          敏感: item.sensitive ? '是（默认脱敏）' : '否',
          说明: item.description || '',
          更新时间: fmtTime(item.updatedAt),
        })),
      }
    },
  },
  {
    name: 'pool_get',
    desc: '读取池内条目（默认脱敏，不返回明文；需要明文请让用户在参数池页查看）',
    handler: async (args) => {
      const name = str(args.pool).trim()
      if (!name) throw new Error('pool 不能为空')
      const poolId = await poolIdByName(name)
      const limit = Math.min(200, Math.max(1, optionalNum(args.limit) ?? 20))
      const detail = await poolGet(poolId, limit)
      const columns = detail.pool.columns ?? []
      return {
        池: name,
        类型: detail.pool.kind === 'token' ? 'Token/密钥' : detail.pool.kind,
        条目数: detail.pool.itemCount,
        启用: detail.pool.enabledCount,
        列: columns,
        健康: {
          可用: detail.items.health.active,
          失效: detail.items.health.invalid,
          过期: detail.items.health.expired,
          冷却: detail.items.health.cooling,
          停用: detail.items.health.disabled,
        },
        展示: detail.items.items.map((item) => {
          const data = item.data ?? {}
          return {
            编号: item.id,
            序号: item.index,
            值: item.masked ? '***' : item.value,
            数据: Object.fromEntries(
              Object.entries(data).map(([key, value]) => [key, item.masked ? '***' : value]),
            ),
            账号: item.account || '无',
            权重: item.weight,
            状态: item.status,
            启用: item.enabled ? '是' : '否',
          }
        }),
        说明: '值已脱敏；如需明文请在「参数池」页面查看',
      }
    },
  },
  {
    name: 'pool_preview',
    desc: '开跑前预览池分配：抽样条目、每个 VU 取值与问题（默认脱敏；column 可指定列或 * 全部列）',
    handler: async (args) => {
      const pool = str(args.pool).trim()
      if (!pool) throw new Error('pool 不能为空')
      const target = str(args.target, 'token').trim() || 'token'
      // column：'' 取首列 / '*' 全部列自动注入 / 具体列名
      const column = str(args.column).trim()
      const mode = str(args.mode, 'per_vu')
      const vuCount = Math.max(0, optionalNum(args.vuCount) ?? 0)
      const bindings: PoolBinding[] = [
        {
          pool,
          target,
          mode: (['per_vu', 'per_request', 'random'].includes(mode) ? mode : 'per_vu') as PoolBinding['mode'],
          refreshOn401: true,
          column,
        },
      ]
      const preview = await poolPreview(bindings, vuCount, false)
      const poolInfo = (await poolList()).find((item) => item.name === pool)
      const columns = poolInfo?.columns ?? []
      const firstBinding = preview.bindings[0]
      return {
        池: pool,
        列: columns,
        目标: column === '*' ? '自动注入' : column || target,
        自动注入: column === '*' ? firstBinding?.targets ?? columns : undefined,
        模式: mode,
        问题: preview.problems.length ? preview.problems : '未发现问题',
        抽样: preview.bindings.flatMap((binding) =>
          binding.sample.map((item) => {
            const data = item.data ?? {}
            const value = column === '*' ? undefined : column ? data[column] ?? item.value : item.value
            return {
              标签: `#${item.id}`,
              值: value ?? '整行',
              数据: data,
              账号: item.account || '无',
              权重: item.weight,
            }
          }),
        ),
        'VU分配': preview.bindings.flatMap((binding) =>
          binding.assignments.map((item) => ({
            VU: item.vu,
            值: item.value,
            账号: item.account || '无',
          })),
        ),
      }
    },
  },
  {
    name: 'cluster_start',
    desc: '用已保存的压测计划创建集群主节点会话（危险操作，需用户确认；创建后把配对码发给从节点）；计划里的自动饱和仅支持单机，集群会按峰值固定并发运行',
    danger: true,
    handler: async (args) => {
      const planId = needNum(args.planId, 'planId')
      const bindings = parsePoolBindings(args.poolBindings)
      const { config, planName, projectId, envId, skipped, autoSaturationDisabled } =
        await clusterConfigFromPlan(planId, bindings)
      if (config.durationSec > 7200 && args.longRunAck !== true) {
        throw new Error('集群时长超过 2 小时，需要用户知悉同机施压风险后再传 longRunAck=true')
      }
      config.longRunAck = args.longRunAck === true
      if (args.varPolicy === 'local_wins') config.varPolicy = 'local_wins'
      else if (args.varPolicy === 'master_wins') config.varPolicy = 'master_wins'
      let envName: string | null = null
      if (envId) {
        try {
          const envs = await envList(projectId)
          envName = envs.find((item) => item.id === envId)?.name ?? null
        } catch {
          envName = null
        }
      }
      const snapshot = await clusterMasterCreate({
        planId,
        planName,
        config,
        envName,
        port: optionalNum(args.port) ?? null,
        pairCodeTtlSec: optionalNum(args.pairCodeTtlSec) ?? null,
        masterName: str(args.masterName).trim() || null,
      })
      return {
        ...clusterDigest(snapshot),
        ...(skipped.length ? { 已跳过接口: skipped } : {}),
        提示: autoSaturationDisabled
          ? '把配对码发给从节点；计划里的自动饱和仅支持单机，本次集群已按峰值固定并发运行，不会自动停在拐点'
          : '把配对码发给从节点；从节点在集群页输入地址和配对码加入，全部到齐后再下发配置',
      }
    },
  },
  {
    name: 'cluster_prepare',
    desc: '按分配模式向已配对节点下发配置（危险操作，需用户确认）：auto 按能力、even 平均、custom 自定义权重与范围；如需在配对阶段调整总并发，先调用 cluster_set_total',
    danger: true,
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const mode =
        args.allocationMode === 'even' || args.allocationMode === 'custom'
          ? args.allocationMode
          : 'auto'
      const weights = Array.isArray(args.weights)
        ? args.weights
            .map((item) => {
              const row = item as Record<string, unknown>
              return {
                nodeId: str(row.nodeId).trim(),
                weight: optionalNum(row.weight) ?? 1,
                minConcurrent: optionalNum(row.minConcurrent),
                maxConcurrent: optionalNum(row.maxConcurrent),
              }
            })
            .filter((item) => item.nodeId)
        : []
      const snapshot = await clusterMasterPrepare(jobId, mode, weights)
      return {
        ...clusterDigest(snapshot),
        提示: '配置已下发，等待从节点预检；全部就绪后用 cluster_launch 同步开跑',
      }
    },
  },
  {
    name: 'cluster_launch',
    desc: '全部从节点预检就绪后统一开跑（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const snapshot = await clusterMasterLaunch(needNum(args.jobId, 'jobId'))
      return {
        ...clusterDigest(snapshot),
        提示: '所有节点已按统一起跑时刻开始；运行中可用 cluster_nodes / cluster_samples 观察，结束后看报告',
      }
    },
  },
  {
    name: 'cluster_var_audit',
    desc: '集群变量体检（只读）：检查每个变量/密钥在主节点是否有值、来源（环境/OS/池）与各从节点状态，不返回变量值',
    handler: async (args) => {
      const report = await clusterVarAudit(needNum(args.jobId, 'jobId'))
      return {
        任务编号: report.jobId,
        环境: report.envName || '未指定',
        变量策略:
          report.varPolicy === 'local_wins' ? '本机优先（仅补主节点缺失项）' : '主节点优先',
        环境变量数: report.envVarCount,
        密钥变量数: report.secretCount,
        节点: report.nodes.map((node) => `${node.name}（${node.status}）`),
        变量: report.items.map((item) => {
          const states: Record<string, string> = {}
          for (const node of report.nodes) {
            states[node.name] = item.nodeStates[node.id]?.state ?? 'unknown'
          }
          return {
            变量: item.name,
            类型: item.kind,
            来源: item.source,
            主节点有值: item.masterHasValue ? '是' : '否',
            节点状态: states,
            说明: item.message || '',
          }
        }),
        全部就绪:
          report.items.length > 0 &&
          report.items.every((item) =>
            report.nodes.every((node) => item.nodeStates[node.id]?.state === 'ok'),
          ),
      }
    },
  },
  {
    name: 'cluster_stop',
    desc: '停止集群任务（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const reason = str(args.reason, 'AI 按用户要求停止').trim()
      await clusterMasterAbort(jobId, reason || null)
      return { 已停止: jobId }
    },
  },
  {
    name: 'cluster_close',
    desc: '关闭并移除集群会话（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      await clusterMasterClose(jobId)
      return { 已关闭: jobId }
    },
  },
  {
    name: 'cluster_approve_join',
    desc: '接受一个待审批的从节点（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const snapshot = await clusterMasterApprove(
        needNum(args.jobId, 'jobId'),
        str(args.nodeId).trim(),
      )
      return { 已接受: args.nodeId, 节点数: snapshot.nodes.length }
    },
  },
  {
    name: 'cluster_reject_join',
    desc: '拒绝一个待审批的从节点（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      await clusterMasterReject(
        needNum(args.jobId, 'jobId'),
        str(args.nodeId).trim(),
        str(args.reason).trim() || null,
      )
      return { 已拒绝: args.nodeId }
    },
  },
  {
    name: 'cluster_auto_accept',
    desc: '开关本次集群任务的「自动接受加入」：开启后新从节点申请直接入列（危险操作，需用户确认；仅对当前任务生效，关闭会话后失效）',
    danger: true,
    handler: async (args) => {
      const enabled = args.enabled
      if (typeof enabled !== 'boolean') throw new Error('enabled 需为 true 或 false')
      const snapshot = await clusterMasterAutoAccept(
        needNum(args.jobId, 'jobId'),
        enabled,
      )
      return {
        自动接受: snapshot.autoAccept ? '已开启' : '已关闭',
        节点数: snapshot.nodes.length,
        待接受: snapshot.pending?.length ?? 0,
      }
    },
  },
  {
    name: 'cluster_set_total',
    desc: '调整配对阶段集群总并发（危险操作，需用户确认）：传 totalConcurrent，或 perNodeConcurrent 按当前参与节点数（主控参与时含主控）换算；配置下发后不可改',
    danger: true,
    handler: async (args) => {
      const jobId = needNum(args.jobId, 'jobId')
      const snapshot = await clusterMasterSnapshot(jobId)
      const totalArg = optionalNum(args.totalConcurrent)
      const perNode = optionalNum(args.perNodeConcurrent)
      if (totalArg === undefined && perNode === undefined) {
        throw new Error('totalConcurrent 和 perNodeConcurrent 至少提供一个')
      }
      if (snapshot.status !== 'pairing') {
        throw new Error(
          '当前任务不在配对阶段，不能调整总并发；配置下发后请关闭任务后重新创建',
        )
      }
      let total = totalArg
      let participants: number | null = null
      if (perNode !== undefined) {
        const perNodeValue = Math.round(perNode)
        if (perNodeValue < 1 || perNodeValue > 100000) {
          throw new Error('perNodeConcurrent 需在 1..100000 之间')
        }
        participants = snapshot.nodes.filter((node) => {
          if (node.role === 'master' && snapshot.masterParticipates !== true) return false
          return !['lost', 'left', 'rejected', 'done'].includes(node.status)
        }).length
        if (participants < 1) throw new Error('当前没有参与施压的节点')
        const converted = perNodeValue * participants
        if (converted > 100000) {
          throw new Error(
            `按每节点 ${perNodeValue} 并发 × ${participants} 个节点换算得到 ${converted}，超过并发上限 100000`,
          )
        }
        if (total !== undefined && Math.round(total) !== converted) {
          throw new Error(
            `totalConcurrent=${Math.round(total)} 与每节点并发换算值 ${converted} 冲突，请只传其中一个`,
          )
        }
        total = converted
      }
      if (total === undefined) throw new Error('缺少总并发')
      const finalTotal = Math.round(total)
      if (finalTotal < 1 || finalTotal > 100000) {
        throw new Error('totalConcurrent 需在 1..100000 之间')
      }
      const updated = await clusterMasterSetTotal(jobId, finalTotal)
      return {
        ...clusterDigest(updated),
        ...(perNode !== undefined
          ? { 每节点并发: Math.round(perNode), 参与节点数: participants }
          : {}),
        提示: '总并发只在配对阶段可调；节点增减后可再次调用；配置下发后需关闭任务重新创建',
      }
    },
  },
  {
    name: 'cluster_join_master',
    desc: '本机作为从节点加入主节点：有配对码时用配对码直连，否则走审批申请（需用户在主机接受；危险操作，需确认）',
    danger: true,
    handler: async (args) => {
      const addr = str(args.masterAddr).trim()
      if (!addr) throw new Error('masterAddr 不能为空')
      const pairCode = str(args.pairCode).trim()
      const nodeName = str(args.nodeName).trim() || null
      const snapshot = pairCode
        ? await clusterSlaveConnect({
            masterAddr: addr,
            pairCode,
            joinMode: 'code',
            nodeName,
          })
        : await clusterJoinDiscovered(addr, nodeName)
      return {
        状态: snapshot.status === 'pending' ? '已申请，等待主机接受' : snapshot.status,
        主节点: snapshot.masterAddr,
        节点名: snapshot.nodeName,
        说明: snapshot.error || '',
      }
    },
  },
  {
    name: 'cluster_jobs_list',
    desc: '集群任务历史（主节点视角，只读）：分页列出本机发起过的分布式压测任务，可按状态（finished / failed / running / preparing）或计划名关键字过滤',
    handler: async (args) => {
      const page = Math.max(1, optionalNum(args.page) ?? 1)
      const pageSize = Math.min(100, Math.max(1, optionalNum(args.pageSize) ?? 20))
      const status = str(args.status).trim()
      const keyword = str(args.keyword).trim()
      const data = await clusterJobsList(page, pageSize, status, keyword)
      return {
        总数: data.total,
        页码: page,
        每页: pageSize,
        任务: data.items.map(clusterJobDigest),
      }
    },
  },
  {
    name: 'cluster_job_detail',
    desc: '集群历史任务详情（只读）：任务本身 + 各节点分配并发、引擎 CPU / 内存、时钟偏差与丢失采样；用于复盘「哪台机器拖慢 / 失联」',
    handler: async (args) => {
      const detail = await clusterJobDetail(needNum(args.jobId, 'jobId'))
      return {
        任务: clusterJobDigest(detail.job),
        节点数: detail.nodes.length,
        节点: detail.nodes.map(clusterWorkerDigest),
      }
    },
  },
  {
    name: 'cluster_slave_history',
    desc: '本机作为从节点的参与记录（只读）：连过哪些主节点、跑了什么计划、本机整机 CPU / 内存 / 网卡峰值；主节点侧看不到这些数据',
    handler: async (args) => {
      const limit = Math.min(200, Math.max(1, optionalNum(args.limit) ?? 20))
      const offset = Math.max(0, optionalNum(args.offset) ?? 0)
      const items = await clusterSlaveHistoryList(limit, offset)
      return {
        条数: items.length,
        记录: items.map(clusterSlaveHistoryDigest),
      }
    },
  },
  {
    name: 'pool_create',
    desc: '新建参数池 / Token 池（需用户确认）',
    danger: true,
    handler: async (args) => {
      const name = str(args.name).trim()
      if (!name) throw new Error('name 不能为空')
      const kind = str(args.kind, 'parameter')
      const columns = Array.isArray(args.columns)
        ? args.columns.map((item) => str(item).trim()).filter(Boolean)
        : []
      const payload = {
        name,
        kind: ['parameter', 'token'].includes(kind) ? kind : 'parameter',
        sensitive: args.sensitive !== false,
        description: str(args.description).trim(),
        columns: columns.length ? columns : undefined,
      }
      const created = await poolCreate(payload)
      return { 已创建: name, 编号: created.id, 列: payload.columns ?? [] }
    },
  },
  {
    name: 'pool_import',
    desc: '向池导入条目（需用户确认）：JSON 数组按列名写入、文本首行与列名一致时按表头、否则按列顺序；未知列忽略',
    danger: true,
    handler: async (args) => {
      const name = str(args.pool).trim()
      const text = str(args.text)
      if (!name) throw new Error('pool 不能为空')
      if (!text.trim()) throw new Error('text 不能为空')
      const poolId = await poolIdByName(name)
      const count = await poolImport(poolId, text)
      return { 池: name, 已导入: count }
    },
  },
  {
    name: 'pool_delete',
    desc: '删除指定池及其全部条目（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const name = str(args.pool).trim()
      if (!name) throw new Error('pool 不能为空')
      const poolId = await poolIdByName(name)
      await poolDelete(poolId)
      return { 已删除: name }
    },
  },
  {
    name: 'pool_bind_plan',
    desc: '把池绑定写入已保存的压测计划（危险操作，需用户确认；只改计划配置，不启动任务；column 可为空取首列、* 全部列自动注入或具体列名）',
    danger: true,
    handler: async (args) => {
      const planId = needNum(args.planId, 'planId')
      const bindings = parsePoolBindings(args.bindings)
      if (!bindings) {
        throw new Error('bindings 不能为空；每项需要 pool，target 仅在 column 不是 "*" 时必填')
      }
      const plan = await planGet(planId)
      const config = (plan.config && typeof plan.config === 'object' ? plan.config : {}) as Record<
        string,
        unknown
      >
      const saved = await planSave({
        id: plan.id,
        projectId: plan.projectId,
        requestId: plan.requestId,
        name: plan.name,
        config: { ...config, poolBindings: bindings },
      })
      return {
        计划: saved.name,
        计划编号: saved.id,
        绑定: bindings.map((item) => {
          const column = item.column === '*' ? '全部列（同名注入）' : item.column || '首列'
          const target = item.target || '自动注入'
          return `${item.pool} → ${column} → ${target}（${item.mode}）`
        }),
      }
    },
  },
  {
    name: 'pool_columns_set',
    desc: '修改池的列定义（写操作，需用户确认）：按新顺序提交列名；列名直接用字符串表示保留同名 / 新增列，重命名用 { from: "旧列名", name: "新列名" }；重命名会迁移旧列数据，删列会丢弃该列数据',
    danger: true,
    handler: async (args) => {
      const name = str(args.pool).trim()
      if (!name) throw new Error('pool 不能为空，先调用 pool_list 确认池名')
      const raw = Array.isArray(args.columns) ? args.columns : []
      if (!raw.length) throw new Error('columns 至少需要 1 列')
      if (raw.length > 24) throw new Error('columns 最多 24 列')
      const poolId = await poolIdByName(name)
      const previous = (await poolGet(poolId, 1)).pool.columns ?? []
      const columns = raw.map((entry) => {
        if (typeof entry === 'string') {
          const column = entry.trim()
          return { from: previous.includes(column) ? column : null, name: column }
        }
        const record = (entry ?? {}) as Record<string, unknown>
        return { from: str(record.from).trim() || null, name: str(record.name).trim() }
      })
      if (columns.some((column) => !column.name)) throw new Error('columns 里的列名不能为空')
      const next = await poolColumnsSet(poolId, columns)
      return {
        池: name,
        原列: previous,
        新列: next,
        说明: '重命名已按列迁移旧数据；被删除的列数据已丢弃；已保存计划引用已删除列时会在预览 / 开跑时报错',
      }
    },
  },
  {
    name: 'pool_item_toggle',
    desc: '启用或停用池内某条条目（写操作，需用户确认；条目编号先用 pool_get 读取）',
    danger: true,
    handler: async (args) => {
      const itemId = needNum(args.itemId, 'itemId')
      const enabled = args.enabled === true
      await poolItemToggle(itemId, enabled)
      return { 条目编号: itemId, 状态: enabled ? '已启用' : '已停用' }
    },
  },
  {
    name: 'pool_health_refresh',
    desc: '重新计算指定池的健康度（写操作，需用户确认；只更新可用 / 冷却 / 失效 / 过期 / 停用计数，不改条目数据）',
    danger: true,
    handler: async (args) => {
      const name = str(args.pool).trim()
      if (!name) throw new Error('pool 不能为空')
      const poolId = await poolIdByName(name)
      const health = await poolHealthRefresh(poolId)
      return {
        池: name,
        总数: health.total,
        可用: health.active,
        冷却: health.cooling,
        失效: health.invalid,
        过期: health.expired,
        停用: health.disabled,
      }
    },
  },
  {
    name: 'env_create',
    desc: '在项目下新建环境（如 dev / test / prod）',
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const name = str(args.name, '新环境').trim() || '新环境'
      const env = await envCreate(projectId, name)
      return { id: env.id, projectId, name: env.name }
    },
  },
  {
    name: 'env_var_save',
    desc: '新增或覆盖环境变量：同 key 覆盖、其他保留，removeKeys 用于删除变量',
    danger: true,
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const envId = needNum(args.envId, 'envId')
      const env = (await envList(projectId)).find((item) => item.id === envId)
      if (!env) throw new Error('所选环境不属于该项目，请先查询项目环境后再试')

      const removeKeys = Array.isArray(args.removeKeys)
        ? args.removeKeys.map((key) => str(key)).filter(Boolean)
        : []
      const merged: EnvVariable[] = env.variables
        .filter((item) => !removeKeys.includes(item.key))
        .map((item) => ({ ...item }))

      const incoming = Array.isArray(args.variables) ? args.variables : []
      for (const entry of incoming) {
        if (!entry || typeof entry !== 'object') continue
        const obj = entry as ToolArgs
        const key = str(obj.key ?? obj.name).trim()
        if (!key) continue
        const value = str(obj.value)
        const isSecret = obj.isSecret === true
        const existing = merged.find((item) => item.key === key)
        if (existing) {
          existing.value = value
          existing.isSecret = isSecret
        } else {
          merged.push({ key, value, isSecret, sortOrder: merged.length })
        }
      }
      merged.forEach((item, index) => {
        item.sortOrder = index
      })

      await envVarSave(envId, merged)
      return {
        环境: env.name,
        变量数: merged.length,
        变量: merged.map((item) => ({
          变量名: item.key,
          值: item.isSecret ? '******（密钥，已隐藏）' : item.value,
          是否密钥: item.isSecret ? '是' : '否',
        })),
      }
    },
  },
  {
    name: 'env_activate',
    desc: '切换项目当前生效的环境',
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const id = needNum(args.id, 'id')
      await envActivate(projectId, id)
      const env = (await envList(projectId)).find((item) => item.id === id)
      const project = (await projectList()).find((item) => item.id === projectId)
      return {
        项目: project?.name ?? '未知项目',
        当前环境: env?.name ?? '未知环境',
      }
    },
  },
  {
    name: 'plan_list',
    desc: '压测计划列表（含关联请求名与本地时间）；省略 projectId 时列出全部项目',
    handler: async (args) => {
      const plans = await planList(optionalNum(args.projectId) ?? null)
      return plans.map((item) => ({
        计划名称: item.name,
        项目: item.projectName || `#${item.projectId}`,
        关联请求: item.requestName || '未关联请求',
        目标地址: item.resolvedUrl || item.urlTemplate || '—',
        环境: item.envName || '未绑定',
        更新时间: fmtTime(item.updatedAt),
      }))
    },
  },
  {
    name: 'plan_get',
    desc: '读取某个压测计划的完整配置（参数、阶段、SLA、关联请求）',
    handler: async (args) => {
      const plan = await planGet(needNum(args.id, 'id'))
      return {
        计划名称: plan.name,
        关联请求: plan.requestId ?? '未关联',
        更新时间: fmtTime(plan.updatedAt),
        配置: plan.config,
      }
    },
  },
  {
    name: 'plan_delete',
    desc: '删除压测计划（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await planDelete(id)
      return `压测计划 #${id} 已删除`
    },
  },
  {
    name: 'plan_templates',
    desc: '内置压测计划模板（只读）：按固定 / 阶梯模式给出并发、时长与阶段，可作为新建计划的起点',
    handler: async () => {
      const templates = await planTemplates()
      return {
        数量: templates.length,
        模板: templates.map((item) => ({
          模板编号: item.id,
          名称: item.name,
          说明: item.description,
          模式: item.mode === 'stages' ? '梯度阶段' : '固定并发',
          并发: item.concurrent ?? null,
          时长秒: item.durationSec ?? null,
          阶段: item.stages ?? [],
          采集模式: item.captureMode ?? 'auto',
        })),
      }
    },
  },
  {
    name: 'plan_duplicate',
    desc: '复制一份压测计划（写操作，需用户确认）：新计划沿用原配置与绑定，名称自动加「副本」',
    danger: true,
    handler: async (args) => {
      const plan = await planDuplicate(needNum(args.id, 'id'))
      return { 新计划编号: plan.id, 新计划名称: plan.name, 来源计划: args.id }
    },
  },
  {
    name: 'plan_export',
    desc: '把压测计划导出为 JSON 文件（写操作，需用户确认；默认剔除敏感信息，includeSensitive 仅限用户明确要求且需二次确认）',
    danger: true,
    handler: async (args) => {
      const ids = Array.isArray(args.planIds)
        ? args.planIds.map((item) => Math.round(Number(item))).filter((item) => item > 0)
        : []
      if (!ids.length) throw new Error('planIds 至少需要 1 项')
      const path = needPath(args.path)
      const includeSensitive = args.includeSensitive === true
      const json = await planExport(ids, includeSensitive)
      const target = path.toLowerCase().endsWith('.json') ? path : `${path}.json`
      await fileWriteText(target, json)
      return `已导出 ${ids.length} 份压测计划到 ${target}${includeSensitive ? '（含敏感字段，请妥善保管）' : '（已剔除敏感信息）'}`
    },
  },
  {
    name: 'plan_save',
    desc: '保存压测计划到项目（固定并发或梯度阶段，可带 SLA）；支持 protocol=auto|http1|http2，autoSaturation=true 需配合至少 4 个递增 stages（仅单机）；多接口合并压测用 requestIds + requestWeights（按顺序对应权重，缺省平均；实际是按权重为每个 VU 每轮抽样，长压测收敛到配置占比），共享同一 Token/参数池；保存后可在「压测」页直接载入执行；poolBindings 每项支持 column：\'*\' 为全部列按列名自动注入，具体列名则把该列注入 target',
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const name = str(args.name).trim()
      if (!name) throw new Error('参数 name 不能为空')
      const requestIds = toRequestIds(args.requestIds)
      const requestId = requestIds.length
        ? requestIds[0]
        : args.requestId === null || args.requestId === undefined
          ? null
          : needNum(args.requestId, 'requestId')
      const requestWeights = toRequestWeights(args.requestWeights, requestIds.length)
      // 多接口计划：存名称 / 方法 / URL 快照，跨机器导入时按 method + URL 重新匹配接口
      const requestSnapshots =
        requestIds.length > 1
          ? await Promise.all(requestIds.map((id) => requestGet(id)))
          : []
      const mode = args.mode === 'stages' ? 'stages' : 'fixed'
      const stages = toStages(args.stages)
      if (mode === 'stages' && !stages.length) throw new Error('梯度模式需要提供 stages 数组')
      const autoSaturation = args.autoSaturation === true
      if (autoSaturation && mode !== 'stages') {
        throw new Error('autoSaturation 仅在 stages 阶梯模式下可用')
      }
      assertAutoSaturationStages(stages, autoSaturation)

      const concurrent = Math.min(100000, Math.max(1, Math.round(optionalNum(args.concurrent) ?? 10)))
      const durationSec = Math.min(86400, Math.max(1, Math.round(optionalNum(args.durationSec) ?? 30)))
      const sla = slaOf(args)
      const poolBindings = parsePoolBindings(args.poolBindings)
      const captureMode =
        args.captureMode === 'capacity' || args.captureMode === 'locate' ? args.captureMode : 'auto'
      const config = {
        settings: {
          mode,
          concurrent,
          durationSec,
          rampUpSec: Math.max(0, Math.round(optionalNum(args.rampUpSec) ?? 0)),
          thinkTimeMs: Math.max(0, Math.round(optionalNum(args.thinkTimeMs) ?? 0)),
          timeoutMs: 30000,
          connectTimeoutMs: 10000,
          followRedirects: true,
          stopOnErrorRate: false,
          stopErrorRate: 5,
          stopMinRequests: 100,
          insecure: false,
          protocol:
            args.protocol === 'http1' || args.protocol === 'http2' ? args.protocol : 'auto',
          autoSaturation,
          targetRps: Math.max(0, Math.round(optionalNum(args.targetRps) ?? 0)),
          captureMode,
          topN: Math.max(0, Math.round(optionalNum(args.topN) ?? 200)),
          slowThresholdMs: Math.max(0, Math.round(optionalNum(args.slowThresholdMs) ?? 0)),
          baselineReportId: optionalNum(args.baselineReportId) ?? null,
          poolBindings: poolBindings ?? [],
          slaEnabled: sla !== null,
          slaP95: sla?.p95Ms ?? 500,
          slaP99: sla?.p99Ms ?? 1000,
          slaErrorRate: sla?.errorRate ?? 1,
          slaMinRps: sla?.minRps ?? 0,
        },
        stages: mode === 'stages' ? stages : [],
        envId: optionalNum(args.envId) ?? null,
        // 单接口 / 多接口模式：载入计划时据此恢复界面选择
        interfaceMode: requestIds.length > 1 ? 'multi' : 'single',
        // 多接口：存 id、名称、方法与 URL 模板，执行时再从请求库读取最新定义
        requests:
          requestIds.length > 1
            ? requestIds.map((id, index) => ({
                requestId: id,
                name: requestSnapshots[index]?.name ?? '',
                method: requestSnapshots[index]?.method ?? 'GET',
                url: requestSnapshots[index]?.url ?? '',
                weight: requestWeights[index] ?? 0,
              }))
            : undefined,
      }

      const saved = await planSave({ projectId, requestId, name, config })
      const shape =
        mode === 'stages'
          ? `${stages.length} 个阶段：${stages.map((item) => `${item.concurrent} 并发 × ${item.durationSec}s`).join(' → ')}`
          : `${concurrent} 并发 × ${durationSec}s`
      const summary = requestIds.length > 1 ? `${requestIds.length} 个接口合并，${shape}` : shape
      const slaText = sla
        ? `，SLA：P95 ≤ ${sla.p95Ms ?? '-'}ms、P99 ≤ ${sla.p99Ms ?? '-'}ms、错误率 ≤ ${sla.errorRate ?? '-'}%`
        : ''
      const poolText =
        requestIds.length > 1 ? '，各接口共享同一 Token / 参数池' : ''
      return `压测计划「${saved.name}」已保存（${summary}${slaText}${poolText}）。到「压测」页选择该项目和接口后，在计划下拉里载入即可执行`
    },
  },
  {
    name: 'stress_start',
    desc: '启动压测：按已保存请求（requestId）或直接给 URL；支持 protocol=auto|http1|http2，autoSaturation=true 需配合至少 4 个递增 stages（仅单机）；多接口合并压测用 requestIds（可选 requestWeights 按顺序配权重，缺省平均；按权重为每个 VU 每轮抽样，整体 KPI 为合并口径），各接口保留自己的 Headers/Params/Body，共享同一 Token/参数池；默认 10 并发 × 30 秒，支持梯度阶段与 SLA；poolBindings 每项支持 column：\'*\' 为全部列按列名自动注入，具体列名则把该列注入 target',
    danger: true,
    handler: async (args) => {
      const requestIds = toRequestIds(args.requestIds)
      const requestWeights = toRequestWeights(args.requestWeights, requestIds.length)
      const requestId = requestIds.length ? requestIds[0] : optionalNum(args.requestId)
      type StressBase = Omit<StressConfig, 'concurrent' | 'durationSec' | 'rampUpSec' | 'thinkTimeMs'>
      let base: StressBase
      let multiRequests: StressRequestDef[] | undefined
      if (requestIds.length > 1) {
        // 多接口：逐个取完整定义，各自保留请求内容，仅共享计划级池绑定
        const details = await Promise.all(requestIds.map((id) => requestGet(id)))
        const empty = details.find((item) => !item.url.trim())
        if (empty) {
          throw new Error(
            `接口「${empty.name || empty.id}」还没有填写 URL，请先到请求编辑器补全`,
          )
        }
        const first = details[0]
        base = {
          requestId: first.id ?? requestIds[0],
          name: str(args.name, `${details.length} 个接口合并压测`),
          method: str(args.method, first.method).toUpperCase(),
          url: first.url,
          headers: first.headers,
          params: first.params,
          bodyType: first.bodyType,
          body: first.body,
          envId: optionalNum(args.envId) ?? null,
        }
        multiRequests = details.map((item, index) => ({
          requestId: item.id ?? requestIds[index],
          name: item.name,
          method: item.method,
          url: item.url,
          headers: item.headers,
          params: item.params,
          bodyType: item.bodyType,
          body: item.body,
          auth: item.auth ?? null,
          weight: requestWeights[index] ?? 0,
        }))
      } else if (requestId) {
        const detail = await requestGet(requestId)
        if (!detail.url.trim()) {
          throw new Error(`接口「${detail.name || requestId}」还没有填写 URL，请先到请求编辑器补全`)
        }
        base = {
          requestId,
          name: str(args.name, detail.name),
          method: str(args.method, detail.method).toUpperCase(),
          url: detail.url,
          headers: detail.headers,
          params: detail.params,
          bodyType: detail.bodyType,
          body: detail.body,
          envId: optionalNum(args.envId) ?? null,
        }
      } else {
        const url = str(args.url).trim()
        if (!url) throw new Error('参数 requestId 和 url 至少提供一个')
        base = {
          requestId: null,
          name: str(args.name, url),
          method: str(args.method, 'GET').toUpperCase(),
          url,
          headers: toItems(args.headers),
          params: toItems(args.params ?? args.query),
          bodyType: bodyTypeOf(args),
          body: bodyText(args.body),
          envId: optionalNum(args.envId) ?? null,
        }
      }

      const stages = toStages(args.stages)
      const autoSaturation = args.autoSaturation === true
      assertAutoSaturationStages(stages, autoSaturation)
      const poolBindings = parsePoolBindings(args.poolBindings)
      const concurrent = stages.length
        ? Math.max(...stages.map((item) => item.concurrent))
        : Math.min(100000, Math.max(1, Math.round(optionalNum(args.concurrent) ?? 10)))
      const durationSec = stages.length
        ? stages.reduce((sum, item) => sum + item.durationSec, 0)
        : Math.min(86400, Math.max(1, Math.round(optionalNum(args.durationSec) ?? 30)))
      const rampUpSec = Math.max(0, Math.round(optionalNum(args.rampUpSec) ?? 0))
      const thinkTimeMs = Math.max(0, Math.round(optionalNum(args.thinkTimeMs) ?? 0))
      const sla = slaOf(args)
      const captureMode =
        args.captureMode === 'capacity' || args.captureMode === 'locate' ? args.captureMode : 'auto'

      await stressStart({
        ...base,
        insecure: false,
        protocol: args.protocol === 'http1' || args.protocol === 'http2' ? args.protocol : 'auto',
        autoSaturation,
        timeoutMs: 30000,
        connectTimeoutMs: 10000,
        followRedirects: true,
        stopErrorRate: null,
        stopMinRequests: null,
        concurrent,
        durationSec,
        rampUpSec,
        thinkTimeMs,
        stages,
        targetRps: optionalNum(args.targetRps) ?? null,
        sla,
        captureMode,
        topN: Math.max(0, Math.round(optionalNum(args.topN) ?? 200)),
        slowThresholdMs: Math.max(0, Math.round(optionalNum(args.slowThresholdMs) ?? 0)),
        baselineReportId: optionalNum(args.baselineReportId) ?? null,
        runGroupId: optionalNum(args.runGroupId) ?? null,
        longRunAck: args.longRunAck === true,
        poolBindings: poolBindings ?? [],
        requests: multiRequests,
      })
      const shape = stages.length
        ? `${stages.length} 个阶段（峰值 ${concurrent} 并发，累计 ${durationSec}s）`
        : `${concurrent} 并发 × ${durationSec}s`
      const targetText = multiRequests
        ? `全部接口（${multiRequests.length} 个，共享同一 Token / 参数池）`
        : `${base.method} ${base.url}`
      return `已启动压测：${base.name}（${targetText}）${shape}${
        rampUpSec ? `，爬坡 ${rampUpSec}s` : ''
      }${sla ? '，已启用 SLA 校验' : ''}；结束后可用 report_list 取最新报告，再用 report_get 查看详情（多接口报告含「按接口汇总」）`
    },
  },
  {
    name: 'stress_stop',
    desc: '停止正在运行的压测（危险操作，需用户确认）',
    danger: true,
    handler: async () => {
      await stressStop()
      return '已发送停止指令，稍后用 report_list 查看已生成的报告'
    },
  },
  {
    name: 'stress_stop_all',
    desc: '停止本机全部运行中的压测任务（危险操作，需用户确认；集群任务需在各主节点分别停止）',
    danger: true,
    handler: async () => {
      const count = await stressStopAll()
      return { 已停止任务数: count, 说明: '只停止本机发起的任务；集群任务需要在主节点停止' }
    },
  },
  /* ---------------- 自动化测试域 ---------------- */
  {
    name: 'test_suite_list',
    desc: '列出自动化测试套件（可按项目 / 关键词 / 标签过滤），返回套件 id、名称、用例数与默认环境',
    handler: async (args) => {
      const projectId = optionalNum(args.projectId)
      const list = await testSuiteList(
        projectId,
        str(args.keyword).trim() || undefined,
        str(args.tag).trim() || undefined,
      )
      return list.map((item) => ({
        id: item.id,
        name: item.name,
        projectId: item.projectId,
        env: item.envName ?? '',
        tags: item.tags ?? '',
        cases: item.caseCount,
      }))
    },
  },
  {
    name: 'test_suite_get',
    desc: '读取测试套件详情：用例顺序、类型、断言、数据集与脚本摘要（完整脚本只回前 600 字）',
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const detail = await testSuiteGet(id)
      return {
        id,
        name: detail.suite.name,
        envId: detail.suite.envId ?? null,
        tags: detail.suite.tags ?? '',
        config: parseJsonText(detail.suite.configJson),
        setupScript: clip(detail.suite.setupScript ?? '', 600),
        teardownScript: clip(detail.suite.teardownScript ?? '', 600),
        datasets: detail.datasets.map((item) => ({
          id: item.id,
          name: item.name,
          format: item.format,
          rows: item.rowCount,
        })),
        cases: detail.cases.map((item) => ({
          id: item.id,
          name: item.name,
          kind: item.kind,
          kindLabel: cnLabel(TEST_CASE_KIND_LABELS, item.kind, ''),
          enabled: item.enabled,
          requestId: item.requestId ?? null,
          datasetId: item.datasetId ?? null,
          dependsOn: item.dependsOn ?? '',
          assertions: parseJsonText(item.assertionsJson),
          stress: item.stressJson ? '已配置压测快照' : undefined,
          preScript: clip(item.preScript ?? '', 200),
          postScript: clip(item.postScript ?? '', 200),
          mainScript: clip(item.mainScript ?? '', 600),
        })),
      }
    },
  },
  {
    name: 'test_suite_create',
    desc: '新建测试套件（可在 config 中写 failFast / maxWorkers / cookieMode / vars 等套件配置）',
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const name = str(args.name).trim()
      if (!name) throw new Error('参数 name 不能为空')
      const id = await testSuiteSave({
        projectId,
        name,
        description: str(args.description) || undefined,
        envId: optionalNum(args.envId),
        tags: testTags(args.tags),
        configJson: jsonField(args.config),
        setupScript: str(args.setupScript) || undefined,
        teardownScript: str(args.teardownScript) || undefined,
      })
      return { id, name, 说明: '套件已创建，继续用 test_case_create 添加用例' }
    },
  },
  {
    name: 'test_suite_update',
    desc: '修改测试套件配置 / 脚本 / 标签（只传需要改的字段）',
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const existing = await testSuiteGet(id)
      const suite = existing.suite
      await testSuiteSave({
        id,
        projectId: suite.projectId,
        name: args.name === undefined ? suite.name : str(args.name).trim(),
        description: args.description === undefined ? suite.description : str(args.description),
        envId: args.envId === undefined ? suite.envId : optionalNum(args.envId),
        tags: args.tags === undefined ? suite.tags : testTags(args.tags),
        pythonPath: suite.pythonPath,
        configJson: args.config === undefined ? suite.configJson : jsonField(args.config),
        setupScript:
          args.setupScript === undefined ? suite.setupScript : str(args.setupScript),
        teardownScript:
          args.teardownScript === undefined ? suite.teardownScript : str(args.teardownScript),
      })
      return { id, name: args.name === undefined ? suite.name : str(args.name).trim(), 说明: '套件已更新' }
    },
  },
  {
    name: 'test_suite_delete',
    desc: '删除测试套件及其用例、数据集与运行记录（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await testSuiteDelete(id)
      return `测试套件 #${id} 已删除`
    },
  },
  {
    name: 'test_case_create',
    desc: '新增测试用例：request（绑定接口 + 断言）、python（mainScript）、stress（内联压测配置 + SLA）',
    handler: async (args) => {
      const suiteId = needNum(args.suiteId, 'suiteId')
      const payload = testCasePayload(args, suiteId)
      const id = await testCaseSave(payload)
      return { id, name: payload.name, 说明: `用例已加入套件 #${suiteId}` }
    },
  },
  {
    name: 'test_case_update',
    desc: '修改测试用例（断言 / 脚本 / 压测配置 / 顺序等；只传需要改的字段）',
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const existing = await testCaseGet(id)
      const payload = testCasePayload(args, existing.suiteId, existing)
      await testCaseSave(payload)
      return { id, name: payload.name, 说明: '用例已更新' }
    },
  },
  {
    name: 'test_case_delete',
    desc: '删除测试用例（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await testCaseDelete(id)
      return `测试用例 #${id} 已删除`
    },
  },
  {
    name: 'test_run_start',
    desc: '启动测试套件运行（先做预检；生产环境需用户确认）。立即返回 runId，用 test_run_get 查询结果',
    danger: true,
    handler: async (args) => {
      const suiteId = needNum(args.suiteId, 'suiteId')
      const envId = optionalNum(args.envId)
      const preflight = await testPreflight(suiteId, envId ?? undefined)
      const errors = preflight.items.filter((item) => item.level === 'error')
      if (errors.length) {
        throw new Error(
          `预检未通过：${errors
            .slice(0, 5)
            .map((item) => `${item.caseName ? item.caseName + '：' : ''}${item.message}`)
            .join('；')}`,
        )
      }
      const runId = await testRunStart(
        suiteId,
        envId ?? undefined,
        {
          failFast: args.failFast === true,
          vars: strMap(args.vars),
          secrets: strMap(args.secrets),
        },
        'ai',
      )
      const warnings = preflight.items
        .filter((item) => item.level === 'warning')
        .slice(0, 5)
        .map((item) => item.message)
      return {
        runId,
        说明: `已启动套件「${preflight.suiteName}」的 ${preflight.enabledCases} 个用例${
          warnings.length ? `；预检提示：${warnings.join('；')}` : ''
        }`,
      }
    },
  },
  {
    name: 'test_run_stop',
    desc: '停止正在运行的测试套件（已完成的用例结果会保留）',
    danger: true,
    handler: async (args) => {
      const runId = needNum(args.runId, 'runId')
      await testRunStop(runId)
      return `已发送停止指令，运行 #${runId} 会保留已完成结果`
    },
  },
  {
    name: 'test_run_get',
    desc: '读取测试运行结果：汇总、失败用例、失败断言与错误；报告生成后用 test_report_export 导出',
    handler: async (args) => {
      const runId = needNum(args.runId, 'runId')
      const detail = await testRunGet(runId)
      const failures = detail.cases.filter((item) => item.status === 'failed' || item.status === 'error')
      return {
        id: detail.run.id,
        status: cnLabel(TEST_RUN_STATUS_LABELS, detail.run.status, '未知'),
        env: detail.run.envName ?? '',
        trigger: cnLabel(TEST_TRIGGER_LABELS, detail.run.trigger, '未知'),
        durationMs: detail.run.durationMs,
        total: detail.run.total,
        passed: detail.run.passed,
        failed: detail.run.failed,
        skipped: detail.run.skipped,
        errored: detail.run.errored,
        failures: failures.slice(0, 20).map((item) => ({
          name: item.name,
          kind: item.kind,
          kindLabel: cnLabel(TEST_CASE_KIND_LABELS, item.kind, ''),
          status: cnLabel(TEST_RUN_STATUS_LABELS, item.status, '未知'),
          error: item.error ?? '',
          assertions: detail.assertions
            .filter((a) => a.runCaseId === item.id && !a.passed)
            .map((a) => `${a.name}：${a.message ?? ''}`),
        })),
        omittedFailures: Math.max(0, failures.length - 20),
      }
    },
  },
  {
    name: 'test_report_export',
    desc: '为一次测试运行生成并导出报告（html / json / junit / summary）',
    handler: async (args) => {
      const runId = needNum(args.runId, 'runId')
      const formats = Array.isArray(args.formats) ? args.formats.map((item) => str(item)) : undefined
      const report = await testReportGenerate(runId, formats)
      return { runId, dir: report.dir, files: report.files }
    },
  },
  {
    name: 'test_dataset_list',
    desc: '列出测试套件的数据集（只返回元信息，不返回 content 全文）',
    handler: async (args) => {
      const datasets = await testDatasetList(needNum(args.suiteId, 'suiteId'))
      return summarizeList(
        datasets.map((item) => ({
          id: item.id,
          名称: item.name,
          格式: item.format,
          行数: item.rowCount,
          路径: item.path ?? '',
          sha256: item.sha256 ?? '',
          创建时间: fmtTime(item.createdAt),
        })),
      )
    },
  },
  {
    name: 'test_dataset_get',
    desc: '读取数据集详情与内容预览（content 最多返回 6000 字符）',
    handler: async (args) => {
      const dataset = await testDatasetGet(needNum(args.id, 'id'))
      const content = dataset.content ?? ''
      return {
        summary: `${dataset.name}（${dataset.format.toUpperCase()}，${dataset.rowCount} 行）`,
        id: dataset.id,
        suiteId: dataset.suiteId,
        name: dataset.name,
        format: dataset.format,
        rowCount: dataset.rowCount,
        path: dataset.path ?? '',
        sha256: dataset.sha256 ?? '',
        content: clip(content, 6000),
        contentChars: content.length,
        truncated: content.length > 6000,
      }
    },
  },
  {
    name: 'test_dataset_save',
    desc: '新建或修改数据集（json / csv；提供 path 或 content 之一，需用户确认）',
    handler: async (args) => {
      const id = optionalNum(args.id)
      let suiteId = optionalNum(args.suiteId)
      let name = str(args.name).trim()
      let format = str(args.format).trim().toLowerCase()
      if (id !== undefined) {
        const existing = await testDatasetGet(id)
        suiteId = suiteId ?? existing.suiteId
        name = name || existing.name
        format = format || existing.format
      }
      if (suiteId === undefined) throw new Error('新建数据集需要参数 suiteId')
      if (!name) throw new Error('参数 name 不能为空')
      if (format !== 'json' && format !== 'csv') {
        throw new Error('参数 format 必须是 json / csv 之一')
      }
      const path = str(args.path).trim() || undefined
      const content = args.content === undefined ? undefined : str(args.content)
      if (!path && content === undefined) {
        throw new Error('参数 path 和 content 至少提供一个')
      }
      const payload: TestDatasetPayload = {
        id,
        suiteId,
        name,
        format,
        path,
        content,
      }
      const savedId = await testDatasetSave(payload)
      return { id: savedId, name, 说明: id === undefined ? '数据集已创建' : '数据集已更新' }
    },
  },
  {
    name: 'test_dataset_delete',
    desc: '删除测试数据集（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await testDatasetDelete(id)
      return `数据集 #${id} 已删除`
    },
  },
  {
    name: 'test_suite_import',
    desc: '从套件包（*.astromantest.json）导入测试套件（可能覆盖同名套件，需用户确认）',
    danger: true,
    handler: async (args) => {
      const path = needPath(args.path)
      const projectId = optionalNum(args.projectId)
      const onConflict = str(args.onConflict, 'rename').trim() || 'rename'
      if (!['skip', 'overwrite', 'rename'].includes(onConflict)) {
        throw new Error('参数 onConflict 必须是 skip / overwrite / rename 之一')
      }
      const id = await testSuiteImport(path, projectId, onConflict)
      const detail = await testSuiteGet(id).catch(() => null)
      return {
        id,
        name: detail?.suite.name ?? `套件 #${id}`,
        说明: `已从 ${path} 导入测试套件（冲突策略：${onConflict}）`,
      }
    },
  },
  {
    name: 'test_suite_export',
    desc: '把测试套件导出为套件包（*.astromantest.json，会写入用户给出的路径）',
    danger: true,
    handler: async (args) => {
      const suiteId = needNum(args.suiteId, 'suiteId')
      const path = needPath(args.path)
      const saved = await testSuiteExport(suiteId, path)
      return { summary: `已导出测试套件 #${suiteId} 到 ${saved || path}`, path: saved || path }
    },
  },
  {
    name: 'test_run_list',
    desc: '分页列出测试运行记录（可按套件过滤；返回 total 总条数，items 最多前 50 条）',
    handler: async (args) => {
      const suiteId = optionalNum(args.suiteId)
      const page = Math.max(1, Math.round(optionalNum(args.page) ?? 1))
      const size = Math.min(100, Math.max(1, Math.round(optionalNum(args.size) ?? 20)))
      const runs = await testRunList(suiteId, page, size)
      // 后端只返回当前页，没有全局 total；不要把它伪装成总数
      return {
        summary: `第 ${page} 页，返回 ${runs.length} 条${
          runs.length >= size ? '（可能还有更多，可翻下一页）' : ''
        }`,
        page,
        size,
        本页条数: runs.length,
        items: runs.map((item) => ({
          id: item.id,
          套件: item.suiteId,
          环境: item.envName ?? '',
          触发方式: cnLabel(TEST_TRIGGER_LABELS, item.trigger, '未知'),
          状态: cnLabel(TEST_RUN_STATUS_LABELS, item.status, '未知'),
          总数: item.total,
          通过: item.passed,
          失败: item.failed,
          跳过: item.skipped,
          错误: item.errored,
          耗时毫秒: item.durationMs,
          开始时间: item.startedAt ? fmtTime(item.startedAt) : '',
        })),
      }
    },
  },
  {
    name: 'test_artifact_list',
    desc: '列出一次测试运行产生的附件（日志 / 截图 / 导出文件），含文件是否存在与大小',
    handler: async (args) => {
      const artifacts = await testArtifactList(needNum(args.runId, 'runId'))
      return summarizeList(
        artifacts.map((item) => ({
          id: item.id,
          类型: item.kind,
          名称: item.name,
          路径: item.path,
          相对路径: item.relativePath ?? '',
          大小: fmtBytes(item.sizeBytes),
          文件存在: item.exists ? '是' : '否',
        })),
      )
    },
  },
  {
    name: 'test_artifact_export',
    desc: '把测试运行附件复制到用户指定路径（需用户确认）',
    danger: true,
    handler: async (args) => {
      const artifactId = needNum(args.artifactId, 'artifactId')
      const path = needPath(args.path)
      await testArtifactExport(artifactId, path)
      return { summary: `已导出附件 #${artifactId} 到 ${path}`, path }
    },
  },
  {
    name: 'test_preflight',
    desc: '运行前预检：检查环境、引用、脚本、数据集与压测配置，给出 errors / warnings 与是否可运行',
    handler: async (args) => {
      const report = await testPreflight(
        needNum(args.suiteId, 'suiteId'),
        optionalNum(args.envId),
      )
      const levelLabel: Record<string, string> = {
        error: '错误',
        warning: '警告',
        info: '提示',
      }
      return {
        summary: `预检${report.runnable ? '通过' : '未通过'}：错误 ${report.errors}，警告 ${report.warnings}`,
        suiteId: report.suiteId,
        suiteName: report.suiteName,
        envName: report.envName ?? '',
        可运行: report.runnable ? '是' : '否',
        用例总数: report.totalCases,
        启用用例: report.enabledCases,
        错误数: report.errors,
        警告数: report.warnings,
        items: report.items.slice(0, 30).map((item) => ({
          级别: levelLabel[item.level] ?? item.level,
          代码: item.code,
          用例: item.caseName ?? '',
          说明: item.message,
          建议: item.hint ?? '',
        })),
        omittedItems: Math.max(0, report.items.length - 30),
      }
    },
  },
  {
    name: 'run_batch',
    desc: '按顺序批量执行已保存请求（最多 50 个 × 20 轮），每个请求完整走环境 / 前置 / 后置脚本与断言，返回状态码、耗时与断言结果',
    danger: true,
    handler: async (args, ctx) => {
      const rawIds = Array.isArray(args.requestIds) ? args.requestIds : []
      const requestIds = rawIds.map((item) => needNum(item, 'requestIds')).slice(0, 50)
      if (!requestIds.length) throw new Error('参数 requestIds 不能为空')
      const rounds = Math.min(20, Math.max(1, Math.round(optionalNum(args.rounds) ?? 1)))
      const envId = optionalNum(args.envId) ?? null
      const stopOnError = args.stopOnError === true
      const timeoutMs = Math.round(optionalNum(args.timeoutMs) ?? 30000)

      const details: HttpRequestDetail[] = []
      for (const id of requestIds) details.push(await requestGet(id))

      // 与界面批量执行一致：本轮开始前清空脚本运行时变量，避免上一轮残留
      clearRuntimeVars()

      let total = 0
      let okCount = 0
      let failCount = 0
      const lines: string[] = []
      let aborted = false

      for (let round = 1; round <= rounds && !aborted; round += 1) {
        for (const detail of details) {
          // AI-02：停止后不再产生新请求
          if (ctx?.isCancelled?.()) {
            aborted = true
            lines.push('用户已停止，后续请求未发送')
            break
          }
          total += 1
          const label = `${detail.name} ${detail.method} ${detail.url}`
          try {
            const outcome = await runDetailWithScripts(detail, {
              envId,
              timeoutMs,
              cookieEnabled: true,
              requestKey: ctx?.requestKey ?? null,
            })
            const failedAssertions = outcome.assertions.filter((item) => !item.passed).length
            const good =
              outcome.result.status >= 200 &&
              outcome.result.status < 400 &&
              failedAssertions === 0 &&
              !outcome.scriptError
            if (good) okCount += 1
            else failCount += 1
            const extra = [
              outcome.result.error ? ` ${outcome.result.error}` : '',
              outcome.assertions.length
                ? ` 断言 ${outcome.assertions.length - failedAssertions}/${outcome.assertions.length}`
                : '',
              outcome.scriptError ? ` ${outcome.scriptError}` : '',
            ].join('')
            lines.push(`第 ${round} 轮 · ${label} → ${outcome.result.status} (${outcome.result.durationMs}ms)${extra}`)
            if (!good && stopOnError) {
              aborted = true
              lines.push('已按 stopOnError 中止后续请求')
              break
            }
          } catch (error) {
            failCount += 1
            lines.push(`第 ${round} 轮 · ${label} → 失败：${String(error)}`)
            if (stopOnError) {
              aborted = true
              lines.push('已按 stopOnError 中止后续请求')
              break
            }
          }
        }
      }

      // 50 × 20 最多 1000 条，全量回灌会挤掉上下文，只保留末尾 300 条明细
      const shown = lines.slice(-300)
      const omitted = lines.length - shown.length
      return [
        `批量执行完成：${requestIds.length} 个请求 × ${rounds} 轮 = ${total} 次，成功 ${okCount}，失败 ${failCount}`,
        ...(omitted > 0 ? [`（较早的 ${omitted} 条明细已省略）`] : []),
        ...shown,
      ].join('\n')
    },
  },
  /* ---------------- 抓包 / 流量 ---------------- */
  {
    name: 'capture_status',
    desc: '读取抓包状态：是否录制、端口、监听地址、已抓流量数、CA 证书与系统代理状态',
    handler: async () => captureStatusDigest(await captureStatus()),
  },
  {
    name: 'capture_flow_list',
    desc: '列出已抓到的流量（可按方法 / 域名 / 状态码 / 关键字过滤；可用 offset 翻页）',
    handler: async (args) => {
      const { limit, offset } = pageWindow(args)
      const method = str(args.method).trim().toUpperCase()
      const host = str(args.host).trim().toLowerCase()
      const status = optionalNum(args.status)
      const keyword = str(args.keyword).trim().toLowerCase()
      const flows = await captureFlows(5000)
      const hits = flows.filter((flow) => {
        if (method && flow.method.toUpperCase() !== method) return false
        if (host && !flow.host.toLowerCase().includes(host)) return false
        if (status !== undefined && flow.status !== status) return false
        if (keyword) {
          const haystack = `${flow.method} ${flow.scheme}://${flow.host}${flow.path} ${flow.contentType} ${flow.error ?? ''}`.toLowerCase()
          if (!haystack.includes(keyword)) return false
        }
        return true
      })
      const rows = captureFlowRows(hits.slice(offset, offset + limit))
      return pageEnvelope(hits.length, rows, args)
    },
  },
  {
    name: 'capture_flow_get',
    desc: '读取单条抓包流量的完整请求 / 响应：头、Body（文本最多 6000 字符）、耗时与错误',
    handler: async (args) => {
      const detail = await captureFlowDetail(needNum(args.id, 'id'))
      const headerRows = (list: CaptureHeader[]) =>
        list.slice(0, 100).map((item) => `${item.name}: ${item.value}`)
      return {
        summary: `${detail.method} ${statusLabel(detail.status ?? 0)} ${detail.scheme}://${detail.host}${detail.path}`,
        id: detail.id,
        时间: fmtTime(detail.startedAt),
        方法: detail.method,
        状态码: detail.status ?? '无响应',
        地址: `${detail.scheme}://${detail.host}${detail.path}`,
        耗时毫秒: detail.durationMs,
        客户端: detail.clientAddr || '—',
        错误: detail.error ?? '',
        请求头: headerRows(detail.requestHeaders),
        响应头: headerRows(detail.responseHeaders),
        请求体: captureBodyDigest(detail.requestBody),
        响应体: captureBodyDigest(detail.responseBody),
      }
    },
  },
  {
    name: 'capture_start',
    desc: '启动本地抓包代理（会开始真实监听；需用户确认）。端口默认沿用当前配置',
    handler: async (args) => {
      const options: CaptureStartOptions = {}
      const port = optionalNum(args.port)
      if (port !== undefined) options.port = port
      if (str(args.bindAddr).trim()) options.bindAddr = str(args.bindAddr).trim()
      if (Array.isArray(args.sslHosts)) options.sslHosts = args.sslHosts.map((item) => str(item)).filter(Boolean)
      if (Array.isArray(args.ignorePatterns)) {
        options.ignorePatterns = args.ignorePatterns.map((item) => str(item)).filter(Boolean)
      }
      if (args.captureStatic !== undefined) options.captureStatic = args.captureStatic === true
      if (args.upstreamProxy !== undefined) {
        options.upstreamProxy = str(args.upstreamProxy).trim() || null
      }
      return captureStatusDigest(await captureStart(options))
    },
  },
  {
    name: 'capture_stop',
    desc: '停止抓包代理（已抓到的流量会保留，不会清空）',
    handler: async () => captureStatusDigest(await captureStop()),
  },
  {
    name: 'capture_auto_get',
    desc: '读取自动捕获状态（只读，v1.1.6）：是否开启、作用范围（仅模型接口 / 全部流量）、是否已接管系统代理、PAC 地址、端口、上游代理与证书状态',
    handler: async () => {
      const auto = await captureAutoGet()
      return {
        开关: auto.enabled ? '开启' : '关闭',
        范围: auto.scope === 'all' ? '全部流量' : '仅模型接口域名',
        运行中: auto.running ? '是' : '否',
        已接管系统代理: auto.takeover ? '是' : '否',
        PAC地址: auto.pacUrl || '无',
        端口: auto.port,
        根证书已安装: auto.caInstalled ? '是' : '否',
        上游代理: auto.upstreamProxy || '无（直连）',
        说明: '自动捕获只把模型接口域名指向本机代理，其他流量直连；上游代理存在时出口仍走用户原代理',
      }
    },
  },
  {
    name: 'capture_auto_set',
    desc: '开启 / 关闭自动捕获（写操作，需用户确认）：开启会在启动后接管系统代理，scope=llm 只代理模型接口域名，scope=all 全部流量走代理',
    danger: true,
    handler: async (args) => {
      const enabled = args.enabled === true
      const scope = args.scope === undefined ? undefined : str(args.scope).trim()
      const auto = await captureAutoSet(enabled, scope as 'llm' | 'all' | undefined)
      return {
        已设置: enabled ? '开启自动捕获' : '关闭自动捕获',
        范围: auto.scope === 'all' ? '全部流量' : '仅模型接口域名',
        运行中: auto.running ? '是' : '否',
        已接管系统代理: auto.takeover ? '是' : '否',
        PAC地址: auto.pacUrl || '无',
        端口: auto.port,
        说明: enabled
          ? '如需恢复系统网络设置，关闭自动捕获或停止录制；异常退出时 PAC 末尾的 DIRECT 会兜底直连'
          : '已关闭自动捕获；已手动启动的抓包仍可继续，需要时用 capture_stop 停止',
      }
    },
  },
  {
    name: 'capture_repeat',
    desc: '重发一条抓包流量，可临时改方法 / URL / 请求头 / Body；录制中会生成一条新流量',
    danger: true,
    handler: async (args) => {
      const payload: CaptureRepeatPayload = { id: needNum(args.id, 'id') }
      if (args.method !== undefined) payload.method = str(args.method).toUpperCase()
      if (args.url !== undefined) payload.url = str(args.url).trim()
      const headers = toCaptureHeaders(args.headers)
      if (headers) payload.headers = headers
      if (args.body !== undefined) payload.body = str(args.body)
      const result = await captureRepeat(payload)
      return {
        ...result,
        summary: `重发完成：${statusLabel(result.status)}，耗时 ${result.durationMs} 毫秒${
          result.recorded ? '，已录制为新流量' : ''
        }`,
      }
    },
    format: formatCaptureRepeat,
  },
  {
    name: 'capture_export',
    desc: '把抓到的流量导出为 HAR 或 ZIP（ZIP 内含按域名分组的请求 / 响应明细，用户可直接打开查看）',
    danger: true,
    handler: async (args) => {
      const path = needPath(args.path)
      const explicit = str(args.format).trim().toLowerCase()
      const format = explicit || (path.toLowerCase().endsWith('.har') ? 'har' : 'zip')
      if (format !== 'har' && format !== 'zip') {
        throw new Error('参数 format 必须是 har / zip 之一')
      }
      const ids = Array.isArray(args.ids)
        ? args.ids.map((item) => needNum(item, 'ids')).filter((item) => item > 0)
        : undefined
      if (format === 'har') await captureExportHar(path, ids)
      else await captureExportZip(path, ids)
      return {
        summary: `已导出${ids?.length ? ` ${ids.length} 条` : '全部'}流量（${format.toUpperCase()}）到 ${path}`,
        path,
        format,
      }
    },
  },
  {
    name: 'project_import',
    desc: '从 AstroMan 项目导出文件（.astroman.json）导入项目（可能覆盖同名项目，需用户确认）',
    danger: true,
    handler: async (args) => {
      const project = await projectImport(needPath(args.path))
      return { id: project.id, name: project.name, description: project.description }
    },
  },
  {
    name: 'project_export',
    desc: '把项目导出为 .astroman.json 文件（会写入用户给出的路径）',
    danger: true,
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const path = needPath(args.path)
      const project = (await projectList()).find((item) => item.id === projectId)
      await projectExport(projectId, path)
      return `已导出项目「${project?.name ?? '未知项目'}」到 ${path}`
    },
  },
  {
    name: 'api_import',
    desc: '导入 Postman Collection v2 / Apifox / HAR 文件（projectId 为空则新建项目）',
    handler: async (args) => {
      const project = await apiImport(needPath(args.path), optionalNum(args.projectId) ?? null)
      return { id: project.id, name: project.name }
    },
  },
  {
    name: 'openapi_import',
    desc: '导入 OpenAPI 3 / Swagger 文件（projectId 为空则新建项目）',
    handler: async (args) => {
      const project = await openapiImport(needPath(args.path), optionalNum(args.projectId) ?? null)
      return { id: project.id, name: project.name }
    },
  },
  {
    name: 'openapi_export',
    desc: '把项目导出为 OpenAPI 3 JSON（会写入用户给出的路径）',
    danger: true,
    handler: async (args) => {
      const projectId = needNum(args.projectId, 'projectId')
      const path = needPath(args.path)
      const project = (await projectList()).find((item) => item.id === projectId)
      await openapiExport(projectId, path)
      return `已导出项目「${project?.name ?? '未知项目'}」的 OpenAPI 文档到 ${path}`
    },
  },
  {
    name: 'report_export',
    desc: '把压测报告导出为 HTML（format=html 现代版 / classic 经典版），会写入用户给出的路径，必要时自动补 .html 后缀',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const path = needPath(args.path)
      const classic = args.format === 'classic'
      const detail = await reportGet(id)
      // HTML 报告只用到首屏明细兜底目标地址与 Top10 慢请求，避免把几万条明细拉进内存
      const pageSize = (detail.slowRequests?.length ?? 0) > 0 ? 200 : 2000
      const page = await reportRequests(id, 1, pageSize, null).catch(() => null)
      const html = classic
        ? (await import('./reportClassic')).buildClassicReportHtml(detail, page?.items ?? [])
        : (await import('./reportExport')).buildReportHtml(detail, page?.items ?? [])
      const target = path.toLowerCase().endsWith('.html') ? path : `${path}.html`
      await reportWriteFile(target, Array.from(new TextEncoder().encode(html)))
      return `已导出报告「${detail.report.planName}」为${classic ? '经典版' : 'HTML'}：${target}`
    },
  },
  {
    name: 'report_export_xlsx',
    desc: '把压测报告导出为 Excel（写操作，需用户确认）：概览、指标、状态码、阶段、按接口汇总等汇总工作表；请求明细与逐秒采样由后端流式追加，必要时自动补 .xlsx 后缀',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const path = needPath(args.path)
      const detail = await reportGet(id)
      // 只为兜底目标地址取一条明细，避免把全量请求拉进内存
      const page = await reportRequests(id, 1, 1, null).catch(() => null)
      const { buildReportSheets } = await import('./reportExport')
      const sheets = buildReportSheets(detail, page?.items ?? [], {
        includeRequestRows: false,
        includeSampleRows: false,
      })
      const payload = sheets.map((sheet) => ({
        name: sheet.name,
        rows: sheet.rows.map((row) => row.map((cell) => (cell === undefined ? null : cell))),
      }))
      const target = path.toLowerCase().endsWith('.xlsx') ? path : `${path}.xlsx`
      await reportExportXlsx(id, target, payload)
      return `已导出报告「${detail.report.planName}」为 Excel：${target}`
    },
  },
  {
    name: 'report_node_series',
    desc: '按节点读取压测报告曲线（只读，v1.1.6）：可传多个报告编号与节点名做横向对比，返回每个节点的逐秒 QPS / 并发 / P95 / 错误数（已抽稀）',
    handler: async (args) => {
      const ids = Array.isArray(args.reportIds)
        ? args.reportIds
            .map((item) => Math.round(Number(item)))
            .filter((item) => item > 0)
            .slice(0, 20)
        : []
      const node = str(args.node).trim() || undefined
      const series = await reportNodeSeries(ids.length ? ids : undefined, node)
      if (!series.length) {
        return { 数量: 0, 说明: '没有匹配的节点曲线；单机旧报告或未上报采样的节点没有该数据' }
      }
      return {
        数量: series.length,
        曲线: series.map((item) => {
          const points = item.points ?? []
          return {
            报告编号: item.reportId,
            节点: item.node,
            角色: item.role,
            采样数: points.length,
            峰值QPS: points.length
              ? Number(Math.max(...points.map((point) => point.qps)).toFixed(1))
              : 0,
            均值QPS: points.length
              ? Number((points.reduce((sum, point) => sum + point.qps, 0) / points.length).toFixed(1))
              : 0,
            峰值并发: points.length ? Math.max(...points.map((point) => point.concurrent)) : 0,
            曲线: downsample(
              points.map((point) => ({
                秒: point.sec,
                QPS: Number(point.qps.toFixed(1)),
                并发: point.concurrent,
                P95: Math.round(point.p95),
                错误数: point.errors,
              })),
              120,
            ),
          }
        }),
      }
    },
  },
  {
    name: 'workspace_stats',
    desc: '工作台总览：项目 / 接口 / 环境 / 记录 / 报告数量与压测成功率（已转中文标签）',
    handler: async () => workspaceDigest(await workspaceStats()),
  },
  {
    name: 'dashboard_metrics',
    desc: '数据大屏指标：趋势、状态码、方法、耗时、热门接口、活跃项目（已转中文标签与可读单位）',
    handler: async () => dashboardDigest(await dashboardMetrics()),
  },
  {
    name: 'system_snapshot',
    desc: '读取当前电脑资源概览（CPU / 内存 / 磁盘 / 网络 / GPU / 电池）；只在用户问「电脑为什么卡 / 现在占用多少」时调用一次',
    handler: async () => {
      const snap = await winstatsSnapshot()
      return {
        时间: fmtTime(snap.timestamp),
        系统: `${snap.system.name} ${snap.system.osVersion}`,
        主机名: snap.system.hostName,
        运行时长: `${Math.floor(snap.system.uptimeSec / 3600)} 小时`,
        逻辑核心: snap.system.logicalCores,
        CPU型号: snap.cpu.brand,
        CPU使用率: `${snap.cpu.total.toFixed(1)}%`,
        内存: `${fmtBytes(snap.memory.used)} / ${fmtBytes(snap.memory.total)}（${snap.memory.percent.toFixed(1)}%）`,
        交换分区: snap.swap
          ? `${fmtBytes(snap.swap.used)} / ${fmtBytes(snap.swap.total)}（${snap.swap.percent.toFixed(1)}%）`
          : '无',
        磁盘: snap.disks.map((disk) => ({
          挂载: disk.mount,
          文件系统: disk.fileSystem,
          总量: fmtBytes(disk.total),
          可用: fmtBytes(disk.available),
          使用率: `${disk.percent.toFixed(1)}%`,
          读: `${fmtBytes(disk.readPerSec)}/s`,
          写: `${fmtBytes(disk.writePerSec)}/s`,
        })),
        网络: snap.networks.map((net) => ({
          网卡: net.name,
          接收: `${fmtBytes(net.receivedPerSec)}/s`,
          发送: `${fmtBytes(net.transmittedPerSec)}/s`,
          地址: net.ipv4.join(', ') || net.ipv6.join(', '),
        })),
        GPU: snap.gpus.map((gpu) => ({ 型号: gpu.name, 使用率: `${gpu.usage.toFixed(1)}%` })),
        电池: snap.battery
          ? `${snap.battery.percent.toFixed(0)}%，${snap.battery.onAc ? '已接电源' : '电池供电'}`
          : '无',
      }
    },
  },
  {
    name: 'system_process_list',
    desc: '按 CPU 或内存列出当前占用最高的进程；可按进程名关键字过滤；只读，不会结束进程',
    handler: async (args) => {
      const limit = Math.min(50, Math.max(1, Math.round(optionalNum(args.limit) ?? 15)))
      const byMemory = args.byMemory === true
      const keyword = str(args.keyword).trim().toLowerCase()
      const list = await winstatsProcesses(limit, byMemory)
      const filtered = keyword
        ? list.filter((item) => item.name.toLowerCase().includes(keyword))
        : list
      const rows = filtered.map((item) => ({
        PID: item.pid,
        进程: item.name,
        'CPU%': Number(item.cpu.toFixed(1)),
        内存: fmtBytes(item.memory),
        内存占比: `${item.memoryPercent.toFixed(1)}%`,
      }))
      return {
        ...summarizeList(rows),
        排序: byMemory ? '按内存占用' : '按 CPU 占用',
        说明: '只读取占用最高的前若干进程，不会结束任何进程',
      }
    },
  },
  {
    name: 'app_info',
    desc: '读取 AstroMan 版本、数据目录与数据库路径；排障或回答「数据存在哪」时使用',
    handler: async () => {
      const info = await appInfo()
      return {
        版本: info.version,
        数据目录: info.dataDir,
        数据库: info.dbPath,
      }
    },
  },
  {
    name: 'token_usage_summary',
    desc: '本机 AI 客户端 Token 用量汇总（只读，v1.1.6）：扫描 WorkBuddy / Codex / Claude / CC Switch 代理 / 抓包观测日志，按时间窗口汇总 token、请求数、费用，并按来源 / 模型 / 工作空间 / 天给出 TopN；不做估算，浏览器网页版与手机调用无法统计',
    handler: async (args) => tokenUsageDigest(args),
  },
  {
    name: 'token_usage_clients',
    desc: 'Token 看板数据源体检（只读）：逐个客户端返回已接入 / 无调用 / 读不到 / 未安装、可解析日志来源、路径数、请求数、token 与本地数据体积',
    handler: async () => {
      const clients = await tokenUsageClients()
      const statusText: Record<string, string> = {
        covered: '已接入',
        idle: '已接入但无调用',
        blind: '读不到（无可用用量日志）',
        absent: '未安装',
      }
      return {
        数量: clients.length,
        客户端: clients.map((item) => ({
          名称: item.name,
          类型: item.kind,
          状态: statusText[item.status] ?? item.status,
          来源: item.source ? TOKEN_SOURCE_LABEL[item.source] ?? item.source : '无',
          路径数: item.paths.length,
          请求数: item.requests,
          token: item.tokens,
          本地体积MB: item.dataMB === null ? '未知' : item.dataMB,
          说明: item.detail,
        })),
        说明: '只读本机日志；浏览器网页版、第三方中转与手机调用不在本机，天然无法统计',
      }
    },
  },
  {
    name: 'notes_counts',
    desc: '读取记事本计数：待办、今日到期、逾期、已完成；回答「我还有多少事」',
    handler: async () => {
      const counts = await notesCounts()
      return {
        待办: counts.open,
        今日到期: counts.dueToday,
        已逾期: counts.overdue,
        已完成: counts.done,
      }
    },
  },
  {
    name: 'notes_tags',
    desc: '列出现有记事本标签及各自条目数，便于按标签筛选',
    handler: async () => summarizeList(await notesTags()),
  },
  {
    name: 'notes_snooze',
    desc: '把某个待办 / 笔记的提醒延后 N 分钟（需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const minutes = Math.min(10_080, Math.max(1, Math.round(needNum(args.minutes, 'minutes'))))
      const note = await notesSnooze(id, minutes)
      return {
        id: note.id,
        标题: note.title,
        延后到: note.snoozeUntil ? fmtTime(note.snoozeUntil) : `${minutes} 分钟后`,
        summary: `已延后「${note.title}」${minutes} 分钟`,
      }
    },
  },
  /* ---------------- 阶段四：业务工具补齐 ---------------- */
  {
    name: 'env_delete',
    desc: '删除某个环境及其变量（危险操作，需用户确认）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await envDelete(id)
      return { deleted: id }
    },
  },
  {
    name: 'env_script_save',
    desc: '写入 / 清空某个环境的环境脚本（每次发请求前执行，可用 vars.set 生成运行时变量）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      if (args.script === undefined) throw new Error('参数 script 不能为空；清空脚本请传空字符串')
      const script = str(args.script)
      await envScriptSave(id, script)
      return { id, 脚本长度: script.length }
    },
  },
  {
    name: 'report_delete',
    desc: '删除某份压测报告（危险操作，需用户确认，无法撤销）',
    danger: true,
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      await reportDelete(id)
      return { deleted: id }
    },
  },
  {
    name: 'report_requests',
    desc: '分页读取压测报告里的单请求记录（状态码、耗时、是否成功、错误原因）；total 为真实总数',
    handler: async (args) => {
      const id = needNum(args.id, 'id')
      const page = Math.max(1, Math.round(optionalNum(args.page) ?? 1))
      const pageSize = Math.min(200, Math.max(1, Math.round(optionalNum(args.pageSize) ?? 50)))
      const success =
        typeof args.success === 'boolean' ? (args.success as boolean) : null
      const data: ReportRequestsPage = await reportRequests(id, page, pageSize, success)
      const rows = (data.items ?? []).map((item: ReportRequestRecord) => ({
        状态码: item.status,
        是否成功: item.success ? '成功' : '失败',
        耗时毫秒: item.latencyMs,
        首字节毫秒: item.ttfbMs,
        响应字节: item.bytes,
        请求方法: item.method,
        地址: item.url,
        错误类型: item.errorType ? cnLabel(ERROR_TYPE_LABELS, item.errorType) : '',
        错误信息: item.errorMessage ?? '',
        时间: fmtTime(item.timeMs),
      }))
      return {
        total: data.total,
        shown: rows.length,
        truncated: data.total > rows.length,
        页码: page,
        每页条数: pageSize,
        items: rows,
      }
    },
  },
  {
    name: 'history_stats',
    desc: '请求历史总览：历史条数、单接口运行记录数、最早 / 最近记录时间',
    handler: async () => {
      const stats: HistoryStats = await historyStats()
      return {
        历史记录数: stats.total,
        单接口运行记录数: stats.runsTotal,
        最早记录: fmtTime(stats.oldestAt),
        最近记录: fmtTime(stats.newestAt),
      }
    },
  },
  {
    name: 'run_list',
    desc: '读取某个已保存请求的运行记录摘要（状态码、耗时、响应片段）；按时间倒序，可用 offset 翻页；需先拿到 requestId',
    handler: async (args) => {
      const requestId = needNum(args.requestId, 'requestId')
      const limit = Math.min(200, Math.max(1, Math.round(optionalNum(args.limit) ?? 50)))
      const offset = Math.min(199, Math.max(0, Math.round(optionalNum(args.offset) ?? 0)))
      // 后端一次最多返回 200 条；先取到 offset+limit，再在本地切出当前页
      const all: RequestRunSummary[] = await runList(requestId, Math.min(200, offset + limit))
      const runs = all.slice(offset, offset + limit)
      const rows = runs.map((run) => ({
        id: run.id,
        状态码: run.responseStatus,
        耗时毫秒: run.durationMs,
        响应大小: run.responseBodySize || run.sizeBytes,
        请求大小: run.requestBodySize,
        错误: run.error ?? '',
        时间: fmtTime(run.createdAt),
        请求方法: run.method,
        地址: run.url,
        响应截断: run.responseBodyTruncated ? '是' : '否',
        响应片段: clip(str(run.responseBodyPreview), 500),
      }))
      return {
        total: all.length,
        shown: rows.length,
        truncated: all.length >= 200,
        offset,
        说明: `单接口最多保留最近 200 次；本次从第 ${offset} 条开始，要更早记录请增大 offset；完整正文用 run_get({ id })`,
        items: rows,
      }
    },
  },
  {
    name: 'run_get',
    desc: '读取单次运行记录的完整快照：请求头、查询参数、请求体、响应头、响应体、耗时与错误；id 来自 run_list',
    handler: async (args) => {
      const run = await runGet(needNum(args.id, 'id'))
      const requestBody = str(run.body)
      const responseBody = str(run.responseBody)
      const headers = Object.fromEntries(
        (run.headers ?? [])
          .filter((item) => item.enabled !== false)
          .map((item) => [item.key, item.value]),
      )
      const params = Object.fromEntries(
        (run.params ?? [])
          .filter((item) => item.enabled !== false)
          .map((item) => [item.key, item.value]),
      )
      const outputTruncated = requestBody.length > 4_000 || responseBody.length > 4_000
      const truncated = run.requestBodyTruncated || run.responseBodyTruncated || outputTruncated
      return {
        summary: `${run.method} ${run.url} · ${run.responseStatus} · ${run.durationMs}ms`,
        truncated,
        说明: truncated
          ? '正文超过单次展示上限或入库时已被 256KB 截断；只看到部分内容，不要编造剩余部分'
          : '完整快照',
        id: run.id,
        请求方法: run.method,
        地址: run.url,
        状态码: run.responseStatus,
        状态文本: run.responseStatusText,
        耗时毫秒: run.durationMs,
        请求大小: run.requestBodySize,
        响应大小: run.responseBodySize,
        请求头: headers,
        查询参数: params,
        请求体: clip(requestBody, 4_000),
        请求体已截断: run.requestBodyTruncated ? '是' : '否',
        响应头: run.responseHeaders ?? {},
        响应体: clip(responseBody, 4_000),
        响应体已截断: run.responseBodyTruncated ? '是' : '否',
        错误: run.error ?? '',
        时间: fmtTime(run.createdAt),
      }
    },
  },
  {
    name: 'cookie_list',
    desc: '列出本机 Cookie 管理器中的 Cookie（值已打码，只用于确认域名与是否过期）',
    handler: async () => {
      const items: CookieItem[] = await cookieList()
      const rows = items.map((item) => ({
        id: item.id,
        域名: item.domain,
        路径: item.path,
        名称: item.name,
        值: maskValue(item.value),
        Secure: item.secure ? '是' : '否',
        HttpOnly: item.httpOnly ? '是' : '否',
        过期时间: item.expiresAt ? fmtTime(item.expiresAt) : '会话级',
        更新时间: fmtTime(item.updatedAt),
      }))
      return summarizeList(rows)
    },
  },
  /* ---------------- 阶段四：工具箱（复用 src/tools/*） ---------------- */
  {
    name: 'toolbox_json_format',
    desc: '格式化 / 压缩 JSON，返回缩进后的文本；解析失败会给出错误原因',
    handler: async (args) => {
      const indent = Math.min(8, Math.max(0, Math.round(optionalNum(args.indent) ?? 2)))
      return stringifyJson(parseJson(str(args.text)), indent)
    },
  },
  {
    name: 'toolbox_json_to_entity',
    desc: '把 JSON 转成 Java / C# / Go / TypeScript 实体类代码',
    handler: async (args) => {
      const target = str(args.target, 'java') as EntityTarget
      return jsonToEntity(target, str(args.text), {
        rootName: str(args.rootName).trim() || undefined,
        packageName: str(args.packageName).trim() || undefined,
        lombok: args.lombok === undefined ? true : args.lombok === true,
        comments: args.comments === undefined ? true : args.comments === true,
      })
    },
  },
  {
    name: 'toolbox_json_to_sql',
    desc: '把 JSON（对象或数组）转成 INSERT SQL 语句，需指定表名',
    handler: async (args) => {
      const mode = str(args.mode, 'single') === 'batch' ? 'batch' : 'single'
      return jsonToSql(str(args.text), str(args.table).trim(), mode)
    },
  },
  {
    name: 'toolbox_convert',
    desc: '结构化数据互转：JSON↔YAML / JSON↔XML / CSV↔JSON / JSON→Markdown / JSON↔Query String',
    handler: async (args) => {
      const text = str(args.text)
      const delimiter = str(args.delimiter, ',') || ','
      switch (str(args.kind)) {
        case 'json2yaml':
          return jsonToYaml(text)
        case 'yaml2json':
          return yamlToJson(text)
        case 'json2xml':
          return jsonToXml(text, str(args.rootName, 'root') || 'root')
        case 'xml2json':
          return xmlToJson(text)
        case 'csv2json':
          return csvToJson(text, delimiter)
        case 'json2csv':
          return jsonToCsv(text, delimiter)
        case 'json2markdown':
          return jsonToMarkdown(text)
        case 'json2query':
          return jsonToQuery(text)
        case 'query2json':
          return queryToJson(text)
        default:
          throw new Error('参数 kind 不在支持范围内')
      }
    },
  },
  {
    name: 'toolbox_timestamp',
    desc: '时间戳 / 日期互转：秒、毫秒、纳秒与本地 / UTC / ISO 时间',
    handler: async (args) => timestampInfo(str(args.input)),
  },
  {
    name: 'toolbox_base64',
    desc: 'Base64 编码 / 解码（含 URL-safe 变体）',
    handler: async (args) => {
      const text = str(args.text)
      switch (str(args.action)) {
        case 'encode':
          return base64Encode(text)
        case 'decode':
          return base64Decode(text)
        case 'urlEncode':
          return base64UrlEncode(text)
        case 'urlDecode':
          return base64UrlDecode(text)
        default:
          throw new Error('参数 action 不在支持范围内')
      }
    },
  },
  {
    name: 'toolbox_hash',
    desc: '计算文本哈希（MD5 / SHA1 / SHA256 / SHA512）；传 hmacKey 时改为 HMAC 签名',
    handler: async (args) => {
      const text = str(args.text)
      const algorithm = str(args.algorithm, 'SHA256') || 'SHA256'
      const key = str(args.hmacKey)
      const digest = key ? await toolHmac(text, key, algorithm) : await toolHash(text, algorithm)
      return { 算法: key ? `HMAC-${algorithm}` : algorithm, 摘要: digest }
    },
  },
  {
    name: 'toolbox_url',
    desc: '解析 URL：协议、主机、端口、路径、查询串与逐项查询参数',
    handler: async (args) => urlInfo(str(args.text)),
  },
  {
    name: 'toolbox_regex',
    desc: '正则匹配：返回命中数量与每组匹配内容；最多返回前 50 条',
    handler: async (args) => {
      const result = runRegex(str(args.pattern), str(args.flags, 'g') || 'g', str(args.text))
      const rows = result.matches.slice(0, 50).map((item) => ({
        位置: item.index,
        内容: item.text,
        分组: item.groups,
        命名分组: item.named,
      }))
      return {
        total: result.matches.length,
        shown: rows.length,
        truncated: result.matches.length > rows.length,
        说明: result.text,
        items: rows,
      }
    },
  },
  {
    name: 'toolbox_jwt',
    desc: '解析 JWT 的 Header / Payload（不校验签名，签名段只显示前 12 位）',
    handler: async (args) => {
      const parts = decodeJwt(str(args.token))
      return {
        Header: parts.header,
        Payload: parts.payload,
        签名: parts.signature ? `${parts.signature.slice(0, 12)}…` : '（无）',
      }
    },
  },
  {
    name: 'toolbox_diff',
    desc: '对比两段文本的行级差异，返回新增 / 删除行数；format=json 时附带明细',
    handler: async (args) => {
      const result = diffLines(str(args.left), str(args.right))
      if (str(args.format, 'text') !== 'json') return diffAsText(result)
      const changed = result.lines.filter((line) => line.kind !== 'same')
      const lines = changed.slice(0, 200).map((line) => ({
        类型: line.kind === 'add' ? '新增' : '删除',
        行号: line.kind === 'add' ? line.rightNo : line.leftNo,
        内容: line.text,
      }))
      return {
        新增行数: result.added,
        删除行数: result.removed,
        相同行数: result.same,
        truncated: changed.length > lines.length,
        items: lines,
      }
    },
  },
  {
    name: 'toolbox_uuid',
    desc: '生成 UUID v4（默认 1 个，最多 20 个）',
    handler: async (args) => {
      const count = Math.min(20, Math.max(1, Math.round(optionalNum(args.count) ?? 1)))
      return { total: count, items: Array.from({ length: count }, () => uuidV4()) }
    },
  },
  {
    name: 'tool_search',
    desc: '按关键词检索工具清单（长尾工具先用它查用法），返回工具名、用途与参数',
    handler: async (args) => {
      const keyword = str(args.keyword).trim().toLowerCase()
      if (!keyword) throw new Error('参数 keyword 不能为空')
      const aliases = TOOL_KEYWORDS.filter((item) => item.words.some((word) => keyword.includes(word)))
      const terms = [keyword, ...aliases.flatMap((item) => item.tools)].map((item) => item.toLowerCase())
      const hits = SPECS.filter((spec) => {
        if (spec.name === 'tool_search') return false
        const haystack = `${spec.name} ${spec.desc} ${toolArgsSignature(spec.name)}`.toLowerCase()
        return terms.some((term) => term && haystack.includes(term))
      }).slice(0, 12)
      if (!hits.length) {
        return {
          total: 0,
          hint: '没有匹配的工具，换更短的关键词，例如：环境 / 报告 / 历史 / 转换 / 编码 / 压测 / 导出',
        }
      }
      return {
        total: hits.length,
        items: hits.map((spec) => ({
          tool: spec.name,
          desc: spec.desc,
          args: toolArgsSignature(spec.name),
        })),
      }
    },
  },
]

/** 中文关键词 → 工具名片段，供 tool_search 检索长尾工具 */
const TOOL_KEYWORDS: Array<{ words: string[]; tools: string[] }> = [
  { words: ['环境', '变量', 'env'], tools: ['env_', 'environment'] },
  { words: ['报告', '压测结果', 'report'], tools: ['report_'] },
  { words: ['历史', '记录', 'history'], tools: ['history_', 'run_', 'cluster_jobs_list', 'cluster_job_detail', 'cluster_slave_history'] },
  { words: ['集群', '分布式', '主节点', '从节点', '配对', 'cluster'], tools: ['cluster_'] },
  { words: ['每节点并发', '每节点', '总并发', '集群并发'], tools: ['cluster_set_total'] },
  { words: ['自动饱和', '饱和', '拐点'], tools: ['stress_start', 'plan_save'] },
  { words: ['设备', '在线设备', '邀请', '局域网', 'presence', 'invite'], tools: ['cluster_presence_get', 'cluster_invite_device', 'cluster_discovered_masters'] },
  { words: ['预算', '并发上限', 'budget'], tools: ['stress_budget_'] },
  { words: ['token 用量', 'token 看板', '费用', '用量统计', 'token usage'], tools: ['token_usage_'] },
  { words: ['自动捕获', '系统代理', 'pac', 'auto capture'], tools: ['capture_auto_'] },
  { words: ['接口曲线', '节点曲线', 'qps 曲线', '逐秒'], tools: ['report_interface_series', 'report_node_series'] },
  { words: ['excel', '表格报告', 'xlsx'], tools: ['report_export_xlsx'] },
  { words: ['模板', 'template'], tools: ['plan_templates'] },
  { words: ['列定义', '改列', '池列'], tools: ['pool_columns_set'] },
  { words: ['变量来源', '变量类型', '系统变量', '占位符来源', 'os:'], tools: ['stress_var_sources'] },
  { words: ['运行详情', '响应头', '响应体', '请求体', 'run'], tools: ['run_get', 'run_list'] },
  { words: ['电脑', '系统', 'CPU', '内存', '磁盘', '进程', '卡顿', 'system'], tools: ['system_'] },
  { words: ['版本', '数据目录', '数据库', 'app', 'info'], tools: ['app_info'] },
  { words: ['记事本', '待办', '笔记', '标签', '提醒', 'notes'], tools: ['notes_'] },
  { words: ['转换', '格式化', 'json', 'yaml', 'xml', 'csv'], tools: ['toolbox_'] },
  { words: ['编码', '解码', 'base64', '哈希', '加密', '签名', 'hash'], tools: ['toolbox_base64', 'toolbox_hash'] },
  { words: ['时间', '时间戳', 'timestamp'], tools: ['toolbox_timestamp'] },
  { words: ['正则', 'regex'], tools: ['toolbox_regex'] },
  { words: ['差异', 'diff', '对比'], tools: ['toolbox_diff'] },
  { words: ['实体', 'entity', 'java', 'go', 'typescript'], tools: ['toolbox_json_to_entity'] },
  { words: ['sql', '建表'], tools: ['toolbox_json_to_sql'] },
  { words: ['jwt', 'token 解析'], tools: ['toolbox_jwt'] },
  { words: ['uuid'], tools: ['toolbox_uuid'] },
  { words: ['url', '链接解析'], tools: ['toolbox_url'] },
  { words: ['cookie'], tools: ['cookie_list'] },
  { words: ['脚本', 'script'], tools: ['request_script_save', 'env_script_save'] },
  { words: ['导入', 'import'], tools: ['_import'] },
  { words: ['导出', 'export'], tools: ['_export'] },
  { words: ['计划', '压测', '多接口', '合并压测'], tools: ['plan_', 'stress_'] },
  { words: ['测试', '套件', '用例', '回归'], tools: ['test_'] },
  { words: ['运行', '执行', '报告'], tools: ['test_run_', 'test_report_'] },
  { words: ['抓包', '录制', '流量', 'har'], tools: ['capture_'] },
  { words: ['数据集', 'dataset', '测试数据'], tools: ['test_dataset_'] },
  { words: ['附件', 'artifact', '用例日志'], tools: ['test_artifact_'] },
  { words: ['预检', '运行前检查'], tools: ['test_preflight'] },
  { words: ['批量创建', '批量新建', '铺量'], tools: ['request_batch_create'] },
]

const TOOL_MAP = new Map(SPECS.map((spec) => [spec.name, spec]))

export const toolNames = () => SPECS.map((spec) => spec.name)

/** 工具 id → 中文名，用于界面展示 */
export const TOOL_LABELS: Record<string, string> = {
  project_list: '读取项目列表',
  project_request_counts: '统计各项目请求数',
  project_create: '新建项目',
  project_update: '修改项目',
  project_delete: '删除项目',
  collection_tree: '读取集合树',
  collection_create: '新建集合',
  collection_rename: '重命名集合',
  collection_delete: '删除集合',
  request_list: '读取请求列表',
  request_get: '读取请求详情',
  request_search: '搜索请求',
  request_options: '待选请求清单',
  request_create: '创建接口请求',
  request_batch_create: '批量创建接口请求',
  request_update: '修改接口请求',
  request_script_save: '写入前后置脚本',
  request_delete: '删除接口请求',
  curl_import: '导入 cURL',
  send_request: '发送 HTTP 请求',
  run_batch: '批量执行请求',
  env_list: '读取环境变量',
  env_create: '新建环境',
  env_var_save: '写入环境变量',
  env_activate: '切换环境',
  history_list: '读取请求历史',
  history_export: '导出执行记录',
  report_list: '读取压测报告',
  report_get: '读取报告详情',
  report_export: '导出压测报告',
  report_export_xlsx: '导出 Excel 报告',
  report_node_series: '读取节点曲线',
  report_interface_series: '读取接口 QPS 曲线',
  project_import: '导入项目',
  project_export: '导出项目',
  api_import: '导入 Postman / Apifox / HAR',
  openapi_import: '导入 OpenAPI',
  openapi_export: '导出 OpenAPI',
  plan_list: '读取压测计划',
  plan_get: '读取压测计划详情',
  plan_delete: '删除压测计划',
  plan_save: '保存压测计划',
  plan_duplicate: '复制压测计划',
  plan_templates: '读取压测模板',
  plan_export: '导出压测计划',
  stress_start: '启动压测',
  stress_stop: '停止压测',
  stress_stop_all: '停止全部压测',
  stress_budget_set: '设置并发预算',
  cluster_presence_get: '读取在线设备',
  cluster_invite_device: '邀请设备加入',
  cluster_set_total: '调整集群总并发',
  pool_list: '读取数据池',
  pool_get: '读取数据池条目',
  pool_create: '新建数据池',
  pool_columns_set: '修改数据池列',
  pool_item_toggle: '启停数据池条目',
  pool_health_refresh: '刷新数据池健康度',
  token_usage_summary: '汇总 Token 用量',
  token_usage_clients: 'Token 数据源体检',
  test_suite_list: '读取测试套件',
  test_suite_get: '读取套件详情',
  test_suite_create: '新建测试套件',
  test_suite_update: '修改测试套件',
  test_suite_delete: '删除测试套件',
  test_case_create: '新增测试用例',
  test_case_update: '修改测试用例',
  test_case_delete: '删除测试用例',
  test_run_start: '启动套件运行',
  test_run_stop: '停止套件运行',
  test_run_get: '读取运行结果',
  test_report_export: '导出测试报告',
  test_dataset_list: '读取测试数据集',
  test_dataset_get: '读取数据集详情',
  test_dataset_save: '保存测试数据集',
  test_dataset_delete: '删除测试数据集',
  test_suite_import: '导入测试套件',
  test_suite_export: '导出测试套件',
  test_run_list: '读取测试运行记录',
  test_artifact_list: '读取运行附件',
  test_artifact_export: '导出运行附件',
  test_preflight: '运行前预检',
  capture_status: '读取抓包状态',
  capture_auto_get: '读取自动捕获状态',
  capture_auto_set: '设置自动捕获',
  capture_flow_list: '读取抓包流量',
  capture_flow_get: '读取流量详情',
  capture_start: '启动抓包',
  capture_stop: '停止抓包',
  capture_repeat: '重发抓包流量',
  capture_export: '导出抓包流量',
  workspace_stats: '工作台统计',
  dashboard_metrics: '数据大屏指标',
  env_delete: '删除环境',
  env_script_save: '写入环境脚本',
  report_delete: '删除压测报告',
  report_requests: '读取报告请求记录',
  history_stats: '请求历史统计',
  run_list: '读取运行记录',
  run_get: '读取运行详情',
  system_snapshot: '读取系统资源概览',
  system_process_list: '读取高占用进程',
  app_info: '读取应用信息',
  notes_counts: '读取记事本计数',
  notes_tags: '读取记事本标签',
  notes_snooze: '延后记事本提醒',
  cookie_list: '读取 Cookie 列表',
  toolbox_json_format: '格式化 JSON',
  toolbox_json_to_entity: 'JSON 转实体类',
  toolbox_json_to_sql: 'JSON 转 SQL',
  toolbox_convert: '结构化数据转换',
  toolbox_timestamp: '时间戳转换',
  toolbox_base64: 'Base64 编解码',
  toolbox_hash: '哈希 / HMAC',
  toolbox_url: '解析 URL',
  toolbox_regex: '正则匹配',
  toolbox_jwt: '解析 JWT',
  toolbox_diff: '文本差异对比',
  toolbox_uuid: '生成 UUID',
  tool_search: '检索工具清单',
}

/** 该工具是否会改动数据，需要用户点击确认 */
export function isDangerousTool(tool: string): boolean {
  return TOOL_MAP.get(tool)?.danger === true
}

/**
 * 会写入 / 触发执行的工具：新建、保存、启动这类操作即使没标 danger，
 * 也必须先把「将要做什么」摆给用户确认，不能由模型直接落库或开跑。
 */
const WRITE_TOOLS = new Set([
  'project_create',
  'project_update',
  'project_delete',
  'collection_create',
  'collection_rename',
  'collection_delete',
  'request_create',
  'request_batch_create',
  'request_update',
  'request_delete',
  'request_script_save',
  'curl_import',
  'env_create',
  'env_var_save',
  'env_activate',
  'env_delete',
  'env_script_save',
  'plan_save',
  'plan_delete',
  'stress_start',
  'stress_stop',
  'test_suite_create',
  'test_suite_update',
  'test_suite_delete',
  'test_case_create',
  'test_case_update',
  'test_case_delete',
  'test_run_start',
  'test_run_stop',
  'test_report_export',
  'test_dataset_save',
  'test_dataset_delete',
  'test_suite_import',
  'test_suite_export',
  'test_artifact_export',
  'capture_start',
  'capture_stop',
  'capture_repeat',
  'capture_export',
  'run_batch',
  'history_export',
  'report_export',
  'report_export_xlsx',
  'plan_duplicate',
  'plan_export',
  'stress_budget_set',
  'stress_stop_all',
  'capture_auto_set',
  'pool_columns_set',
  'pool_item_toggle',
  'pool_health_refresh',
  'cluster_invite_device',
  'report_delete',
  'project_import',
  'project_export',
  'api_import',
  'openapi_import',
  'openapi_export',
  'notes_snooze',
])

/** 需要用户先确认再执行的工具，判断统一走这里 */
export function isWriteTool(tool: string): boolean {
  return isDangerousTool(tool) || WRITE_TOOLS.has(tool)
}

/**
 * 失败分类：Tauri invoke 没有取消原语，超时只是前端停止等待。
 * 写工具可能已经在后台执行完成，必须标记为「结果未知」并禁止自动重试；
 * 只读工具超时没有副作用，可以换更小的范围重试。
 */
export function classifyToolFailure(
  tool: string,
  timedOut: boolean,
  ok = false,
): { outcome: NonNullable<ToolResult['outcome']>; retryable: boolean } {
  if (ok) return { outcome: 'ok', retryable: true }
  if (!timedOut) return { outcome: 'error', retryable: true }
  return isWriteTool(tool)
    ? { outcome: 'unknown', retryable: false }
    : { outcome: 'timeout', retryable: true }
}

export function toolLabel(tool: string): string {
  return TOOL_LABELS[tool] ?? tool
}

/** 测试用例类型的中文名；认不出就返回空串，由调用方决定退回原值还是标「未知」 */
export const testCaseKindLabel = (kind: unknown): string =>
  TEST_CASE_KIND_LABELS[str(kind).trim().toLowerCase()] ?? ''

/**
 * 常用工具直接注入提示词；其余长尾工具只列名字，
 * 由 tool_search 按需检索，避免工具越多提示词越臃肿（T-12）。
 */
const CORE_TOOL_NAMES = new Set([
  'project_list',
  'project_request_counts',
  'collection_tree',
  'request_list',
  'request_get',
  'request_search',
  'request_options',
  'request_create',
  'request_update',
  'request_script_save',
  'request_delete',
  'curl_import',
  'send_request',
  'run_batch',
  'run_get',
  'env_list',
  'history_list',
  'history_export',
  'report_list',
  'report_get',
  'plan_save',
  'stress_start',
  'stress_stop',
  'test_suite_list',
  'test_run_start',
  'test_run_get',
  'workspace_stats',
  'tool_search',
])

const catalogLine = (spec: ToolSpec) =>
  `- ${spec.name}：${spec.desc}；参数 ${toolArgsSignature(spec.name)}`

/** 供系统提示词使用的工具清单：常用工具给全量说明，长尾只给名字 */
export const TOOL_CATALOG = [
  SPECS.filter((spec) => CORE_TOOL_NAMES.has(spec.name)).map(catalogLine).join('\n'),
  '',
  `其余工具（未列说明，先调用 tool_search({ keyword }) 检索用法，再按返回的参数调用）：${SPECS.filter(
    (spec) => !CORE_TOOL_NAMES.has(spec.name),
  )
    .map((spec) => spec.name)
    .join('、')}`,
].join('\n')

/** 目录分层效果：core 为实际注入提示词的字符数，full 为全量注入时的字符数 */
export function toolCatalogStats(): { core: number; full: number; ratio: number } {
  const full = SPECS.map(catalogLine).join('\n').length
  const core = TOOL_CATALOG.length
  return { core, full, ratio: full ? core / full : 1 }
}

/* ---------------- 工具硬超时 ---------------- */

/** 普通工具等待上限 */
const DEFAULT_TOOL_TIMEOUT = 60_000
/** 导出入 / 导出类要读写整份文件，给更宽的上限 */
const FILE_TOOL_TIMEOUT = 120_000
const FILE_TOOLS = new Set([
  'history_export',
  'report_export',
  'report_export_xlsx',
  'plan_export',
  'token_usage_summary',
  'project_export',
  'openapi_export',
  'project_import',
  'api_import',
  'openapi_import',
  'capture_export',
  'test_suite_import',
  'test_suite_export',
  'test_artifact_export',
])
/** 压测启停本身立即返回任务句柄，包超时反而会误判 */
const NO_TIMEOUT_TOOLS = new Set(['stress_start', 'stress_stop', 'test_run_start'])

class ToolTimeoutError extends Error {}

/**
 * 每个工具的等待上限：
 * - send_request / run_batch 沿用入参 timeoutMs（逐次 × 轮数再加余量）
 * - 导入导出 120 秒，其余 60 秒；压测启停不包
 */
export function toolTimeoutOf(tool: string, args: ToolArgs): number | null {
  if (NO_TIMEOUT_TOOLS.has(tool)) return null
  const argTimeout = Number(args.timeoutMs)
  if (tool === 'send_request') {
    const per = Number.isFinite(argTimeout) && argTimeout > 0 ? Math.min(argTimeout, 120_000) : 30_000
    return per + 5_000
  }
  if (tool === 'run_batch') {
    const rounds = Math.max(1, Number(args.rounds) || (Array.isArray(args.requestIds) ? args.requestIds.length : 1))
    const per = Number.isFinite(argTimeout) && argTimeout > 0 ? Math.min(argTimeout, 120_000) : 30_000
    return Math.min(rounds * per + 10_000, 600_000)
  }
  return FILE_TOOLS.has(tool) ? FILE_TOOL_TIMEOUT : DEFAULT_TOOL_TIMEOUT
}

/** 只限制前端等待时间：Tauri invoke 没有取消原语，超时后迟到的结果直接丢弃 */
function withTimeout<T>(task: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    let settled = false
    const timer = setTimeout(() => {
      if (settled) return
      settled = true
      reject(new ToolTimeoutError(`工具执行超时（${Math.round(ms / 1000)} 秒），任务未完成`))
    }, ms)
    task.then(
      (value) => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        resolve(value)
      },
      (error) => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        reject(error)
      },
    )
  })
}

/**
 * 执行一个工具：统一捕获错误、截断输出，并把本次调用写入独立流水表。
 * 无论成功失败都会记录，便于用户回看每次工具请求。
 */
export async function executeTool(
  tool: string,
  args: ToolArgs,
  sessionId: number | null,
  meta?: {
    round?: number
    traceId?: string | null
    confirmed?: boolean
    requestKey?: string | null
    isCancelled?: () => boolean
  },
): Promise<ToolResult> {
  const spec = TOOL_MAP.get(tool)
  const started = typeof performance !== 'undefined' ? performance.now() : Date.now()
  let ok = true
  let output = ''
  let raw: unknown
  let timedOut = false

  if (!spec) {
    ok = false
    output = `未知工具「${tool}」。可用工具：${toolNames().join('、')}`
  } else {
    // 硬规则 3：入参先过 JSON Schema，非法直接拒绝底层调用并把原因回灌给模型
    const invalid = validateToolArgs(tool, args)
    if (invalid) {
      ok = false
      output = `参数校验失败：${invalid}`
    } else {
      try {
        const limit = toolTimeoutOf(tool, args)
        let task = spec.handler(args, {
          confirmed: meta?.confirmed === true,
          traceId: meta?.traceId ?? null,
          requestKey: meta?.requestKey ?? null,
          isCancelled: meta?.isCancelled,
        })
        if (limit) task = withTimeout(task, limit)
        raw = await task
        output = spec.format ? spec.format(raw) : clip(pretty(raw), 8000)
      } catch (error) {
        ok = false
        if (error instanceof ToolTimeoutError) {
          timedOut = true
          if (classifyToolFailure(tool, true).outcome === 'unknown') {
            output =
              '工具等待超时，但后台可能已经执行完成，结果未知。禁止自动重试；请先让用户核对目标数据或文件，再由用户决定是否重试。'
          } else {
            output = '工具等待超时，任务未完成。可以换用更小的范围重试。'
          }
        } else {
          output = `工具执行失败：${error instanceof Error ? error.message : String(error)}`
        }
      }
    }
    // 硬规则 6：结果进入模型上下文前做脱敏
    output = maskSensitive(output)
  }

  // AI-02：停止后的结果统一标记「已取消」，写工具无法确认是否已落库，按结果未知处理
  const cancelled = meta?.isCancelled?.() === true
  if (cancelled) {
    ok = false
    if (!output.startsWith('已取消')) {
      output = `已取消：${output || '用户已停止，未产生可复用的结果'}`
    }
  }
  const failed = classifyToolFailure(tool, timedOut, ok)
  const outcome = cancelled && isWriteTool(tool) ? 'unknown' : failed.outcome
  const retryable = cancelled ? false : failed.retryable

  const durationMs = Math.round(
    (typeof performance !== 'undefined' ? performance.now() : Date.now()) - started,
  )
  // 统一信封：界面卡片先展示 summary，total / truncated 供计数与提示
  const envelope = ok ? envelopeOf(tool, raw) : { summary: output.split('\n')[0] || '执行失败' }
  try {
    await aiToolLogAdd({
      sessionId,
      tool,
      args: maskedArgsForLog(tool, args ?? {}),
      ok,
      durationMs,
      resultPreview: clip(output, 2000),
      round: meta?.round ?? 0,
      traceId: meta?.traceId ?? null,
      timeout: timedOut || cancelled,
    })
  } catch {
    // 流水写入失败不影响主流程
  }

  return { ok, output, raw, durationMs, outcome, retryable, ...envelope }
}
