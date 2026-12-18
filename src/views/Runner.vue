<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { message, Modal } from 'ant-design-vue'
import { open, save } from '@tauri-apps/plugin-dialog'
import {
  ArrowDownOutlined,
  ArrowUpOutlined,
  CaretRightOutlined,
  CheckOutlined,
  CodeOutlined,
  DeleteOutlined,
  DownloadOutlined,
  FolderOpenOutlined,
  HistoryOutlined,
  PlusOutlined,
  ReloadOutlined,
  SearchOutlined,
  SlidersOutlined,
  StopOutlined,
  WarningOutlined,
} from '@ant-design/icons-vue'
import AiSparkIcon from '@/components/AiSparkIcon.vue'
import PageHeader from '@/components/PageHeader.vue'
import { flyDropletFromEvent } from '@/design/droplet'
import ScriptOutputPanel from '@/components/ScriptOutputPanel.vue'
import { useAiAssistStore } from '@/stores/aiAssist'
import { runnerAnalyzePrompt } from '@/utils/aiScenarios'
import * as api from '@/api'
import { useProjectStore } from '@/stores/project'
import { useErrorDialogStore } from '@/stores/errorDialog'
import { usePageState } from '@/composables/usePageState'
import { usePageActive } from '@/composables/usePageActive'
import { formatDateTime } from '@/utils/datetime'
import {
  clearRuntimeVars,
  renderRuntimeVars,
  listRuntimeVars,
  setRuntimeVars,
  type ScriptAssertion,
  type ScriptLog,
  type ScriptRequest,
} from '@/utils/scriptRunner'
import { runScriptJob } from '@/utils/scriptHost'
import type { HttpRequestDetail, HttpResult, PoolItem, PoolSummary, RequestSearchHit } from '@/types/models'

defineOptions({ name: 'Runner' })

const router = useRouter()
const store = useProjectStore()
const errorDialog = useErrorDialogStore()

const projectId = usePageState<number | null>('runner.project-id', null)
const envId = usePageState<number | null>('runner.env-id', null)
const candidates = ref<RequestSearchHit[]>([])
const keyword = usePageState('runner.keyword', '')
const selected = usePageState<number[]>('runner.selected', [])
const iterations = usePageState('runner.iterations', 1)
const delayMs = usePageState('runner.delay-ms', 0)
const insecure = usePageState('runner.insecure', false)
const loading = ref(false)
const running = ref(false)
const stopFlag = ref(false)
const stopOnFailure = usePageState('runner.stop-on-failure', false)
const failedOnly = usePageState('runner.failed-only', false)
const elapsedMs = ref(0)
let elapsedTimer: number | undefined
let runStartedAt = 0

interface DataRow {
  [key: string]: string
}

const dataPath = ref('')
const dataRows = ref<DataRow[]>([])
const dataError = ref('')

interface RunItem {
  index: number
  iteration: number
  requestId: number
  name: string
  method: string
  url: string
  status: number
  durationMs: number
  sizeBytes: number
  passed: number
  failed: number
  error?: string
  /** 仅脚本执行失败时记录，用于区分网络 / 请求错误与脚本错误 */
  scriptError?: string
  assertions: ScriptAssertion[]
  /** 环境 / 前置 / 后置脚本的控制台输出，供结果明细查看 */
  logs: ScriptLog[]
  /** 脚本执行总耗时（环境 + 前置 + 后置） */
  scriptMs: number
  startedAt: number
}

const results = ref<RunItem[]>([])
const currentIndex = ref(0)
const totalTasks = ref(0)
const resultDetail = ref<RunItem | null>(null)
const resultCard = ref<HTMLElement | null>(null)

function isFailedItem(item: RunItem) {
  return Boolean(item.error || item.status === 0 || item.status >= 400 || item.failed > 0)
}

function startElapsedTimer() {
  stopElapsedTimer()
  elapsedTimer = window.setInterval(() => {
    if (running.value && runStartedAt) elapsedMs.value = Date.now() - runStartedAt
  }, 250)
}

function resumeElapsedTimer() {
  if (!running.value || !runStartedAt) return
  elapsedMs.value = Date.now() - runStartedAt
  startElapsedTimer()
}

function stopElapsedTimer() {
  if (elapsedTimer !== undefined) {
    window.clearInterval(elapsedTimer)
    elapsedTimer = undefined
  }
}

onBeforeUnmount(stopElapsedTimer)

// 保活缓存：离开页面暂停计时刷新，回到页面按真实开始时间补算
usePageActive(
  () => {
    if (running.value) resumeElapsedTimer()
  },
  stopElapsedTimer,
)

/* ---------- 参数池（可选）：按轮 / 按次 / 随机取值 ---------- */
/** 条目：v20 起带整行 data（旧池 / 旧接口可能没有） */
type PoolItemWithData = PoolItem & { data?: Record<string, string> }

const pools = ref<PoolSummary[]>([])
const poolId = usePageState<number | null>('runner.pool-id', null)
const poolTarget = usePageState('runner.pool-target', '')
/** 列选择：'' 取首列、'*' 注入整行、具体列名取该列 */
const poolColumn = usePageState('runner.pool-column', '')
const poolMode = usePageState<'round' | 'request' | 'random'>('runner.pool-mode', 'round')
const poolItemsList = ref<PoolItemWithData[]>([])
let poolCursor = 0

const selectedPool = computed(() => pools.value.find((item) => item.id === poolId.value) ?? null)

const poolColumnOptions = computed(() => {
  const columns = selectedPool.value?.columns ?? []
  return [
    { label: '全部列（同名注入）', value: '*' },
    ...columns.map((column) => ({ label: column, value: column })),
  ]
})

/** 池值：'*' 返回整行 data，其余返回单值 */
type PoolPick =
  | { kind: 'row'; data: Record<string, string> }
  | { kind: 'value'; value: string }

async function loadPools() {
  try {
    pools.value = await api.poolList()
  } catch {
    pools.value = []
  }
}

async function loadPoolItems(id: number | null) {
  poolItemsList.value = []
  poolCursor = 0
  if (!id) return
  try {
    const items = (await api.poolItems(id, true)) as PoolItemWithData[]
    poolItemsList.value = items.filter(
      (item) => item.enabled !== false && ((item.value ?? '') !== '' || Object.keys(item.data ?? {}).length > 0),
    )
  } catch (error) {
    message.error(String(error))
  }
}

function pickPoolValue(round: number): PoolPick | null {
  const items = poolItemsList.value
  if (!poolId.value || !items.length) return null
  if (poolColumn.value !== '*' && !poolTarget.value.trim()) return null
  const index =
    poolMode.value === 'round'
      ? round - 1
      : poolMode.value === 'random'
        ? Math.floor(Math.random() * items.length)
        : poolCursor++
  const item = items[index % items.length]
  if (!item) return null
  if (poolColumn.value === '*') {
    // 旧池 / 旧接口没有 data 时退回首列值，保证仍能渲染
    const data = item.data
    return { kind: 'row', data: data && Object.keys(data).length ? data : { value: item.value ?? '' } }
  }
  const value = poolColumn.value ? item.data?.[poolColumn.value] ?? item.value : item.value
  return value != null && value !== '' ? { kind: 'value', value } : null
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

async function loadProjectContext(id: number, resetSelection: boolean) {
  if (resetSelection) {
    selected.value = []
    envId.value = null
  }
  candidates.value = []
  if (!id) return
  loading.value = true
  try {
    await store.openProject(id)
    candidates.value = await api.requestOptions(id)
    // 只保留仍然存在的已选接口，避免恢复的旧选择触发不存在的请求
    const existing = new Set(candidates.value.map((item) => item.id))
    selected.value = selected.value.filter((itemId) => existing.has(itemId))
    const active = store.environments.find((env) => env.isActive)
    if (!envId.value || !store.environments.some((env) => env.id === envId.value)) {
      envId.value = active?.id ?? store.environments[0]?.id ?? null
    }
  } catch (e) {
    message.error(String(e))
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  await store.loadProjects()
  const valid = projectId.value && store.projects.some((item) => item.id === projectId.value)
  if (!valid && store.projects.length) {
    // 赋值触发下方 watch，由 watch 负责加载上下文
    projectId.value = store.projects[0].id
  } else if (projectId.value) {
    await loadProjectContext(projectId.value, false)
  }
  await loadPools()
  if (poolId.value) await loadPoolItems(poolId.value)
})

watch(projectId, async (id) => {
  await loadProjectContext(id ?? 0, true)
})

const filtered = computed(() => {
  const key = keyword.value.trim().toLowerCase()
  if (!key) return candidates.value
  return candidates.value.filter(
    (item) =>
      item.name.toLowerCase().includes(key) ||
      item.url.toLowerCase().includes(key) ||
      item.collectionName.toLowerCase().includes(key),
  )
})

const selectedRequests = computed(() =>
  selected.value
    .map((id) => candidates.value.find((item) => item.id === id))
    .filter((item): item is RequestSearchHit => !!item),
)

/* ---------- 另存为测试套件（迁移 M1） ---------- */
const suiteSave = reactive({ open: false, saving: false, name: '' })

function openSuiteSave() {
  if (!selectedRequests.value.length) {
    message.warning('先勾选要保存的接口')
    return
  }
  const project = store.projects.find((item) => item.id === projectId.value)
  suiteSave.name = `${project?.name ?? '批量运行'} 冒烟套件`
  suiteSave.open = true
}

async function saveAsSuite() {
  if (!projectId.value || !suiteSave.name.trim()) {
    message.warning('请填写套件名称')
    return
  }
  suiteSave.saving = true
  try {
    const suiteId = await api.testSuiteSave({
      projectId: projectId.value,
      name: suiteSave.name.trim(),
      envId: envId.value ?? undefined,
    })
    // 数据文件内联进套件，跨机器打开仍可用；读取失败不阻塞套件创建
    let datasetId: number | undefined
    if (dataRows.value.length && dataPath.value) {
      try {
        const content = await api.fileReadText(dataPath.value)
        datasetId = await api.testDatasetSave({
          suiteId,
          name: dataPath.value.split(/[\\/]/).pop() || '数据集',
          format: dataPath.value.toLowerCase().endsWith('.json') ? 'json' : 'csv',
          content,
        })
      } catch {
        datasetId = undefined
      }
    }
    let order = 0
    for (const item of selectedRequests.value) {
      const detail = await api.requestGet(item.id)
      await api.testCaseSave({
        suiteId,
        name: item.name,
        kind: 'request',
        requestId: item.id,
        datasetId,
        sortOrder: order++,
        tags: 'migrated',
        assertionsJson: detail.assertions?.trim() || undefined,
      })
    }
    suiteSave.open = false
    // 预检：把 JS 钩子 / 环境脚本 / 未执行断言字段等跳过项明确告知
    const report = await api.testPreflight(suiteId, envId.value ?? undefined).catch(() => null)
    const warnings = report?.items.filter((item) => item.level === 'warning') ?? []
    const hint = warnings.length
      ? `预检提示 ${warnings.length} 项：\n${warnings
          .slice(0, 5)
          .map((item) => `${item.caseName ? item.caseName + '：' : ''}${item.message}`)
          .join('\n')}`
      : '预检通过。接口自带的 JS 前置 / 后置与环境脚本不会在套件中执行，如需迁移请改写为 Python 钩子。'
    Modal.info({
      title: '测试套件已创建',
      content: `${suiteSave.name.trim()} · ${selectedRequests.value.length} 个用例\n${hint}`,
      okText: '去测试场景',
      onOk: () => router.push('/automation'),
    })
  } finally {
    suiteSave.saving = false
  }
}

const envVars = computed<Record<string, string>>(() => {
  const env = store.environments.find((item) => item.id === envId.value)
  if (!env) return {}
  return Object.fromEntries(env.variables.map((item) => [item.key, item.value ?? '']))
})

const envScript = computed(() => store.environments.find((item) => item.id === envId.value)?.script ?? '')

const summary = computed(() => {
  const list = results.value
  const total = list.length
  const failed = list.filter(isFailedItem).length
  const passed = total - failed
  const assertions = list.reduce((sum, item) => sum + item.passed + item.failed, 0)
  const assertionFailed = list.reduce((sum, item) => sum + item.failed, 0)
  const logs = list.reduce((sum, item) => sum + item.logs.length, 0)
  const logErrors = list.reduce(
    (sum, item) => sum + item.logs.filter((log) => log.level === 'error').length,
    0,
  )
  const itemsWithLogs = list.filter((item) => item.logs.length > 0).length
  const avg = total ? list.reduce((sum, item) => sum + item.durationMs, 0) / total : 0
  return { total, passed, failed, assertions, assertionFailed, logs, logErrors, itemsWithLogs, avg }
})

const passRate = computed(() =>
  summary.value.total ? Math.round((summary.value.passed / summary.value.total) * 100) : 0,
)

const progressPercent = computed(() => {
  const total = totalTasks.value || plannedTasks.value
  if (!total) return 0
  return Math.min(100, Math.round((results.value.length / total) * 100))
})

const visibleResults = computed(() =>
  failedOnly.value ? results.value.filter(isFailedItem) : results.value,
)

const resultEmptyText = computed(() =>
  failedOnly.value && results.value.length ? '没有失败的执行记录' : '还没有执行结果',
)

interface RequestStatSummary {
  key: string
  requestId: number
  name: string
  total: number
  passed: number
  failed: number
  avgMs: number
}

const requestStats = computed<RequestStatSummary[]>(() => {
  const map = new Map<
    string,
    { requestId: number; name: string; total: number; passed: number; failed: number; totalMs: number }
  >()
  for (const item of results.value) {
    const key = `${item.requestId}:${item.name}`
    const stat =
      map.get(key) ??
      { requestId: item.requestId, name: item.name, total: 0, passed: 0, failed: 0, totalMs: 0 }
    stat.total += 1
    if (isFailedItem(item)) stat.failed += 1
    else stat.passed += 1
    stat.totalMs += item.durationMs
    map.set(key, stat)
  }
  return [...map.entries()].map(([key, stat]) => ({
    key,
    requestId: stat.requestId,
    name: stat.name,
    total: stat.total,
    passed: stat.passed,
    failed: stat.failed,
    avgMs: stat.total ? Math.round(stat.totalMs / stat.total) : 0,
  }))
})

const aiAssist = useAiAssistStore()

function aiAnalyzeResults() {
  if (!results.value.length) {
    message.warning('还没有可分析的执行结果')
    return
  }
  void aiAssist.show({
    title: '批量执行结果分析',
    prompt: runnerAnalyzePrompt(
      { ...summary.value, passRate: passRate.value, requestStats: requestStats.value },
      results.value,
    ),
    source: 'test-run',
    hint: `共 ${summary.value.total} 次执行，失败 ${summary.value.failed} 次，断言失败 ${summary.value.assertionFailed} 条`,
  })
}

const plannedTasks = computed(() => {
  const rows = dataRows.value.length
  const rounds = rows || iterations.value
  return selected.value.length * rounds
})

function toggle(id: number) {
  const index = selected.value.indexOf(id)
  if (index >= 0) selected.value.splice(index, 1)
  else selected.value.push(id)
}

function move(index: number, delta: number) {
  const target = index + delta
  if (target < 0 || target >= selected.value.length) return
  const list = [...selected.value]
  const [item] = list.splice(index, 1)
  list.splice(target, 0, item)
  selected.value = list
}

function selectAll() {
  selected.value = filtered.value.map((item) => item.id)
}

function clearAll() {
  selected.value = []
}

/* ---------- 数据文件 ---------- */
async function pickDataFile() {
  const picked = await open({
    multiple: false,
    title: '选择数据文件（CSV 或 JSON）',
    filters: [
      { name: '数据文件', extensions: ['csv', 'json'] },
    ],
  })
  if (typeof picked !== 'string') return
  try {
    const text = await api.fileReadText(picked)
    const isJson = picked.toLowerCase().endsWith('.json')
    if (isJson) {
      const parsed = JSON.parse(text)
      if (!Array.isArray(parsed) || !parsed.every((row) => row && typeof row === 'object')) {
        throw new Error('JSON 需为对象数组，例如 [{"username":"a"},{"username":"b"}]')
      }
      dataRows.value = parsed.map((row) =>
        Object.fromEntries(Object.entries(row).map(([key, value]) => [key, String(value ?? '')])),
      )
    } else {
      dataRows.value = parseCsv(text)
    }
    if (!dataRows.value.length) throw new Error('文件中没有可用数据行')
    dataPath.value = picked
    dataError.value = ''
    message.success(`已加载 ${dataRows.value.length} 行数据`)
  } catch (e) {
    dataRows.value = []
    dataPath.value = ''
    dataError.value = e instanceof Error ? e.message : String(e)
    message.error(dataError.value)
  }
}

function clearDataFile() {
  dataRows.value = []
  dataPath.value = ''
  dataError.value = ''
}

/** 解析 CSV（支持双引号包裹与转义，首行为表头） */
function parseCsv(text: string): DataRow[] {
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  for (let i = 0; i < text.length; i += 1) {
    const char = text[i]
    if (quoted) {
      if (char === '"') {
        if (text[i + 1] === '"') {
          cell += '"'
          i += 1
        } else {
          quoted = false
        }
      } else {
        cell += char
      }
      continue
    }
    if (char === '"') {
      quoted = true
    } else if (char === ',') {
      row.push(cell)
      cell = ''
    } else if (char === '\n') {
      row.push(cell)
      rows.push(row)
      row = []
      cell = ''
    } else if (char !== '\r') {
      cell += char
    }
  }
  if (cell || row.length) {
    row.push(cell)
    rows.push(row)
  }
  const cleaned = rows.filter((item) => item.some((value) => value.trim() !== ''))
  if (cleaned.length < 2) return []
  const header = cleaned[0].map((item) => item.trim())
  return cleaned.slice(1).map((values) => {
    const record: DataRow = {}
    header.forEach((key, index) => {
      record[key] = (values[index] ?? '').trim()
    })
    return record
  })
}

watch(poolId, (id) => {
  // 切换池时列选择回到旧行为，并重新拉取条目
  poolColumn.value = ''
  void loadPoolItems(id)
})

watch(poolColumn, () => {
  // 列选择变化时重新加载，确保拿到当前池最新条目
  void loadPoolItems(poolId.value)
})

/* ---------- 执行 ---------- */
function applyData(text: string, row: DataRow | null): string {
  if (!row) return text
  return text.replace(/\{\{\s*([\w.-]+)\s*\}\}/g, (raw, key: string) =>
    Object.prototype.hasOwnProperty.call(row, key) ? row[key] : raw,
  )
}

function toScriptRequest(detail: HttpRequestDetail): ScriptRequest {
  const headers: Record<string, string> = {}
  detail.headers.filter((item) => item.enabled && item.key).forEach((item) => {
    headers[item.key] = item.value
  })
  const params: Record<string, string> = {}
  detail.params.filter((item) => item.enabled && item.key).forEach((item) => {
    params[item.key] = item.value
  })
  return {
    method: detail.method,
    url: detail.url,
    headers,
    params,
    bodyType: detail.bodyType,
    body: detail.body,
  }
}

async function start() {
  if (!selected.value.length) {
    message.warning('请先选择要执行的接口')
    return
  }
  if (plannedTasks.value > 5000) {
    message.warning('单次执行超过 5000 次，请减少接口数量或迭代次数')
    return
  }
  if (poolId.value && poolColumn.value !== '*' && !poolTarget.value.trim()) {
    message.warning('已选择参数池，请填写占位符名（请求里用 {{名字}} 引用）')
    return
  }
  if (poolId.value && !poolItemsList.value.length) {
    message.warning('所选参数池没有可用条目，请先在数据池导入')
    return
  }
  poolCursor = 0
  results.value = []
  resultDetail.value = null
  stopFlag.value = false
  running.value = true
  currentIndex.value = 0
  totalTasks.value = plannedTasks.value
  runStartedAt = Date.now()
  elapsedMs.value = 0
  startElapsedTimer()
  clearRuntimeVars()
  // 结果区在编辑区下方，开始执行时滚到结果区让用户立即看到进度与输出
  nextTick(() => resultCard.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))

  let failedStop = false
  const rounds = dataRows.value.length || iterations.value
  try {
    for (let round = 1; round <= rounds && !stopFlag.value; round += 1) {
      const row = dataRows.value.length ? dataRows.value[round - 1] : null
      for (const requestId of selected.value) {
        if (stopFlag.value) break
        currentIndex.value += 1
        await runOne(requestId, round, row)
        const last = results.value[results.value.length - 1]
        if (stopOnFailure.value && last && isFailedItem(last)) {
          failedStop = true
          stopFlag.value = true
          break
        }
        if (delayMs.value > 0) {
          await new Promise((resolve) => setTimeout(resolve, delayMs.value))
        }
      }
    }
    if (failedStop) {
      message.warning(`遇到失败已停止执行（已执行 ${results.value.length} 次）`)
    } else if (stopFlag.value) message.info('已停止执行')
    else message.success('批量执行完成')
  } catch (e) {
    const env = store.environments.find((item) => item.id === envId.value)
    errorDialog.show({
      title: '批量执行失败',
      error: e,
      context: [
        { label: '项目', value: store.currentProject?.name ?? '—' },
        { label: '接口数', value: `${selected.value.length} 个` },
        { label: '轮次', value: `${dataRows.value.length || iterations.value} 轮` },
        { label: '环境', value: env?.name ?? '未选择' },
        { label: '数据文件', value: dataPath.value || '未使用' },
      ],
    })
  } finally {
    if (runStartedAt) elapsedMs.value = Date.now() - runStartedAt
    stopElapsedTimer()
    running.value = false
  }
}

function stop() {
  stopFlag.value = true
}

async function runOne(requestId: number, round: number, row: DataRow | null) {
  const detail = await api.requestGet(requestId)
  const poolPick = pickPoolValue(round)
  const targetName = poolTarget.value.trim()
  const poolPattern = targetName
    ? new RegExp(`\\{\\{\\s*${escapeRegExp(targetName)}\\s*\\}\\}`, 'g')
    : null
  if (!detail.auth) {
    detail.auth = { kind: 'none', token: '', username: '', password: '', key: '', value: '', addTo: 'header' }
  }
  let outgoing = toScriptRequest(detail)
  const logs: ScriptLog[] = []
  let scriptMs = 0

  if (envScript.value.trim()) {
    const envResult = await runScriptJob({
      phase: 'env',
      code: envScript.value,
      request: outgoing,
      env: envVars.value,
      vars: listRuntimeVars(),
    })
    logs.push(...envResult.logs)
    scriptMs += envResult.durationMs
    if (envResult.error) {
      const error = `环境脚本执行失败：${envResult.error}`
      pushFailure(detail, round, error, { logs, scriptMs, scriptError: error })
      return
    }
    setRuntimeVars(envResult.vars)
    outgoing = envResult.request
  }
  if (detail.preScript?.trim()) {
    const preResult = await runScriptJob({
      phase: 'pre',
      code: detail.preScript,
      request: outgoing,
      env: envVars.value,
      vars: listRuntimeVars(),
    })
    logs.push(...preResult.logs)
    scriptMs += preResult.durationMs
    if (preResult.error) {
      const error = `前置脚本执行失败：${preResult.error}`
      pushFailure(detail, round, error, { logs, scriptMs, scriptError: error })
      return
    }
    setRuntimeVars(preResult.vars)
    outgoing = preResult.request
  }

  const render = (text: string) => {
    let out = applyData(renderRuntimeVars(text), row)
    // 池值优先级最高：整行注入时按列名替换，指定列时替换单个占位符
    if (poolPick?.kind === 'row') {
      for (const [key, value] of Object.entries(poolPick.data)) {
        out = out.replace(new RegExp(`\\{\\{\\s*${escapeRegExp(key)}\\s*\\}\\}`, 'g'), value)
      }
    } else if (poolPick?.kind === 'value' && poolPattern) {
      out = out.replace(poolPattern, poolPick.value)
    }
    return out
  }
  const renderAuth = detail.auth
    ? {
        ...detail.auth,
        token: render(detail.auth.token ?? ''),
        username: render(detail.auth.username ?? ''),
        password: render(detail.auth.password ?? ''),
        key: render(detail.auth.key ?? ''),
        value: render(detail.auth.value ?? ''),
      }
    : detail.auth
  let result: HttpResult
  try {
    result = await api.sendRequest({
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
      envId: envId.value,
      insecure: insecure.value,
      timeoutMs: 30000,
      auth: renderAuth,
      cookieEnabled: true,
    })
  } catch (e) {
    pushFailure(detail, round, String(e), { logs, scriptMs, url: render(outgoing.url), method: outgoing.method })
    return
  }

  const item: RunItem = {
    index: results.value.length + 1,
    iteration: round,
    requestId: detail.id ?? 0,
    name: detail.name,
    method: outgoing.method,
    url: render(outgoing.url),
    status: result.status,
    durationMs: result.durationMs,
    sizeBytes: result.sizeBytes,
    passed: 0,
    failed: 0,
    error: result.error ?? undefined,
    assertions: [],
    logs,
    scriptMs,
    startedAt: Date.now(),
  }

  if (detail.postScript?.trim() && !result.error) {
    const postResult = await runScriptJob({
      phase: 'post',
      code: detail.postScript,
      request: outgoing,
      response: result,
      env: envVars.value,
      vars: listRuntimeVars(),
    })
    if (!postResult.error) setRuntimeVars(postResult.vars)
    item.assertions = postResult.assertions
    item.passed = postResult.assertions.filter((a) => a.passed).length
    item.failed = postResult.assertions.filter((a) => !a.passed).length
    item.logs.push(...postResult.logs)
    item.scriptMs += postResult.durationMs
    if (postResult.error) {
      item.error = `后置脚本执行失败：${postResult.error}`
      item.scriptError = item.error
    }
  }

  results.value.push(item)
}

function pushFailure(
  detail: HttpRequestDetail,
  round: number,
  error: string,
  extra?: {
    logs?: ScriptLog[]
    scriptMs?: number
    url?: string
    method?: string
    scriptError?: string
  },
) {
  results.value.push({
    index: results.value.length + 1,
    iteration: round,
    requestId: detail.id ?? 0,
    name: detail.name,
    method: extra?.method ?? detail.method,
    url: extra?.url ?? detail.url,
    status: 0,
    durationMs: 0,
    sizeBytes: 0,
    passed: 0,
    failed: 0,
    error,
    scriptError: extra?.scriptError,
    assertions: [],
    logs: extra?.logs ?? [],
    scriptMs: extra?.scriptMs ?? 0,
    startedAt: Date.now(),
  })
}

async function exportResult() {
  if (!results.value.length) return
  const target = await save({
    title: '导出批量执行结果',
    defaultPath: `runner-${formatDateTime(Date.now()).replace(/[: ]/g, '-')}.json`,
    filters: [{ name: 'JSON', extensions: ['json'] }],
  })
  if (!target) return
  const payload = {
    exportedAt: formatDateTime(Date.now()),
    project: store.projects.find((item) => item.id === projectId.value)?.name ?? '',
    environment: store.environments.find((item) => item.id === envId.value)?.name ?? '',
    iterations: dataRows.value.length || iterations.value,
    dataRows: dataRows.value.length,
    summary: summary.value,
    items: results.value,
  }
  try {
    await api.fileWriteText(target, JSON.stringify(payload, null, 2))
    message.success('已导出执行结果')
  } catch (e) {
    message.error(String(e))
  }
}

function statusClass(item: RunItem) {
  return isFailedItem(item) ? 'bad' : 'ok'
}

function failureText(item: RunItem) {
  const names = item.assertions.filter((a) => !a.passed).map((a) => a.name)
  return names.length ? names.join('、') : '-'
}

function hasErrorLogs(item: RunItem) {
  return item.logs.some((log) => log.level === 'error')
}

function openRequest(id: number) {
  if (!id) return
  void router.push(`/request/${id}`)
}

/* ---------- 运行控制台：进度环 / 结果环 / 启动水滴 ---------- */
const RUN_RING_LEN = 239
const PASS_RING_LEN = 264
const ringOffset = computed(() => RUN_RING_LEN * (1 - progressPercent.value / 100))
const passRingOffset = computed(() => PASS_RING_LEN * (1 - passRate.value / 100))
const dataFileName = computed(() => dataPath.value.split(/[\\/]/).pop() || dataPath.value)

function onStartClick(event: MouseEvent) {
  flyDropletFromEvent(event, '.result-card')
  void start()
}
</script>

<template>
  <div class="page runner-page">
    <PageHeader
      title="批量运行"
      subtitle="按顺序批量执行接口，支持 CSV / JSON 数据驱动与脚本断言汇总；环境、前置、后置脚本输出均可在执行详情中查看"
    >
      <a-button :disabled="!results.length" @click="aiAnalyzeResults">
        <template #icon><AiSparkIcon /></template>
        AI 分析结果
      </a-button>
      <a-button :disabled="running" @click="router.push('/history')">
        <template #icon><HistoryOutlined /></template>
        查看历史记录
      </a-button>
    </PageHeader>

    <!-- 运行控制台 -->
    <div
      class="fm-card glass-focal run-bar"
      :class="{
        running,
        done: !running && results.length > 0,
        failed: !running && results.length > 0 && summary.failed > 0,
      }"
    >
      <div class="run-orb">
        <svg class="run-ring" viewBox="0 0 88 88" aria-hidden="true">
          <circle class="ring-track" cx="44" cy="44" r="38" />
          <circle
            class="ring-value"
            cx="44"
            cy="44"
            r="38"
            :stroke-dasharray="RUN_RING_LEN"
            :stroke-dashoffset="ringOffset"
          />
        </svg>
        <span class="run-orb-core">
          <template v-if="running">
            <span class="orb-pct mono">{{ progressPercent }}<i>%</i></span>
          </template>
          <template v-else-if="results.length">
            <CheckOutlined />
          </template>
          <CaretRightOutlined v-else />
        </span>
      </div>

      <div class="run-copy">
        <div class="run-state">
          <span class="pulse-dot" />
          <span>{{
            running
              ? '批量执行中'
              : results.length
                ? summary.failed
                  ? '执行完成 · 存在失败'
                  : '执行完成 · 全部通过'
                : '准备就绪'
          }}</span>
          <span class="run-plan">计划执行 {{ plannedTasks }} 次</span>
        </div>
        <div class="run-title">
          {{ running ? '正在批量执行' : results.length ? '执行完成' : '准备开始批量执行' }}
        </div>
        <div class="run-meta">
          <span><b>{{ selected.length }}</b> 个接口</span>
          <i class="sep" />
          <span>{{ dataRows.length ? `数据文件驱动 ${dataRows.length} 轮` : `迭代 ${iterations} 轮` }}</span>
          <i class="sep" />
          <span>{{ store.environments.find((e) => e.id === envId)?.name || '未选择环境' }}</span>
          <i class="sep" />
          <span>请求间隔 {{ delayMs }} ms</span>
        </div>
      </div>

      <div class="run-bar-actions">
        <a-button :disabled="running || !selected.length" @click="openSuiteSave">另存为测试套件</a-button>
        <a-button v-if="!running" type="primary" class="run-start" :disabled="!selected.length" @click="onStartClick">
          <template #icon><CaretRightOutlined /></template>
          开始执行
        </a-button>
        <a-button v-else danger class="run-start" @click="stop">
          <template #icon><StopOutlined /></template>
          停止执行
        </a-button>
      </div>

      <div v-if="running || results.length" class="run-progress">
        <div class="progress-track">
          <span class="progress-fill" :style="{ width: `${progressPercent}%` }" />
        </div>
        <span class="run-progress-meta mono">
          {{ results.length }} / {{ totalTasks || plannedTasks }} · {{ progressPercent }}%
          <template v-if="running"> · 执行中 {{ currentIndex }} / {{ totalTasks }} · 已用时 {{ (elapsedMs / 1000).toFixed(1) }}s</template>
          <template v-else-if="elapsedMs"> · 总用时 {{ (elapsedMs / 1000).toFixed(1) }}s</template>
        </span>
      </div>
    </div>

    <div class="workspace">
      <aside class="fm-card config-panel">
        <div class="side-head">
          <div class="side-title">
            <span class="side-icon"><SlidersOutlined /></span>
            <h2>执行配置</h2>
          </div>
          <p class="side-note">离开页面后再回来保留当前配置</p>
        </div>

        <div class="cfg-section">
          <div class="cfg-label">运行环境</div>
          <div class="cfg-row">
            <span class="cfg-key">项目</span>
            <a-select
              v-model:value="projectId"
              :disabled="running"
              :options="store.projects.map((p) => ({ label: p.name, value: p.id }))"
              placeholder="选择项目"
            />
          </div>
          <div class="cfg-row">
            <span class="cfg-key">环境</span>
            <a-select
              v-model:value="envId"
              allow-clear
              :disabled="running"
              placeholder="不使用环境"
              :options="store.environments.map((e) => ({ label: e.name, value: e.id }))"
            />
          </div>
        </div>

        <div class="cfg-section">
          <div class="cfg-label">
            <span>数据驱动</span>
            <a-button v-if="dataRows.length" size="small" type="text" danger class="cfg-clear" @click="clearDataFile">
              清除
            </a-button>
          </div>
          <button type="button" class="data-drop" :class="{ loaded: dataRows.length > 0 }" :disabled="running" @click="pickDataFile">
            <span class="data-drop-icon"><FolderOpenOutlined /></span>
            <span class="data-drop-copy">
              <b :title="dataPath">{{ dataPath ? dataFileName : '选择 CSV / JSON 数据文件' }}</b>
              <em>
                {{
                  dataRows.length
                    ? `${dataRows.length} 行 · ${Object.keys(dataRows[0]).join(' / ')}`
                    : dataPath
                      ? '未解析到数据行'
                      : '可选：按数据行驱动每一轮参数'
                }}
              </em>
            </span>
          </button>
          <div v-if="dataError" class="data-error">{{ dataError }}</div>
          <div class="cfg-pair">
            <div class="cfg-cell">
              <span class="field-label">迭代次数</span>
              <a-input-number
                v-model:value="iterations"
                :min="1"
                :max="1000"
                class="num wide"
                :disabled="running || dataRows.length > 0"
              />
            </div>
            <div class="cfg-cell">
              <span class="field-label">请求间隔</span>
              <div class="input-unit">
                <a-input-number
                  v-model:value="delayMs"
                  :min="0"
                  :max="60000"
                  :step="100"
                  class="num wide"
                  :disabled="running"
                />
                <span class="unit">ms</span>
              </div>
            </div>
          </div>
          <span v-if="dataRows.length" class="hint">数据文件驱动，共 {{ dataRows.length }} 轮</span>
        </div>

        <div class="cfg-section">
          <div class="cfg-label">
            <span>参数池</span>
            <span class="cfg-optional">可选</span>
          </div>
          <a-select
            v-model:value="poolId"
            allow-clear
            :disabled="running"
            placeholder="不使用参数池"
            :options="pools.map((p) => ({ label: p.name, value: p.id }))"
          />
          <div v-if="poolId" class="pool-body">
            <div class="pool-row">
              <a-select
                v-if="selectedPool?.columns?.length"
                v-model:value="poolColumn"
                :disabled="running"
                placeholder="默认（首列）"
                :options="poolColumnOptions"
              />
              <a-input
                v-if="poolColumn !== '*'"
                v-model:value="poolTarget"
                :disabled="running"
                placeholder="占位符名，如 phone"
              />
              <span v-else class="hint">列名即变量名</span>
              <a-select
                v-model:value="poolMode"
                :disabled="running"
                :options="[
                  { label: '每轮固定', value: 'round' },
                  { label: '每次执行轮换', value: 'request' },
                  { label: '随机', value: 'random' },
                ]"
              />
            </div>
            <span class="hint">
              URL / Query / Header / Body / 认证字段里写 &#123;&#123;占位符名&#125;&#125; 即可取池值；选「全部列」时列名即变量名，批量运行只取值，不做 401 刷新
            </span>
          </div>
        </div>

        <div class="cfg-section">
          <div class="cfg-label">执行选项</div>
          <div class="opt-list">
            <a-checkbox v-model:checked="insecure" :disabled="running" class="opt-tile">
              <span class="opt-copy">
                <span class="opt-title">忽略证书校验</span>
                <span class="opt-hint">跳过 TLS 校验，适合自签证书环境</span>
              </span>
            </a-checkbox>
            <a-checkbox v-model:checked="stopOnFailure" :disabled="running" class="opt-tile">
              <span class="opt-copy">
                <span class="opt-title">遇到失败立即停止</span>
                <span class="opt-hint">首次失败或断言不通过后不再执行后续任务</span>
              </span>
            </a-checkbox>
          </div>
        </div>
      </aside>

      <div class="work-col">
        <section class="fm-card composer-panel">
          <div class="card-head">
            <div class="card-title">
              <h2>接口与执行队列</h2>
              <span class="card-sub">从左侧接口库勾选接口，右侧按顺序编排执行</span>
            </div>
            <div class="composer-stats">
              <span class="stat-inline">已选 <b class="mono">{{ selected.length }}</b></span>
              <span class="stat-inline muted">接口库 {{ candidates.length }}</span>
            </div>
          </div>

          <div class="composer-grid">
            <div class="picker-col">
              <div class="col-head">
                <span class="col-title">接口库</span>
                <div class="col-actions">
                  <button type="button" class="text-act" @click="selectAll">全选</button>
                  <button type="button" class="text-act" @click="clearAll">清空</button>
                </div>
              </div>
              <a-input
                v-model:value="keyword"
                allow-clear
                placeholder="搜索接口名称 / URL / 集合"
                class="search-box"
              >
                <template #prefix><SearchOutlined /></template>
              </a-input>
              <a-spin :spinning="loading">
                <div class="list">
                  <div
                    v-for="item in filtered"
                    :key="item.id"
                    class="list-item"
                    :class="{ active: selected.includes(item.id) }"
                    @click="toggle(item.id)"
                  >
                    <span class="method mono" :class="`m-${item.method.toLowerCase()}`">{{ item.method }}</span>
                    <div class="item-copy">
                      <span class="name">{{ item.name }}</span>
                      <span class="path">{{ item.collectionName }}</span>
                    </div>
                    <span class="pick-mark" :class="{ on: selected.includes(item.id) }">
                      <CheckOutlined />
                    </span>
                  </div>
                  <div v-if="!filtered.length" class="empty-hint">没有匹配的接口</div>
                </div>
              </a-spin>
            </div>

            <div class="order-col">
              <div class="col-head">
                <span class="col-title">
                  执行队列
                  <span class="count-badge mono">{{ selectedRequests.length }}</span>
                </span>
                <span class="col-hint">按顺序执行</span>
              </div>
              <div class="order-list">
                <div v-for="(item, index) in selectedRequests" :key="item.id" class="order-item">
                  <span class="index mono">{{ String(index + 1).padStart(2, '0') }}</span>
                  <span class="method mono" :class="`m-${item.method.toLowerCase()}`">{{ item.method }}</span>
                  <span class="name">{{ item.name }}</span>
                  <div class="order-actions">
                    <a-button
                      size="small"
                      type="text"
                      class="icon-btn"
                      title="上移"
                      :disabled="index === 0"
                      @click="move(index, -1)"
                    >
                      <template #icon><ArrowUpOutlined /></template>
                    </a-button>
                    <a-button
                      size="small"
                      type="text"
                      class="icon-btn"
                      title="下移"
                      :disabled="index === selectedRequests.length - 1"
                      @click="move(index, 1)"
                    >
                      <template #icon><ArrowDownOutlined /></template>
                    </a-button>
                    <a-button size="small" type="text" class="icon-btn" danger title="移出队列" @click="toggle(item.id)">
                      <template #icon><DeleteOutlined /></template>
                    </a-button>
                  </div>
                </div>
                <div v-if="!selectedRequests.length" class="queue-empty">
                  <div class="queue-empty-icon"><PlusOutlined /></div>
                  <div class="queue-empty-title">执行队列为空</div>
                  <div class="queue-empty-desc">从左侧接口库勾选接口，在这里调整执行顺序</div>
                </div>
              </div>
            </div>
          </div>
        </section>

        <section ref="resultCard" class="fm-card result-card" :class="{ 'has-results': results.length > 0 }">
          <div class="card-head">
            <div class="card-title">
              <h2>执行结果</h2>
              <span v-if="results.length" class="card-sub">共 {{ summary.total }} 条记录</span>
              <span v-else class="card-sub">运行后在这里查看汇总与逐条明细</span>
            </div>
            <div class="result-tools">
              <div class="filter-seg" role="group" aria-label="结果筛选">
                <button
                  type="button"
                  class="seg-btn"
                  :class="{ active: !failedOnly }"
                  :disabled="!results.length"
                  @click="failedOnly = false"
                >
                  全部
                </button>
                <button
                  type="button"
                  class="seg-btn"
                  :class="{ active: failedOnly, bad: summary.failed > 0 }"
                  :disabled="!results.length"
                  @click="failedOnly = true"
                >
                  仅失败 <span class="mono">{{ summary.failed }}</span>
                </button>
              </div>
              <a-button size="small" :disabled="!results.length" @click="exportResult">
                <template #icon><DownloadOutlined /></template>
                导出 JSON
              </a-button>
              <a-button size="small" :disabled="running || !results.length" @click="results = []">
                <template #icon><ReloadOutlined /></template>
                清空
              </a-button>
            </div>
          </div>

          <div class="result-overview" :class="{ empty: !results.length, 'tone-bad': results.length > 0 && summary.failed > 0 }">
            <div class="pass-ring">
              <svg viewBox="0 0 100 100" aria-hidden="true">
                <circle class="ring-track" cx="50" cy="50" r="42" />
                <circle
                  class="ring-value"
                  cx="50"
                  cy="50"
                  r="42"
                  :stroke-dasharray="PASS_RING_LEN"
                  :stroke-dashoffset="passRingOffset"
                />
              </svg>
              <div class="pass-ring-core">
                <span class="pass-ring-num mono">{{ passRate }}<small>%</small></span>
                <span class="pass-ring-label">通过率</span>
              </div>
            </div>
            <div :key="summary.total" class="stat-grid">
              <div class="stat-item">
                <span class="stat-label">总次数</span>
                <span class="stat-value mono">{{ summary.total }}</span>
              </div>
              <div class="stat-item ok">
                <span class="stat-label">通过</span>
                <span class="stat-value mono">{{ summary.passed }}</span>
              </div>
              <div class="stat-item bad">
                <span class="stat-label">失败</span>
                <span class="stat-value mono">{{ summary.failed }}</span>
              </div>
              <div class="stat-item">
                <span class="stat-label">断言通过 / 失败</span>
                <span class="stat-value mono">
                  {{ summary.assertions - summary.assertionFailed }}<small>/ {{ summary.assertionFailed }}</small>
                </span>
              </div>
              <div class="stat-item">
                <span class="stat-label">平均耗时</span>
                <span class="stat-value mono">{{ summary.avg.toFixed(0) }}<small>ms</small></span>
              </div>
            </div>
          </div>

          <div v-if="summary.logs" class="script-note">
            <CodeOutlined />
            <span>
              脚本共输出 <b>{{ summary.logs }}</b> 条日志（{{ summary.itemsWithLogs }} 次执行）
              <template v-if="summary.logErrors">，其中 <b class="bad">{{ summary.logErrors }}</b> 条 error</template>；点击结果行「详情」可查看环境 / 前置 / 后置脚本输出与断言
            </span>
          </div>

          <div v-if="requestStats.length" class="request-stats">
            <div class="stats-head">按接口汇总</div>
            <div class="stats-list">
              <div
                v-for="stat in requestStats"
                :key="stat.key"
                class="stat-row"
                :class="{ bad: stat.failed > 0 }"
              >
                <span class="stat-name" :title="stat.name">{{ stat.name }}</span>
                <span class="stat-bar">
                  <i :style="{ width: stat.total ? `${Math.round((stat.passed / stat.total) * 100)}%` : '0%' }" />
                </span>
                <span class="stat-num mono">{{ stat.passed }}/{{ stat.total }}</span>
                <span class="stat-avg mono">{{ stat.avgMs }} ms</span>
              </div>
            </div>
          </div>

          <div class="result-table">
            <a-table
              :data-source="visibleResults"
              :pagination="{ pageSize: 20, size: 'small', hideOnSinglePage: true }"
              size="small"
              row-key="index"
              :scroll="{ x: 640, y: 320 }"
              :locale="{ emptyText: resultEmptyText }"
            >
              <a-table-column title="#" data-index="index" key="index" :width="40" />
              <a-table-column title="轮次" data-index="iteration" key="iteration" :width="48" />
              <a-table-column title="接口" key="name" ellipsis>
                <template #default="{ record }">
                  <span class="name-cell">
                    <span class="method tbl-method mono" :class="`m-${record.method.toLowerCase()}`">{{ record.method }}</span>
                    <a class="link" :title="record.name" @click="openRequest(record.requestId)">{{ record.name }}</a>
                  </span>
                </template>
              </a-table-column>
              <a-table-column title="状态" key="status" :width="68">
                <template #default="{ record }">
                  <span class="status-pill mono" :class="statusClass(record)">{{ record.status || 'ERR' }}</span>
                </template>
              </a-table-column>
              <a-table-column title="耗时" key="durationMs" :width="74">
                <template #default="{ record }">
                  <span class="mono">{{ record.durationMs }} ms</span>
                </template>
              </a-table-column>
              <a-table-column title="断言" key="assertions" :width="58">
                <template #default="{ record }">
                  <span class="mono">{{ record.passed }} / {{ record.passed + record.failed }}</span>
                </template>
              </a-table-column>
              <a-table-column title="脚本" key="logs" :width="54">
                <template #default="{ record }">
                  <span
                    v-if="record.logs?.length"
                    class="log-badge mono"
                    :class="{ bad: hasErrorLogs(record) }"
                    title="查看脚本输出"
                  >
                    <CodeOutlined /> {{ record.logs.length }}
                  </span>
                  <span v-else class="muted-dash">—</span>
                </template>
              </a-table-column>
              <a-table-column title="说明" key="error" class-name="desc-cell" :width="170" ellipsis>
                <template #default="{ record }">
                  <span :class="{ err: record.error || failureText(record) !== '-' }" :title="record.error || failureText(record)">
                    {{ record.error || failureText(record) }}
                  </span>
                </template>
              </a-table-column>
              <a-table-column title="操作" key="detail" :width="48">
                <template #default="{ record }">
                  <a class="link" @click="resultDetail = record">详情</a>
                </template>
              </a-table-column>
            </a-table>
          </div>
        </section>
      </div>
    </div>

    <a-modal
      :open="Boolean(resultDetail)"
      title="执行详情"
      :footer="null"
      :width="760"
      @cancel="resultDetail = null"
    >
      <div v-if="resultDetail" class="result-detail">
        <div class="detail-hero">
          <div class="detail-hero-top">
            <span class="method mono" :class="`m-${resultDetail.method.toLowerCase()}`">{{ resultDetail.method }}</span>
            <span class="detail-name">{{ resultDetail.name }}</span>
            <span class="status-pill mono" :class="statusClass(resultDetail)">{{ resultDetail.status || 'ERR' }}</span>
          </div>
          <div class="detail-url mono">{{ resultDetail.url }}</div>
          <div class="detail-meta-chips">
            <span class="meta-chip">第 {{ resultDetail.iteration }} 轮</span>
            <span class="meta-chip">耗时 {{ resultDetail.durationMs }} ms</span>
            <span class="meta-chip">响应大小 {{ resultDetail.sizeBytes }} B</span>
            <span
              class="meta-chip"
              :class="{ bad: resultDetail.failed > 0, ok: resultDetail.passed > 0 && !resultDetail.failed }"
            >
              断言 {{ resultDetail.passed }}/{{ resultDetail.passed + resultDetail.failed }}
            </span>
            <span v-if="resultDetail.scriptMs" class="meta-chip">脚本耗时 {{ resultDetail.scriptMs }} ms</span>
            <span v-if="resultDetail.logs.length" class="meta-chip">脚本日志 {{ resultDetail.logs.length }}</span>
          </div>
        </div>

        <div v-if="resultDetail.error" class="detail-error">
          <WarningOutlined class="detail-error-icon" />
          <div class="detail-error-body">
            <div class="detail-error-title">{{ resultDetail.scriptError ? '脚本执行出错' : '请求执行失败' }}</div>
            <pre class="detail-error-text mono">{{ resultDetail.error }}</pre>
          </div>
        </div>

        <ScriptOutputPanel
          :logs="resultDetail.logs"
          :assertions="resultDetail.assertions"
          :duration-ms="resultDetail.scriptMs"
          empty-text="本次执行没有脚本输出。可在接口「脚本」页或环境脚本中使用 console.log() / test()，输出会记录在这里。"
        />
      </div>
    </a-modal>

    <a-modal
      v-model:open="suiteSave.open"
      title="另存为测试套件"
      :confirm-loading="suiteSave.saving"
      ok-text="创建套件"
      cancel-text="取消"
      @ok="saveAsSuite"
    >
      <div class="suite-save-form">
        <span class="label">套件名称</span>
        <a-input v-model:value="suiteSave.name" placeholder="例如：订单回归冒烟" />
        <div class="hint">
          将把当前勾选的 {{ selected.length }} 个接口按现有顺序写成 HTTP 用例，并内联当前数据文件。
          接口自带的 JS 前置 / 后置与环境脚本在套件中不会执行，需要时请改写为 Python 钩子。
        </div>
      </div>
    </a-modal>
  </div>
</template>
<style scoped>
.runner-page {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

/* ============================================================
   顶部运行控制台
   ============================================================ */
.run-bar {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 14px 20px;
  padding: 18px 22px;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
}

.run-orb {
  position: relative;
  width: 86px;
  height: 86px;
  display: grid;
  place-items: center;
  flex-shrink: 0;
}

.run-ring {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  transform: rotate(-90deg);
}

.ring-track {
  fill: none;
  stroke: var(--glass-rail, var(--fm-border));
  stroke-width: 5;
}

.ring-value {
  fill: none;
  stroke: var(--fm-primary);
  stroke-width: 5;
  stroke-linecap: round;
  transition: stroke-dashoffset 0.5s cubic-bezier(0.2, 0.8, 0.2, 1), stroke 0.3s ease;
}

.run-orb-core {
  width: 58px;
  height: 58px;
  display: grid;
  place-items: center;
  border-radius: var(--fm-radius-pill);
  background: var(--glass-orb, var(--fm-primary-soft));
  color: var(--fm-primary);
  font-size: 19px;
  box-shadow: var(--glass-orb-shadow, var(--fm-shadow-sm));
  transition: background 0.3s ease, color 0.3s ease, transform 0.3s cubic-bezier(0.34, 1.56, 0.64, 1);
}

.orb-pct {
  font-size: 16px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.02em;
}

.orb-pct i {
  font-style: normal;
  font-size: 10px;
  font-weight: 600;
  margin-left: 1px;
  opacity: 0.7;
}

.run-bar.running .ring-value {
  stroke: var(--fm-warning);
}

.run-bar.running .run-orb-core {
  color: var(--fm-warning);
}

.run-bar.running .run-orb-core .orb-pct {
  animation: run-pulse 1.3s ease-in-out infinite;
}

.run-bar.done .ring-value {
  stroke: var(--fm-success);
}

.run-bar.done .run-orb-core {
  color: var(--fm-success);
  transform: scale(1.04);
}

.run-bar.failed .ring-value {
  stroke: var(--fm-danger);
}

.run-bar.failed .run-orb-core {
  color: var(--fm-danger);
}

.run-copy {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.run-state {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.pulse-dot {
  width: 7px;
  height: 7px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary);
  box-shadow: 0 0 0 3px var(--fm-primary-soft);
  flex-shrink: 0;
}

.run-bar.running .pulse-dot {
  background: var(--fm-warning);
  box-shadow: 0 0 0 3px var(--fm-warning-soft);
  animation: run-pulse-dot 1.4s ease-in-out infinite;
}

.run-bar.done .pulse-dot {
  background: var(--fm-success);
  box-shadow: 0 0 0 3px var(--fm-success-soft);
}

.run-bar.failed .pulse-dot {
  background: var(--fm-danger);
  box-shadow: 0 0 0 3px var(--fm-danger-soft);
}

.run-plan {
  font-weight: 500;
  color: var(--fm-muted);
}

.run-title {
  font-size: 19px;
  font-weight: 700;
  letter-spacing: -0.012em;
  line-height: 1.25;
  color: var(--fm-text);
}

.run-meta {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px 8px;
  font-size: 12px;
  color: var(--fm-muted);
}

.run-meta b {
  color: var(--fm-text-2);
  font-weight: 600;
}

.run-meta .sep {
  width: 3px;
  height: 3px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-border-strong);
  opacity: 0.8;
}

.run-bar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.run-start {
  height: 38px;
  padding: 0 18px;
  font-weight: 600;
}

.run-progress {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 12px;
}

.progress-track {
  flex: 1;
  height: 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--glass-rail, var(--fm-border));
  overflow: hidden;
}

.progress-fill {
  display: block;
  height: 100%;
  border-radius: var(--fm-radius-pill);
  background: linear-gradient(90deg, color-mix(in srgb, var(--fm-primary) 50%, transparent), var(--fm-primary));
  transition: width 0.45s cubic-bezier(0.2, 0.8, 0.2, 1);
}

.run-bar.running .progress-fill {
  background: linear-gradient(90deg, color-mix(in srgb, var(--fm-warning) 45%, transparent), var(--fm-warning));
}

.run-bar.failed .progress-fill {
  background: linear-gradient(90deg, color-mix(in srgb, var(--fm-danger) 45%, transparent), var(--fm-danger));
}

.run-progress-meta {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
}

@keyframes run-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.55; }
}

@keyframes run-pulse-dot {
  0%, 100% { transform: scale(1); opacity: 1; }
  50% { transform: scale(0.8); opacity: 0.6; }
}

/* ============================================================
   主体工作区
   ============================================================ */
.workspace {
  display: grid;
  grid-template-columns: 296px minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}

.work-col {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

/* ---------- 左侧配置栏 ---------- */
.config-panel {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 0;
}

.side-head {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--glass-hairline, var(--fm-border-soft));
}

.side-title {
  display: flex;
  align-items: center;
  gap: 9px;
}

.side-icon {
  width: 26px;
  height: 26px;
  flex-shrink: 0;
  display: grid;
  place-items: center;
  border-radius: var(--fm-radius-sm);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  color: var(--fm-primary);
  font-size: 12px;
}

.side-title h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 700;
  letter-spacing: -0.01em;
  color: var(--fm-text);
}

.side-note {
  margin: 0;
  padding-left: 35px;
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-muted);
}

.cfg-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px 0 4px;
}

.cfg-section + .cfg-section {
  border-top: 1px solid var(--glass-hairline, var(--fm-border-soft));
}

.cfg-label {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
  color: var(--fm-text-2);
}

.cfg-optional {
  font-weight: 400;
  color: var(--fm-muted);
}

.cfg-row {
  display: grid;
  grid-template-columns: 48px minmax(0, 1fr);
  align-items: center;
  gap: 10px;
}

.cfg-key {
  font-size: 12px;
  color: var(--fm-muted);
}

.cfg-row :deep(.ant-select),
.cfg-section > :deep(.ant-select) {
  width: 100%;
}

.cfg-clear {
  height: 22px;
  padding: 0 6px;
  font-size: 11px;
}

.data-drop {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 10px 12px;
  text-align: left;
  cursor: pointer;
  border: 1px dashed var(--glass-border-strong, var(--fm-border-strong));
  border-radius: var(--fm-radius);
  background: var(--glass-input-bg, var(--fm-surface-alt));
  color: inherit;
  font: inherit;
  transition: border-color 0.18s ease, background 0.18s ease, transform 0.18s cubic-bezier(0.34, 1.56, 0.64, 1);
}

.data-drop:hover:not(:disabled) {
  border-color: var(--fm-primary);
  transform: translateY(-1px);
}

.data-drop:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}

.data-drop.loaded {
  border-style: solid;
  border-color: color-mix(in srgb, var(--fm-primary) 42%, transparent);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
}

.data-drop-icon {
  width: 30px;
  height: 30px;
  flex-shrink: 0;
  display: grid;
  place-items: center;
  border-radius: var(--fm-radius-sm);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  color: var(--fm-primary);
  font-size: 13px;
}

.data-drop-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  flex: 1;
}

.data-drop-copy b {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.data-drop-copy em {
  font-style: normal;
  font-size: 11px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.data-error {
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-danger);
}

.cfg-pair {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
}

.cfg-cell {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}

.field-label {
  font-size: 11.5px;
  color: var(--fm-muted);
}

.input-unit {
  display: flex;
  align-items: center;
  gap: 6px;
}

.input-unit .unit {
  font-size: 11px;
  color: var(--fm-muted);
}

.num {
  width: 100%;
}

.hint {
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.pool-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pool-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 8px;
}

.pool-row :deep(.ant-select) {
  width: 100%;
}

.opt-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.opt-tile {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  margin: 0;
  padding: 9px 10px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius);
  background: var(--glass-input-bg, var(--fm-surface-alt));
  white-space: normal;
  transition: border-color 0.18s ease, background 0.18s ease;
}

.opt-tile:hover {
  border-color: var(--glass-hover-border, var(--fm-border-strong));
}

.opt-tile :deep(.ant-checkbox) {
  margin-top: 2px;
}

.opt-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.opt-title {
  font-size: 12.5px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--fm-text);
}

.opt-hint {
  font-size: 11px;
  line-height: 1.5;
  color: var(--fm-muted);
}

/* ---------- 卡片通用头 ---------- */
.composer-panel,
.result-card {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.card-title {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.card-title h2 {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
  letter-spacing: -0.01em;
  color: var(--fm-text);
}

.card-sub {
  font-size: 11.5px;
  color: var(--fm-muted);
}

/* ============================================================
   接口库与执行队列
   ============================================================ */
.composer-stats {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-shrink: 0;
  padding-top: 2px;
}

.stat-inline {
  font-size: 11.5px;
  color: var(--fm-text-2);
  white-space: nowrap;
}

.stat-inline b {
  font-weight: 700;
  color: var(--fm-primary);
}

.stat-inline.muted {
  color: var(--fm-muted);
}

.composer-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 0;
}

.picker-col {
  padding-right: 16px;
  border-right: 1px solid var(--glass-hairline, var(--fm-border-soft));
  min-width: 0;
}

.order-col {
  padding-left: 16px;
  min-width: 0;
}

.col-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 9px;
  min-height: 22px;
}

.col-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.col-hint {
  font-size: 11px;
  color: var(--fm-muted);
}

.col-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}

.text-act {
  border: 0;
  background: transparent;
  padding: 2px 7px;
  border-radius: var(--fm-radius-sm);
  font: inherit;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-primary);
  cursor: pointer;
  transition: background 0.18s ease;
}

.text-act:hover {
  background: var(--glass-primary-soft, var(--fm-primary-soft));
}

.search-box {
  width: 100%;
  margin-bottom: 10px;
}

.list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 286px;
  min-height: 236px;
  overflow-y: auto;
  padding-right: 2px;
}

.list-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px 8px 10px;
  border: 1px solid transparent;
  border-radius: var(--fm-radius);
  background: var(--glass-input-bg, var(--fm-surface-alt));
  cursor: pointer;
  transition:
    background 0.18s ease,
    border-color 0.18s ease,
    transform 0.18s cubic-bezier(0.34, 1.56, 0.64, 1),
    box-shadow 0.18s ease;
}

.list-item:hover {
  border-color: var(--glass-hover-border, var(--fm-border-strong));
  transform: translateX(2px);
}

.list-item.active {
  border-color: color-mix(in srgb, var(--fm-primary) 50%, transparent);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  box-shadow: 0 8px 18px -12px var(--glass-focus-ring, transparent);
}

.method {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 42px;
  padding: 2px 7px;
  border-radius: var(--fm-radius-sm);
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.03em;
  line-height: 1.6;
}

.m-get { color: var(--fm-method-get); background: var(--fm-method-get-soft); }
.m-post { color: var(--fm-method-post); background: var(--fm-method-post-soft); }
.m-put { color: var(--fm-method-put); background: var(--fm-method-put-soft); }
.m-patch { color: var(--fm-method-patch); background: var(--fm-method-patch-soft); }
.m-delete { color: var(--fm-method-delete); background: var(--fm-method-delete-soft); }
.m-head,
.m-options { color: var(--fm-method-other); background: var(--fm-method-other-soft); }

.tbl-method {
  font-size: 11px;
  font-weight: 700;
  background: transparent;
}

.item-copy {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 1px;
}

.item-copy .name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.item-copy .path {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pick-mark {
  flex-shrink: 0;
  width: 18px;
  height: 18px;
  display: grid;
  place-items: center;
  border-radius: var(--fm-radius-pill);
  border: 1.5px solid var(--glass-rail, var(--fm-border-strong));
  font-size: 9px;
  color: transparent;
  background: transparent;
  transition: background 0.18s ease, border-color 0.18s ease, color 0.18s ease, transform 0.24s cubic-bezier(0.34, 1.56, 0.64, 1);
}

.pick-mark.on {
  color: var(--fm-on-accent);
  border-color: transparent;
  background: var(--glass-btn-primary, var(--fm-primary));
  box-shadow: 0 4px 10px -4px var(--glass-focus-ring, transparent);
  transform: scale(1.06);
}

.empty-hint {
  padding: 28px 12px;
  text-align: center;
  font-size: 12px;
  color: var(--fm-muted);
}

.count-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 18px;
  padding: 0 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  color: var(--fm-primary);
  font-size: 10.5px;
  font-weight: 700;
}

.order-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-height: 236px;
  max-height: 286px;
  overflow-y: auto;
  padding-right: 2px;
}

.order-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 6px 7px 10px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius);
  background: var(--glass-input-bg, var(--fm-surface-alt));
  transition: border-color 0.18s ease, transform 0.18s cubic-bezier(0.34, 1.56, 0.64, 1), box-shadow 0.18s ease;
}

.order-item:hover {
  border-color: var(--glass-hover-border, var(--fm-border-strong));
  transform: translateY(-1px);
  box-shadow: 0 8px 18px -14px var(--glass-focus-ring, transparent);
}

.order-item .index {
  width: 18px;
  flex-shrink: 0;
  font-size: 10.5px;
  font-weight: 700;
  color: var(--fm-muted);
}

.order-item .method {
  min-width: 38px;
  padding: 1px 5px;
  font-size: 9.5px;
}

.order-item .name {
  flex: 1;
  min-width: 0;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.order-actions {
  display: flex;
  align-items: center;
  gap: 0;
  flex-shrink: 0;
  opacity: 0.5;
  transition: opacity 0.18s ease;
}

.order-item:hover .order-actions {
  opacity: 1;
}

.icon-btn {
  width: 24px !important;
  height: 24px !important;
  min-width: 24px !important;
  padding: 0 !important;
  display: inline-grid !important;
  place-items: center;
  font-size: 11px;
  color: var(--fm-muted);
}

.queue-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 5px;
  padding: 26px 16px;
  text-align: center;
  border: 1px dashed var(--glass-border-strong, var(--fm-border-strong));
  border-radius: var(--fm-radius);
}

.queue-empty-icon {
  width: 34px;
  height: 34px;
  display: grid;
  place-items: center;
  margin-bottom: 3px;
  border-radius: var(--fm-radius-pill);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  color: var(--fm-primary);
  font-size: 13px;
}

.queue-empty-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.queue-empty-desc {
  max-width: 190px;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

/* ============================================================
   执行结果
   ============================================================ */
.result-tools {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  flex-shrink: 0;
}

.filter-seg {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius-pill);
  background: var(--glass-surface-alt, var(--fm-surface-alt));
}

.seg-btn {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border: 0;
  padding: 3px 12px;
  border-radius: var(--fm-radius-pill);
  background: transparent;
  font: inherit;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-muted);
  cursor: pointer;
  transition: background 0.18s ease, color 0.18s ease, box-shadow 0.18s ease;
}

.seg-btn:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.seg-btn.active {
  background: var(--glass-surface, var(--fm-surface));
  color: var(--fm-text);
  box-shadow: var(--glass-rim, 0 1px 2px transparent), 0 4px 12px -8px var(--glass-focus-ring, transparent);
}

.seg-btn.active.bad {
  color: var(--fm-danger);
}

.result-overview {
  display: flex;
  align-items: center;
  gap: 22px;
  padding: 16px 20px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius);
  background: linear-gradient(120deg, var(--glass-surface, var(--fm-surface)), var(--glass-surface-alt, var(--fm-surface-alt)));
  transition: opacity 0.3s ease;
}

.result-overview.empty {
  background: var(--glass-surface, var(--fm-surface));
}

.pass-ring {
  position: relative;
  width: 96px;
  height: 96px;
  flex-shrink: 0;
}

.pass-ring svg {
  width: 100%;
  height: 100%;
  transform: rotate(-90deg);
}

.pass-ring .ring-value {
  stroke: var(--fm-success);
  stroke-width: 7;
}

.result-overview.tone-bad .pass-ring .ring-value {
  stroke: var(--fm-danger);
}

.result-overview.empty .pass-ring .ring-value {
  stroke: var(--glass-rail, var(--fm-border-strong));
}

.pass-ring-core {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
}

.pass-ring-num {
  font-size: 21px;
  font-weight: 700;
  line-height: 1;
  letter-spacing: -0.03em;
  color: var(--fm-text);
  font-variant-numeric: tabular-nums;
}

.pass-ring-num small {
  margin-left: 1px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-muted);
}

.pass-ring-label {
  margin-top: 4px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.stat-grid {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  animation: stat-pop 0.42s cubic-bezier(0.34, 1.56, 0.64, 1) both;
}

.stat-item {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 2px 14px;
  border-left: 1px solid var(--glass-hairline, var(--fm-border-soft));
  min-width: 0;
}

.stat-item:first-child {
  border-left: 0;
  padding-left: 0;
}

.stat-label {
  font-size: 11px;
  color: var(--fm-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.stat-value {
  display: flex;
  align-items: baseline;
  gap: 3px;
  font-size: 20px;
  font-weight: 700;
  line-height: 1.1;
  color: var(--fm-text);
  font-variant-numeric: tabular-nums;
  letter-spacing: -0.02em;
}

.stat-value small {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-muted);
  letter-spacing: 0;
}

.stat-item.ok .stat-value {
  color: var(--fm-success);
}

.stat-item.bad .stat-value {
  color: var(--fm-danger);
}

@keyframes stat-pop {
  0% { transform: scale(0.97); opacity: 0.55; }
  60% { transform: scale(1.012); }
  100% { transform: scale(1); opacity: 1; }
}

.script-note {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 9px 12px;
  border-radius: var(--fm-radius);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
  font-size: 12px;
  line-height: 1.6;
  color: var(--fm-text-2);
}

.script-note .anticon {
  margin-top: 2px;
  color: var(--fm-primary);
}

.script-note b {
  color: var(--fm-text);
  font-weight: 700;
}

.script-note b.bad {
  color: var(--fm-danger);
}

.request-stats {
  display: flex;
  flex-direction: column;
  gap: 9px;
}

.stats-head {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
  color: var(--fm-text-2);
}

.stats-list {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 8px 22px;
}

.stat-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.stat-name {
  width: 92px;
  flex-shrink: 0;
  font-size: 12px;
  font-weight: 500;
  color: var(--fm-text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.stat-bar {
  flex: 1;
  height: 5px;
  border-radius: var(--fm-radius-pill);
  background: var(--glass-rail, var(--fm-border));
  overflow: hidden;
}

.stat-bar i {
  display: block;
  height: 100%;
  border-radius: var(--fm-radius-pill);
  background: linear-gradient(90deg, color-mix(in srgb, var(--fm-success) 55%, transparent), var(--fm-success));
  transition: width 0.5s cubic-bezier(0.2, 0.8, 0.2, 1);
}

.stat-row.bad .stat-bar i {
  background: linear-gradient(90deg, color-mix(in srgb, var(--fm-danger) 55%, transparent), var(--fm-danger));
}

.stat-num {
  width: 34px;
  flex-shrink: 0;
  text-align: right;
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.stat-avg {
  width: 52px;
  flex-shrink: 0;
  text-align: right;
  font-size: 11px;
  color: var(--fm-muted);
}

/* ---------- 结果表格 ---------- */
.result-table :deep(.ant-table),
.result-table :deep(.ant-table-container),
.result-table :deep(.ant-table-tbody > tr > td) {
  background: transparent;
}

.result-table :deep(.ant-table-thead > tr > th:first-child) {
  border-start-start-radius: var(--fm-radius-sm);
  border-end-start-radius: 0;
}

.result-table :deep(.ant-table-thead > tr > th:last-child) {
  border-start-end-radius: var(--fm-radius-sm);
}

.result-table :deep(.desc-cell) {
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.result-table :deep(.ant-table-placeholder > td) {
  background: transparent !important;
}

.result-table :deep(.ant-empty-description) {
  font-size: 12px;
  color: var(--fm-muted);
}

.name-cell {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.name-cell .method {
  min-width: 36px;
  padding: 1px 5px;
  font-size: 9.5px;
}

.name-cell .link {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.result-table :deep(.name-cell) {
  display: flex;
  max-width: 100%;
  overflow: hidden;
}

.link {
  color: var(--fm-primary);
  cursor: pointer;
  font-weight: 500;
}

.link:hover {
  text-decoration: underline;
}

.status-pill {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 42px;
  padding: 1px 8px;
  border-radius: var(--fm-radius-pill);
  font-size: 11px;
  font-weight: 700;
  line-height: 1.6;
  font-variant-numeric: tabular-nums;
}

.status-pill.ok {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.status-pill.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.log-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 7px;
  border-radius: var(--fm-radius-pill);
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-primary);
  background: var(--glass-primary-soft, var(--fm-primary-soft));
}

.log-badge.bad {
  color: var(--fm-danger);
  background: var(--fm-danger-soft);
}

.muted-dash {
  color: var(--fm-muted);
}

.err {
  color: var(--fm-danger);
}

/* ============================================================
   执行详情 / 另存为套件 弹窗
   ============================================================ */
.result-detail {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.detail-hero {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px 16px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius);
  background: var(--glass-surface, var(--fm-surface-alt));
}

.detail-hero-top {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.detail-name {
  font-size: 14px;
  font-weight: 700;
  color: var(--fm-text);
}

.detail-url {
  padding: 6px 9px;
  border-radius: var(--fm-radius-sm);
  background: var(--glass-code-bg, var(--fm-code-bg));
  font-size: 11.5px;
  color: var(--fm-text-2);
  word-break: break-all;
}

.detail-meta-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.meta-chip {
  padding: 2px 9px;
  border: 1px solid var(--glass-hairline, var(--fm-border-soft));
  border-radius: var(--fm-radius-pill);
  background: var(--glass-chip-bg, var(--fm-surface));
  font-size: 11px;
  color: var(--fm-text-2);
}

.meta-chip.ok {
  color: var(--fm-success);
}

.meta-chip.bad {
  color: var(--fm-danger);
}

.detail-error {
  display: flex;
  gap: 10px;
  padding: 12px 14px;
  border: 1px solid color-mix(in srgb, var(--fm-danger) 28%, transparent);
  border-radius: var(--fm-radius);
  background: var(--fm-danger-soft);
}

.detail-error-icon {
  margin-top: 2px;
  font-size: 15px;
  color: var(--fm-danger);
}

.detail-error-body {
  min-width: 0;
  flex: 1;
}

.detail-error-title {
  font-size: 12.5px;
  font-weight: 700;
  color: var(--fm-danger);
}

.detail-error-text {
  margin: 4px 0 0;
  font-size: 11.5px;
  line-height: 1.6;
  color: var(--fm-text);
  white-space: pre-wrap;
  word-break: break-word;
}

.suite-save-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.suite-save-form .label {
  font-size: 12px;
  color: var(--fm-muted);
}

@media (max-width: 1180px) {
  .workspace {
    grid-template-columns: minmax(0, 1fr);
  }
}

@media (max-width: 760px) {
  .run-bar {
    grid-template-columns: auto minmax(0, 1fr);
  }

  .run-bar-actions {
    grid-column: 1 / -1;
  }

  .composer-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .picker-col {
    padding-right: 0;
    padding-bottom: 14px;
    border-right: 0;
    border-bottom: 1px solid var(--glass-hairline, var(--fm-border-soft));
  }

  .order-col {
    padding-left: 0;
    padding-top: 14px;
  }

  .result-overview {
    flex-direction: column;
    align-items: stretch;
  }

  .stat-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px 0;
  }

  .stat-item:nth-child(odd) {
    border-left: 0;
    padding-left: 0;
  }
}
</style>
