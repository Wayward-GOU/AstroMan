/**
 * 自动化测试「执行流程」模型：把套件配置、用例顺序、依赖、数据集与运行结果
 * 归一成可渲染的流程图数据，供 Automation.vue 与单元测试共用。
 *
 * 规则与后端 test_runner.rs 保持一致：
 * - 用例按 sortOrder ASC, id ASC 顺序执行，禁用用例不参与执行
 * - setup 失败后所有用例记 skipped，teardown 仍会执行
 * - dependsOn 引用的是用例 ID；依赖项未执行或非 passed 时当前用例记 skipped
 * - failFast 命中后（且用例未勾选 continueOnFailure）剩余用例记 skipped
 * - 用例绑定数据集时按数据集行数重复执行
 */
export type FlowCaseKind = 'request' | 'python' | 'stress' | 'unknown'

export type FlowNodeStatus =
  | 'idle'
  | 'pending'
  | 'passed'
  | 'failed'
  | 'error'
  | 'skipped'
  | 'disabled'

export interface SuiteFlowConfig {
  failFast: boolean
  cookieMode: 'shared' | 'isolated'
  suiteTimeoutSec: number
  teardownFailureFatal: boolean
  parseError?: string
}

export const DEFAULT_SUITE_FLOW_CONFIG: SuiteFlowConfig = {
  failFast: false,
  cookieMode: 'shared',
  suiteTimeoutSec: 0,
  teardownFailureFatal: true,
}

export function parseSuiteFlowConfig(raw?: string | null): SuiteFlowConfig {
  const text = (raw ?? '').trim()
  if (!text) return { ...DEFAULT_SUITE_FLOW_CONFIG }
  try {
    const value: unknown = JSON.parse(text)
    if (!value || typeof value !== 'object' || Array.isArray(value)) {
      return { ...DEFAULT_SUITE_FLOW_CONFIG, parseError: '套件配置必须是 JSON 对象，请先修复后再运行' }
    }
    const record = value as Record<string, unknown>
    return {
      failFast: record.failFast === true,
      cookieMode: String(record.cookieMode ?? '').toLowerCase() === 'isolated' ? 'isolated' : 'shared',
      suiteTimeoutSec: Math.max(0, Math.floor(Number(record.suiteTimeoutSec) || 0)),
      teardownFailureFatal: record.teardownFailureFatal !== false,
    }
  } catch {
    return {
      ...DEFAULT_SUITE_FLOW_CONFIG,
      parseError: '套件配置 JSON 格式错误，运行时会直接报错，请先修复',
    }
  }
}

/** 合并修改套件配置 JSON，保留未识别的字段与键顺序 */
export function patchSuiteConfigJson(
  raw: string | null | undefined,
  patch: Record<string, unknown>,
): string {
  const text = (raw ?? '').trim()
  let base: Record<string, unknown> = {}
  if (text) {
    const parsed: unknown = JSON.parse(text)
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      throw new Error('套件配置需为 JSON 对象')
    }
    base = parsed as Record<string, unknown>
  }
  return JSON.stringify({ ...base, ...patch }, null, 2)
}

export function normalizeCaseKind(kind: string): FlowCaseKind {
  const value = (kind ?? '').trim().toLowerCase()
  if (value === 'request' || value === 'http') return 'request'
  if (value === 'python') return 'python'
  if (value === 'stress') return 'stress'
  return 'unknown'
}

export const FLOW_KIND_LABEL: Record<FlowCaseKind, string> = {
  request: 'HTTP',
  python: 'Python',
  stress: '压测',
  unknown: '其他',
}

export const FLOW_STATUS_LABEL: Record<FlowNodeStatus, string> = {
  idle: '待运行',
  pending: '待执行',
  passed: '通过',
  failed: '失败',
  error: '错误',
  skipped: '跳过',
  disabled: '已禁用',
}

export interface FlowSuiteInput {
  envId?: number | null
  configJson?: string | null
  setupScript?: string | null
  teardownScript?: string | null
}

export interface FlowCaseInput {
  id: number
  name: string
  kind: string
  enabled: boolean
  dependsOn?: string | null
  datasetId?: number | null
  tags?: string | null
  timeoutMs?: number
  retries?: number
  retryOnFailure?: boolean
  continueOnFailure?: boolean
  sortOrder?: number
}

export interface FlowDatasetInput {
  id: number
  name?: string
  rowCount?: number
}

export interface FlowRunCaseInput {
  id?: number
  caseId?: number | null
  name?: string
  status: string
  attempts?: number
  durationMs?: number
  error?: string
}

export interface FlowRunSummaryInput {
  status: string
  total: number
  passed: number
  failed: number
  skipped: number
  errored: number
  durationMs?: number
}

export interface FlowCaseNode {
  caseId: number
  order: number
  name: string
  kind: FlowCaseKind
  kindLabel: string
  enabled: boolean
  status: FlowNodeStatus
  tags: string[]
  dependsOn: number[]
  dependencyNames: string[]
  datasetName?: string
  datasetRows: number
  attempts: number
  durationMs: number
  badges: string[]
  warnings: string[]
  runCaseIds: number[]
}

export interface FlowStageNode {
  key: 'prepare' | 'setup' | 'teardown' | 'finish'
  title: string
  subtitle: string
  chips: string[]
  status: FlowNodeStatus
  configured: boolean
}

export interface AutomationFlowModel {
  config: SuiteFlowConfig
  prepare: FlowStageNode
  setup: FlowStageNode
  teardown: FlowStageNode
  finish: FlowStageNode
  cases: FlowCaseNode[]
  warnings: string[]
  counts: {
    total: number
    enabled: number
    disabled: number
    passed: number
    failed: number
    error: number
    skipped: number
    pending: number
    idle: number
    byKind: Record<FlowCaseKind, number>
  }
  hasRun: boolean
  runActive: boolean
}

export interface BuildAutomationFlowInput {
  suite: FlowSuiteInput
  cases: FlowCaseInput[]
  datasets?: FlowDatasetInput[]
  envName?: string | null
  runCases?: FlowRunCaseInput[]
  run?: FlowRunSummaryInput | null
  runActive?: boolean
}

function parseDependencyIds(raw?: string | null): number[] {
  const text = (raw ?? '').trim()
  if (!text) return []
  const ids: number[] = []
  for (const token of text.split(',')) {
    const value = Number(token.trim())
    if (Number.isInteger(value) && value > 0 && !ids.includes(value)) ids.push(value)
  }
  return ids
}

function aggregateStatuses(statuses: string[]): FlowNodeStatus {
  if (!statuses.length) return 'idle'
  if (statuses.some((status) => status === 'running' || status === 'queued')) return 'pending'
  if (statuses.some((status) => status === 'error')) return 'error'
  if (statuses.some((status) => status === 'failed')) return 'failed'
  const nonSkipped = statuses.filter((status) => status !== 'skipped')
  if (!nonSkipped.length) return 'skipped'
  if (nonSkipped.every((status) => status === 'passed')) return 'passed'
  return 'error'
}

function runStatusToNodeStatus(status?: string): FlowNodeStatus {
  switch ((status ?? '').toLowerCase()) {
    case 'passed':
      return 'passed'
    case 'failed':
      return 'failed'
    case 'error':
      return 'error'
    case 'cancelled':
      return 'skipped'
    case 'running':
    case 'queued':
      return 'pending'
    default:
      return 'idle'
  }
}

function isScriptRow(name: string | undefined, tag: 'setup' | 'teardown'): boolean {
  return Boolean(name?.trim().startsWith(`[${tag}]`))
}

export function buildAutomationFlow(input: BuildAutomationFlowInput): AutomationFlowModel {
  const config = parseSuiteFlowConfig(input.suite.configJson)
  const envName = (input.envName ?? '').trim()
  const hasEnv = Boolean(input.suite.envId) || Boolean(envName)
  const hasSetup = Boolean(input.suite.setupScript?.trim())
  const hasTeardown = Boolean(input.suite.teardownScript?.trim())
  const hasRun = Boolean(input.run)
  const runActive = Boolean(input.runActive)
  const runCases = input.runCases ?? []

  const datasetMap = new Map<number, FlowDatasetInput>()
  for (const item of input.datasets ?? []) datasetMap.set(item.id, item)

  const sortedCases = input.cases
    .slice()
    .sort((a, b) => (a.sortOrder ?? 0) - (b.sortOrder ?? 0) || a.id - b.id)
  const caseNameById = new Map<number, string>()
  const orderById = new Map<number, number>()
  const enabledById = new Map<number, boolean>()
  sortedCases.forEach((item, index) => {
    caseNameById.set(item.id, item.name)
    orderById.set(item.id, index)
    enabledById.set(item.id, item.enabled)
  })

  const runByCaseId = new Map<number, FlowRunCaseInput[]>()
  const runByName = new Map<string, FlowRunCaseInput[]>()
  const setupRows: FlowRunCaseInput[] = []
  const teardownRows: FlowRunCaseInput[] = []
  for (const row of runCases) {
    if (isScriptRow(row.name, 'setup')) {
      setupRows.push(row)
      continue
    }
    if (isScriptRow(row.name, 'teardown')) {
      teardownRows.push(row)
      continue
    }
    if (typeof row.caseId === 'number' && row.caseId > 0) {
      const list = runByCaseId.get(row.caseId) ?? []
      list.push(row)
      runByCaseId.set(row.caseId, list)
    }
    if (row.name) {
      const list = runByName.get(row.name) ?? []
      list.push(row)
      runByName.set(row.name, list)
    }
  }

  const warnings: string[] = []
  if (config.parseError) warnings.push(config.parseError)

  const counts: AutomationFlowModel['counts'] = {
    total: sortedCases.length,
    enabled: 0,
    disabled: 0,
    passed: 0,
    failed: 0,
    error: 0,
    skipped: 0,
    pending: 0,
    idle: 0,
    byKind: { request: 0, python: 0, stress: 0, unknown: 0 },
  }

  const cases: FlowCaseNode[] = sortedCases.map((item, index) => {
    const order = index + 1
    const kind = normalizeCaseKind(item.kind)
    const kindLabel = FLOW_KIND_LABEL[kind]
    const tags = (item.tags ?? '')
      .split(',')
      .map((tag) => tag.trim())
      .filter(Boolean)
    const dependsOn = parseDependencyIds(item.dependsOn)
    const dependencyNames = dependsOn.map((id) => caseNameById.get(id) ?? `#${id}`)
    const nodeWarnings: string[] = []
    for (const depId of dependsOn) {
      if (!caseNameById.has(depId)) {
        nodeWarnings.push(`依赖用例 #${depId} 不存在`)
        continue
      }
      if (!enabledById.get(depId)) {
        nodeWarnings.push(`依赖用例「${caseNameById.get(depId)}」已禁用，运行时会跳过当前用例`)
      }
      if ((orderById.get(depId) ?? -1) >= index) {
        nodeWarnings.push(`依赖用例「${caseNameById.get(depId)}」排在当前用例之后，运行时会因未执行而跳过`)
      }
    }

    let datasetName: string | undefined
    let datasetRows = 1
    const badges: string[] = []
    if (item.datasetId) {
      const dataset = datasetMap.get(item.datasetId)
      if (!dataset) {
        nodeWarnings.push(`引用的数据集 #${item.datasetId} 不存在，将不注入数据`)
      } else {
        datasetName = dataset.name
        datasetRows = Math.max(1, dataset.rowCount ?? 0)
        if ((dataset.rowCount ?? 0) <= 0) nodeWarnings.push(`数据集「${dataset.name}」没有数据行`)
        badges.push(`数据集 ×${datasetRows} 行`)
      }
    }
    if (item.retryOnFailure && (item.retries ?? 0) > 0) badges.push(`重试 ×${item.retries}`)
    if (item.continueOnFailure) badges.push('失败继续')
    if (dependsOn.length) badges.push(`依赖 ${dependsOn.map((id) => `#${id}`).join(',')}`)

    const rows = runByCaseId.get(item.id) ?? runByName.get(item.name) ?? []
    let status: FlowNodeStatus
    let attempts = 0
    let durationMs = 0
    const runCaseIds: number[] = []
    if (!item.enabled) {
      status = 'disabled'
    } else if (!hasRun) {
      status = 'idle'
    } else if (rows.length) {
      status = aggregateStatuses(rows.map((row) => row.status))
      attempts = Math.max(...rows.map((row) => row.attempts ?? 0))
      durationMs = rows.reduce((sum, row) => sum + (row.durationMs ?? 0), 0)
      for (const row of rows) {
        if (typeof row.id === 'number') runCaseIds.push(row.id)
      }
      const passedRows = rows.filter((row) => row.status === 'passed').length
      if (rows.length > 1) badges.push(`${passedRows}/${rows.length} 通过`)
      if (attempts > 1) badges.push(`尝试 ×${attempts}`)
    } else {
      // 运行已结束但没有该用例的记录：被 failFast / 取消 / 套件超时跳过
      status = runActive ? 'pending' : 'skipped'
    }

    if (item.enabled) {
      counts.enabled += 1
      counts.byKind[kind] += 1
      if (status === 'passed') counts.passed += 1
      else if (status === 'failed') counts.failed += 1
      else if (status === 'error') counts.error += 1
      else if (status === 'skipped') counts.skipped += 1
      else if (status === 'pending') counts.pending += 1
      else counts.idle += 1
    } else {
      counts.disabled += 1
    }

    for (const warning of nodeWarnings) {
      warnings.push(`用例「${item.name}」：${warning}`)
    }

    return {
      caseId: item.id,
      order,
      name: item.name,
      kind,
      kindLabel,
      enabled: item.enabled,
      status,
      tags,
      dependsOn,
      dependencyNames,
      datasetName,
      datasetRows,
      attempts,
      durationMs,
      badges,
      warnings: nodeWarnings,
      runCaseIds,
    }
  })

  if (!cases.length) {
    warnings.push('套件还没有用例，请先新增用例后再运行')
  } else if (counts.enabled === 0) {
    warnings.push('套件没有启用的用例，运行时会被拒绝')
  }

  const scriptStatus = (
    configured: boolean,
    rows: FlowRunCaseInput[],
  ): FlowNodeStatus => {
    if (!configured) return 'disabled'
    if (!hasRun) return 'idle'
    if (rows.length) return aggregateStatuses(rows.map((row) => row.status))
    return runActive ? 'pending' : 'skipped'
  }

  const prepare: FlowStageNode = {
    key: 'prepare',
    title: hasEnv ? envName || '已指定环境' : '未指定环境',
    subtitle: hasEnv ? '加载环境变量与脚本' : '使用空环境运行',
    chips: [
      config.failFast ? '失败即停' : '遇错继续',
      `Cookie ${config.cookieMode === 'isolated' ? '隔离' : '共享'}`,
      ...(config.suiteTimeoutSec > 0 ? [`总超时 ${config.suiteTimeoutSec}s`] : []),
    ],
    status: 'idle',
    configured: hasEnv,
  }

  const setup: FlowStageNode = {
    key: 'setup',
    title: 'Setup 钩子',
    subtitle: hasSetup ? '运行前执行 Python 初始化' : '未配置，直接进入用例',
    chips: hasSetup ? ['已配置'] : [],
    status: scriptStatus(hasSetup, setupRows),
    configured: hasSetup,
  }

  const teardown: FlowStageNode = {
    key: 'teardown',
    title: 'Teardown 钩子',
    subtitle: hasTeardown ? '全部用例结束后执行清理' : '未配置，运行直接结束',
    chips: hasTeardown ? [config.teardownFailureFatal ? '失败致命' : '失败忽略'] : [],
    status: scriptStatus(hasTeardown, teardownRows),
    configured: hasTeardown,
  }

  const finish: FlowStageNode = {
    key: 'finish',
    title: hasRun ? '运行结果与报告' : '报告与附件',
    subtitle: input.run
      ? `通过 ${input.run.passed} · 失败 ${input.run.failed} · 跳过 ${input.run.skipped} · 错误 ${input.run.errored}`
      : '运行完成后生成 HTML 报告与附件',
    chips: input.run?.durationMs ? [`耗时 ${(input.run.durationMs / 1000).toFixed(1)}s`] : [],
    status: hasRun ? runStatusToNodeStatus(input.run?.status) : 'idle',
    configured: true,
  }

  return {
    config,
    prepare,
    setup,
    teardown,
    finish,
    cases,
    warnings,
    counts,
    hasRun,
    runActive,
  }
}
