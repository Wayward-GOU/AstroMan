<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { Modal, message } from 'ant-design-vue'
import {
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  StopOutlined,
  FileTextOutlined,
  DownloadOutlined,
  UploadOutlined,
  SearchOutlined,
  ExperimentOutlined,
  InboxOutlined,
  PartitionOutlined,
  ArrowUpOutlined,
  ArrowDownOutlined,
  GlobalOutlined,
  CodeOutlined,
  ThunderboltOutlined,
  LinkOutlined,
  HistoryOutlined,
} from '@ant-design/icons-vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import { useRouter } from 'vue-router'
import PageHeader from '@/components/PageHeader.vue'
import AutomationFlow from '@/components/automation/AutomationFlow.vue'
import CodeLogViewer from '@/components/CodeLogViewer.vue'
import * as api from '@/api'
import type {
  Environment,
  PlanSummary,
  PoolItem,
  PoolSummary,
  PreflightReport,
  Project,
  RequestSearchHit,
  RunCase,
  RunDetail,
  SuiteDetail,
  TestArtifact,
  TestCase,
  TestDataset,
  TestRun,
  TestSuiteSummary,
} from '@/types/models'
import { formatDateTime } from '@/utils/datetime'
import {
  buildAutomationFlow,
  normalizeCaseKind,
  parseSuiteFlowConfig,
  patchSuiteConfigJson,
  type AutomationFlowModel,
  type FlowCaseKind,
} from '@/utils/automationFlow'
import { usePageState } from '@/composables/usePageState'
import { usePageActive } from '@/composables/usePageActive'

defineOptions({ name: 'Automation' })

const projects = ref<Project[]>([])
const projectId = usePageState<number | null>('automation.project-id', null)
const suites = ref<TestSuiteSummary[]>([])
const keyword = usePageState('automation.keyword', '')
const suite = ref<SuiteDetail | null>(null)
const envs = ref<Environment[]>([])
const requestOptions = ref<RequestSearchHit[]>([])
const tab = usePageState<'cases' | 'flow' | 'runs' | 'datasets' | 'settings'>('automation.tab', 'cases')
const caseKeyword = usePageState('automation.case-keyword', '')
const caseKindFilter = usePageState<'all' | FlowCaseKind | 'enabled' | 'disabled'>(
  'automation.case-filter',
  'all',
)
/** 记住当前套件与运行，切页/重启后回到原来的编排现场 */
const savedSuiteId = usePageState<number | null>('automation.suite-id', null)
const savedRunId = usePageState<number | null>('automation.run-id', null)
const loading = ref(false)
const router = useRouter()

function openStressReport(reportId?: number) {
  if (!reportId) return
  router.push(`/reports/${reportId}`)
}

const envName = computed(() => {
  const id = suite.value?.suite.envId
  return envs.value.find((item) => item.id === id)?.name ?? '默认环境'
})

const enabledCaseCount = computed(
  () => suite.value?.cases.filter((item) => item.enabled).length ?? 0,
)
const suiteTags = computed(() =>
  (suite.value?.suite.tags ?? '')
    .split(/[,，\s]+/)
    .map((item) => item.trim())
    .filter(Boolean),
)
const lastRun = computed(() => runs.value[0] ?? null)

function splitTags(tags?: string | null) {
  return (tags ?? '')
    .split(/[,，\s]+/)
    .map((item) => item.trim())
    .filter(Boolean)
}

function kindIcon(kind: string) {
  const normalized = normalizeCaseKind(kind)
  if (normalized === 'python') return CodeOutlined
  if (normalized === 'stress') return ThunderboltOutlined
  return GlobalOutlined
}

function formatDuration(ms: number) {
  return ms > 1000 ? `${(ms / 1000).toFixed(1)} s` : `${ms} ms`
}

/* ---------- 套件 ---------- */
async function loadProjects() {
  projects.value = await api.projectList()
  const valid = projectId.value && projects.value.some((item) => item.id === projectId.value)
  if (!valid && projects.value.length) {
    projectId.value = projects.value[0].id
  }
}

async function loadSuites() {
  if (!projectId.value) return
  suites.value = await api.testSuiteList(projectId.value, keyword.value.trim() || undefined)
  if (suite.value && !suites.value.some((item) => item.id === suite.value?.suite.id)) {
    suite.value = null
  }
}

async function loadContext() {
  if (!projectId.value) return
  envs.value = await api.envList(projectId.value)
  requestOptions.value = await api.requestOptions(projectId.value)
}

async function selectSuite(id: number) {
  loading.value = true
  try {
    suite.value = await api.testSuiteGet(id)
    await loadRuns(id)
  } finally {
    loading.value = false
  }
}

const suiteModal = reactive({ open: false, name: '', envId: undefined as number | undefined })
function openSuiteModal() {
  suiteModal.open = true
  suiteModal.name = ''
  suiteModal.envId = undefined
}
async function saveSuiteModal() {
  if (!projectId.value || !suiteModal.name.trim()) {
    message.warning('请填写套件名称')
    return
  }
  const id = await api.testSuiteSave({
    projectId: projectId.value,
    name: suiteModal.name.trim(),
    envId: suiteModal.envId,
  })
  suiteModal.open = false
  await loadSuites()
  await selectSuite(id)
  message.success('套件已创建')
}

async function exportSuitePack() {
  if (!suite.value) return
  const path = await saveDialog({
    title: '导出测试套件包',
    defaultPath: `${suite.value.suite.name}.astromantest.json`,
    filters: [{ name: 'AstroMan 测试套件', extensions: ['json'] }],
  })
  if (!path) return
  try {
    await api.testSuiteExport(suite.value.suite.id, path)
    message.success('套件包已导出')
  } catch (error) {
    message.error(String(error))
  }
}

async function importSuitePack() {
  if (!projectId.value) {
    message.warning('先选择项目')
    return
  }
  const path = await openDialog({
    multiple: false,
    title: '导入测试套件包',
    filters: [{ name: 'AstroMan 测试套件', extensions: ['json'] }],
  })
  if (!path || Array.isArray(path)) return
  try {
    const id = await api.testSuiteImport(path, projectId.value, 'rename')
    await loadSuites()
    await selectSuite(id)
    message.success('套件包已导入')
  } catch (error) {
    message.error(String(error))
  }
}

function deleteSuite(item: TestSuiteSummary) {
  Modal.confirm({
    title: `删除套件「${item.name}」？`,
    content: '套件下的用例、数据集与运行记录会一起删除，且不可恢复。',
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.testSuiteDelete(item.id)
      if (suite.value?.suite.id === item.id) suite.value = null
      await loadSuites()
      message.success('已删除')
    },
  })
}

/* ---------- 用例 ---------- */

/** 用例类型短标签 */
const kindLabel: Record<string, string> = {
  request: 'HTTP',
  http: 'HTTP',
  python: 'Python',
  stress: '压测',
}

const kindFilterOptions = [
  { label: '全部类型', value: 'all' },
  { label: 'HTTP', value: 'request' },
  { label: 'Python', value: 'python' },
  { label: '压测', value: 'stress' },
  { label: '已启用', value: 'enabled' },
  { label: '已禁用', value: 'disabled' },
]

const filteredCases = computed(() => {
  const list = suite.value?.cases ?? []
  const keyword = caseKeyword.value.trim().toLowerCase()
  return list.filter((item) => {
    const filter = caseKindFilter.value
    if (filter === 'enabled' && !item.enabled) return false
    if (filter === 'disabled' && item.enabled) return false
    if (filter !== 'all' && filter !== 'enabled' && filter !== 'disabled') {
      if (normalizeCaseKind(item.kind) !== filter) return false
    }
    if (!keyword) return true
    return [item.name, item.tags ?? '', item.dependsOn ?? ''].some((value) =>
      value.toLowerCase().includes(keyword),
    )
  })
})

const orderingCaseId = ref<number | null>(null)

function caseOrder(row: TestCase) {
  return (suite.value?.cases.findIndex((item) => item.id === row.id) ?? -1) + 1
}

/** 用例顺序直接决定执行顺序，支持上移/下移并持久化到后端 */
async function moveCase(row: TestCase, delta: number) {
  if (!suite.value || orderingCaseId.value !== null) return
  const list = suite.value.cases.slice()
  const index = list.findIndex((item) => item.id === row.id)
  const target = index + delta
  if (index < 0 || target < 0 || target >= list.length) return
  const [moved] = list.splice(index, 1)
  list.splice(target, 0, moved)
  orderingCaseId.value = row.id
  suite.value.cases = list.map((item, idx) => ({ ...item, sortOrder: idx }))
  try {
    await api.testCaseReorder(
      suite.value.suite.id,
      list.map((item) => item.id),
    )
    message.success('用例顺序已更新')
  } catch (error) {
    message.error(String(error))
    await selectSuite(suite.value.suite.id)
  } finally {
    orderingCaseId.value = null
  }
}

/* ---------- 执行流程图 ---------- */
const suiteFlowModel = computed<AutomationFlowModel | null>(() => {
  if (!suite.value) return null
  return buildAutomationFlow({
    suite: suite.value.suite,
    cases: suite.value.cases,
    datasets: suite.value.datasets,
    envName: envName.value,
  })
})

const runFlowModel = computed<AutomationFlowModel | null>(() => {
  if (!suite.value || !runDrawer.detail) return null
  return buildAutomationFlow({
    suite: suite.value.suite,
    cases: suite.value.cases,
    datasets: suite.value.datasets,
    envName: runDrawer.detail.run.envName ?? envName.value,
    runCases: runDrawer.detail.cases,
    run: runDrawer.detail.run,
    runActive: running.value,
  })
})

function handleFlowCaseSelect(caseId: number) {
  const row = suite.value?.cases.find((item) => item.id === caseId)
  if (row) openEditCase(row)
}

function handleRunFlowSelect(caseId: number) {
  const cases = runDrawer.detail?.cases ?? []
  const row = suite.value?.cases.find((item) => item.id === caseId)
  const matched = cases.filter(
    (item) => item.caseId === caseId || (row && item.name === row.name),
  )
  if (!matched.length) {
    message.info('该用例还没有运行记录，可能尚未执行或被跳过')
    return
  }
  activeCase.value =
    matched.find((item) => item.status === 'failed' || item.status === 'error') ?? matched[0]
}

const activeCaseAssertions = computed(() => {
  if (!activeCase.value || !runDrawer.detail) return []
  return runDrawer.detail.assertions.filter((item) => item.runCaseId === activeCase.value?.id)
})
const caseEditor = reactive({
  open: false,
  saving: false,
  form: {
    id: undefined as number | undefined,
    name: '',
    kind: 'request',
    requestId: undefined as number | undefined,
    datasetId: undefined as number | undefined,
    dependsOn: '',
    tags: '',
    enabled: true,
    timeoutMs: 30000,
    retries: 0,
    retryOnFailure: false,
    continueOnFailure: false,
    variablesJson: '',
    assertionsJson: '',
    preScript: '',
    postScript: '',
    mainScript: '',
    stressJson: '',
    planId: undefined as number | undefined,
  },
})

const assertionHint =
  '[{"type":"status","op":"in","value":[200,201]},\n {"type":"jsonPath","path":"$.code","op":"eq","value":0}]'

function openNewCase(kind: 'request' | 'python' | 'stress') {
  Object.assign(caseEditor.form, {
    id: undefined,
    name: '',
    kind,
    requestId: undefined,
    datasetId: undefined,
    dependsOn: '',
    tags: '',
    enabled: true,
    timeoutMs: kind === 'python' ? 60000 : 30000,
    retries: 0,
    retryOnFailure: false,
    continueOnFailure: false,
    variablesJson: '',
    assertionsJson: '',
    preScript: '',
    postScript: '',
    mainScript: kind === 'python' ? 'def main(ctx, result):\n    result.ok()\n' : '',
    stressJson: kind === 'stress' ? stressTemplate() : '',
    planId: undefined,
  })
  caseEditor.open = true
  if (kind === 'stress') void loadPlans()
}

/** 压测用例的内联配置模板：导入计划后会被覆盖 */
function stressTemplate() {
  return JSON.stringify(
    {
      name: '',
      method: 'GET',
      url: '{{baseUrl}}/api/ping',
      headers: [],
      params: [],
      bodyType: 'none',
      concurrent: 10,
      durationSec: 30,
      thinkTimeMs: 0,
      timeoutMs: 30000,
      sla: { p95Ms: 500, p99Ms: 1000, errorRate: 1, minRps: 0 },
      slaOverride: null,
      baselineReportId: null,
    },
    null,
    2,
  )
}

const plans = ref<PlanSummary[]>([])
const planOptions = computed(() => plans.value.map((item) => ({ label: item.name, value: item.id })))

async function loadPlans() {
  if (!projectId.value || plans.value.length) return
  plans.value = await api.planList(projectId.value)
}

async function importPlan(planId: number) {
  try {
    const plan = await api.planGet(planId)
    const config = (plan.config ?? {}) as Record<string, unknown>
    caseEditor.form.stressJson = JSON.stringify(
      { ...config, slaOverride: null, baselineReportId: null },
      null,
      2,
    )
    if (!caseEditor.form.name.trim()) caseEditor.form.name = `${plan.name} 压测`
    message.success('已导入压测计划配置')
  } catch (error) {
    message.error(`导入失败：${String(error)}`)
  }
}

function openEditCase(row: TestCase) {
  Object.assign(caseEditor.form, {
    id: row.id,
    name: row.name,
    kind: row.kind === 'http' ? 'request' : row.kind,
    requestId: row.requestId,
    datasetId: row.datasetId,
    dependsOn: row.dependsOn ?? '',
    tags: row.tags ?? '',
    enabled: row.enabled,
    timeoutMs: row.timeoutMs,
    retries: row.retries,
    retryOnFailure: row.retryOnFailure,
    continueOnFailure: row.continueOnFailure,
    variablesJson: row.variablesJson ?? '',
    assertionsJson: row.assertionsJson ?? '',
    preScript: row.preScript ?? '',
    postScript: row.postScript ?? '',
    mainScript: row.mainScript ?? '',
    stressJson: row.stressJson ?? '',
    planId: row.planId,
  })
  caseEditor.open = true
  if (row.kind === 'stress') void loadPlans()
}

function validJson(text: string, label: string) {
  if (!text.trim()) return true
  try {
    JSON.parse(text)
    return true
  } catch {
    message.error(`${label}不是合法 JSON`)
    return false
  }
}

async function saveCase() {
  if (!suite.value) return
  const form = caseEditor.form
  if (!form.name.trim()) {
    message.warning('请填写用例名称')
    return
  }
  if (form.kind === 'request' && !form.requestId) {
    message.warning('HTTP 用例需要绑定一个接口')
    return
  }
  if (form.kind === 'python' && !form.mainScript.trim()) {
    message.warning('Python 用例需要 mainScript')
    return
  }
  if (form.kind === 'stress') {
    if (!form.stressJson.trim()) {
      message.warning('压测用例需要内联压测配置')
      return
    }
    if (!validJson(form.stressJson, '压测配置')) return
  }
  if (!validJson(form.assertionsJson, '断言') || !validJson(form.variablesJson, '变量')) return
  caseEditor.saving = true
  try {
    await api.testCaseSave({
      id: form.id,
      suiteId: suite.value.suite.id,
      name: form.name.trim(),
      kind: form.kind,
      requestId: form.requestId,
      datasetId: form.datasetId,
      dependsOn: form.dependsOn.trim() || undefined,
      enabled: form.enabled,
      timeoutMs: form.timeoutMs,
      retries: form.retries,
      retryOnFailure: form.retryOnFailure,
      continueOnFailure: form.continueOnFailure,
      tags: form.tags.trim() || undefined,
      variablesJson: form.variablesJson.trim() || undefined,
      assertionsJson: form.assertionsJson.trim() || undefined,
      preScript: form.preScript || undefined,
      postScript: form.postScript || undefined,
      mainScript: form.mainScript || undefined,
      stressJson: form.kind === 'stress' ? form.stressJson.trim() : undefined,
      planId: form.planId,
    })
    caseEditor.open = false
    await selectSuite(suite.value.suite.id)
    await loadSuites()
    message.success('用例已保存')
  } finally {
    caseEditor.saving = false
  }
}

function deleteCase(row: TestCase) {
  Modal.confirm({
    title: `删除用例「${row.name}」？`,
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.testCaseDelete(row.id)
      if (suite.value) await selectSuite(suite.value.suite.id)
      await loadSuites()
      message.success('已删除')
    },
  })
}

/* ---------- 数据集 ---------- */
const datasetEditor = reactive({
  open: false,
  saving: false,
  form: {
    id: undefined as number | undefined,
    name: '',
    format: 'csv',
    content: '',
    path: '',
  },
})
function openNewDataset() {
  Object.assign(datasetEditor.form, { id: undefined, name: '', format: 'json', content: '', path: '' })
  datasetEditor.open = true
}
function openEditDataset(row: TestDataset) {
  Object.assign(datasetEditor.form, {
    id: row.id,
    name: row.name,
    format: row.format,
    content: row.content ?? '',
    path: row.path ?? '',
  })
  datasetEditor.open = true
}
async function saveDataset() {
  if (!suite.value) return
  if (!datasetEditor.form.name.trim()) {
    message.warning('请填写数据集名称')
    return
  }
  datasetEditor.saving = true
  try {
    await api.testDatasetSave({
      id: datasetEditor.form.id,
      suiteId: suite.value.suite.id,
      name: datasetEditor.form.name.trim(),
      format: datasetEditor.form.format,
      content: datasetEditor.form.content.trim() || undefined,
      path: datasetEditor.form.path.trim() || undefined,
    })
    datasetEditor.open = false
    await selectSuite(suite.value.suite.id)
    message.success('数据集已保存')
  } finally {
    datasetEditor.saving = false
  }
}
function deleteDataset(row: TestDataset) {
  Modal.confirm({
    title: `删除数据集「${row.name}」？`,
    okText: '删除',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      await api.testDatasetDelete(row.id)
      if (suite.value) await selectSuite(suite.value.suite.id)
      message.success('已删除')
    },
  })
}

/* ---------- 套件设置 ---------- */
const settingsForm = reactive({
  name: '',
  envId: undefined as number | undefined,
  tags: '',
  pythonPath: '',
  configJson: '',
  setupScript: '',
  teardownScript: '',
  saving: false,
})
const suiteConfigPreview = computed(() => parseSuiteFlowConfig(settingsForm.configJson))

function updateSuiteConfig(patch: Record<string, unknown>) {
  if (suiteConfigPreview.value.parseError) return
  try {
    settingsForm.configJson = patchSuiteConfigJson(settingsForm.configJson, patch)
  } catch (error) {
    message.error(error instanceof Error ? error.message : String(error))
  }
}

function fillSettings() {
  const current = suite.value?.suite
  if (!current) return
  settingsForm.name = current.name
  settingsForm.envId = current.envId
  settingsForm.tags = current.tags ?? ''
  settingsForm.pythonPath = current.pythonPath ?? ''
  settingsForm.configJson = current.configJson ?? ''
  settingsForm.setupScript = current.setupScript ?? ''
  settingsForm.teardownScript = current.teardownScript ?? ''
}
async function saveSettings() {
  if (!suite.value || !projectId.value) return
  if (!validJson(settingsForm.configJson, '套件配置')) return
  settingsForm.saving = true
  try {
    await api.testSuiteSave({
      id: suite.value.suite.id,
      projectId: projectId.value,
      name: settingsForm.name.trim(),
      envId: settingsForm.envId,
      tags: settingsForm.tags.trim() || undefined,
      pythonPath: settingsForm.pythonPath.trim() || undefined,
      configJson: settingsForm.configJson.trim() || undefined,
      setupScript: settingsForm.setupScript || undefined,
      teardownScript: settingsForm.teardownScript || undefined,
    })
    await loadSuites()
    await selectSuite(suite.value.suite.id)
    message.success('设置已保存')
  } finally {
    settingsForm.saving = false
  }
}

/* ---------- 运行 ---------- */
const runEnvId = ref<number | undefined>(undefined)

/* 参数池（可选）：每次运行取一条，注入为运行时变量 */
const pools = ref<PoolSummary[]>([])
const poolId = ref<number | null>(null)
const poolTarget = ref('')
const poolItemsList = ref<PoolItem[]>([])
let poolCursor = 0

async function loadPools() {
  try {
    pools.value = await api.poolList()
  } catch {
    pools.value = []
  }
}

async function loadPoolItems() {
  poolItemsList.value = []
  if (!poolId.value) return
  try {
    const items = await api.poolItems(poolId.value, true)
    poolItemsList.value = items.filter((item) => item.enabled !== false && (item.value ?? '') !== '')
  } catch (error) {
    message.error(String(error))
  }
}

watch(poolId, loadPoolItems)

function pickPoolVars(): Record<string, string> | undefined {
  const target = poolTarget.value.trim()
  const items = poolItemsList.value
  if (!poolId.value || !target || !items.length) return undefined
  const item = items[poolCursor % items.length]
  poolCursor += 1
  return item?.value ? { [target]: item.value } : undefined
}

const preflightOpen = ref(false)
const preflight = ref<PreflightReport | null>(null)
const runDrawer = reactive({ open: false, runId: 0, detail: null as RunDetail | null })
const running = computed(() =>
  ['queued', 'running'].includes(runDrawer.detail?.run.status ?? ''),
)
const progress = computed(() => {
  const run = runDrawer.detail?.run
  if (!run || run.total <= 0) return 0
  const done = run.passed + run.failed + run.skipped + run.errored
  return Math.min(100, Math.round((done / run.total) * 100))
})
const activeCase = ref<RunCase | null>(null)
const activeCaseLogLines = computed(() => {
  const raw = (activeCase.value?.logs ?? '').replace(/\s+$/, '')
  return raw ? raw.split(/\r?\n/).length : 0
})
let pollTimer: number | null = null

/** 运行详情刷新后保持当前选中用例；首次打开优先定位失败用例，方便直接看到错误与脚本日志 */
function syncActiveCase(cases: RunCase[]) {
  if (!cases.length) {
    activeCase.value = null
    return
  }
  const current = activeCase.value ? cases.find((item) => item.id === activeCase.value?.id) : undefined
  activeCase.value =
    current ??
    cases.find((item) => item.status === 'failed' || item.status === 'error') ??
    cases.find((item) => item.status === 'running') ??
    cases[0]
}

async function startRun() {
  if (!suite.value) return
  const envId = runEnvId.value ?? suite.value.suite.envId
  if (poolId.value && !poolTarget.value.trim()) {
    message.warning('已选择参数池，请填写占位符名（请求里用 {{名字}} 引用）')
    return
  }
  if (poolId.value && !poolItemsList.value.length) {
    message.warning('所选参数池没有可用条目，请先在数据池导入')
    return
  }
  const poolVars = pickPoolVars()
  try {
    const report = await api.testPreflight(suite.value.suite.id, envId, poolVars)
    preflight.value = report
    if (!report.runnable) {
      preflightOpen.value = true
      return
    }
  } catch (error) {
    message.error(String(error))
    return
  }
  try {
    const runId = await api.testRunStart(
      suite.value.suite.id,
      envId,
      poolVars ? { vars: poolVars } : undefined,
    )
    reportDir.value = ''
    artifacts.value = []
    runDrawer.open = true
    runDrawer.runId = runId
    savedRunId.value = runId
    activeCase.value = null
    await refreshRun()
    startPolling()
    await loadRuns(suite.value.suite.id)
  } catch (error) {
    message.error(String(error))
  }
}

async function refreshRun() {
  if (!runDrawer.runId) return
  try {
    runDrawer.detail = await api.testRunGet(runDrawer.runId)
    syncActiveCase(runDrawer.detail.cases ?? [])
    if (!running.value) {
      stopPolling()
      if (suite.value) await loadRuns(suite.value.suite.id)
    }
  } catch {
    stopPolling()
  }
}

function startPolling() {
  stopPolling()
  pollTimer = window.setInterval(refreshRun, 800)
}
function stopPolling() {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer)
    pollTimer = null
  }
}

async function stopRun() {
  if (!runDrawer.runId) return
  try {
    await api.testRunStop(runDrawer.runId)
    message.success('已发送停止信号')
    await refreshRun()
  } catch (error) {
    message.error(String(error))
  }
}

function openRun(runId: number) {
  reportDir.value = ''
  artifacts.value = []
  runDrawer.open = true
  runDrawer.runId = runId
  savedRunId.value = runId
  activeCase.value = null
  refreshRun().then(() => {
    if (running.value) startPolling()
  })
}

function closeRunDrawer() {
  stopPolling()
  savedRunId.value = null
}

/** 恢复上次选中的套件；已被删除则静默清理 */
async function restoreSuite() {
  const sid = savedSuiteId.value
  if (!sid) return
  try {
    if (suites.value.some((item) => item.id === sid)) {
      await selectSuite(sid)
    } else {
      suite.value = await api.testSuiteGet(sid)
      await loadRuns(sid)
    }
  } catch {
    savedSuiteId.value = null
  }
}

/** 恢复仍在执行的运行抽屉：离开期间已结束的运行不自动弹出 */
async function restoreRun() {
  const runId = savedRunId.value
  if (!runId) return
  try {
    const detail = await api.testRunGet(runId)
    if (['queued', 'running'].includes(detail.run.status)) {
      runDrawer.open = true
      runDrawer.runId = runId
      runDrawer.detail = detail
      startPolling()
    } else {
      savedRunId.value = null
    }
  } catch {
    savedRunId.value = null
  }
}

const runs = ref<TestRun[]>([])
const runsLoading = ref(false)
async function loadRuns(suiteId: number) {
  runsLoading.value = true
  try {
    runs.value = await api.testRunList(suiteId, 1, 50)
  } finally {
    runsLoading.value = false
  }
}

const statusColor: Record<string, string> = {
  passed: 'green',
  failed: 'red',
  error: 'orange',
  skipped: 'default',
  cancelled: 'default',
  running: 'blue',
  queued: 'blue',
}
const statusText: Record<string, string> = {
  passed: '通过',
  failed: '失败',
  error: '错误',
  skipped: '跳过',
  cancelled: '已取消',
  running: '运行中',
  queued: '排队中',
}

/* ---------- 报告与附件 ---------- */
const artifacts = ref<TestArtifact[]>([])
const reportDir = ref('')

async function generateReport() {
  if (!runDrawer.runId) return
  try {
    const report = await api.testReportGenerate(runDrawer.runId)
    reportDir.value = report.dir
    artifacts.value = await api.testArtifactList(runDrawer.runId)
    message.success('报告已生成')
  } catch (error) {
    message.error(String(error))
  }
}
function openReport() {
  if (!reportDir.value) return
  api.openExternal(`${reportDir.value}/report.html`).catch((error) => message.error(String(error)))
}
async function downloadArtifact(item: TestArtifact) {
  const path = await saveDialog({ title: '保存附件', defaultPath: item.name })
  if (!path) return
  await api.testArtifactExport(item.id, path)
  message.success('附件已保存')
}

/* ---------- 生命周期 ---------- */
watch(projectId, async () => {
  suite.value = null
  runs.value = []
  savedSuiteId.value = null
  await Promise.all([loadSuites(), loadContext()])
})
watch(keyword, loadSuites)
watch(() => suite.value?.suite.id, fillSettings)
watch(
  () => suite.value?.suite.id ?? null,
  (id) => {
    savedSuiteId.value = id
  },
)

onMounted(async () => {
  try {
    await loadProjects()
    await Promise.all([loadSuites(), loadContext(), loadPools()])
    await restoreSuite()
    await restoreRun()
  } catch (error) {
    message.error(String(error))
  }
})
onBeforeUnmount(stopPolling)

// 保活缓存：离开页面暂停轮询，回来先补一次运行状态再继续轮询
usePageActive(
  () => {
    if (runDrawer.open && runDrawer.runId) {
      void refreshRun().then(() => {
        if (running.value) startPolling()
      })
    }
  },
  stopPolling,
)
</script>

<template>
  <div class="page automation">
    <PageHeader
      eyebrow="Automation"
      title="自动化测试"
      subtitle="套件编排 · Python 钩子 · 断言报告 · CLI / CI 同源执行"
    >
      <a-select
        v-model:value="projectId"
        :options="projects.map((item) => ({ label: item.name, value: item.id }))"
        style="width: 180px"
        placeholder="选择项目"
      />
      <a-button @click="loadSuites"><ReloadOutlined /> 刷新</a-button>
    </PageHeader>

    <div class="layout">
      <aside class="suite-pane">
        <div class="pane-head">
          <div class="pane-title">
            <span class="pane-title-icon"><ExperimentOutlined /></span>
            <span class="pane-title-text">测试套件</span>
            <span class="pane-count mono">{{ suites.length }}</span>
          </div>
          <div class="pane-tools">
            <a-tooltip title="导入套件包">
              <a-button type="text" size="small" @click="importSuitePack">
                <template #icon><UploadOutlined /></template>
              </a-button>
            </a-tooltip>
            <a-button type="primary" size="small" class="new-suite-btn" @click="openSuiteModal">
              <template #icon><PlusOutlined /></template>
              新建
            </a-button>
          </div>
        </div>

        <div class="pane-search">
          <a-input v-model:value="keyword" allow-clear placeholder="搜索套件" size="small">
            <template #prefix><SearchOutlined /></template>
          </a-input>
        </div>

        <div class="suite-list">
          <div
            v-for="item in suites"
            :key="item.id"
            class="suite-item"
            :class="{ active: suite?.suite.id === item.id }"
            role="button"
            tabindex="0"
            @click="selectSuite(item.id)"
            @keydown.enter="selectSuite(item.id)"
            @keydown.space.prevent="selectSuite(item.id)"
          >
            <span class="suite-dot"><ExperimentOutlined /></span>
            <span class="suite-main">
              <span class="suite-name" :title="item.name">{{ item.name }}</span>
              <span class="suite-meta">
                <span class="meta-chip mono">{{ item.caseCount }} 用例</span>
                <span class="meta-env">{{ item.envName ?? '未指定环境' }}</span>
              </span>
            </span>
            <a-button
              class="suite-del"
              type="text"
              size="small"
              danger
              title="删除套件"
              @click.stop="deleteSuite(item)"
            >
              <template #icon><DeleteOutlined /></template>
            </a-button>
          </div>

          <div v-if="!suites.length" class="pane-empty">
            <InboxOutlined class="pane-empty-icon" />
            <p>还没有套件</p>
            <a-button size="small" type="primary" @click="openSuiteModal">
              <template #icon><PlusOutlined /></template>
              新建套件
            </a-button>
          </div>
        </div>

        <div class="pane-foot">
          <span>可导出 .astromantest.json 跨机器导入</span>
        </div>
      </aside>

      <main class="main-pane">
        <template v-if="suite">
          <header class="suite-hero">
            <div class="suite-hero-main">
              <div class="suite-title">
                <span class="suite-badge"><ExperimentOutlined /></span>
                <div class="suite-title-text">
                  <div class="suite-eyebrow">
                    TEST SUITE <span class="sep">/</span> {{ envName }}
                  </div>
                  <h2 :title="suite.suite.name">{{ suite.suite.name }}</h2>
                  <div class="suite-tags">
                    <span v-for="tag in suiteTags" :key="tag" class="suite-tag">#{{ tag }}</span>
                    <span v-if="!suiteTags.length" class="suite-tag muted">未设置标签</span>
                  </div>
                </div>
              </div>
              <div class="suite-actions">
                <a-button size="small" @click="tab = 'flow'"><PartitionOutlined /> 流程图</a-button>
                <a-button size="small" @click="exportSuitePack"><DownloadOutlined /> 导出套件</a-button>
                <a-select
                  v-model:value="runEnvId"
                  allow-clear
                  placeholder="选择环境"
                  style="width: 132px"
                  size="small"
                  :options="envs.map((item) => ({ label: item.name, value: item.id }))"
                />
                <a-button type="primary" size="small" class="run-btn" :loading="loading" @click="startRun">
                  <template #icon><PlayCircleOutlined /></template>
                  运行
                </a-button>
              </div>
            </div>

            <div class="suite-stats">
              <div class="hero-stat">
                <span class="hero-stat-label">用例</span>
                <span class="hero-stat-value mono">{{ suite.cases.length }}</span>
              </div>
              <div class="hero-stat">
                <span class="hero-stat-label">已启用</span>
                <span class="hero-stat-value mono">{{ enabledCaseCount }}</span>
              </div>
              <div class="hero-stat">
                <span class="hero-stat-label">数据集</span>
                <span class="hero-stat-value mono">{{ suite.datasets.length }}</span>
              </div>
              <div class="hero-stat">
                <span class="hero-stat-label">运行记录</span>
                <span class="hero-stat-value mono">{{ runs.length }}</span>
              </div>
              <div v-if="lastRun" class="hero-last-run">
                <span class="hero-last-label">最近运行</span>
                <span class="run-status-pill" :class="lastRun.status">
                  <i class="status-dot" />
                  {{ statusText[lastRun.status] ?? lastRun.status }}
                </span>
                <span class="hero-last-time mono">
                  #{{ lastRun.id }} · {{ formatDateTime(lastRun.startedAt ?? lastRun.createdAt) }}
                </span>
              </div>
            </div>

            <div v-if="pools.length" class="run-pools">
              <span class="run-pools-label">参数池</span>
              <a-select
                v-model:value="poolId"
                allow-clear
                size="small"
                style="width: 150px"
                placeholder="不使用"
                :options="pools.map((p) => ({ label: p.name, value: p.id }))"
              />
              <template v-if="poolId">
                <a-input
                  v-model:value="poolTarget"
                  size="small"
                  style="width: 170px"
                  placeholder="占位符名，如 phone"
                />
                <span class="run-pools-hint">每次运行轮换一条；请求里写 &#123;&#123;占位符名&#125;&#125; 生效</span>
              </template>
            </div>
          </header>

          <a-tabs v-model:activeKey="tab" size="small" class="suite-tabs">
            <a-tab-pane key="cases" tab="用例">
              <div class="tab-tools">
                <div class="case-add-group">
                  <a-button size="small" @click="openNewCase('request')"><GlobalOutlined /> HTTP 用例</a-button>
                  <a-button size="small" @click="openNewCase('python')"><CodeOutlined /> Python 用例</a-button>
                  <a-button size="small" @click="openNewCase('stress')"><ThunderboltOutlined /> 压测用例</a-button>
                </div>
                <div class="tab-tools-right">
                  <a-input
                    v-model:value="caseKeyword"
                    allow-clear
                    size="small"
                    placeholder="搜索用例 / 标签 / 依赖"
                    class="case-search"
                  >
                    <template #prefix><SearchOutlined /></template>
                  </a-input>
                  <a-select
                    v-model:value="caseKindFilter"
                    size="small"
                    style="width: 116px"
                    :options="kindFilterOptions"
                  />
                </div>
              </div>

              <div class="case-board">
                <div class="case-board-inner">
                  <div class="case-head-row">
                    <span>顺序</span>
                    <span>用例</span>
                    <span>类型</span>
                    <span>标签</span>
                    <span>依赖</span>
                    <span>状态</span>
                    <span class="right">操作</span>
                  </div>
                  <div class="case-rows">
                    <div
                      v-for="row in filteredCases"
                      :key="row.id"
                      class="case-row"
                      :class="{ off: !row.enabled }"
                    >
                      <span class="case-order mono">{{ String(caseOrder(row)).padStart(2, '0') }}</span>
                      <div class="case-main">
                        <span class="case-kind-icon" :class="`kind-${normalizeCaseKind(row.kind)}`">
                          <component :is="kindIcon(row.kind)" />
                        </span>
                        <span class="case-name" :title="row.name">{{ row.name }}</span>
                      </div>
                      <div class="case-col-kind">
                        <span class="kind-chip" :class="`kind-${normalizeCaseKind(row.kind)}`">
                          {{ kindLabel[row.kind] ?? row.kind }}
                        </span>
                      </div>
                      <div class="case-tags">
                        <template v-if="splitTags(row.tags).length">
                          <span v-for="tag in splitTags(row.tags)" :key="tag" class="tag-pill">#{{ tag }}</span>
                        </template>
                        <span v-else class="cell-muted">—</span>
                      </div>
                      <div class="case-col-dep">
                        <span v-if="row.dependsOn" class="dep-pill mono" :title="row.dependsOn">
                          <LinkOutlined /> {{ row.dependsOn }}
                        </span>
                        <span v-else class="cell-muted">—</span>
                      </div>
                      <div class="case-col-state">
                        <span class="state-pill" :class="row.enabled ? 'on' : 'off'">
                          {{ row.enabled ? '启用' : '禁用' }}
                        </span>
                      </div>
                      <div class="case-actions">
                        <a-button
                          type="text"
                          size="small"
                          class="icon-btn"
                          title="上移"
                          :disabled="orderingCaseId !== null || caseOrder(row) <= 1"
                          @click="moveCase(row, -1)"
                        >
                          <template #icon><ArrowUpOutlined /></template>
                        </a-button>
                        <a-button
                          type="text"
                          size="small"
                          class="icon-btn"
                          title="下移"
                          :disabled="orderingCaseId !== null || caseOrder(row) >= suite.cases.length"
                          @click="moveCase(row, 1)"
                        >
                          <template #icon><ArrowDownOutlined /></template>
                        </a-button>
                        <a-button type="text" size="small" class="icon-btn" title="编辑" @click="openEditCase(row)">
                          <template #icon><EditOutlined /></template>
                        </a-button>
                        <a-button type="text" size="small" class="icon-btn" danger title="删除" @click="deleteCase(row)">
                          <template #icon><DeleteOutlined /></template>
                        </a-button>
                      </div>
                    </div>

                    <div v-if="!filteredCases.length" class="list-empty">
                      <InboxOutlined class="list-empty-icon" />
                      <div class="list-empty-title">
                        {{ suite.cases.length ? '没有匹配筛选条件的用例' : '还没有用例' }}
                      </div>
                      <div class="list-empty-desc">
                        {{
                          suite.cases.length
                            ? '试试调整搜索关键字或类型筛选'
                            : '点击上方按钮新增 HTTP、Python 或压测用例；用例顺序就是执行顺序'
                        }}
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            </a-tab-pane>

            <a-tab-pane key="flow" tab="执行流程">
              <div class="flow-stage">
                <div class="section-head">
                  <div>
                    <div class="section-title">执行流程图</div>
                    <div class="section-desc">
                      按用例顺序串行执行；依赖未通过、failFast 命中或套件初始化失败都会跳过后续用例
                    </div>
                  </div>
                  <a-button size="small" @click="tab = 'cases'">返回用例列表</a-button>
                </div>
                <div v-if="suiteFlowModel" class="flow-wrap">
                  <AutomationFlow :model="suiteFlowModel" @select-case="handleFlowCaseSelect" />
                </div>
              </div>
            </a-tab-pane>

            <a-tab-pane key="runs" tab="运行记录">
              <div class="runs-board">
                <div class="section-head">
                  <div>
                    <div class="section-title">运行历史</div>
                    <div class="section-desc">共 {{ runs.length }} 次运行，展示最近 50 次；点击「详情」查看用例断言、脚本日志与报告</div>
                  </div>
                </div>
                <a-spin :spinning="runsLoading">
                  <div v-if="runs.length" class="run-list">
                    <div class="run-list-head">
                      <span>运行</span>
                      <span>状态</span>
                      <span>结果分布</span>
                      <span>耗时</span>
                      <span>开始时间</span>
                      <span class="right">操作</span>
                    </div>
                    <div v-for="record in runs" :key="record.id" class="run-row" :class="record.status">
                      <span class="run-id mono">#{{ record.id }}</span>
                      <span class="run-status-pill" :class="record.status">
                        <i class="status-dot" />
                        {{ statusText[record.status] ?? record.status }}
                      </span>
                      <div class="run-counts">
                        <span class="count-chip ok">通过 <b>{{ record.passed }}</b></span>
                        <span class="count-chip bad">失败 <b>{{ record.failed }}</b></span>
                        <span class="count-chip">跳过 <b>{{ record.skipped }}</b></span>
                        <span class="count-chip warn">错误 <b>{{ record.errored }}</b></span>
                        <span class="count-total mono">/ {{ record.total }}</span>
                      </div>
                      <span class="run-cell-mono mono">{{ formatDuration(record.durationMs) }}</span>
                      <span class="run-time">{{ formatDateTime(record.startedAt ?? record.createdAt) }}</span>
                      <a-button size="small" class="run-detail-btn" @click="openRun(record.id)">
                        <template #icon><FileTextOutlined /></template>
                        详情
                      </a-button>
                    </div>
                  </div>
                  <div v-else class="list-empty">
                    <HistoryOutlined class="list-empty-icon" />
                    <div class="list-empty-title">还没有运行记录</div>
                    <div class="list-empty-desc">
                      点击右上角「运行」开始第一次执行，运行结果、脚本日志与报告会保存在这里
                    </div>
                  </div>
                </a-spin>
              </div>
            </a-tab-pane>

            <a-tab-pane key="datasets" tab="数据集">
              <div class="tab-tools">
                <a-button size="small" @click="openNewDataset"><PlusOutlined /> 新建数据集</a-button>
              </div>
              <div v-if="suite.datasets.length" class="dataset-grid">
                <div v-for="item in suite.datasets" :key="item.id" class="dataset-card">
                  <div class="dataset-card-head">
                    <span class="kind-chip" :class="String(item.format).toLowerCase() === 'json' ? 'kind-python' : 'kind-request'">
                      {{ String(item.format).toUpperCase() }}
                    </span>
                    <div class="dataset-actions">
                      <a-button type="text" size="small" class="icon-btn" title="编辑" @click="openEditDataset(item)">
                        <template #icon><EditOutlined /></template>
                      </a-button>
                      <a-button type="text" size="small" class="icon-btn" danger title="删除" @click="deleteDataset(item)">
                        <template #icon><DeleteOutlined /></template>
                      </a-button>
                    </div>
                  </div>
                  <div class="dataset-name" :title="item.name">{{ item.name }}</div>
                  <div class="dataset-meta">
                    <span>{{ item.rowCount ?? 0 }} 行数据</span>
                    <span v-if="item.path" class="mono dataset-path">{{ item.path }}</span>
                  </div>
                  <pre class="dataset-preview mono">{{
                    item.content ? item.content.slice(0, 160) : '（点击编辑查看内容）'
                  }}</pre>
                </div>
              </div>
              <div v-else class="list-empty">
                <InboxOutlined class="list-empty-icon" />
                <div class="list-empty-title">还没有数据集</div>
                <div class="list-empty-desc">数据集用于为用例提供多轮测试数据（CSV / JSON）</div>
                <a-button size="small" type="primary" @click="openNewDataset">
                  <template #icon><PlusOutlined /></template>
                  新建数据集
                </a-button>
              </div>
            </a-tab-pane>

            <a-tab-pane key="settings" tab="套件设置">
              <div class="settings-panel">
                <div class="settings-card">
                  <div class="settings-card-head">
                    <div>
                      <div class="card-title">常用执行策略</div>
                      <div class="card-desc">修改会同步写入下方「套件配置（JSON）」，未识别字段会保留</div>
                    </div>
                  </div>
                  <a-alert
                    v-if="suiteConfigPreview.parseError"
                    type="warning"
                    show-icon
                    :message="suiteConfigPreview.parseError"
                  />
                  <div class="quick-config-grid">
                    <label class="quick-item">
                      <span class="quick-copy">
                        <span class="quick-name">失败即停</span>
                        <span class="quick-key mono">failFast</span>
                      </span>
                      <a-switch
                        size="small"
                        :checked="suiteConfigPreview.failFast"
                        :disabled="Boolean(suiteConfigPreview.parseError)"
                        @change="(checked: boolean) => updateSuiteConfig({ failFast: checked })"
                      />
                    </label>
                    <label class="quick-item">
                      <span class="quick-copy">
                        <span class="quick-name">Cookie 模式</span>
                        <span class="quick-key mono">cookieMode</span>
                      </span>
                      <a-select
                        size="small"
                        style="width: 112px"
                        :value="suiteConfigPreview.cookieMode"
                        :disabled="Boolean(suiteConfigPreview.parseError)"
                        :options="[
                          { label: '共享', value: 'shared' },
                          { label: '隔离', value: 'isolated' },
                        ]"
                        @change="(value: string) => updateSuiteConfig({ cookieMode: value })"
                      />
                    </label>
                    <label class="quick-item">
                      <span class="quick-copy">
                        <span class="quick-name">套件总超时</span>
                        <span class="quick-key mono">suiteTimeoutSec</span>
                      </span>
                      <a-input-number
                        size="small"
                        style="width: 112px"
                        :min="0"
                        :max="86400"
                        :value="suiteConfigPreview.suiteTimeoutSec"
                        :disabled="Boolean(suiteConfigPreview.parseError)"
                        @change="(value: number | string | null) => updateSuiteConfig({ suiteTimeoutSec: Math.max(0, Math.floor(Number(value) || 0)) })"
                      />
                    </label>
                    <label class="quick-item">
                      <span class="quick-copy">
                        <span class="quick-name">Teardown 失败致命</span>
                        <span class="quick-key mono">teardownFailureFatal</span>
                      </span>
                      <a-switch
                        size="small"
                        :checked="suiteConfigPreview.teardownFailureFatal"
                        :disabled="Boolean(suiteConfigPreview.parseError)"
                        @change="(checked: boolean) => updateSuiteConfig({ teardownFailureFatal: checked })"
                      />
                    </label>
                  </div>
                </div>

                <div class="settings-card">
                  <div class="card-title">基础信息</div>
                  <div class="settings-grid">
                    <label>
                      <span class="settings-label">名称</span>
                      <a-input v-model:value="settingsForm.name" />
                    </label>
                    <label>
                      <span class="settings-label">默认环境</span>
                      <a-select
                        v-model:value="settingsForm.envId"
                        allow-clear
                        :options="envs.map((item) => ({ label: item.name, value: item.id }))"
                      />
                    </label>
                    <label>
                      <span class="settings-label">标签</span>
                      <a-input v-model:value="settingsForm.tags" placeholder="smoke,order" />
                    </label>
                    <label>
                      <span class="settings-label">解释器路径</span>
                      <a-input v-model:value="settingsForm.pythonPath" placeholder="留空自动探测" />
                    </label>
                  </div>
                </div>

                <div class="settings-card">
                  <div class="card-title">配置与钩子脚本（Python）</div>
                  <div class="settings-grid">
                    <label class="wide">
                      <span class="settings-label">套件配置（JSON）</span>
                      <a-textarea
                        v-model:value="settingsForm.configJson"
                        :rows="4"
                        class="mono"
                        placeholder='{"failFast":true,"maxWorkers":1,"cookieMode":"shared"}'
                      />
                    </label>
                    <label class="wide">
                      <span class="settings-label">setupScript（套件初始化）</span>
                      <a-textarea v-model:value="settingsForm.setupScript" :rows="4" class="mono" />
                    </label>
                    <label class="wide">
                      <span class="settings-label">teardownScript（套件清理）</span>
                      <a-textarea v-model:value="settingsForm.teardownScript" :rows="4" class="mono" />
                    </label>
                  </div>
                </div>

                <div class="settings-foot">
                  <a-button type="primary" :loading="settingsForm.saving" @click="saveSettings">保存设置</a-button>
                </div>
              </div>
            </a-tab-pane>
          </a-tabs>
        </template>

        <div v-else class="main-empty">
          <div class="empty-illus"><ExperimentOutlined /></div>
          <h3>还没有选择套件</h3>
          <p>从左侧选择一个套件，或新建一个来编排 HTTP 用例、Python 脚本、数据集与断言</p>
          <a-button type="primary" @click="openSuiteModal">
            <template #icon><PlusOutlined /></template>
            新建套件
          </a-button>
        </div>
      </main>
    </div>

    <!-- 新建套件 -->
    <a-modal v-model:open="suiteModal.open" title="新建套件" :width="420" @ok="saveSuiteModal">
      <a-form layout="vertical">
        <a-form-item label="套件名称" required>
          <a-input v-model:value="suiteModal.name" placeholder="例如：订单回归" />
        </a-form-item>
        <a-form-item label="默认环境">
          <a-select
            v-model:value="suiteModal.envId"
            allow-clear
            :options="envs.map((item) => ({ label: item.name, value: item.id }))"
          />
        </a-form-item>
      </a-form>
    </a-modal>

    <!-- 用例编辑 -->
    <a-drawer v-model:open="caseEditor.open" :width="720" :title="caseEditor.form.id ? '编辑用例' : '新建用例'">
      <div class="editor-grid">
        <label>名称 <a-input v-model:value="caseEditor.form.name" /></label>
        <label>
          类型
          <a-select
            v-model:value="caseEditor.form.kind"
            :options="[
              { label: 'HTTP 请求', value: 'request' },
              { label: 'Python 脚本', value: 'python' },
              { label: '压测执行', value: 'stress' },
            ]"
          />
        </label>
        <div v-if="caseEditor.form.kind === 'stress'" class="wide stress-config">
          <div class="stress-config-head">
            <span>压测配置（StressConfig JSON，含 sla / slaOverride / baselineReportId）</span>
            <a-select
              :value="caseEditor.form.planId"
              allow-clear
              placeholder="从压测计划导入"
              size="small"
              style="width: 200px"
              :options="planOptions"
              @change="(value: number) => { caseEditor.form.planId = value; if (value) importPlan(value) }"
            />
          </div>
          <a-textarea
            v-model:value="caseEditor.form.stressJson"
            :rows="12"
            class="mono"
            placeholder="压测配置 JSON"
          />
          <div class="stress-hint">
            SLA 达标判定由后端完成：P95 / P99 / 错误率 / 最小 QPS 任一超标即用例失败；填
            baselineReportId 可做基线回归（P95/P99 超基线 1.2 倍、QPS 低于基线 80%、错误率高于基线 0.5% 即失败）
          </div>
        </div>
        <label v-if="caseEditor.form.kind === 'request'" class="wide">
          接口
          <a-select
            v-model:value="caseEditor.form.requestId"
            show-search
            option-filter-prop="label"
            :options="requestOptions.map((item) => ({ label: `${item.method} ${item.name}`, value: item.id }))"
          />
        </label>
        <label>
          数据集
          <a-select
            v-model:value="caseEditor.form.datasetId"
            allow-clear
            :options="(suite?.datasets ?? []).map((item) => ({ label: item.name, value: item.id }))"
          />
        </label>
        <label>依赖用例 ID <a-input v-model:value="caseEditor.form.dependsOn" placeholder="逗号分隔" /></label>
        <label>标签 <a-input v-model:value="caseEditor.form.tags" placeholder="smoke" /></label>
        <label>超时（ms） <a-input-number v-model:value="caseEditor.form.timeoutMs" :min="500" :max="600000" style="width: 100%" /></label>
        <label>重试次数 <a-input-number v-model:value="caseEditor.form.retries" :min="0" :max="5" style="width: 100%" /></label>
        <label class="row">
          <a-checkbox v-model:checked="caseEditor.form.enabled">启用</a-checkbox>
          <a-checkbox v-model:checked="caseEditor.form.retryOnFailure">失败重试</a-checkbox>
          <a-checkbox v-model:checked="caseEditor.form.continueOnFailure">失败继续</a-checkbox>
        </label>
        <label class="wide">
          断言（JSON）
          <a-textarea v-model:value="caseEditor.form.assertionsJson" :rows="4" :placeholder="assertionHint" />
        </label>
        <label class="wide">
          变量（JSON）
          <a-textarea v-model:value="caseEditor.form.variablesJson" :rows="3" placeholder='{"orderId": 42}' />
        </label>
        <label class="wide">
          前置脚本（Python）
          <a-textarea v-model:value="caseEditor.form.preScript" :rows="4" class="mono" />
        </label>
        <label class="wide">
          后置脚本（Python）
          <a-textarea v-model:value="caseEditor.form.postScript" :rows="4" class="mono" />
        </label>
        <label v-if="caseEditor.form.kind === 'python'" class="wide">
          mainScript（Python）
          <a-textarea v-model:value="caseEditor.form.mainScript" :rows="8" class="mono" />
        </label>
      </div>
      <div class="drawer-foot">
        <a-button @click="caseEditor.open = false">取消</a-button>
        <a-button type="primary" :loading="caseEditor.saving" @click="saveCase">保存</a-button>
      </div>
    </a-drawer>

    <!-- 数据集编辑 -->
    <a-modal v-model:open="datasetEditor.open" :width="560" :title="datasetEditor.form.id ? '编辑数据集' : '新建数据集'" @ok="saveDataset">
      <a-form layout="vertical">
        <a-form-item label="名称" required><a-input v-model:value="datasetEditor.form.name" /></a-form-item>
        <a-form-item label="格式">
          <a-select
            v-model:value="datasetEditor.form.format"
            :options="[
              { label: 'JSON', value: 'json' },
              { label: 'CSV', value: 'csv' },
            ]"
          />
        </a-form-item>
        <a-form-item label="内联内容（JSON 数组或 CSV 文本）">
          <a-textarea v-model:value="datasetEditor.form.content" :rows="8" class="mono" />
        </a-form-item>
        <a-form-item label="或文件路径（相对数据目录）">
          <a-input v-model:value="datasetEditor.form.path" />
        </a-form-item>
      </a-form>
    </a-modal>

    <!-- 预检 -->
    <a-modal v-model:open="preflightOpen" title="运行前预检未通过" :footer="null" :width="640">
      <a-alert type="error" :message="`${preflight?.errors ?? 0} 个错误，${preflight?.warnings ?? 0} 个提醒`" show-icon />
      <div class="preflight-list">
        <div v-for="(item, index) in preflight?.items ?? []" :key="index" class="preflight-item" :class="item.level">
          <a-tag :color="item.level === 'error' ? 'red' : 'orange'">{{ item.code }}</a-tag>
          <span class="preflight-case">{{ item.caseName ? `${item.caseName}：` : '' }}</span>
          <span>{{ item.message }}</span>
          <div v-if="item.hint" class="preflight-hint">{{ item.hint }}</div>
        </div>
      </div>
    </a-modal>

    <!-- 运行详情 -->
    <a-drawer v-model:open="runDrawer.open" :width="880" :title="`运行 #${runDrawer.runId}`" @close="closeRunDrawer">
      <template v-if="runDrawer.detail">
        <div class="run-drawer-body">
          <div class="run-head">
            <a-tag :color="statusColor[runDrawer.detail.run.status]">
              {{ statusText[runDrawer.detail.run.status] ?? runDrawer.detail.run.status }}
            </a-tag>
            <span class="run-meta">
              开始于 {{ formatDateTime(runDrawer.detail.run.startedAt ?? runDrawer.detail.run.createdAt) }}
              · 环境 {{ runDrawer.detail.run.envName ?? envName }}
            </span>
            <div class="run-head-actions">
              <a-button v-if="running" danger size="small" @click="stopRun"><StopOutlined /> 停止</a-button>
              <a-button size="small" :disabled="running" @click="generateReport"><FileTextOutlined /> 生成报告</a-button>
              <a-button v-if="reportDir" size="small" type="primary" @click="openReport">打开报告</a-button>
            </div>
          </div>

          <div class="run-overview">
            <div class="run-progress-card">
              <div class="run-progress-head">
                <span>执行进度</span>
                <span class="mono">{{ progress }}%</span>
              </div>
              <a-progress
                :percent="progress"
                size="small"
                :show-info="false"
                :status="running ? 'active' : (runDrawer.detail.run.failed || runDrawer.detail.run.errored ? 'exception' : 'success')"
              />
              <div class="run-progress-meta">
                共 {{ runDrawer.detail.run.total }} 个用例
                <template v-if="runDrawer.detail.run.durationMs"> · 耗时 {{ formatDuration(runDrawer.detail.run.durationMs) }}</template>
              </div>
            </div>
            <div class="run-metrics">
              <div class="run-metric ok">
                <span>通过</span>
                <b class="mono">{{ runDrawer.detail.run.passed }}</b>
              </div>
              <div class="run-metric bad">
                <span>失败</span>
                <b class="mono">{{ runDrawer.detail.run.failed }}</b>
              </div>
              <div class="run-metric muted">
                <span>跳过</span>
                <b class="mono">{{ runDrawer.detail.run.skipped }}</b>
              </div>
              <div class="run-metric warn">
                <span>错误</span>
                <b class="mono">{{ runDrawer.detail.run.errored }}</b>
              </div>
            </div>
          </div>

          <div v-if="runFlowModel" class="run-flow">
            <div class="run-flow-head">
              <div>
                <div class="detail-label">执行流程</div>
                <span class="run-flow-hint">点击节点查看对应用例的断言与脚本日志</span>
              </div>
            </div>
            <AutomationFlow :model="runFlowModel" compact @select-case="handleRunFlowSelect" />
          </div>

          <div class="run-cases-card">
            <div class="run-card-head">
              <div class="run-card-title">用例结果</div>
              <div class="run-card-desc">
                {{ runDrawer.detail.cases.length }} 个用例 · 点击行查看断言、脚本日志与快照
              </div>
            </div>
            <div v-if="runDrawer.detail.cases.length" class="run-case-list">
              <div class="run-case-head-row">
                <span>用例</span>
                <span>状态</span>
                <span>断言</span>
                <span>耗时</span>
                <span>输出</span>
              </div>
              <button
                v-for="record in runDrawer.detail.cases"
                :key="record.id"
                type="button"
                class="run-case-row"
                :class="[record.status, { active: activeCase?.id === record.id }]"
                @click="activeCase = record"
              >
                <span class="run-case-main">
                  <span class="run-case-dot" />
                  <span class="run-case-name">{{ record.name }}</span>
                </span>
                <span class="run-case-status">{{ statusText[record.status] ?? record.status }}</span>
                <span class="run-case-assert mono">
                  {{ record.assertionsTotal - record.assertionsFailed }}/{{ record.assertionsTotal }}
                </span>
                <span class="run-case-duration mono">{{ record.durationMs }} ms</span>
                <span class="run-case-flag" :class="{ has: Boolean(record.logs) }">
                  {{ record.logs ? '有日志' : '—' }}
                </span>
              </button>
            </div>
            <div v-else class="run-cases-empty">
              {{ running ? '等待用例执行…' : '本次运行没有用例记录' }}
            </div>
          </div>

          <div v-if="activeCase" class="case-detail-card">
            <div class="case-detail-head">
              <div class="case-detail-title">
                <span class="run-status-pill" :class="activeCase.status">
                  <i class="status-dot" />
                  {{ statusText[activeCase.status] ?? activeCase.status }}
                </span>
                <span class="case-detail-name">{{ activeCase.name }}</span>
              </div>
              <a-button
                v-if="activeCase.reportId"
                type="link"
                size="small"
                @click="openStressReport(activeCase.reportId)"
              >
                查看压测报告 #{{ activeCase.reportId }}
              </a-button>
            </div>

            <div class="case-detail-meta">
              <span class="meta-chip">耗时 {{ activeCase.durationMs }} ms</span>
              <span class="meta-chip">
                断言 {{ activeCase.assertionsTotal - activeCase.assertionsFailed }}/{{ activeCase.assertionsTotal }}
              </span>
              <span v-if="activeCaseLogLines" class="meta-chip">日志 {{ activeCaseLogLines }} 行</span>
              <span v-if="activeCase.attempts > 1" class="meta-chip">尝试 {{ activeCase.attempts }} 次</span>
            </div>

            <a-alert v-if="activeCase.error" type="error" :message="activeCase.error" show-icon />

            <div v-if="activeCaseAssertions.length" class="detail-block">
              <div class="detail-block-head">
                <span>断言结果</span>
                <span class="detail-block-meta">
                  通过 {{ activeCaseAssertions.filter((item) => item.passed).length }} / 失败
                  {{ activeCaseAssertions.filter((item) => !item.passed).length }}
                </span>
              </div>
              <div class="assertion-list">
                <div
                  v-for="item in activeCaseAssertions"
                  :key="item.id"
                  class="assertion-row"
                  :class="{ failed: !item.passed }"
                >
                  <span class="assertion-state">{{ item.passed ? '通过' : '失败' }}</span>
                  <span class="assertion-name">{{ item.name }}</span>
                  <span v-if="item.message" class="assertion-msg">{{ item.message }}</span>
                </div>
              </div>
            </div>

            <div class="detail-block">
              <div class="detail-block-head">
                <span>脚本日志</span>
                <span class="detail-block-meta">前置 / 后置脚本、mainScript 与 Python print 输出</span>
              </div>
              <CodeLogViewer
                v-if="activeCase.logs"
                :text="activeCase.logs"
                title="控制台输出"
                empty-text="本次用例没有脚本日志输出"
                :max-height="300"
              />
              <div v-else class="no-log-hint">
                本次用例没有脚本日志输出。可在前置 / 后置脚本或 Python 用例中使用 print()，输出会显示在这里。
              </div>
            </div>

            <div v-if="activeCase.requestSnapshot || activeCase.responseSnapshot" class="snapshot-grid">
              <div v-if="activeCase.requestSnapshot" class="detail-block">
                <div class="detail-block-head"><span>请求快照</span></div>
                <CodeLogViewer :text="activeCase.requestSnapshot" title="Request" :max-height="200" />
              </div>
              <div v-if="activeCase.responseSnapshot" class="detail-block">
                <div class="detail-block-head"><span>响应快照</span></div>
                <CodeLogViewer :text="activeCase.responseSnapshot" title="Response" :max-height="200" />
              </div>
            </div>
          </div>

          <div v-if="artifacts.length" class="artifacts-card">
            <div class="run-card-head">
              <div class="run-card-title">报告附件</div>
              <div class="run-card-desc">共 {{ artifacts.length }} 个文件</div>
            </div>
            <div v-for="item in artifacts" :key="item.id" class="artifact-row">
              <FileTextOutlined class="artifact-icon" />
              <span class="artifact-name">{{ item.name }}</span>
              <span class="artifact-size mono">{{ item.sizeBytes }} B</span>
              <a-button size="small" :disabled="!item.exists" @click="downloadArtifact(item)">
                <template #icon><DownloadOutlined /></template>
                保存
              </a-button>
            </div>
          </div>
        </div>
      </template>
    </a-drawer>
  </div>
</template>

<style scoped>
.automation {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}

.layout {
  display: flex;
  gap: 16px;
  flex: 1;
  min-height: 0;
}

/* ---------- 左侧套件列表 ---------- */
.suite-pane {
  width: 272px;
  flex: 0 0 272px;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  overflow: hidden;
}

.pane-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 14px 12px 10px;
}

.pane-title {
  display: flex;
  align-items: center;
  gap: 7px;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  min-width: 0;
}

.pane-title-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
  font-size: 12px;
}

.pane-title-text {
  white-space: nowrap;
}

.pane-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 17px;
  padding: 0 5px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  font-size: 9.5px;
  font-weight: 500;
  color: var(--fm-muted);
}

.pane-tools {
  display: flex;
  align-items: center;
  gap: 2px;
  flex-shrink: 0;
}

.new-suite-btn {
  height: 24px;
  padding: 0 8px;
  font-size: 11px;
}

.pane-search {
  padding: 0 12px 10px;
}

.pane-search :deep(.ant-input-affix-wrapper) {
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  border-color: transparent;
  font-size: 11.5px;
}

.pane-search :deep(.ant-input-affix-wrapper-focused) {
  background: var(--fm-surface);
  border-color: var(--fm-primary);
}

.suite-list {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 0 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.suite-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  padding: 9px 8px;
  border: 1px solid transparent;
  border-radius: var(--fm-radius);
  background: transparent;
  text-align: left;
  cursor: pointer;
  transition: background var(--fm-dur-fast) var(--fm-ease), border-color var(--fm-dur-fast) var(--fm-ease);
}

.suite-item:hover {
  background: var(--fm-surface-alt);
}

.suite-item.active {
  background: var(--fm-primary-soft);
  border-color: color-mix(in srgb, var(--fm-primary) 28%, transparent);
}

.suite-dot {
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 13px;
  background: var(--fm-surface-alt);
  color: var(--fm-muted);
  transition: background var(--fm-dur-fast) var(--fm-ease), color var(--fm-dur-fast) var(--fm-ease);
}

.suite-item.active .suite-dot {
  background: var(--fm-primary);
  color: var(--fm-surface);
}

.suite-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.suite-name {
  font-size: 12.5px;
  font-weight: 500;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.suite-item.active .suite-name {
  color: var(--fm-primary);
  font-weight: 600;
}

.suite-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  font-size: 10px;
  color: var(--fm-muted);
}

.meta-chip {
  flex-shrink: 0;
  padding: 0 6px;
  border-radius: var(--fm-radius-pill);
  border: 1px solid var(--fm-border);
  background: var(--fm-surface);
  line-height: 15px;
}

.suite-item.active .meta-chip {
  border-color: transparent;
  background: var(--fm-surface);
}

.meta-env {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.suite-del {
  flex-shrink: 0;
  opacity: 0;
  transition: opacity var(--fm-dur-fast) var(--fm-ease);
}

.suite-item:hover .suite-del,
.suite-item.active .suite-del {
  opacity: 1;
}

.pane-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 36px 10px;
  color: var(--fm-muted);
  font-size: 11.5px;
}

.pane-empty-icon {
  font-size: 22px;
  opacity: 0.55;
}

.pane-empty p {
  margin: 0;
}

.pane-foot {
  flex-shrink: 0;
  padding: 9px 12px;
  border-top: 1px solid var(--fm-border);
  background: var(--fm-surface-alt);
  font-size: 10px;
  line-height: 1.5;
  color: var(--fm-muted);
}

/* ---------- 右侧主区 ---------- */
.main-pane {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  overflow: hidden;
}

.suite-hero {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 15px 18px 12px;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
  border-bottom: 1px solid var(--fm-border);
}

.suite-hero-main {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 14px;
  flex-wrap: wrap;
}

.suite-title {
  display: flex;
  align-items: center;
  gap: 11px;
  min-width: 0;
}

.suite-badge {
  width: 38px;
  height: 38px;
  flex-shrink: 0;
  border-radius: var(--fm-radius);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 16px;
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.suite-title-text {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.suite-eyebrow {
  font-family: var(--fm-font-mono);
  font-size: 9px;
  letter-spacing: 0.14em;
  color: var(--fm-brass-text);
}

.suite-eyebrow .sep {
  opacity: 0.5;
}

.suite-title h2 {
  margin: 0;
  font-family: var(--fm-font-serif);
  font-size: 19px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.suite-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  margin-top: 1px;
}

.suite-tag {
  padding: 0 6px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  font-size: 9.5px;
  line-height: 16px;
  color: var(--fm-text-2);
}

.suite-tag.muted {
  color: var(--fm-muted);
  border-style: dashed;
}

.suite-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
  flex-shrink: 0;
}

.run-btn {
  height: 26px;
  padding: 0 14px;
  font-weight: 600;
}

.suite-stats {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.hero-stat {
  display: inline-flex;
  align-items: baseline;
  gap: 5px;
  padding: 4px 10px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
}

.hero-stat-label {
  font-size: 10px;
  color: var(--fm-muted);
}

.hero-stat-value {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
}

.hero-last-run {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: auto;
  min-width: 0;
  font-size: 10px;
  color: var(--fm-muted);
}

.hero-last-label {
  flex-shrink: 0;
}

.hero-last-time {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.run-status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface-alt);
  color: var(--fm-text-2);
  font-size: 10px;
  font-weight: 600;
  white-space: nowrap;
}

.status-dot {
  width: 6px;
  height: 6px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-muted);
}

.run-status-pill.passed {
  background: var(--fm-success-soft);
  color: var(--fm-success);
}

.run-status-pill.passed .status-dot {
  background: var(--fm-success);
}

.run-status-pill.failed {
  background: var(--fm-danger-soft);
  color: var(--fm-danger);
}

.run-status-pill.failed .status-dot {
  background: var(--fm-danger);
}

.run-status-pill.error {
  background: var(--fm-warning-soft);
  color: var(--fm-warning);
}

.run-status-pill.error .status-dot {
  background: var(--fm-warning);
}

.run-status-pill.running,
.run-status-pill.queued {
  background: var(--fm-primary-soft);
  color: var(--fm-primary);
}

.run-status-pill.running .status-dot,
.run-status-pill.queued .status-dot {
  background: var(--fm-primary);
}

.run-pools {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding-top: 10px;
  border-top: 1px dashed var(--fm-border);
}

.run-pools-label {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.run-pools-hint {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.suite-tabs {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 0 18px;
}

.suite-tabs :deep(.ant-tabs-nav) {
  margin: 0 0 12px;
}

.suite-tabs :deep(.ant-tabs-tab) {
  padding: 10px 0;
  font-size: 12px;
}

.suite-tabs :deep(.ant-tabs-content-holder) {
  overflow: auto;
  padding-bottom: 16px;
}

.tab-tools {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
}

.case-add-group {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.tab-tools-right {
  display: flex;
  align-items: center;
  gap: 6px;
}

.case-search {
  width: 196px;
}

/* ---------- 用例列表 ---------- */
.case-board {
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  overflow-x: auto;
  background: var(--fm-surface);
}

.case-board-inner {
  min-width: 760px;
}

.case-head-row,
.case-row {
  display: grid;
  grid-template-columns: 40px minmax(180px, 1fr) 72px 150px 100px 62px 118px;
  align-items: center;
  gap: 8px;
  padding: 0 12px;
}

.case-head-row {
  height: 30px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  font-size: 10px;
  font-weight: 600;
  color: var(--fm-muted);
}

.case-head-row .right {
  text-align: right;
}

.case-rows {
  display: flex;
  flex-direction: column;
}

.case-row {
  min-height: 46px;
  padding-top: 6px;
  padding-bottom: 6px;
  border-bottom: 1px dashed var(--fm-border);
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.case-row:last-child {
  border-bottom: none;
}

.case-row:hover {
  background: var(--fm-surface-alt);
}

.case-row.off .case-name,
.case-row.off .case-kind-icon {
  opacity: 0.55;
}

.case-order {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.case-main {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.case-kind-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-sm);
  font-size: 12px;
}

.case-name {
  font-size: 12px;
  font-weight: 500;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.case-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 3px;
  min-width: 0;
}

.tag-pill {
  padding: 1px 5px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  font-size: 9.5px;
  line-height: 15px;
  color: var(--fm-text-2);
}

.case-col-dep,
.case-col-kind,
.case-col-state {
  min-width: 0;
}

.dep-pill {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  max-width: 100%;
  padding: 1px 6px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  font-size: 9.5px;
  line-height: 16px;
  color: var(--fm-text-2);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.case-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 0;
}

.icon-btn {
  width: 24px;
  height: 24px;
  padding: 0;
  font-size: 11px;
}

.cell-muted {
  color: var(--fm-muted);
  font-size: 11px;
}

.kind-chip {
  display: inline-flex;
  align-items: center;
  height: 20px;
  padding: 0 7px;
  border-radius: var(--fm-radius-sm);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.kind-request {
  color: var(--fm-method-put);
  background: var(--fm-method-put-soft);
}

.kind-python {
  color: var(--fm-method-patch);
  background: var(--fm-method-patch-soft);
}

.kind-stress {
  color: var(--fm-method-post);
  background: var(--fm-method-post-soft);
}

.state-pill {
  display: inline-flex;
  align-items: center;
  height: 20px;
  padding: 0 8px;
  border-radius: var(--fm-radius-pill);
  font-size: 10px;
  font-weight: 500;
}

.state-pill.on {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.state-pill.off {
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
}

/* ---------- 通用区块头与空态 ---------- */
.section-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 10px;
}

.section-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
}

.section-desc {
  margin-top: 3px;
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.list-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 38px 16px;
  text-align: center;
}

.list-empty-icon {
  font-size: 24px;
  color: var(--fm-muted);
  opacity: 0.55;
  margin-bottom: 2px;
}

.list-empty-title {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.list-empty-desc {
  max-width: 320px;
  font-size: 11px;
  line-height: 1.65;
  color: var(--fm-muted);
  margin-bottom: 4px;
}

/* ---------- 流程图 ---------- */
.flow-stage {
  padding: 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface-alt);
}

.flow-wrap {
  border-radius: var(--fm-radius);
  overflow: hidden;
}

/* ---------- 运行记录 ---------- */
.runs-board {
  overflow-x: auto;
}

.run-list {
  min-width: 760px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  overflow: hidden;
  background: var(--fm-surface);
}

.run-list-head,
.run-row {
  display: grid;
  grid-template-columns: 66px 82px minmax(250px, 1fr) 76px 156px 72px;
  align-items: center;
  gap: 10px;
  padding: 0 12px;
}

.run-list-head {
  height: 30px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  font-size: 10px;
  font-weight: 600;
  color: var(--fm-muted);
}

.run-list-head .right {
  text-align: right;
}

.run-row {
  min-height: 46px;
  border-bottom: 1px dashed var(--fm-border);
  font-size: 11.5px;
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.run-row:last-child {
  border-bottom: none;
}

.run-row:hover {
  background: var(--fm-surface-alt);
}

.run-id {
  font-size: 11px;
  color: var(--fm-text-2);
}

.run-counts {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 4px;
}

.count-chip {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 1px 6px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface-alt);
  font-size: 9.5px;
  line-height: 16px;
  color: var(--fm-text-2);
}

.count-chip b {
  font-weight: 600;
}

.count-chip.ok {
  background: var(--fm-success-soft);
  color: var(--fm-success);
}

.count-chip.bad {
  background: var(--fm-danger-soft);
  color: var(--fm-danger);
}

.count-chip.warn {
  background: var(--fm-warning-soft);
  color: var(--fm-warning);
}

.count-total {
  font-size: 9.5px;
  color: var(--fm-muted);
}

.run-cell-mono {
  font-size: 10.5px;
  color: var(--fm-text-2);
}

.run-time {
  font-size: 10.5px;
  color: var(--fm-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.run-detail-btn {
  justify-self: end;
}

/* ---------- 数据集 ---------- */
.dataset-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 10px;
}

.dataset-card {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface);
  transition: border-color var(--fm-dur-fast) var(--fm-ease);
}

.dataset-card:hover {
  border-color: var(--fm-border-strong);
}

.dataset-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
}

.dataset-actions {
  display: flex;
  align-items: center;
  gap: 0;
}

.dataset-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.dataset-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 8px;
  font-size: 10px;
  color: var(--fm-muted);
}

.dataset-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 160px;
}

.dataset-preview {
  margin: 0;
  padding: 8px;
  max-height: 86px;
  overflow: hidden;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-code-bg);
  font-size: 10px;
  line-height: 1.6;
  color: var(--fm-text-2);
  white-space: pre-wrap;
  word-break: break-all;
}

/* ---------- 套件设置 ---------- */
.settings-panel {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding-bottom: 4px;
}

.settings-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface);
}

.settings-card-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}

.card-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text);
}

.card-desc {
  margin-top: 3px;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.quick-config-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}

.quick-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 9px 10px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface-alt);
  cursor: pointer;
}

.quick-copy {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.quick-name {
  font-size: 11.5px;
  color: var(--fm-text);
}

.quick-key {
  font-size: 9.5px;
  color: var(--fm-muted);
}

.settings-grid,
.editor-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 12px 16px;
}

.settings-grid label,
.editor-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 11.5px;
  color: var(--fm-text-2);
  min-width: 0;
}

.settings-label {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-muted);
}

.settings-grid label.wide,
.editor-grid label.wide {
  grid-column: 1 / -1;
}

.editor-grid label.row {
  flex-direction: row;
  align-items: center;
  gap: 12px;
  color: var(--fm-text);
}

.editor-grid {
  margin-bottom: 12px;
}

.editor-grid .stress-config {
  grid-column: 1 / -1;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.stress-config-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
  color: var(--fm-muted);
}

.stress-hint {
  font-size: 11px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.settings-foot {
  position: sticky;
  bottom: 0;
  display: flex;
  justify-content: flex-end;
  padding: 10px 0 4px;
  margin-top: -2px;
  background: var(--fm-surface);
  border-top: 1px solid var(--fm-border);
}

.drawer-foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  border-top: 1px solid var(--fm-border);
  padding-top: 10px;
}

.mono textarea,
textarea.mono {
  font-family: var(--fm-font-mono);
  font-size: 11.5px;
}

/* ---------- 空白态 ---------- */
.main-empty {
  flex: 1;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 40px 20px;
  text-align: center;
}

.empty-illus {
  width: 64px;
  height: 64px;
  border-radius: var(--fm-radius-lg);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 26px;
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

.main-empty h3 {
  margin: 6px 0 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--fm-text);
}

.main-empty p {
  margin: 0 0 6px;
  max-width: 340px;
  font-size: 11.5px;
  line-height: 1.8;
  color: var(--fm-muted);
}

/* ---------- 预检 ---------- */
.preflight-list {
  margin-top: 10px;
  max-height: 360px;
  overflow: auto;
}
.preflight-item {
  padding: 6px 0;
  border-bottom: 1px dashed var(--fm-border);
  font-size: 12px;
}
.preflight-item.error {
  color: var(--fm-danger);
}
.preflight-hint {
  color: var(--fm-muted);
  font-size: 11px;
  padding-left: 4px;
}

/* ---------- 运行详情抽屉 ---------- */
.run-drawer-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.run-head {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.run-meta {
  flex: 1;
  min-width: 160px;
  font-size: 11px;
  color: var(--fm-muted);
}

.run-head-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.run-overview {
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  gap: 10px;
}

.run-progress-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface-alt);
}

.run-progress-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.run-progress-card :deep(.ant-progress) {
  margin: 0;
}

.run-progress-meta {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.run-metrics {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 6px;
}

.run-metric {
  display: flex;
  flex-direction: column;
  gap: 4px;
  justify-content: center;
  padding: 8px 9px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  min-width: 0;
}

.run-metric span {
  font-size: 9.5px;
  color: var(--fm-muted);
}

.run-metric b {
  font-size: 16px;
  line-height: 1.1;
  font-weight: 600;
  color: var(--fm-text-2);
}

.run-metric.ok b {
  color: var(--fm-success);
}

.run-metric.bad b {
  color: var(--fm-danger);
}

.run-metric.warn b {
  color: var(--fm-warning);
}

.run-flow {
  padding: 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface-alt);
}

.run-flow-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
}

.run-flow-head .detail-label {
  margin: 0;
}

.run-flow-hint {
  display: block;
  margin-top: 2px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.run-flow :deep(.af-cases) {
  background: var(--fm-surface);
}

.detail-label {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.run-cases-card,
.case-detail-card,
.artifacts-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
  background: var(--fm-surface);
}

.case-detail-card {
  background: var(--fm-surface-alt);
}

.run-card-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.run-card-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--fm-text);
}

.run-card-desc {
  font-size: 10.5px;
  color: var(--fm-muted);
}

.run-case-list {
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  overflow: hidden;
  background: var(--fm-surface);
}

.run-case-head-row,
.run-case-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 62px 48px 72px 52px;
  align-items: center;
  gap: 8px;
  padding: 0 10px;
}

.run-case-head-row {
  height: 27px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
  font-size: 9.5px;
  font-weight: 600;
  color: var(--fm-muted);
}

.run-case-row {
  width: 100%;
  min-height: 38px;
  border: none;
  border-bottom: 1px dashed var(--fm-border);
  border-left: 2px solid transparent;
  background: transparent;
  text-align: left;
  font-size: 11.5px;
  cursor: pointer;
  transition: background var(--fm-dur-fast) var(--fm-ease);
}

.run-case-row:last-child {
  border-bottom: none;
}

.run-case-row:hover {
  background: var(--fm-surface-alt);
}

.run-case-row.active {
  background: var(--fm-primary-soft);
  border-left-color: var(--fm-primary);
}

.run-case-main {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.run-case-dot {
  width: 7px;
  height: 7px;
  flex-shrink: 0;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-muted);
}

.run-case-row.passed .run-case-dot,
.run-status-pill.passed .run-case-dot {
  background: var(--fm-success);
}

.run-case-row.failed .run-case-dot {
  background: var(--fm-danger);
}

.run-case-row.error .run-case-dot {
  background: var(--fm-warning);
}

.run-case-row.running .run-case-dot,
.run-case-row.queued .run-case-dot {
  background: var(--fm-primary);
}

.run-case-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--fm-text);
}

.run-case-row.passed .run-case-status {
  color: var(--fm-success);
}

.run-case-row.failed .run-case-status {
  color: var(--fm-danger);
}

.run-case-row.error .run-case-status {
  color: var(--fm-warning);
}

.run-case-status {
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-muted);
}

.run-case-assert,
.run-case-duration {
  font-size: 10px;
  color: var(--fm-muted);
}

.run-case-flag {
  font-size: 9.5px;
  color: var(--fm-muted);
}

.run-case-flag.has {
  color: var(--fm-primary);
  font-weight: 600;
}

.run-cases-empty {
  padding: 18px 10px;
  text-align: center;
  font-size: 11px;
  color: var(--fm-muted);
}

.case-detail-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.case-detail-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.case-detail-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--fm-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.case-detail-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.meta-chip {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  font-size: 10px;
  color: var(--fm-text-2);
  white-space: nowrap;
}

.detail-block {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.detail-block-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.detail-block-meta {
  font-size: 9.5px;
  font-weight: 400;
  color: var(--fm-muted);
}

.assertion-list {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.assertion-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 6px 9px;
  border-radius: var(--fm-radius);
  background: var(--fm-success-soft);
  font-size: 11.5px;
  color: var(--fm-text);
}

.assertion-row.failed {
  background: var(--fm-danger-soft);
}

.assertion-state {
  flex-shrink: 0;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-success);
}

.assertion-row.failed .assertion-state {
  color: var(--fm-danger);
}

.assertion-name {
  font-weight: 500;
}

.assertion-msg {
  font-size: 10.5px;
  color: var(--fm-muted);
  word-break: break-word;
}

.no-log-hint {
  padding: 12px;
  border: 1px dashed var(--fm-border);
  border-radius: var(--fm-radius);
  background: var(--fm-surface);
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.snapshot-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.artifacts-card {
  gap: 6px;
}

.artifact-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 0;
  border-bottom: 1px dashed var(--fm-border);
  font-size: 11.5px;
}

.artifact-row:last-child {
  border-bottom: none;
}

.artifact-icon {
  color: var(--fm-muted);
  font-size: 12px;
}

.artifact-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--fm-text-2);
}

.artifact-size {
  color: var(--fm-muted);
  font-size: 10px;
}

@media (max-width: 1120px) {
  .suite-pane {
    width: 236px;
    flex-basis: 236px;
  }

  .run-overview {
    grid-template-columns: 1fr;
  }
}

@media (max-width: 900px) {
  .layout {
    flex-direction: column;
  }

  .suite-pane {
    width: 100%;
    flex: 0 0 200px;
  }

  .snapshot-grid,
  .quick-config-grid {
    grid-template-columns: 1fr;
  }
}
</style>
