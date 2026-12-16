/**
 * 分布式压测（v1.1.1 一期）共享类型
 *
 * 字段与 `src-tauri/src/services/cluster/protocol.rs` 保持一致；
 * 一期为主从模型，主节点同时作为施压节点参与压测。
 */

import type { StressConfig } from '@/types/models'

export interface ClusterProtocolInfo {
  version: number
  defaultPort: number
  pairCodeTtlSec: number
  minPairCodeTtlSec: number
  maxPairCodeTtlSec: number
  pairCodeDigits: number
  heartbeatSec: number
  heartbeatMisses: number
  clockRounds: number
  clockDropUncertaintyMs: number
  maxNodes: number
}

export type ClusterNodeRole = 'master' | 'slave'

/** pairing / pending / pairReady / preparing / preflight / ready / running / done / lost / left / rejected */
export type ClusterNodeStatus =
  | 'pairing'
  | 'pending'
  | 'pairReady'
  | 'preparing'
  | 'preflight'
  | 'ready'
  | 'running'
  | 'done'
  | 'lost'
  | 'left'
  | 'rejected'
  | 'reconnecting'

/** 节点能力：核数 / 内存 / 本机预算 */
export interface NodeCapacity {
  cores: number
  memGb: number
  machineLimit: number
  /** 预算受限项：cpu / mem / fd / probe / manual / config；空表示未上报 */
  limitedBy?: string
}

/** 节点身份与配置：加入时上报一次，供节点详情、历史与报告追溯 */
export interface NodeFacts {
  /** 真实计算机名 */
  hostName: string
  /** macos / windows / linux */
  os: string
  osVersion: string
  /** aarch64 / x86_64 */
  arch: string
  appVersion: string
  cores: number
  memGb: number
  /** 本机非回环 IP */
  ips: string[]
  /** 稳定设备指纹 */
  machineId: string
  fdLimit?: number | null
  budget: number
  /** 预算受限项：cpu / mem / fd / probe / manual / config */
  limitedBy?: string
  /** 硬件指纹（跨重装稳定，用于编号与同机去重） */
  hardwareId?: string
  /** 节点编号：AST-XXXXXX */
  nodeNo?: string
  /** 运行形态：desktop / headless */
  runtime?: string
  /** 信任级别：owned / borrowed */
  trustLevel?: string
  alias?: string
  labels?: string[]
  interfaces?: Array<{ name: string; ip: string; mac: string; up: boolean }>
  gateway?: string
  cpuBrand?: string
  kernelVersion?: string
  container?: { engine: string; containerId: string } | null
  serviceManager?: string
  capabilities?: string[]
  maxConcurrency?: number
  autoAccept?: boolean
  installedAt?: number
}

/** 节点链路类型 */
export type ClusterTransport = 'lan' | 'relay'

/** 采集健康度：ok / waiting / gap / lost / done */
export interface SampleHealth {
  state: string
  firstSampleMs?: number | null
  lastSampleMs?: number | null
  expected: number
  received: number
  lost: number
  gapSec: number
  message?: string | null
}

/** 引擎累计计数（从节点心跳回传） */
export interface EngineStats {
  statsAtMs: number
  total: number
  success: number
  errors: number
  qps: number
  concurrent: number
}

export interface ClusterNodeInfo {
  id: string
  name: string
  role: ClusterNodeRole
  addr: string
  weight: number
  concurrent: number
  status: ClusterNodeStatus
  qps: number
  cpu?: number | null
  memMb?: number | null
  /** 整机 CPU 使用率（%） */
  hostCpuPercent?: number | null
  /** 整机内存使用率（%） */
  hostMemPercent?: number | null
  /** 网卡接收 / 发送速率（KB/s） */
  netRxKbps?: number | null
  netTxKbps?: number | null
  /** 进程线程数 */
  threads?: number | null
  /** 1 分钟平均负载 */
  load1?: number | null
  /** 从节点相对主节点的时钟偏移（毫秒，正数表示从节点更快） */
  clockOffsetMs?: number | null
  clockUncertaintyMs?: number | null
  /** 运行期复测的漂移（毫秒）：相对配对时刻偏移的变化量 */
  clockDriftMs?: number | null
  /** 最近一次时钟复测时刻 */
  clockRecheckAt?: number | null
  droppedSamples: number
  joinedAt: number
  lastSeenAt?: number | null
  error?: string | null
  capacity?: NodeCapacity | null
  /** 节点身份与配置：旧节点为 null */
  facts?: NodeFacts | null
  /** 链路类型：局域网 / 公网 relay */
  transport?: ClusterTransport
  /** 经公网 relay 中转时的任务标识 */
  relayId?: string | null
  /** 设备指纹 */
  deviceId?: string | null
  /** 本次分配并发 */
  quota: number
  health: SampleHealth
  peakQps: number
  peakConcurrent: number
  /** 本次配对以来整机 CPU 使用率峰值（%） */
  peakHostCpuPercent?: number | null
  /** 本次配对以来整机内存使用率峰值（%） */
  peakHostMemPercent?: number | null
  /** 本次配对以来网卡收发合计峰值（KB/s） */
  peakNetKbps?: number | null
  vuStart: number
  vuCount: number
  /** 最近一次心跳回传的引擎累计计数 */
  engineStats?: EngineStats | null
  /** 最近一次 PrepareAck 报告的缺失变量（含 os:NAME） */
  missingVars?: string[]
  /** 从节点是否支持池自定义列 / 自动注入（v20） */
  poolColumns: boolean
  /** 从节点是否支持加密池切片；v4 起为 false 的节点无法接收池数据 */
  poolCrypto: boolean
  /** 是否提供加密公钥：旧节点为 false 时只能读取本机同名环境 */
  envBundle: boolean
  /** 本次下发给该节点的池切片字节数（prepare 后才有） */
  poolSliceBytes?: number | null
  /** 池数据分块：已投递块数 */
  poolChunksSent?: number
  /** 池数据分块：总块数，0 表示没有分块数据 */
  poolChunksTotal?: number
  /** 调度时间线：配对、准备、开跑、结束、失联等关键事件 */
  events?: NodeEvent[]
  /** 宽限截止时刻（毫秒）：reconnecting 期间有效 */
  reconnectUntil?: number | null
  /** 本任务重连成功次数 */
  resumeCount?: number
}

/** 节点调度时间线上的一个事件 */
export interface NodeEvent {
  /** 事件时刻（主节点时钟毫秒） */
  at: number
  /** joined / preparing / preflight / ready / running / firstSample / done / lost / left / rejected */
  kind: string
  detail?: string | null
}

/** 数据池体量预估：创建任务时按池条目算一次 */
export interface PoolSizeEstimate {
  pools: number
  items: number
  bytes: number
}

/** 变量体检：单个变量在某个从节点上的状态 */
export interface VarAuditNodeState {
  /** ok / missing / pending / unknown */
  state: string
  detail?: string | null
}

/** 变量体检：表格一行 */
export interface VarAuditItem {
  name: string
  /** user / secret / os / pool */
  kind: string
  /** 主节点环境里是否有值 */
  masterHasValue: boolean
  /** env / os / pool / none */
  source: string
  message?: string | null
  /** nodeId → 状态 */
  nodeStates: Record<string, VarAuditNodeState>
}

export interface VarAuditNode {
  id: string
  name: string
  addr: string
  status: string
}

/** 变量体检：只读报告，不含变量值 */
export interface VarAuditReport {
  jobId: number
  envName?: string | null
  varPolicy: string
  envVarCount: number
  secretCount: number
  nodes: VarAuditNode[]
  items: VarAuditItem[]
}

/** 待接受节点（审批模式） */
export interface PendingNodeInfo {
  requestId: string
  nodeId: string
  name: string
  addr: string
  deviceId?: string | null
  capacity?: NodeCapacity | null
  /** 节点身份与配置 */
  facts?: NodeFacts | null
  requestedAt: number
}

/** 主节点任务快照 */
export interface ClusterMasterSnapshot {
  /** 快照序号：主节点每次生成自增，前端据此丢弃迟到的旧快照 */
  seq?: number
  jobId: number
  name: string
  planId: number
  target: string
  method: string
  /** pairing / preparing / running / finished / failed */
  status: string
  port: number
  pairCode?: string | null
  pairCodeExpiresAt?: number | null
  /** 本任务创建时选定的配对码有效期（秒） */
  pairCodeTtlSec: number
  localAddresses: string[]
  totalConcurrent: number
  /** 分配模式：auto / even / custom */
  allocationMode: string
  /** 本机并发预算（主节点） */
  budget: number
  startAtMs?: number | null
  elapsedSec: number
  reportId?: number | null
  incomplete: boolean
  message?: string | null
  nodes: ClusterNodeInfo[]
  /** 待接受节点（审批模式） */
  pending: PendingNodeInfo[]
  autoAccept: boolean
  /** 自动开始：从机就绪后由主控自动下发配置并开跑 */
  autoStart?: boolean
  /** 自动开始阶段：空 = 等待节点，prepare / launch = 倒计时中 */
  autoStartStage?: string
  /** 自动开始倒计时（秒） */
  autoStartCountdownSec?: number
  discovery: boolean
  /** 数据池体量预估；无池绑定时为 null */
  poolEstimate?: PoolSizeEstimate | null
  /** 单节点池切片字节上限 */
  poolSliceLimitBytes: number
  /** 本任务发出的设备邀请 */
  invites?: MasterInvite[]
  /** 经公网 relay 中转时的 relay 标识；局域网任务为 null */
  relayId?: string | null
  /** 主节点是否参与施压（false = 仅调度） */
  masterParticipates: boolean
  createdAt: number
}

/** 在线设备（UDP 17803 在场广播） */
export interface DiscoveredPeer {
  deviceId: string
  name: string
  host: string
  invitePort: number
  addr: string
  version: string
  os: string
  arch: string
  cores: number
  memGb: number
  budget: number
  /** idle / busy / running */
  state: string
  joinable: boolean
  allowInvite: boolean
  lastSeenMs: number
  latencyMs: number
  isSelf: boolean
}

/** 设备发现状态 */
export interface PresenceStatus {
  running: boolean
  deviceId: string
  deviceName: string
  discoverable: boolean
  /** ask / auto / off */
  invitePolicy: string
  udpPort: number
  invitePort: number
  peerCount: number
  pendingCount: number
  state: string
  error?: string | null
}

/** 主节点发出的邀请 */
export interface MasterInvite {
  requestId: string
  jobId: number
  peerDeviceId?: string | null
  peerName: string
  peerAddr: string
  /** pending / accepted / expired / failed */
  status: string
  message?: string | null
  createdAt: number
  expiresAt: number
}

/** 收到邀请时的弹窗内容 */
export interface InviteNotice {
  requestId: string
  masterName: string
  masterAddr: string
  jobName: string
  expectedConcurrency: number
  expiresAt: number
  receivedAt: number
}

/** 从节点展示用的接口摘要（不含请求体与密钥） */
export interface SlaveRequestInfo {
  name: string
  method: string
  url: string
  weight: number
}

/** 从节点会话快照 */
export interface ClusterSlaveSnapshot {
  /** idle / connecting / pending / preparing / ready / running / done / lost / left / rejected */
  status: string
  masterAddr: string
  /** 主节点展示名：握手后由 HelloAck 下发 */
  masterName?: string | null
  /** 主节点身份与配置；旧主节点为 null */
  masterFacts?: NodeFacts | null
  nodeName: string
  nodeId?: string | null
  planName?: string | null
  target?: string | null
  method?: string | null
  /** 本次任务的全部接口（多接口压测时从节点也能看到完整计划） */
  requests?: SlaveRequestInfo[]
  concurrent: number
  /** 集群总并发（主节点下发），用于对照自己的份额 */
  totalConcurrent?: number
  startAtMs?: number | null
  elapsedSec: number
  qps: number
  error?: string | null
  missingVars: string[]
  joinedAt?: number | null
  engineStats?: EngineStats | null
  /** 准备阶段池数据分块：已接收块数 */
  poolChunksReceived?: number
  /** 准备阶段池数据分块：总块数，0 表示本次没有分块数据 */
  poolChunksTotal?: number
}

/** 创建主节点任务：Total 并发取自 config.concurrent，节点间按权重拆分 */
export interface ClusterMasterStartPayload {
  /** 计划 ID：仅用于报告归属，可空 */
  planId?: number | null
  planName?: string | null
  config: StressConfig
  /** 环境名：从节点用它查找本机同名环境做兜底；引用到的变量 / Cookie 由主节点加密下发 */
  envName?: string | null
  port?: number | null
  /** 配对码有效期（秒）：缺省 300，允许 60–3600 */
  pairCodeTtlSec?: number | null
  /** 主节点自身显示名，缺省取本机计算机名 */
  masterName?: string | null
  /** 主节点是否参与施压；false = 仅调度，不占并发也不进报告节点 */
  masterParticipates?: boolean
  /** 公网任务断线宽限（秒），缺省取设置值 */
  wanGraceSec?: number | null
}

/** 单节点权重：缺省为 1，主节点与从节点一视同仁 */
export interface ClusterNodeWeight {
  nodeId: string
  weight: number
  /** 该节点最少分配并发，缺省 1 */
  minConcurrent?: number | null
  /** 该节点最多分配并发，缺省取本机预算 */
  maxConcurrent?: number | null
}

/** 从节点加入 */
export interface ClusterSlaveConnectPayload {
  /** 主节点地址：`192.168.1.10:17801`，端口可省略 */
  masterAddr: string
  /** 6 位单次配对码：审批模式可留空 */
  pairCode: string
  /** 加入方式：code（配对码）/ request（发现后申请，需审批） */
  joinMode?: 'code' | 'request' | null
  /** 节点名：缺省取本机计算机名 */
  nodeName?: string | null
}

/** 发现到的主节点 */
export interface DiscoveredMaster {
  instanceId: string
  name: string
  host: string
  port: number
  addr: string
  jobId: number
  status: string
  joinMode: string
  nodeCount: number
  maxNodes: number
  capacity?: { cores: number; memMb: number; budget: number } | null
  lastSeenMs: number
  latencyMs: number
}

/** 发现监听状态 */
export interface DiscoveryStatus {
  running: boolean
  port: number
  ttlSec: number
  error?: string | null
}

/** 并发预算来源 */
export interface BudgetSources {
  cores: number
  memGb: number
  fdLimit: number
  probeSaturation?: number | null
  byCpu: number
  byFd: number
  byMem: number
  limitedBy: string
  computedAt: number
}

/** 本机并发预算 */
export interface StressBudget {
  mode: 'auto' | 'manual'
  machineLimit: number
  perJobLimit: number
  activeJobs: number
  maxJobs: number
  sources: BudgetSources
}

/** 每秒采样（W1/W4 合并用，前端一般只读快照） */
export interface ClusterSamplePayload {
  elapsedSec: number
  concurrent: number
  qps: number
  avgRt: number
  ttfbAvg: number
  bodyAvg: number
  bytes: number
  successCount: number
  errorCount: number
  sumRtMs: number
  /** 本秒 TTFB 累加，跨节点加权与失联节点还原用 */
  sumTtfbMs?: number
  latencyBuckets: [number, number][]
}

/** 单节点某一秒的图表字段：直方图桶留在后端，界面上只画需要的值 */
export interface ClusterSampleNode {
  nodeId: string
  qps: number
  concurrent: number
  avgRt: number
  errorCount: number
  cpu?: number | null
  memMb?: number | null
}

/** 采样帧：每秒一帧，替代逐节点逐条推送 */
export interface ClusterSampleFrame {
  jobId: number
  sec: number
  nodes: ClusterSampleNode[]
}

/** 主节点任务历史 */
export interface ClusterJobSummary {
  id: number
  createdAt: number
  finishedAt?: number | null
  status: string
  planName: string
  masterNode: string
  totalConcurrent: number
  nodeCount: number
  avgQps?: number | null
  reportId?: number | null
  incomplete: boolean
  message?: string | null
}

export interface ClusterJobPage {
  total: number
  items: ClusterJobSummary[]
}

/** 历史任务里的节点记录 */
export interface ClusterWorkerRow {
  nodeName: string
  addr: string
  role: string
  deviceId?: string | null
  facts?: NodeFacts | null
  transport?: ClusterTransport
  relayId?: string | null
  weight: number
  concurrent: number
  status: string
  qps: number
  cpu?: number | null
  memMb?: number | null
  clockOffsetMs: number
  clockUncertaintyMs: number
  droppedSamples: number
  joinedAt: number
  lastSeenAt?: number | null
  error?: string | null
}

export interface ClusterJobDetail {
  job: ClusterJobSummary
  nodes: ClusterWorkerRow[]
}

/** 从节点参与记录 */
export interface ClusterSlaveHistoryItem {
  id: number
  createdAt: number
  masterAddr: string
  masterNode: string
  masterJobId?: number | null
  nodeName: string
  planName: string
  joinMode: string
  concurrent: number
  totalConcurrent: number
  status: string
  qpsAvg: number
  cpuPeak: number
  memPeakMb: number
  /** 整机 CPU 使用率峰值（%） */
  hostCpuPeak: number
  /** 网卡收发合计峰值（KB/s） */
  netPeakKbps: number
  startedAt?: number | null
  endedAt?: number | null
  message?: string | null
}

/** 写入报告 config.cluster 的元数据 */
export interface ClusterReportMeta {
  protocolVersion: number
  masterNode: string
  totalConcurrent: number
  incomplete: boolean
  startedAt: number
  finishedAt: number
  droppedSamples: number
  /** 传输方式：lan / relay；旧报告为空 */
  transport?: string | null
  /** 公网 relay 标识 */
  relayId?: string | null
  /** 时钟质量：good / warn / poor / unknown */
  clockQuality?: string | null
  nodes: ClusterReportNode[]
  peaks?: ReportPeaks | null
  nodeSeries: NodeSeries[]
  note?: string | null
}

/** 单个峰值指标 */
export interface PeakMetric {
  value: number
  atMs: number
  second: number
  heldSec: number
  topNode?: string | null
}

/** 报告峰值专题 */
export interface ReportPeaks {
  qps: PeakMetric
  concurrent: PeakMetric
  bandwidth: PeakMetric
  p95: PeakMetric
  p99: PeakMetric
  errorRate: PeakMetric
}

export interface NodeSeries {
  node: string
  role: string
  points: SeriesPoint[]
}

export interface SeriesPoint {
  sec: number
  qps: number
  concurrent: number
  p95: number
  errors: number
  cpu?: number
  hostCpuPercent?: number
  memMb?: number
  netRxKbps?: number
  netTxKbps?: number
}

export interface ClusterReportNode {
  name: string
  role: ClusterNodeRole
  addr: string
  /** 设备指纹：旧报告为 null */
  deviceId?: string | null
  /** 节点身份与配置：旧报告 / 旧节点为 null */
  facts?: NodeFacts | null
  /** 链路类型：lan / relay；旧报告缺省 lan */
  transport?: ClusterTransport
  /** 公网 relay 标识 */
  relayId?: string | null
  weight: number
  concurrent: number
  status: string
  qpsAvg: number
  cpuPeak: number
  memPeakMb: number
  /** 整机 CPU 使用率峰值（%） */
  hostCpuPeak: number
  /** 整机内存使用率峰值（%） */
  hostMemPeakPercent: number
  /** 网卡收发合计峰值（KB/s） */
  netPeakKbps: number
  clockOffsetMs: number
  clockUncertaintyMs: number
  /** 运行期时钟复测得到的漂移（毫秒） */
  clockDriftMs: number
  droppedSamples: number
  startMs: number
  endMs: number
  peakQps: number
  peakConcurrent: number
  /** 贡献占比（0~1） */
  share: number
  health: SampleHealth
  /** 节点总请求数：旧报告 / 旧节点缺失时为 null */
  totalRequests?: number | null
  successCount?: number | null
  errorCount?: number | null
  /** 客户端平均耗时（ms） */
  avgRtMs?: number | null
  /** 总请求数 / 施压时长 */
  tps?: number | null
  /** 出站带宽平均（KB/s） */
  egressAvgKbps?: number | null
  /** 整机 CPU 平均使用率（%） */
  hostCpuAvg?: number | null
  /** 入站带宽平均（KB/s） */
  ingressAvgKbps?: number | null
}

/* ---------- P3：公网设备池（中转服务） ---------- */

/** 中转连接状态：disconnected / connecting / connected / error */
export type RelayState = 'disconnected' | 'connecting' | 'connected' | 'error'

/** 中转连接状态摘要 */
export interface RelayStatus {
  state: RelayState
  relayId?: string | null
  orgId?: string | null
  role?: string | null
  lastError?: string | null
  connectedAt?: number | null
  deviceCount: number
  ticketCount: number
  /** relay 下发的单任务节点上限 */
  maxNodesPerJob?: number | null
  /** 主控在 relay 上创建的公网任务 */
  jobs: RelayJobInfo[]
}

/** relay 公网任务与本地主控任务的映射 */
/** 一次性任务码：临时施压端用短码自动登记并加入任务 */
export interface RelayTaskCode {
  jobId: string
  code: string
  expiresAt: number
  maxUses: number
}

export interface RelayJobInfo {
  relayJobId: string
  localJobId: number
  localPort: number
  name: string
  target: string
  concurrency: number
  durationSec?: number | null
  createdAt: number
  /** 创建前本地任务的自动接受开关，关闭任务时恢复 */
  previousAutoAccept?: boolean
}

/** relay 主控事件（邀请、隧道、任务） */
export interface RelayEvent {
  type?: string
  event?: string
  jobId?: string
  deviceId?: string
  tunnelId?: string
  message?: string
  /** 隧道关闭原因：not_spliced = 两端未接通 */
  reason?: string
}

/** 已保存的 relay 接入配置（只返回是否保存了密钥，不返回明文） */
export interface RelaySettingsView {
  master: {
    url: string
    fingerprint: string
    tunnelPort: number
    tls: boolean
    hasOrgKey: boolean
    autoConnect: boolean
  }
  agent: {
    url: string
    orgId: string
    tunnelPort: number
    fingerprint: string
    tls: boolean
    hasToken: boolean
    autoAccept: boolean
    autoReconnect: boolean
  }
}

/** 邀请逐台结果 */
export interface RelayInviteOutcome {
  deviceId: string
  /** pending / offline / busy / rejected / rate_limited / invalid */
  status: string
  inviteId?: string | null
  message?: string | null
}

/** 连接中转服务的入参 */
export interface RelayConnectPayload {
  /** 中转服务地址（https / wss 等由后端解析） */
  url: string
  /** 组织密钥：只用于连接，不做持久化 */
  orgKey: string
  /** 证书指纹：留空表示不做额外校验 */
  fingerprint?: string | null
  /** 本机在中转侧的显示名，留空由后端取计算机名 */
  name?: string | null
  /** 是否使用 TLS，留空取后端默认（开启） */
  tls?: boolean | null
  /** 隧道面端口，缺省 8443 */
  tunnelPort?: number | null
}

/** 登记票据：明文 ticket 只在创建响应里出现一次 */
export interface RelayTicket {
  ticketId: string
  /** 明文只在 create 响应里出现一次，列表里恒为空 */
  ticket?: string | null
  maxUses: number
  used: number
  expiresAt: number
  revoked: boolean
}

/** 设备池里的一台设备 */
export interface RelayPoolDevice {
  deviceId: string
  name: string
  labels: string[]
  os: string
  arch: string
  cores: number
  memGb: number
  budget: number
  state: string
  allowInvite: boolean
  currentJobId?: string | null
  host?: { cpuPct?: number; memUsedMb?: number; netKbps?: number } | null
  lastSeen?: number | null
  rttMs?: number | null
  online: boolean
  version?: string
}

/* ---------- P4：被邀请端（relay agent） ---------- */

/** 被邀请端连接 relay 的入参 */
export interface RelayAgentConnectPayload {
  url: string
  /** 组织 ID：加入串里的 org */
  orgId: string
  /** 一次性登记票据 */
  ticket: string
  fingerprint?: string | null
  name?: string | null
  tls?: boolean | null
  tunnelPort?: number | null
}

/** 收到的邀请 */
export interface RelayInvite {
  inviteId: string
  jobId: string
  masterName: string
  name: string
  target?: string | null
  concurrency?: number | null
  durationSec?: number | null
  expiresAt: number
  /** pending / accepted / rejected / cancelled / timeout */
  status: string
  receivedAt: number
}

/** 被邀请端状态 */
export interface RelayAgentStatus {
  state: RelayState
  relayId?: string | null
  orgId?: string | null
  deviceId?: string | null
  lastError?: string | null
  connectedAt?: number | null
  allowInvite: boolean
  activeJobId?: string | null
  activeTunnelId?: string | null
  invites: RelayInvite[]
}
