<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useRouter } from 'vue-router'
import { message, Modal } from 'ant-design-vue'
import { save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  ApiOutlined,
  CheckCircleOutlined,
  ClearOutlined,
  CodeOutlined,
  ControlOutlined,
  CopyOutlined,
  DownOutlined,
  DownloadOutlined,
  DeleteOutlined,
  FileZipOutlined,
  FilterOutlined,
  FolderOutlined,
  GlobalOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  ReloadOutlined,
  RightOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SearchOutlined,
  SendOutlined,
  SettingOutlined,
  StopOutlined,
} from '@ant-design/icons-vue'
import * as api from '@/api/capture'
import { usePageState } from '@/composables/usePageState'
import { usePageActive } from '@/composables/usePageActive'
import type {
  AutoCaptureView,
  CaptureBody,
  CaptureCaInfo,
  CaptureFlow,
  CaptureFlowDetail,
  CaptureHeader,
  CaptureRepeatResult,
  CaptureStatus,
  InterceptView,
  PendingBreakpoint,
} from '@/types/capture'
import { captureFlowPrompt } from '@/utils/aiScenarios'
import { setHandoff } from '@/stores/handoff'
import { formatDateTime } from '@/utils/datetime'
import {
  buildCaptureTree,
  captureFlowLabel,
  captureTreeKeys,
  captureTreeWindow,
  type CaptureHostTree,
  type CaptureTreeNode,
} from '@/utils/captureTree'
import CaptureInterceptDrawer from '@/components/CaptureInterceptDrawer.vue'
import CaptureBreakpointModal from '@/components/CaptureBreakpointModal.vue'
import { copyToClipboard } from '@/utils/clipboard'
import { isMac } from '@/utils/platform'

/** 树形列表的扁平化行：域名根 / 路径目录 / 请求叶子 */
type TreeRow =
  | { kind: 'host'; key: string; depth: number; group: CaptureHostTree }
  | { kind: 'folder'; key: string; depth: number; node: CaptureTreeNode }
  | { kind: 'flow'; key: string; depth: number; flow: CaptureFlow }

interface GroupMenu {
  x: number
  y: number
  key: string
  host: string
  ids: number[]
}

interface RepeatForm {
  method: string
  url: string
  headers: CaptureHeader[]
  body: string
  /** 原始请求体是二进制时不允许改写，重发按原样发送 */
  bodyLocked: boolean
  originalBody: string
}

defineOptions({ name: 'Capture' })

const status = ref<CaptureStatus>(emptyStatus())
// 自动捕获：启动应用就接管系统代理，用户不用来这一页点「录制」
const autoCapture = ref<AutoCaptureView | null>(null)
const autoBusy = ref(false)
const autoVia = computed(
  () => Boolean(autoCapture.value?.running && autoCapture.value?.upstreamProxy),
)

const autoHint = computed(() => {
  if (!autoCapture.value) return '正在读取自动捕获状态'
  if (!autoCapture.value.enabled) return '已关闭：只有手动点「录制」时才抓流量'
  if (autoVia.value) {
    return `经上游代理 ${autoCapture.value.upstreamProxy} 转发：抓得到流量，出口仍沿用你原来的代理，不抢它的分流规则`
  }
  if (autoCapture.value.scope === 'all') {
    return '开启中：全部流量经本机代理（退出自动还原）'
  }
  return '开启中：只把大模型接口域名指到本机，浏览器等流量直连（退出自动还原）'
})
const ca = ref<CaptureCaInfo>(emptyCa())
// 流量与详情都是整块替换，用 shallowRef 避免每次轮询为上千条记录创建深层响应式代理
const flows = shallowRef<CaptureFlow[]>([])
const detail = shallowRef<CaptureFlowDetail | null>(null)
const selectedId = ref<number | null>(null)
const filter = usePageState('capture.filter', '')
const onlyErrors = usePageState('capture.only-errors', false)
// 展示层过滤：只影响列表显示，不影响录制、重发与导出
const hostFilter = usePageState<string[]>('capture.host-filter', [])
const methodFilter = usePageState<string[]>('capture.method-filter', [])
const statusFilter = usePageState('capture.status-filter', 'all')
const mimeFilter = usePageState<string[]>('capture.mime-filter', [])
const minDuration = usePageState<number | null>('capture.min-duration', null)
const autoScroll = ref(true)
const filtersOpen = ref(false)
const port = ref(8888)
const bindAddr = ref('127.0.0.1')
const starting = ref(false)
const stopping = ref(false)
const loadingCa = ref(false)
const installingCa = ref(false)
const sysproxyBusy = ref(false)
const settingsOpen = ref(false)
const interceptOpen = ref(false)
const interceptView = shallowRef<InterceptView>(emptyIntercept())
const repeatBusy = ref(false)
const repeatOpen = ref(false)
const repeatResultOpen = ref(false)
const repeatResult = ref<CaptureRepeatResult | null>(null)
const repeatResultPretty = ref(true)
const repeatForm = ref<RepeatForm>({
  method: 'GET',
  url: '',
  headers: [],
  body: '',
  bodyLocked: false,
  originalBody: '',
})
const repeatMethods = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS']
const repeatSkipHeaders = new Set([
  'host',
  'content-length',
  'connection',
  'proxy-connection',
  'transfer-encoding',
  'upgrade',
  'keep-alive',
  'content-encoding',
])
const exporting = ref(false)
/** 已展开的域名 / 目录节点键（h:域名、d:域名:/路径）；默认为空，即全部折叠 */
const expandedNodes = ref<Set<string>>(new Set())
const groupMenu = ref<GroupMenu | null>(null)
const requestPretty = usePageState('capture.request-pretty', true)
const responsePretty = usePageState('capture.response-pretty', true)
const flowList = ref<HTMLElement | null>(null)
/** 虚拟滚动的输入：列表滚动位置与可视高度（行高固定，窗口按像素算） */
const listScrollTop = ref(0)
const listViewport = ref(0)
let listObserver: ResizeObserver | null = null
const workspace = ref<HTMLElement | null>(null)
const splitWidth = ref(380)
const resizing = ref(false)
const tauriReady = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
let timer: number | undefined
let caTimer: number | undefined
/** 上一次列表刷新时后端已记录的流量总数，用来跳过没有新增流量的轮询 */
let lastFlowCount = -1
let tickBusy = false

function emptyStatus(): CaptureStatus {
  return {
    state: 'idle',
    port: 0,
    bindAddr: '127.0.0.1',
    sessionId: null,
    startedAt: 0,
    flowCount: 0,
    dropped: 0,
    caInstalled: false,
    sysproxyOn: false,
    upstreamProxy: null,
    lastError: null,
  }
}

function emptyCa(): CaptureCaInfo {
  return {
    exists: false,
    fingerprint: '',
    thumbprint: '',
    createdAt: 0,
    expiresAt: 0,
    installed: false,
  }
}

function emptyIntercept(): InterceptView {
  return {
    breakpointsEnabled: false,
    breakpointsActive: false,
    mapEnabled: false,
    mapActive: false,
    remoteEnabled: false,
    remoteActive: false,
    weak: {
      enabled: false,
      preset: 'custom',
      latencyMs: 200,
      jitterMs: 50,
      bandwidthKbps: 0,
      lossPercent: 0,
      patterns: [],
    },
    breakpointRules: [],
    mapRules: [],
    remoteRules: [],
    pausedTotal: 0,
    pendingCount: 0,
    maxPending: 32,
    timeoutSeconds: 120,
    pending: [],
  }
}

const pendingBreakpoints = computed<PendingBreakpoint[]>(
  () => interceptView.value.pending ?? [],
)
const pendingCount = computed(() => pendingBreakpoints.value.length)
const interceptActive = computed(
  () =>
    interceptView.value.breakpointsActive ||
    interceptView.value.mapActive ||
    interceptView.value.remoteActive ||
    interceptView.value.weak?.enabled === true,
)

const running = computed(
  () => status.value.state === 'running' || status.value.state === 'starting',
)
const stateText = computed(() => {
  switch (status.value.state) {
    case 'starting':
      return '启动中'
    case 'running':
      return '录制中'
    case 'stopping':
      return '停止中'
    case 'error':
      return '异常'
    default:
      return '未开始'
  }
})
const proxyAddress = computed(() => {
  const activePort = status.value.port > 0 ? status.value.port : Number(port.value) || 8888
  const activeBind = status.value.port > 0 ? status.value.bindAddr : bindAddr.value
  return `${activeBind}:${activePort}`
})
const localProxy = computed(() => {
  const activePort = status.value.port > 0 ? status.value.port : Number(port.value) || 8888
  return `127.0.0.1:${activePort}`
})
const isLan = computed(() => bindAddr.value === '0.0.0.0' || status.value.bindAddr === '0.0.0.0')
const lanIps = ref<string[]>([])
const phoneProxy = computed(() => {
  const ip = lanIps.value[0]
  if (!ip) return ''
  const activePort = status.value.port > 0 ? status.value.port : Number(port.value) || 8888
  return `${ip}:${activePort}`
})
const statusOptions = [
  { value: 'all', label: '全部状态' },
  { value: '2xx', label: '2xx 成功' },
  { value: '3xx', label: '3xx 重定向' },
  { value: '4xx', label: '4xx 客户端错误' },
  { value: '5xx', label: '5xx 服务端错误' },
  { value: 'error', label: '请求失败' },
]

const mimeKinds = [
  { value: 'json', label: 'JSON' },
  { value: 'xml', label: 'XML' },
  { value: 'html', label: 'HTML' },
  { value: 'javascript', label: 'JS' },
  { value: 'css', label: 'CSS' },
  { value: 'image', label: '图片' },
  { value: 'font', label: '字体' },
  { value: 'text', label: '文本' },
  { value: 'other', label: '其他' },
]

/** 把 Content-Type 归成有限的几类，避免下拉里出现几百种带参数的写法 */
function mimeKind(contentType: string) {
  const value = (contentType || '').toLowerCase()
  if (!value) return 'other'
  if (value.includes('json')) return 'json'
  if (value.includes('xml')) return 'xml'
  if (value.includes('html')) return 'html'
  if (value.includes('javascript') || value.includes('ecmascript')) return 'javascript'
  if (value.includes('css')) return 'css'
  if (value.startsWith('image/')) return 'image'
  if (value.includes('font')) return 'font'
  if (value.startsWith('text/')) return 'text'
  return 'other'
}

function statusKind(flow: CaptureFlow) {
  if (flow.error || flow.status == null) return 'error'
  if (flow.status >= 500) return '5xx'
  if (flow.status >= 400) return '4xx'
  if (flow.status >= 300) return '3xx'
  return '2xx'
}

const hostOptions = computed(() =>
  [...new Set(flows.value.map((flow) => flow.host))].sort().map((host) => ({
    value: host,
    label: host,
  })),
)
const methodOptions = computed(() =>
  [...new Set(flows.value.map((flow) => flow.method.toUpperCase()))].sort().map((method) => ({
    value: method,
    label: method,
  })),
)
const mimeOptions = computed(() =>
  mimeKinds.filter((kind) => flows.value.some((flow) => mimeKind(flow.contentType) === kind.value)),
)

const filterActive = computed(
  () =>
    !!filter.value.trim() ||
    onlyErrors.value ||
    hostFilter.value.length > 0 ||
    methodFilter.value.length > 0 ||
    statusFilter.value !== 'all' ||
    mimeFilter.value.length > 0 ||
    (minDuration.value ?? 0) > 0,
)
const activeFilterCount = computed(() => {
  let count = 0
  if (filter.value.trim()) count += 1
  if (onlyErrors.value) count += 1
  if (hostFilter.value.length) count += 1
  if (methodFilter.value.length) count += 1
  if (statusFilter.value !== 'all') count += 1
  if (mimeFilter.value.length) count += 1
  if ((minDuration.value ?? 0) > 0) count += 1
  return count
})

function resetFilters() {
  filter.value = ''
  onlyErrors.value = false
  hostFilter.value = []
  methodFilter.value = []
  statusFilter.value = 'all'
  mimeFilter.value = []
  minDuration.value = null
}

const visibleFlows = computed(() => {
  const keyword = filter.value.trim().toLowerCase()
  const minMs = minDuration.value ?? 0
  return flows.value.filter((flow) => {
    if (onlyErrors.value && !flow.error && (flow.status ?? 0) < 400) return false
    if (hostFilter.value.length && !hostFilter.value.includes(flow.host)) return false
    if (methodFilter.value.length && !methodFilter.value.includes(flow.method.toUpperCase())) {
      return false
    }
    if (statusFilter.value !== 'all' && statusKind(flow) !== statusFilter.value) return false
    if (mimeFilter.value.length && !mimeFilter.value.includes(mimeKind(flow.contentType))) return false
    if (minMs > 0 && flow.durationMs < minMs) return false
    if (!keyword) return true
    return [flow.method, flow.host, flow.path, flow.status?.toString() ?? '', flow.contentType]
      .some((value) => value.toLowerCase().includes(keyword))
  })
})

/** 域名 → 路径分段树；过滤只改树的内容，不改抓包本身 */
const hostTree = computed(() => buildCaptureTree(visibleFlows.value))

/** 把树按当前折叠状态拍平成可渲染的行，避免递归组件与深层响应式开销 */
const treeRows = computed<TreeRow[]>(() => {
  const rows: TreeRow[] = []
  const walk = (nodes: CaptureTreeNode[], depth: number) => {
    for (const node of nodes) {
      rows.push({ kind: 'folder', key: node.key, depth, node })
      if (isCollapsed(node.key)) continue
      walk(node.children, depth + 1)
      for (const flow of node.flows) {
        rows.push({ kind: 'flow', key: `f:${flow.id}`, depth: depth + 1, flow })
      }
    }
  }
  for (const group of hostTree.value) {
    rows.push({ kind: 'host', key: group.key, depth: 0, group })
    if (isCollapsed(group.key)) continue
    walk(group.children, 1)
    // 根路径请求直接挂在域名下
    for (const flow of group.flows) {
      rows.push({ kind: 'flow', key: `f:${flow.id}`, depth: 1, flow })
    }
  }
  return rows
})

/** 虚拟滚动窗口：只渲染视口附近的几十行，5000 条流量也不一次性铺 DOM */
const listWindow = computed(() =>
  captureTreeWindow(treeRows.value, listScrollTop.value, listViewport.value || 600),
)

// 列表容器挂载 / 尺寸变化时同步可视高度
watch(flowList, (element) => {
  listObserver?.disconnect()
  listObserver = null
  if (!element) return
  listViewport.value = element.clientHeight
  listObserver = new ResizeObserver(() => {
    listViewport.value = element.clientHeight
  })
  listObserver.observe(element)
})

// 折叠 / 过滤后总高度变矮时把滚动位置收回，避免停在空白区
watch(
  treeRows,
  () => {
    const element = flowList.value
    if (!element) return
    const max = Math.max(0, element.scrollHeight - element.clientHeight)
    if (element.scrollTop > max) element.scrollTop = max
    listScrollTop.value = element.scrollTop
  },
  { flush: 'post' },
)

const errorCount = computed(() => flows.value.filter((flow) => flow.error).length)
const queryParams = computed(() => (detail.value ? queryRows(detail.value.path) : []))
const requestCookies = computed(() =>
  detail.value ? cookieRows(detail.value.requestHeaders, 'request') : [],
)
const responseCookies = computed(() =>
  detail.value ? cookieRows(detail.value.responseHeaders, 'response') : [],
)

function isCollapsed(key: string) {
  // 过滤时强制展开，确保命中的请求一眼可见
  if (filterActive.value) return false
  return !expandedNodes.value.has(key)
}

function toggleNode(key: string) {
  const next = new Set(expandedNodes.value)
  if (next.has(key)) next.delete(key)
  else next.add(key)
  expandedNodes.value = next
}

/** 该域名下所有层级的请求 ID，供右键菜单导出 / 删除使用 */
function flowIdsOf(group: CaptureHostTree): number[] {
  const ids: number[] = []
  const walk = (nodes: CaptureTreeNode[]) => {
    for (const node of nodes) {
      for (const flow of node.flows) ids.push(flow.id)
      walk(node.children)
    }
  }
  for (const flow of group.flows) ids.push(flow.id)
  walk(group.children)
  return ids
}

function openGroupMenu(event: MouseEvent, group: CaptureHostTree) {
  closeGroupMenu()
  // 菜单宽约 230、高约 190，贴边时向内收，避免被窗口裁掉
  const x = Math.max(8, Math.min(event.clientX, window.innerWidth - 238))
  const y = Math.max(8, Math.min(event.clientY, window.innerHeight - 198))
  groupMenu.value = {
    x,
    y,
    key: group.key,
    host: group.host,
    // 右键菜单的导出 / 删除要求该域名下所有层级的流量
    ids: flowIdsOf(group),
  }
}

function closeGroupMenu() {
  groupMenu.value = null
}

function expandAll() {
  expandedNodes.value = new Set(captureTreeKeys(hostTree.value))
}

function collapseAll() {
  expandedNodes.value = new Set()
}

function methodClass(method: string) {
  return `method-${method.toUpperCase()}`
}

function statusTone(code: number | null) {
  if (code == null) return 'st-error'
  if (code >= 500) return 'st-5xx'
  if (code >= 400) return 'st-4xx'
  if (code >= 300) return 'st-3xx'
  if (code >= 200) return 'st-2xx'
  return 'st-error'
}

function statusClass(flow: CaptureFlow) {
  return flow.error ? 'st-error' : statusTone(flow.status)
}

function formatBytes(value: number) {
  if (!value) return '—'
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`
  return `${(value / 1024 / 1024).toFixed(2)} MB`
}

function formatDuration(value: number) {
  if (value < 1000) return `${value} ms`
  return `${(value / 1000).toFixed(2)} s`
}

function pad(value: number, length = 2) {
  return String(value).padStart(length, '0')
}

function formatClock(timestamp: number) {
  if (!timestamp) return '—'
  const date = new Date(timestamp)
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(
    date.getMilliseconds(),
    3,
  )}`
}

function headerText(headers: CaptureHeader[]) {
  return headers.map((header) => `${header.name}: ${header.value}`).join('\n') || '（空）'
}

function decodeValue(value: string) {
  try {
    return decodeURIComponent(value.replace(/\+/g, ' '))
  } catch {
    return value
  }
}

function queryRows(path: string): CaptureHeader[] {
  const index = path.indexOf('?')
  if (index < 0) return []
  return path
    .slice(index + 1)
    .split('&')
    .filter(Boolean)
    .map((pair) => {
      const [name, ...rest] = pair.split('=')
      return { name: decodeValue(name ?? ''), value: decodeValue(rest.join('=')) }
    })
}

function cookieRows(headers: CaptureHeader[], kind: 'request' | 'response'): CaptureHeader[] {
  if (kind === 'request') {
    return headers
      .filter((header) => header.name.toLowerCase() === 'cookie')
      .flatMap((header) =>
        header.value
          .split(';')
          .map((item) => item.trim())
          .filter(Boolean)
          .map((item) => {
            const [name, ...rest] = item.split('=')
            return { name: name.trim(), value: rest.join('=').trim() }
          }),
      )
  }
  return headers
    .filter((header) => header.name.toLowerCase() === 'set-cookie')
    .map((header) => {
      const [pair, ...attrs] = header.value.split(';')
      const [name, ...rest] = pair.split('=')
      return {
        name: name.trim(),
        value: [rest.join('=').trim(), ...attrs.map((attr) => attr.trim())]
          .filter(Boolean)
          .join('; '),
      }
    })
}

function currentUrl(flow: CaptureFlowDetail) {
  return `${flow.scheme}://${flow.host}${flow.path}`
}

function shellQuote(value: string) {
  return `'${value.replace(/'/g, `'\\''`)}'`
}

function curlText(flow: CaptureFlowDetail) {
  const parts = [`curl -X ${flow.method} ${shellQuote(currentUrl(flow))}`]
  for (const header of flow.requestHeaders) {
    const name = header.name.toLowerCase()
    if (['host', 'content-length', 'connection', 'proxy-connection'].includes(name)) continue
    parts.push(`  -H ${shellQuote(`${header.name}: ${header.value}`)}`)
  }
  if (flow.requestBody.text) {
    parts.push(`  --data-raw ${shellQuote(flow.requestBody.text)}`)
  }
  return parts.join(' \\\n')
}

function isJsonBody(body: CaptureBody) {
  if (!body.text) return false
  if (body.contentType.includes('json')) return true
  return /^\s*[{\[]/.test(body.text)
}

/** 超过这个体积不再做 JSON 美化：大 body 的 parse/stringify 会明显阻塞渲染 */
const BODY_PRETTY_LIMIT = 512 * 1024

function bodyText(body: CaptureBody, pretty: boolean) {
  if (!body.text) return ''
  if (!pretty || !isJsonBody(body) || body.text.length > BODY_PRETTY_LIMIT) return body.text
  try {
    return JSON.stringify(JSON.parse(body.text), null, 2)
  } catch {
    return body.text
  }
}

function bodyDataUrl(body: CaptureBody) {
  if (!body.base64) return ''
  return `data:${body.contentType || 'application/octet-stream'};base64,${body.base64}`
}

function rawRequest() {
  const flow = detail.value
  if (!flow) return ''
  const body = flow.requestBody.text ? `\n\n${flow.requestBody.text}` : ''
  return `${flow.method} ${flow.path} ${flow.httpVersion}\n${headerText(flow.requestHeaders)}${body}`
}

function rawResponse() {
  const flow = detail.value
  if (!flow) return ''
  const body = flow.responseBody.text ? `\n\n${flow.responseBody.text}` : ''
  return `${flow.httpVersion} ${flow.status ?? 'ERR'}\n${headerText(flow.responseHeaders)}${body}`
}

// 模板里多次读取同一份 body；缓存成 computed，轮询引起的重渲染不再重复 parse / stringify
const requestBodyDisplay = computed(() =>
  detail.value ? bodyText(detail.value.requestBody, requestPretty.value) : '',
)
const responseBodyDisplay = computed(() =>
  detail.value ? bodyText(detail.value.responseBody, responsePretty.value) : '',
)
const rawRequestText = computed(() => rawRequest())
const rawResponseText = computed(() => rawResponse())

function bodyExtension(body: CaptureBody) {
  const type = body.contentType
  if (type.includes('json')) return 'json'
  if (type.includes('html')) return 'html'
  if (type.includes('xml')) return 'xml'
  if (type.includes('javascript')) return 'js'
  if (type.includes('css')) return 'css'
  if (type.includes('svg')) return 'svg'
  if (type.includes('png')) return 'png'
  if (type.includes('jpeg') || type.includes('jpg')) return 'jpg'
  if (type.includes('gif')) return 'gif'
  if (type.includes('webp')) return 'webp'
  if (type.startsWith('text/')) return 'txt'
  return 'bin'
}

/** 状态对象每次都是新引用；值没变就不赋值，避免整页无意义重渲染 */
function sameStatus(a: CaptureStatus, b: CaptureStatus) {
  return (
    a.state === b.state &&
    a.port === b.port &&
    a.bindAddr === b.bindAddr &&
    a.sessionId === b.sessionId &&
    a.startedAt === b.startedAt &&
    a.flowCount === b.flowCount &&
    a.dropped === b.dropped &&
    a.caInstalled === b.caInstalled &&
    a.sysproxyOn === b.sysproxyOn &&
    a.upstreamProxy === b.upstreamProxy &&
    a.lastError === b.lastError
  )
}

function sameCa(a: CaptureCaInfo, b: CaptureCaInfo) {
  return (
    a.exists === b.exists &&
    a.fingerprint === b.fingerprint &&
    a.thumbprint === b.thumbprint &&
    a.createdAt === b.createdAt &&
    a.expiresAt === b.expiresAt &&
    a.installed === b.installed
  )
}

async function refreshStatus() {
  try {
    const next = await api.captureStatus()
    if (sameStatus(status.value, next)) return
    status.value = next
    if (next.state !== 'idle') {
      port.value = next.port || port.value
      bindAddr.value = next.bindAddr || bindAddr.value
    }
  } catch {
    // 页面刚启动或后端重启时忽略，下一轮再取
  }
}

function onAutoChange(checked: boolean | string | number) {
  void toggleAuto(Boolean(checked))
}

async function refreshAuto() {  try {
    autoCapture.value = await api.captureAutoGet()
  } catch {
    // 后端还没就绪时保持上一次的值
  }
}

/** 开关自动捕获：后端会立即启停代理并接管/还原系统代理 */
async function toggleAuto(next: boolean) {
  if (autoBusy.value) return
  autoBusy.value = true
  try {
    autoCapture.value = await api.captureAutoSet(next, autoCapture.value?.scope)
    await refreshStatus()
    message.success(next ? '自动捕获已开启，重启应用后依然生效' : '自动捕获已关闭')
  } catch (error) {
    message.error(String(error))
    await refreshAuto()
  } finally {
    autoBusy.value = false
  }
}

/** `force` 用于主动刷新（首次进入、重发、清空后），轮询时流量数没变就跳过 */async function refreshFlows(force = false) {
  if (!force && flows.value.length > 0 && status.value.flowCount === lastFlowCount) return
  try {
    const next = await api.captureFlows(1000)
    lastFlowCount = status.value.flowCount
    flows.value = next
    if (autoScroll.value && !filterActive.value) {
      await nextTick()
      if (flowList.value) flowList.value.scrollTop = flowList.value.scrollHeight
    }
  } catch {
    // 代理未启动或后端重启时忽略，下一轮再取
  }
}

/** 挂起队列里带 body，不能整体深比较；用轻量签名判断是否真的变了 */
function interceptKey(view: InterceptView) {
  return [
    view.breakpointsEnabled,
    view.mapEnabled,
    view.remoteEnabled,
    view.pendingCount,
    view.pausedTotal,
    view.pending.map((item) => item.pauseId).join(','),
    view.weak.enabled,
    view.weak.preset,
    view.weak.latencyMs,
    view.weak.jitterMs,
    view.weak.bandwidthKbps,
    view.weak.lossPercent,
    view.weak.patterns.join('|'),
    view.breakpointRules.length,
    view.mapRules.length,
    view.remoteRules.length,
  ].join('|')
}

let lastInterceptKey = ''

/** 断点 / 本地映射 / 弱网状态与挂起队列；空闲时也取，方便显示已有规则 */
async function refreshIntercept() {
  try {
    const next = await api.captureInterceptState()
    const key = interceptKey(next)
    if (key === lastInterceptKey) return
    lastInterceptKey = key
    interceptView.value = next
  } catch {
    // 后端未就绪时忽略，下一轮再取
  }
}

function onInterceptChanged(view: InterceptView) {
  lastInterceptKey = interceptKey(view)
  interceptView.value = view
}

async function refreshCa(silent = false) {
  if (!silent) loadingCa.value = true
  try {
    const next = await api.captureCaInfo()
    if (!sameCa(ca.value, next)) ca.value = next
  } catch (error) {
    if (!silent) message.error(String(error))
  } finally {
    if (!silent) loadingCa.value = false
  }
}

/** 页面不可见或上一轮没跑完时跳过，避免后台空转与请求堆积 */
async function tick() {
  if (tickBusy || document.visibilityState !== 'visible') return
  tickBusy = true
  try {
    await refreshStatus()
    if (running.value) {
      void refreshIntercept()
      await refreshFlows()
    }
  } finally {
    tickBusy = false
  }
}

function onListScroll() {
  closeGroupMenu()
  const element = flowList.value
  if (!element) return
  listScrollTop.value = element.scrollTop
  autoScroll.value = element.scrollHeight - element.scrollTop - element.clientHeight < 40
}

const router = useRouter()

/** 5.5 页面现场交接：把当前流量摘要交给航仔，不自动发送 */
function askHangzai() {
  const flow = detail.value
  if (!flow) return
  setHandoff({
    source: 'capture',
    title: `${flow.method} ${flow.host}${flow.path}${flow.status ? ` · ${flow.status}` : ''}`,
    prompt: captureFlowPrompt(flow),
  })
  router.push('/ai')
}

async function selectFlow(flow: CaptureFlow) {
  selectedId.value = flow.id
  requestPretty.value = true
  responsePretty.value = true
  try {
    detail.value = await api.captureFlowDetail(flow.id)
  } catch (error) {
    detail.value = null
    message.error(String(error))
  }
}

async function clearFlows() {
  try {
    status.value = await api.captureFlowClear()
    flows.value = []
    expandedNodes.value = new Set()
    lastFlowCount = 0
    selectedId.value = null
    detail.value = null
  } catch (error) {
    message.error(String(error))
  }
}

async function start() {
  if (running.value) return
  const targetPort = Number(port.value)
  if (!Number.isInteger(targetPort) || targetPort < 0 || targetPort > 65535) {
    message.warning('端口需在 0~65535 之间')
    return
  }
  starting.value = true
  try {
    flows.value = []
    expandedNodes.value = new Set()
    lastFlowCount = 0
    selectedId.value = null
    detail.value = null
    status.value = await api.captureStart({
      port: targetPort,
      bindAddr: bindAddr.value,
      sslHosts: [],
      ignorePatterns: [],
      captureStatic: true,
    })
    port.value = status.value.port || targetPort
    autoScroll.value = true
    message.success(`代理已启动：${proxyAddress.value}`)
    void refreshIntercept()
    if (!ca.value.installed) {
      message.warning('代理已启动，但根证书未被系统信任，HTTPS 仍无法解密')
    }
  } catch (error) {
    message.error(String(error))
    await refreshStatus()
  } finally {
    starting.value = false
  }
}

async function stop() {
  if (!running.value) return
  stopping.value = true
  try {
    status.value = await api.captureStop()
    // 自动捕获开着时点「停止」，说明这次不想抓了：顺带关掉开关，
    // 否则下次启动又悄悄接管，用户会觉得「明明停了怎么又开了」
    if (autoCapture.value?.enabled) {
      autoCapture.value = await api.captureAutoSet(false, autoCapture.value.scope)
      message.success('已停止录制，自动捕获一并关闭')
    } else {
      message.success('已停止录制，端口已释放')
    }
    void refreshIntercept()
  } catch (error) {
    message.error(String(error))
  } finally {
    stopping.value = false
  }
}

async function exportCa() {
  try {
    const path = await saveDialog({
      defaultPath: 'astroman-ca.crt',
      filters: [{ name: '根证书', extensions: ['crt', 'pem'] }],
    })
    if (!path) return
    await api.captureCaExport(path)
    message.success(
      isMac
        ? '证书已导出，双击导入钥匙串并把「安全套接字层（SSL）」设为「始终信任」'
        : '证书已导出，双击安装到「受信任的根证书颁发机构」',
    )
  } catch (error) {
    message.error(String(error))
  }
}

function installCa() {
  Modal.confirm({
    title: '安装当前根证书？',
    content: isMac
      ? '将把当前根证书写入登录钥匙串并设为「始终信任」（可能需要输入一次登录密码）。安装后 HTTPS 流量才能被解密；如果之前装过旧证书，这一步会用当前证书覆盖安装。'
      : '将把当前根证书安装到「当前用户 → 受信任的根证书颁发机构」。安装后 HTTPS 流量才能被解密；如果之前装过旧证书，这一步会用当前证书覆盖安装。',
    okText: '安装',
    cancelText: '取消',
    async onOk() {
      installingCa.value = true
      try {
        ca.value = await api.captureCaInstall()
        if (ca.value.installed) {
          message.success('根证书已安装并被系统信任')
        } else {
          message.warning('安装命令已执行，但暂未检测到信任状态，请点「重新检测」')
        }
      } catch (error) {
        message.error(String(error))
      } finally {
        installingCa.value = false
      }
    },
  })
}

async function toggleSysproxy() {
  sysproxyBusy.value = true
  try {
    status.value = status.value.sysproxyOn
      ? await api.captureSysproxyDisable()
      : await api.captureSysproxyEnable()
    message.success(status.value.sysproxyOn ? '已接管系统代理' : '已恢复系统代理')
  } catch (error) {
    message.error(String(error))
  } finally {
    sysproxyBusy.value = false
  }
}

function regenerateCa() {
  Modal.confirm({
    title: '重新生成根证书？',
    content:
      '旧证书会立即失效。已经安装过旧证书的浏览器和手机会出现证书警告，需要卸载旧证书并重新安装。',
    okText: '重新生成',
    okType: 'danger',
    cancelText: '取消',
    async onOk() {
      try {
        ca.value = await api.captureCaGenerate(true)
        message.success('已生成新证书，请重新安装')
      } catch (error) {
        message.error(String(error))
      }
    },
  })
}

async function copyText(text: string, label: string) {
  if (!text) return
  try {
    await copyToClipboard(text)
    message.success(`${label}已复制`)
  } catch {
    message.warning('当前环境不支持剪贴板')
  }
}

async function refreshLanIps() {
  try {
    lanIps.value = await api.captureLanIps()
  } catch {
    lanIps.value = []
  }
}

const repeatMethodOptions = computed(() => {
  const options = new Set(repeatMethods)
  if (repeatForm.value.method) options.add(repeatForm.value.method)
  return Array.from(options)
})

function fillRepeatForm(flow: CaptureFlowDetail) {
  const text = flow.requestBody.text
  repeatForm.value = {
    method: flow.method,
    url: currentUrl(flow),
    headers: flow.requestHeaders
      .filter((header) => !repeatSkipHeaders.has(header.name.toLowerCase()))
      .map((header) => ({ name: header.name, value: header.value })),
    body: text ?? '',
    bodyLocked: flow.requestBody.size > 0 && text === null,
    originalBody: text ?? '',
  }
}

function openRepeat() {
  if (!detail.value) return
  fillRepeatForm(detail.value)
  repeatOpen.value = true
}

function resetRepeat() {
  if (detail.value) fillRepeatForm(detail.value)
}

function addRepeatHeader() {
  repeatForm.value.headers.push({ name: '', value: '' })
}

function removeRepeatHeader(index: number) {
  repeatForm.value.headers.splice(index, 1)
}

function closeRepeatResult() {
  repeatResultOpen.value = false
  repeatResult.value = null
}

async function submitRepeat() {
  if (repeatBusy.value) return
  const flow = detail.value
  if (!flow) return
  const form = repeatForm.value
  const url = form.url.trim()
  if (!/^https?:\/\//i.test(url)) {
    message.warning('URL 需要以 http:// 或 https:// 开头')
    return
  }
  const method = form.method.trim().toUpperCase()
  if (!method) {
    message.warning('请求方法不能为空')
    return
  }
  const headers = form.headers
    .map((header) => ({ name: header.name.trim(), value: header.value }))
    .filter((header) => header.name)
  const bodyOverride =
    form.bodyLocked || form.body === form.originalBody ? undefined : form.body

  repeatBusy.value = true
  try {
    const result = await api.captureRepeat({
      id: flow.id,
      method,
      url,
      headers,
      body: bodyOverride,
    })
    repeatOpen.value = false
    if (!result.recorded) {
      repeatResult.value = result
      repeatResultPretty.value = true
      repeatResultOpen.value = true
      return
    }
    message.success('已重发，新流量已记录')
    window.setTimeout(async () => {
      await refreshFlows(true)
      try {
        const target = new URL(result.url)
        const path = `${target.pathname}${target.search}`
        const candidates = flows.value.filter(
          (item) => item.id > flow.id && item.method === method && item.path === path,
        )
        const latest = candidates[candidates.length - 1]
        if (latest) await selectFlow(latest)
      } catch {
        // URL 解析失败时只保留列表刷新
      }
    }, 450)
  } catch (error) {
    message.error(String(error))
  } finally {
    repeatBusy.value = false
  }
}

type ExportKind = 'har' | 'zip'

/** 导出 HAR 或 ZIP；传 ids 时只导出选中的流量（域名分组） */
async function exportCapture(kind: ExportKind, ids?: number[], host?: string) {
  if (!flows.value.length) return
  exporting.value = true
  try {
    const stamp = new Date()
    const stampText = `${stamp.getFullYear()}${pad(stamp.getMonth() + 1)}${pad(
      stamp.getDate(),
    )}-${pad(stamp.getHours())}${pad(stamp.getMinutes())}`
    const safeHost = host?.replace(/[^a-zA-Z0-9._-]+/g, '_')
    const name = `${safeHost ? `${safeHost}-` : 'astroman-'}${stampText}.${kind}`
    const path = await saveDialog({
      defaultPath: name,
      filters: [
        kind === 'har'
          ? { name: 'HAR 会话', extensions: ['har'] }
          : { name: 'ZIP 压缩包', extensions: ['zip'] },
      ],
    })
    if (!path) return
    if (kind === 'har') {
      try {
        await api.captureExportHar(path, ids)
      } catch (error) {
        // 正文超 64MB：引导改用仅元数据导出，避免满载时序列化吃满内存
        if (!String(error).includes('E_CAPTURE_HAR_LARGE')) throw error
        const detail = String(error).replace(/^E_CAPTURE_HAR_LARGE:\s*/, '')
        const confirmed = await new Promise<boolean>((resolve) => {
          Modal.confirm({
            title: '正文过多，改为仅元数据导出？',
            content: `${detail}。仅元数据会保留 URL、状态、请求头、响应头与大小，不写请求与响应正文。`,
            okText: '仅元数据导出',
            cancelText: '取消',
            onOk: () => resolve(true),
            onCancel: () => resolve(false),
          })
        })
        if (!confirmed) return
        await api.captureExportHar(path, ids, true)
        message.success('HAR 已导出（仅元数据）')
        return
      }
    } else {
      await api.captureExportZip(path, ids)
    }
    if (host && ids?.length) {
      message.success(`已导出 ${host} 的 ${ids.length} 条请求`)
    } else if (kind === 'har') {
      message.success('HAR 已导出')
    } else {
      message.success('ZIP 已导出，解压后打开 index.html')
    }
  } catch (error) {
    message.error(String(error))
  } finally {
    exporting.value = false
  }
}

function exportHar() {
  void exportCapture('har')
}

function exportZip() {
  void exportCapture('zip')
}

/** 右键域名分组：只导出该分组下的请求 */
function exportGroupHar() {
  const menu = groupMenu.value
  closeGroupMenu()
  if (!menu || !menu.ids.length) return
  void exportCapture('har', menu.ids, menu.host)
}

function exportGroupZip() {
  const menu = groupMenu.value
  closeGroupMenu()
  if (!menu || !menu.ids.length) return
  void exportCapture('zip', menu.ids, menu.host)
}

async function saveBody(part: 'request' | 'response') {
  const flow = detail.value
  if (!flow) return
  const body = part === 'request' ? flow.requestBody : flow.responseBody
  if (!body.size) {
    message.warning('没有可保存的 body')
    return
  }
  try {
    const path = await saveDialog({
      defaultPath: `flow-${flow.id}-${part}.${bodyExtension(body)}`,
    })
    if (!path) return
    await api.captureSaveBody(flow.id, part, path)
    message.success('body 已保存')
  } catch (error) {
    message.error(String(error))
  }
}

function beginResize(event: PointerEvent) {
  if (window.innerWidth < 1120) return
  event.preventDefault()
  closeGroupMenu()
  resizing.value = true
  window.addEventListener('pointermove', onResizeMove)
  window.addEventListener('pointerup', endResize, { once: true })
}

function onResizeMove(event: PointerEvent) {
  const element = workspace.value
  if (!element) return
  const rect = element.getBoundingClientRect()
  splitWidth.value = Math.min(Math.max(event.clientX - rect.left, 280), rect.width - 520)
}

function endResize() {
  resizing.value = false
  window.removeEventListener('pointermove', onResizeMove)
  localStorage.setItem('astroman.capture.split.v2', String(splitWidth.value))
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') closeGroupMenu()
}

let captureRuntimeOn = false

function startCaptureRuntime() {
  if (captureRuntimeOn) return
  captureRuntimeOn = true
  if (timer) window.clearInterval(timer)
  timer = window.setInterval(() => {
    void tick()
  }, 1500)
  if (caTimer) window.clearInterval(caTimer)
  caTimer = window.setInterval(() => {
    // 已信任后不再轮询：证书状态查询要启动 reg/certutil，没必要一直空转；
    // 手动卸载证书后可用「刷新」按钮重新检测。
    if (ca.value.installed || document.visibilityState !== 'visible') return
    void refreshCa(true)
  }, 10000)
}

function stopCaptureRuntime() {
  if (!captureRuntimeOn) return
  captureRuntimeOn = false
  if (timer) {
    window.clearInterval(timer)
    timer = undefined
  }
  if (caTimer) {
    window.clearInterval(caTimer)
    caTimer = undefined
  }
  listObserver?.disconnect()
}

let captureActivatedOnce = false

onMounted(async () => {
  const stored = Number(localStorage.getItem('astroman.capture.split.v2'))
  if (Number.isFinite(stored) && stored >= 280) {
    splitWidth.value = Math.min(stored, Math.max(window.innerWidth - 780, 280))
  }
  window.addEventListener('click', closeGroupMenu)
  window.addEventListener('keydown', onGlobalKeydown)
  window.addEventListener('blur', closeGroupMenu)
  await Promise.all([
    refreshStatus(),
    refreshCa(),
    refreshFlows(true),
    refreshLanIps(),
    refreshIntercept(),
    refreshAuto(),
  ])
})

// 保活缓存：离开页面暂停轮询，回到页面立即刷新流量与状态
usePageActive(
  () => {
    startCaptureRuntime()
    if (captureActivatedOnce) {
      void refreshStatus()
      void refreshFlows(true)
      void refreshIntercept()
    }
    captureActivatedOnce = true
  },
  stopCaptureRuntime,
)

onBeforeUnmount(() => {
  stopCaptureRuntime()
  window.removeEventListener('pointermove', onResizeMove)
  window.removeEventListener('click', closeGroupMenu)
  window.removeEventListener('keydown', onGlobalKeydown)
  window.removeEventListener('blur', closeGroupMenu)
})

watch(settingsOpen, (open) => {
  if (open) void refreshLanIps()
})
</script>

<template>
  <div class="page capture-page">
    <header class="capture-head">
      <div class="head-copy">
        <div class="head-eyebrow">CAPTURE</div>
        <div class="head-title-row">
          <h1 class="page-title">抓包</h1>
          <span class="state-pill" :class="status.state">
            <span class="state-dot" :class="status.state" />
            {{ stateText }}
          </span>
          <span v-if="interceptActive" class="head-flag">拦截已开启</span>
        </div>
        <p class="head-sub">
          本机代理抓取 HTTP / HTTPS 流量，支持断点改包、映射、弱网模拟与一键重发
        </p>
      </div>

      <div class="head-actions">
        <a-button
          v-if="!running"
          type="primary"
          class="record-btn"
          :loading="starting"
          @click="start"
        >
          <template #icon><span class="rec-dot" /></template>
          录制
        </a-button>
        <a-button v-else danger class="record-btn" :loading="stopping" @click="stop">
          <template #icon><span class="rec-square" /></template>
          停止
        </a-button>
        <a-button :disabled="!flows.length" @click="clearFlows">
          <ClearOutlined />
          清空
        </a-button>
        <a-button class="icon-btn" title="抓包设置" @click="settingsOpen = true">
          <SettingOutlined />
        </a-button>
      </div>
    </header>

    <div class="fm-card capture-control">
      <div class="control-group">
        <a-tooltip :title="autoHint">
          <label class="auto-chip" :class="{ 'is-on': autoCapture?.enabled }">
            <a-switch
              size="small"
              :checked="Boolean(autoCapture?.enabled)"
              :loading="autoBusy"
              @change="onAutoChange"
            />
            <span class="auto-label">自动捕获</span>
            <span v-if="autoVia" class="auto-hold">经上游</span>
          </label>
        </a-tooltip>
        <span class="control-sep" />
        <span class="proxy-chip">
          <ApiOutlined />
          <span class="mono">{{ proxyAddress }}</span>
        </span>
        <a-button
          size="small"
          class="ca-btn"
          :class="{ trusted: ca.installed }"
          @click="settingsOpen = true"
        >
          <SafetyCertificateOutlined />
          {{ ca.installed ? 'CA 已信任' : 'CA 未安装' }}
        </a-button>
        <a-button
          size="small"
          :disabled="!running"
          :type="status.sysproxyOn ? 'primary' : 'default'"
          :loading="sysproxyBusy"
          @click="toggleSysproxy"
        >
          <GlobalOutlined />
          {{ status.sysproxyOn ? '系统代理已接管' : '接管系统代理' }}
        </a-button>
        <span v-if="status.dropped" class="toolbar-warn">丢弃 {{ status.dropped }}</span>
      </div>

      <div class="control-group control-right">
        <a-button
          size="small"
          :disabled="!flows.length"
          :loading="exporting"
          @click="exportHar"
        >
          <DownloadOutlined />
          导出 HAR
        </a-button>
        <a-button
          size="small"
          :disabled="!flows.length"
          :loading="exporting"
          title="导出 ZIP：含 index.html、HAR 与每条流量的可读明细"
          @click="exportZip"
        >
          <FileZipOutlined />
          导出 ZIP
        </a-button>
        <a-button
          size="small"
          class="intercept-btn"
          :class="{ 'is-on': interceptActive }"
          title="断点改入参/返参、本地/远程映射、弱网模拟"
          @click="interceptOpen = true"
        >
          <ControlOutlined />
          拦截
          <span v-if="pendingCount" class="intercept-count">{{ pendingCount }}</span>
          <span v-else-if="interceptActive" class="intercept-dot" />
        </a-button>
      </div>
    </div>

    <a-alert
      v-if="!tauriReady"
      type="warning"
      show-icon
      message="当前在浏览器预览中运行，代理后端不可用；请用 npm run tauri dev 或桌面安装包启动。"
      class="capture-alert"
    />
    <a-alert
      v-if="status.lastError"
      type="error"
      show-icon
      :message="status.lastError"
      class="capture-alert"
    />

    <div ref="workspace" class="capture-workspace" :class="{ resizing }">
      <section class="fm-card flow-pane" :style="{ width: `${splitWidth}px` }">
        <div class="pane-head">
          <div class="pane-title">
            <span>会话</span>
            <span class="count">{{ visibleFlows.length }}</span>
            <span class="sub">{{ hostTree.length }} 个域名</span>
            <span v-if="errorCount" class="error-count">{{ errorCount }} 错误</span>
          </div>
          <div class="pane-tools">
            <a-input
              v-model:value="filter"
              allow-clear
              size="small"
              placeholder="过滤域名 / 路径 / 方法 / 状态"
              class="tree-filter"
            >
              <template #prefix><SearchOutlined /></template>
            </a-input>
            <a-checkbox v-model:checked="onlyErrors" class="err-check">仅错误</a-checkbox>
          </div>
        </div>

        <div class="tree-bar">
          <div class="tree-left">
            <span class="tree-head">域名 / 请求</span>
            <button
              type="button"
              class="filter-toggle"
              :class="{ active: filtersOpen || activeFilterCount > 0 }"
              :title="filtersOpen ? '收起高级筛选' : '按域名、方法、状态、类型与耗时筛选'"
              @click="filtersOpen = !filtersOpen"
            >
              <FilterOutlined />
              筛选
              <span v-if="activeFilterCount" class="filter-badge">{{ activeFilterCount }}</span>
            </button>
          </div>
          <div class="tree-actions">
            <a-checkbox v-model:checked="autoScroll" class="auto-check">自动滚动</a-checkbox>
            <a-button type="text" size="small" @click="expandAll">展开</a-button>
            <a-button type="text" size="small" @click="collapseAll">折叠</a-button>
          </div>
        </div>

        <div v-show="filtersOpen" class="flow-filters">
          <a-select
            v-model:value="hostFilter"
            mode="multiple"
            size="small"
            allow-clear
            :max-tag-count="1"
            placeholder="全部域名"
            :options="hostOptions"
            class="filter-select host-select"
          />
          <a-select
            v-model:value="methodFilter"
            mode="multiple"
            size="small"
            allow-clear
            :max-tag-count="1"
            placeholder="全部方法"
            :options="methodOptions"
            class="filter-select"
          />
          <a-select
            v-model:value="statusFilter"
            size="small"
            :options="statusOptions"
            class="filter-select"
          />
          <a-select
            v-model:value="mimeFilter"
            mode="multiple"
            size="small"
            allow-clear
            :max-tag-count="1"
            placeholder="全部类型"
            :options="mimeOptions"
            class="filter-select"
          />
          <a-input-number
            v-model:value="minDuration"
            size="small"
            :min="0"
            :precision="0"
            placeholder="≥ 耗时"
            class="filter-duration"
          >
            <template #suffix><span class="unit">ms</span></template>
          </a-input-number>
          <a-button v-if="activeFilterCount" size="small" type="link" @click="resetFilters">
            清除筛选（{{ activeFilterCount }}）
          </a-button>
        </div>

        <div v-if="!flows.length" class="empty-state guide">
          <div class="guide-hero">
            <div class="empty-icon">
              <ApiOutlined />
            </div>
            <div class="guide-copy">
              <div class="guide-eyebrow">LOCAL PROXY · {{ localProxy }}</div>
              <h2>{{ running ? '代理已就绪，等待流量' : '开始抓包' }}</h2>
              <p>
                {{
                  running
                    ? isLan && phoneProxy
                      ? `代理正在 ${proxyAddress} 监听；手机 Wi-Fi 代理填 ${phoneProxy}，HTTPS 需在手机安装根证书。`
                      : `代理正在 ${proxyAddress} 监听，先在设置里确认根证书与系统代理。`
                    : '按顺序完成录制、证书、代理三步，然后发起请求。'
                }}
              </p>
            </div>
          </div>
          <div class="guide-actions">
            <a-button
              v-if="!running"
              size="small"
              type="primary"
              :loading="starting"
              @click="start"
            >
              <PlayCircleOutlined />
              开始录制
            </a-button>
            <a-button size="small" @click="settingsOpen = true">
              <SafetyCertificateOutlined />
              证书与代理
            </a-button>
            <a-button size="small" @click="copyText(localProxy, '代理地址')">
              <CopyOutlined />
              复制代理地址
            </a-button>
          </div>
          <ol class="mini-steps">
            <li :class="{ done: running }">
              <b>{{ running ? '✓' : '1' }}</b>
              <div>
                <strong>开始录制</strong>
                <span>启动本机代理</span>
              </div>
            </li>
            <li :class="{ done: ca.installed }">
              <b>{{ ca.installed ? '✓' : '2' }}</b>
              <div>
                <strong>信任根证书</strong>
                <span>HTTPS 解密前提</span>
              </div>
            </li>
            <li :class="{ done: status.sysproxyOn }">
              <b>{{ status.sysproxyOn ? '✓' : '3' }}</b>
              <div>
                <strong>接管系统代理</strong>
                <span>或手动填写代理</span>
              </div>
            </li>
            <li>
              <b>4</b>
              <div>
                <strong>发起请求</strong>
                <span>浏览器 / curl / 手机</span>
              </div>
            </li>
          </ol>
          <div class="code-block mono">
            <span class="code-label">curl 示例</span>
            curl -x http://{{ localProxy }} http://example.com
          </div>
          <p class="empty-hint">
            流量只存内存，最多 5000 条 / 128 MB body；重启后清空。HTTPS 需信任根证书，Firefox 要单独设代理。
          </p>
        </div>

        <div v-else-if="!visibleFlows.length" class="empty-state">
          <div class="empty-icon">
            <ApiOutlined />
          </div>
          <h2>没有匹配的流量</h2>
          <p>调整过滤条件，或点「清除」后再看；过滤只影响展示，不影响录制与导出。</p>
        </div>

        <div v-else ref="flowList" class="tree" @scroll="onListScroll">
          <div class="tree-space" :style="{ height: `${listWindow.height}px` }">
            <div class="tree-window" :style="{ transform: `translateY(${listWindow.top}px)` }">
              <template v-for="item in listWindow.items" :key="item.row.key">
                <div v-if="item.row.kind === 'host'" class="host-group">
                  <button
                    type="button"
                    class="host-row"
                    @click="toggleNode(item.row.group.key)"
                    @contextmenu.prevent="openGroupMenu($event, item.row.group)"
                  >
                    <RightOutlined v-if="isCollapsed(item.row.group.key)" class="caret" />
                    <DownOutlined v-else class="caret" />
                    <GlobalOutlined class="host-icon" />
                    <span class="host-name" :title="item.row.group.host">{{ item.row.group.host }}</span>
                    <span class="host-count">{{ item.row.group.count }}</span>
                    <span v-if="item.row.group.errors" class="host-errors">
                      {{ item.row.group.errors }} 错误
                    </span>
                    <span class="host-last" :class="statusTone(item.row.group.lastStatus)">
                      {{ item.row.group.lastStatus ?? 'ERR' }}
                    </span>
                  </button>
                </div>

                <button
                  v-else-if="item.row.kind === 'folder'"
                  type="button"
                  class="folder-row"
                  :style="{ paddingLeft: `${10 + item.row.depth * 16}px` }"
                  :title="item.row.node.path"
                  @click="toggleNode(item.row.node.key)"
                >
                  <RightOutlined v-if="isCollapsed(item.row.node.key)" class="caret" />
                  <DownOutlined v-else class="caret" />
                  <FolderOutlined class="folder-icon" />
                  <span class="folder-name">{{ item.row.node.name }}</span>
                  <span class="host-count">{{ item.row.node.count }}</span>
                  <span v-if="item.row.node.errors" class="host-errors">
                    {{ item.row.node.errors }} 错误
                  </span>
                </button>

                <button
                  v-else
                  type="button"
                  class="flow-row"
                  :class="{ active: selectedId === item.row.flow.id, failed: !!item.row.flow.error }"
                  :style="{ paddingLeft: `${24 + item.row.depth * 16}px` }"
                  @click="selectFlow(item.row.flow)"
                >
                  <span class="method-tag flow-method" :class="methodClass(item.row.flow.method)">
                    {{ item.row.flow.method }}
                  </span>
                  <span
                    class="flow-path"
                    :title="`${item.row.flow.path}\n${item.row.flow.status ?? 'ERR'} · ${formatDuration(item.row.flow.durationMs)}`"
                  >
                    {{ captureFlowLabel(item.row.flow) }}
                  </span>
                  <span class="flow-state">
                    <span class="flow-status" :class="statusClass(item.row.flow)">
                      {{ item.row.flow.status ?? 'ERR' }}
                    </span>
                    <span
                      v-if="item.row.flow.mapped"
                      class="flow-flag mapped"
                      title="本地映射直接返回"
                    >本地</span>
                    <span
                      v-if="item.row.flow.remote"
                      class="flow-flag remote"
                      :title="`远程映射到 ${item.row.flow.remote}`"
                    >远程</span>
                    <span
                      v-if="item.row.flow.modified"
                      class="flow-flag modified"
                      title="断点修改过请求或响应"
                    >已改</span>
                  </span>
                  <span class="flow-time">{{ formatDuration(item.row.flow.durationMs) }}</span>
                  <span class="flow-size">{{ formatBytes(item.row.flow.responseSize) }}</span>
                </button>
              </template>
            </div>
          </div>
        </div>

        <div class="pane-foot">
          <span>{{ status.flowCount }} 条</span>
          <span v-if="filterActive">匹配 {{ visibleFlows.length }}</span>
          <span v-if="status.dropped">丢弃 {{ status.dropped }}</span>
          <span class="mono foot-proxy">{{ localProxy }}</span>
        </div>
      </section>

      <div class="splitter" :class="{ active: resizing }" @pointerdown="beginResize" />

      <section class="fm-card detail-pane" :class="{ 'detail-empty': !detail }">
        <template v-if="detail">
          <div class="detail-head">
            <div class="detail-line">
              <span class="method-tag detail-method" :class="methodClass(detail.method)">
                {{ detail.method }}
              </span>
              <span class="flow-status detail-status" :class="statusClass(detail)">
                {{ detail.status ?? 'ERR' }}
              </span>
              <span class="detail-duration">{{ formatDuration(detail.durationMs) }}</span>
              <span class="detail-clock">{{ formatClock(detail.startedAt) }}</span>
              <a-tag v-if="detail.mapped" color="purple" class="detail-flag">本地映射</a-tag>
              <a-tag v-if="detail.remote" color="cyan" class="detail-flag">远程映射</a-tag>
              <a-tag v-if="detail.modified" color="orange" class="detail-flag">断点改包</a-tag>
              <div class="detail-actions">
                <a-button size="small" @click="askHangzai">
                  <RobotOutlined />
                  问航仔
                </a-button>
                <a-button size="small" :loading="repeatBusy" @click="openRepeat">
                  <SendOutlined />
                  重发
                </a-button>
                <a-button size="small" @click="copyText(currentUrl(detail), 'URL')">
                  <CopyOutlined />
                  URL
                </a-button>
                <a-button size="small" @click="copyText(curlText(detail), 'cURL')">
                  <CodeOutlined />
                  cURL
                </a-button>
              </div>
            </div>
            <p class="detail-url mono">{{ currentUrl(detail) }}</p>
          </div>

          <a-alert
            v-if="detail.error"
            type="error"
            show-icon
            :message="detail.error"
            class="detail-error"
          />

          <a-tabs size="small" class="detail-tabs">
            <a-tab-pane key="overview" tab="概览">
              <div class="meta-grid">
                <div class="meta-item">
                  <span>请求方法</span><b>{{ detail.method }}</b>
                </div>
                <div class="meta-item">
                  <span>响应状态</span>
                  <b :class="statusTone(detail.status)">{{ detail.status ?? 'ERR' }}</b>
                </div>
                <div class="meta-item">
                  <span>HTTP 版本</span><b>{{ detail.httpVersion || '—' }}</b>
                </div>
                <div class="meta-item">
                  <span>总耗时</span><b>{{ formatDuration(detail.durationMs) }}</b>
                </div>
                <div class="meta-item">
                  <span>请求大小</span><b>{{ formatBytes(detail.requestSize) }}</b>
                </div>
                <div class="meta-item">
                  <span>响应大小</span><b>{{ formatBytes(detail.responseSize) }}</b>
                </div>
                <div class="meta-item">
                  <span>请求类型</span><b>{{ detail.requestBody.contentType || '—' }}</b>
                </div>
                <div class="meta-item">
                  <span>响应类型</span><b>{{ detail.contentType || '—' }}</b>
                </div>
                <div class="meta-item">
                  <span>开始时间</span><b>{{ formatDateTime(detail.startedAt) }}</b>
                </div>
                <div class="meta-item">
                  <span>客户端</span><b class="mono">{{ detail.clientAddr || '—' }}</b>
                </div>
                <div class="meta-item wide">
                  <span>完整 URL</span><b class="mono">{{ currentUrl(detail) }}</b>
                </div>
                <div v-if="detail.remote" class="meta-item wide">
                  <span>远程映射目标</span><b class="mono remote-target">{{ detail.remote }}</b>
                </div>
              </div>
              <p class="overview-hint">
                总耗时包含连接、等待与传输；DNS / TCP / TLS / 首字节的拆分随后续版本接入。
              </p>
            </a-tab-pane>

            <a-tab-pane key="request" tab="请求">
              <section class="detail-section">
                <h4>Query 参数 <span class="section-count">{{ queryParams.length }}</span></h4>
                <table v-if="queryParams.length" class="kv-table">
                  <thead><tr><th>名称</th><th>值</th></tr></thead>
                  <tbody>
                    <tr v-for="(item, index) in queryParams" :key="`${item.name}-${index}`">
                      <td class="mono">{{ item.name }}</td>
                      <td class="mono">{{ item.value }}</td>
                    </tr>
                  </tbody>
                </table>
                <p v-else class="section-empty">没有 Query 参数</p>
              </section>

              <section v-if="requestCookies.length" class="detail-section">
                <h4>Cookie <span class="section-count">{{ requestCookies.length }}</span></h4>
                <table class="kv-table">
                  <thead><tr><th>名称</th><th>值</th></tr></thead>
                  <tbody>
                    <tr v-for="(item, index) in requestCookies" :key="`${item.name}-${index}`">
                      <td class="mono">{{ item.name }}</td>
                      <td class="mono">{{ item.value }}</td>
                    </tr>
                  </tbody>
                </table>
              </section>

              <section class="detail-section">
                <h4>请求头 <span class="section-count">{{ detail.requestHeaders.length }}</span></h4>
                <table class="kv-table">
                  <thead><tr><th>名称</th><th>值</th></tr></thead>
                  <tbody>
                    <tr v-for="(header, index) in detail.requestHeaders" :key="index">
                      <td class="mono">{{ header.name }}</td>
                      <td class="mono">{{ header.value }}</td>
                    </tr>
                  </tbody>
                </table>
              </section>

              <section class="detail-section">
                <h4>请求体</h4>
                <div class="body-block">
                  <div class="body-bar">
                    <span>{{ detail.requestBody.contentType || '未知类型' }}</span>
                    <span>· {{ formatBytes(detail.requestBody.size) }}</span>
                    <a-tag v-if="detail.requestBody.truncated" color="warning" class="body-tag">
                      仅保留前 2 MB
                    </a-tag>
                    <span class="spacer" />
                    <a-checkbox
                      v-if="isJsonBody(detail.requestBody)"
                      v-model:checked="requestPretty"
                      class="pretty-check"
                    >
                      格式化
                    </a-checkbox>
                    <a-button
                      size="small"
                      type="text"
                      title="复制请求体"
                      @click="copyText(requestBodyDisplay, '请求体')"
                    >
                      <CopyOutlined />
                    </a-button>
                    <a-button size="small" type="text" title="保存请求体" @click="saveBody('request')">
                      <DownloadOutlined />
                    </a-button>
                  </div>
                  <div v-if="!detail.requestBody.size" class="body-empty">无请求体</div>
                  <pre
                    v-else-if="detail.requestBody.text !== null"
                    class="body-pre"
                  >{{ requestBodyDisplay }}</pre>
                  <div v-else class="body-empty">
                    二进制内容（{{ formatBytes(detail.requestBody.size) }}），暂不预览
                  </div>
                </div>
              </section>
            </a-tab-pane>

            <a-tab-pane key="response" tab="响应">
              <section v-if="responseCookies.length" class="detail-section">
                <h4>Set-Cookie <span class="section-count">{{ responseCookies.length }}</span></h4>
                <table class="kv-table">
                  <thead><tr><th>名称</th><th>值 / 属性</th></tr></thead>
                  <tbody>
                    <tr v-for="(item, index) in responseCookies" :key="`${item.name}-${index}`">
                      <td class="mono">{{ item.name }}</td>
                      <td class="mono">{{ item.value }}</td>
                    </tr>
                  </tbody>
                </table>
              </section>

              <section class="detail-section">
                <h4>响应头 <span class="section-count">{{ detail.responseHeaders.length }}</span></h4>
                <table v-if="detail.responseHeaders.length" class="kv-table">
                  <thead><tr><th>名称</th><th>值</th></tr></thead>
                  <tbody>
                    <tr v-for="(header, index) in detail.responseHeaders" :key="index">
                      <td class="mono">{{ header.name }}</td>
                      <td class="mono">{{ header.value }}</td>
                    </tr>
                  </tbody>
                </table>
                <p v-else class="section-empty">没有响应头</p>
              </section>

              <section class="detail-section">
                <h4>响应体</h4>
                <div class="body-block">
                  <div class="body-bar">
                    <span>{{ detail.responseBody.contentType || '未知类型' }}</span>
                    <span>· {{ formatBytes(detail.responseBody.size) }}</span>
                    <a-tag v-if="detail.responseBody.truncated" color="warning" class="body-tag">
                      仅保留前 2 MB
                    </a-tag>
                    <span class="spacer" />
                    <a-checkbox
                      v-if="isJsonBody(detail.responseBody)"
                      v-model:checked="responsePretty"
                      class="pretty-check"
                    >
                      格式化
                    </a-checkbox>
                    <a-button
                      size="small"
                      type="text"
                      title="复制响应体"
                      @click="copyText(responseBodyDisplay, '响应体')"
                    >
                      <CopyOutlined />
                    </a-button>
                    <a-button size="small" type="text" title="保存响应体" @click="saveBody('response')">
                      <DownloadOutlined />
                    </a-button>
                  </div>
                  <div v-if="!detail.responseBody.size" class="body-empty">无响应体</div>
                  <img
                    v-else-if="detail.responseBody.base64 && detail.responseBody.contentType.startsWith('image/')"
                    class="body-image"
                    :src="bodyDataUrl(detail.responseBody)"
                    alt="响应图片预览"
                  />
                  <pre
                    v-else-if="detail.responseBody.text !== null"
                    class="body-pre"
                  >{{ responseBodyDisplay }}</pre>
                  <div v-else class="body-empty">
                    二进制内容（{{ formatBytes(detail.responseBody.size) }}），暂不预览
                  </div>
                </div>
              </section>
            </a-tab-pane>

            <a-tab-pane key="raw" tab="原始">
              <div class="raw-block">
                <div class="raw-head">
                  <span>请求</span>
                  <a-button type="text" size="small" @click="copyText(rawRequestText, '原始请求')">
                    <CopyOutlined />
                  </a-button>
                </div>
                <pre class="raw-pre">{{ rawRequestText }}</pre>
              </div>
              <div class="raw-block">
                <div class="raw-head">
                  <span>响应</span>
                  <a-button type="text" size="small" @click="copyText(rawResponseText, '原始响应')">
                    <CopyOutlined />
                  </a-button>
                </div>
                <pre class="raw-pre">{{ rawResponseText }}</pre>
              </div>
            </a-tab-pane>
          </a-tabs>
        </template>

        <template v-else>
          <div class="detail-empty-card">
            <div class="empty-icon small">
              <ApiOutlined />
            </div>
            <h3>请求详情</h3>
            <p>在左侧选择一个请求，查看概览、请求/响应头、Query、Cookie、body 与原始报文。</p>
            <div class="detail-empty-tags">
              <span>概览</span>
              <span>请求 / 响应头</span>
              <span>Body</span>
              <span>原始报文</span>
            </div>
          </div>
        </template>
      </section>
    </div>

    <footer class="capture-statusbar">
      <span :class="{ 'status-ok': running, 'status-bad': status.state === 'error' }">
        ● {{ stateText }}
      </span>
      <span>端口 {{ status.port || '—' }}</span>
      <span>请求 {{ status.flowCount }}</span>
      <span>域名 {{ hostTree.length }}</span>
      <span v-if="status.dropped">丢弃 {{ status.dropped }}</span>
      <span v-if="interceptView.breakpointsActive" :class="{ 'status-warn': pendingCount }">
        断点 {{ pendingCount ? `挂起 ${pendingCount}` : '已启用' }}
      </span>
      <span v-if="interceptView.mapActive" class="status-info">本地映射</span>
      <span v-if="interceptView.remoteActive" class="status-info">远程映射</span>
      <span v-if="interceptView.weak.enabled" class="status-warn">弱网模拟</span>
      <span>系统代理 {{ status.sysproxyOn ? '已接管' : '未接管' }}</span>
      <span :class="{ 'status-ok': ca.installed, 'status-bad': !ca.installed }">
        CA {{ ca.installed ? '已信任' : '未信任' }}
      </span>
      <span class="mono">{{ localProxy }}</span>
    </footer>

    <a-drawer
      v-model:open="settingsOpen"
      title="抓包设置"
      placement="right"
      width="min(400px, 92vw)"
    >
      <div class="settings-body">
        <section class="settings-section">
          <h4>代理</h4>
          <div class="settings-row">
            <span>监听端口</span>
            <a-input-number
              v-model:value="port"
              :min="0"
              :max="65535"
              :disabled="running"
              size="small"
              class="settings-port"
            />
          </div>
          <div class="settings-row">
            <span>监听地址</span>
            <a-select v-model:value="bindAddr" :disabled="running" size="small" class="settings-select">
              <a-select-option value="127.0.0.1">仅本机 127.0.0.1</a-select-option>
              <a-select-option value="0.0.0.0">同网段 0.0.0.0（手机）</a-select-option>
            </a-select>
          </div>
          <div class="settings-line">
            <span class="mono">{{ proxyAddress }}</span>
            <a-button type="text" size="small" @click="copyText(localProxy, '代理地址')">
              <CopyOutlined />
              复制
            </a-button>
          </div>
          <div v-if="isLan" class="settings-line phone-line">
            <span class="phone-label">手机代理填</span>
            <span class="mono">{{ phoneProxy || '未检测到局域网 IPv4' }}</span>
            <a-button
              v-if="phoneProxy"
              type="text"
              size="small"
              @click="copyText(phoneProxy, '手机代理地址')"
            >
              <CopyOutlined />
              复制
            </a-button>
          </div>
          <p v-if="isLan" class="settings-hint phone-warn">
            开代理后手机如果像“断网”，通常是还没安装或信任根证书：所有 HTTPS 请求都会被拒绝。先装证书，
            或暂时关闭手机代理恢复上网。
          </p>
          <div class="settings-actions">
            <a-button
              v-if="!running"
              type="primary"
              size="small"
              :loading="starting"
              @click="start"
            >
              <PlayCircleOutlined />
              开始录制
            </a-button>
            <a-button v-else danger size="small" :loading="stopping" @click="stop">
              <StopOutlined />
              停止录制
            </a-button>
            <a-button
              size="small"
              :disabled="!running"
              :loading="sysproxyBusy"
              @click="toggleSysproxy"
            >
              <GlobalOutlined />
              {{ status.sysproxyOn ? '恢复系统代理' : '一键接管系统代理' }}
            </a-button>
          </div>
          <p class="settings-hint">
            接管后会修改当前网络服务的系统代理（macOS 会请求一次管理员授权），停止录制或退出应用时自动恢复原值。手机抓包把监听地址切到
            0.0.0.0，手机和电脑连同一 Wi-Fi，Wi-Fi 代理填上面的「手机代理」地址；HTTPS 还需在手机上安装根证书。
          </p>
        </section>

        <section class="settings-section">
          <h4>
            根证书
            <a-tag :color="ca.installed ? 'success' : 'error'" class="settings-tag">
              {{ ca.installed ? '已安装并信任' : '未安装' }}
            </a-tag>
          </h4>
          <a-spin :spinning="loadingCa">
            <dl class="cert-meta">
              <dt>SHA-1（证书管理器里的「指纹」）</dt>
              <dd class="mono fingerprint">
                {{ ca.thumbprint || '生成后显示' }}
                <a-button
                  v-if="ca.thumbprint"
                  type="text"
                  size="small"
                  class="copy-btn"
                  @click="copyText(ca.thumbprint, 'SHA-1 指纹')"
                >
                  <CopyOutlined />
                </a-button>
              </dd>
              <dt>SHA-256</dt>
              <dd class="mono fingerprint">
                {{ ca.fingerprint || '生成后显示' }}
                <a-button
                  v-if="ca.fingerprint"
                  type="text"
                  size="small"
                  class="copy-btn"
                  @click="copyText(ca.fingerprint, 'SHA-256 指纹')"
                >
                  <CopyOutlined />
                </a-button>
              </dd>
              <dt>有效期至</dt>
              <dd>{{ ca.expiresAt ? formatDateTime(ca.expiresAt) : '—' }}</dd>
            </dl>
          </a-spin>
          <div class="cert-actions">
            <a-button size="small" @click="exportCa">
              <DownloadOutlined />
              导出
            </a-button>
            <a-button
              size="small"
              type="primary"
              ghost
              :loading="installingCa"
              @click="installCa"
            >
              <SafetyCertificateOutlined />
              {{ ca.installed ? '重新安装' : '一键安装' }}
            </a-button>
            <a-button size="small" :loading="loadingCa" @click="refreshCa()">
              <ReloadOutlined />
              检测
            </a-button>
          </div>
          <p class="card-hint" :class="{ 'hint-ok': ca.installed }">
            <template v-if="ca.installed">
              <CheckCircleOutlined /> 当前证书已被系统信任，HTTPS 可以解密。
            </template>
            <template v-else-if="isMac">
              检测不到当前证书的信任记录。若确定装过，请确认装的是当前这张（重新生成后旧证书会失效），点「一键安装」重建信任；仍失败时到「钥匙串访问」把该证书的「安全套接字层（SSL）」设为「始终信任」，再点「检测」。
            </template>
            <template v-else>
              检测不到当前证书。若确定装过，多半装成了旧证书（重新生成后旧证书会失效），点「一键安装」覆盖即可。
            </template>
          </p>
          <a-button type="text" size="small" danger class="regen-btn" @click="regenerateCa">
            <ReloadOutlined />
            重新生成根证书
          </a-button>
        </section>

        <section class="settings-section">
          <h4>使用顺序</h4>
          <ol class="settings-steps">
            <li :class="{ done: running }">
              <b>1</b>
              <div><strong>开始录制</strong><span>启动本机代理 {{ proxyAddress }}</span></div>
            </li>
            <li :class="{ done: ca.installed }">
              <b>2</b>
              <div><strong>安装并信任根证书</strong><span>HTTPS 解密的前提</span></div>
            </li>
            <li :class="{ done: status.sysproxyOn }">
              <b>3</b>
              <div><strong>接管系统代理</strong><span>也可以手动填 {{ localProxy }}</span></div>
            </li>
            <li>
              <b>4</b>
              <div><strong>发起请求</strong><span>浏览器、curl 或手机 App 均可</span></div>
            </li>
          </ol>
          <div class="code-block mono">curl -x http://{{ localProxy }} http://example.com</div>
        </section>

        <section class="settings-section">
          <h4>提示</h4>
          <ul class="tip-list">
            <li>Firefox 使用独立证书库和代理设置，需要单独导入证书、填代理地址。</li>
            <li>HTTP/3（QUIC）不经过代理，必要时关闭浏览器 QUIC。</li>
            <li>部分 App 做了证书固定（pinning），这类流量无法解密。</li>
            <li v-if="isLan">当前监听 0.0.0.0，手机代理填电脑局域网 IP + 端口，不是 127.0.0.1。</li>
            <li>流量仅存内存（5000 条 / 128 MB body），重启应用后清空。</li>
          </ul>
        </section>
      </div>
    </a-drawer>

    <Teleport to="body">
      <div
        v-if="groupMenu"
        class="capture-context-menu"
        :style="{ left: `${groupMenu.x}px`, top: `${groupMenu.y}px` }"
        @click.stop
        @contextmenu.prevent
      >
        <div class="context-head" :title="groupMenu.host">
          <span class="context-host">{{ groupMenu.host }}</span>
          <span class="context-count">{{ groupMenu.ids.length }} 条</span>
        </div>
        <button type="button" :disabled="exporting" @click="exportGroupHar">
          <DownloadOutlined />
          导出该分组 HAR
        </button>
        <button type="button" :disabled="exporting" @click="exportGroupZip">
          <FileZipOutlined />
          导出该分组 ZIP
        </button>
        <button type="button" @click="copyText(groupMenu.host, '域名')">
          <CopyOutlined />
          复制域名
        </button>
        <div class="context-sep" />
        <button type="button" @click="toggleNode(groupMenu.key)">
          <RightOutlined v-if="isCollapsed(groupMenu.key)" />
          <DownOutlined v-else />
          {{ isCollapsed(groupMenu.key) ? '展开该分组' : '折叠该分组' }}
        </button>
      </div>
    </Teleport>

    <a-modal
      v-model:open="repeatOpen"
      title="重发请求"
      :width="780"
      :body-style="{ maxHeight: '66vh', overflow: 'auto' }"
      :mask-closable="false"
      ok-text="发送"
      cancel-text="取消"
      :confirm-loading="repeatBusy"
      @ok="submitRepeat"
    >
      <div class="repeat-form">
        <div class="repeat-line">
          <a-select v-model:value="repeatForm.method" size="small" class="repeat-method">
            <a-select-option v-for="item in repeatMethodOptions" :key="item" :value="item">
              {{ item }}
            </a-select-option>
          </a-select>
          <a-input
            v-model:value="repeatForm.url"
            size="small"
            class="mono"
            placeholder="https://host/path?query"
            @press-enter="submitRepeat"
          />
        </div>

        <div class="repeat-sect-head">
          <span>请求头 <em>{{ repeatForm.headers.length }}</em></span>
          <a-button size="small" type="link" @click="addRepeatHeader">
            <PlusOutlined />
            添加
          </a-button>
        </div>
        <div class="repeat-headers">
          <div
            v-for="(header, index) in repeatForm.headers"
            :key="index"
            class="repeat-header-row"
          >
            <a-input v-model:value="header.name" size="small" class="mono" placeholder="Header" />
            <a-input v-model:value="header.value" size="small" class="mono" placeholder="Value" />
            <a-button
              size="small"
              type="text"
              danger
              title="删除请求头"
              @click="removeRepeatHeader(index)"
            >
              <DeleteOutlined />
            </a-button>
          </div>
          <p v-if="!repeatForm.headers.length" class="repeat-empty">没有请求头</p>
        </div>

        <div class="repeat-sect-head">
          <span>请求体</span>
          <em v-if="!repeatForm.bodyLocked">{{ formatBytes(repeatForm.body.length) }}</em>
        </div>
        <a-textarea
          v-model:value="repeatForm.body"
          :rows="8"
          class="mono repeat-body"
          :disabled="repeatForm.bodyLocked"
          placeholder="无请求体"
        />
        <p v-if="repeatForm.bodyLocked" class="repeat-locked">
          原始请求体为二进制（{{ detail ? formatBytes(detail.requestBody.size) : '' }}），重发时按原样发送。
        </p>
        <p v-else class="repeat-hint">
          {{ running
            ? '当前录制中：重发会经过本机代理并生成一条新记录。'
            : '当前未录制：重发直接发送，响应只在弹窗里展示，不会写入列表。' }}
        </p>

        <div class="repeat-actions">
          <a-button size="small" @click="resetRepeat">恢复原请求</a-button>
        </div>
      </div>
    </a-modal>

    <a-modal
      v-model:open="repeatResultOpen"
      :title="repeatResult ? `重发结果 · ${repeatResult.status} ${repeatResult.statusText}` : '重发结果'"
      :width="860"
      :footer="null"
      @cancel="closeRepeatResult"
    >
      <div v-if="repeatResult" class="repeat-result">
        <div class="repeat-result-meta">
          <span class="method-tag" :class="methodClass(repeatForm.method)">
            {{ repeatForm.method }}
          </span>
          <b :class="statusTone(repeatResult.status)">
            {{ repeatResult.status }} {{ repeatResult.statusText }}
          </b>
          <span>{{ formatDuration(repeatResult.durationMs) }}</span>
          <span>{{ formatBytes(repeatResult.body.size) }}</span>
          <a-tag>未录制，仅本次展示</a-tag>
        </div>
        <p class="repeat-result-url mono">{{ repeatResult.url }}</p>
        <a-tabs size="small">
          <a-tab-pane key="body" tab="响应体">
            <div class="body-block">
              <div class="body-bar">
                <span>{{ repeatResult.body.contentType || '未知类型' }}</span>
                <span>· {{ formatBytes(repeatResult.body.size) }}</span>
                <a-tag v-if="repeatResult.body.truncated" color="warning" class="body-tag">
                  仅保留前 2 MB
                </a-tag>
                <span class="spacer" />
                <a-checkbox
                  v-if="isJsonBody(repeatResult.body)"
                  v-model:checked="repeatResultPretty"
                  class="pretty-check"
                >
                  格式化
                </a-checkbox>
                <a-button
                  size="small"
                  type="text"
                  title="复制响应体"
                  @click="copyText(bodyText(repeatResult.body, repeatResultPretty), '响应体')"
                >
                  <CopyOutlined />
                </a-button>
              </div>
              <div v-if="!repeatResult.body.size" class="body-empty">无响应体</div>
              <img
                v-else-if="
                  repeatResult.body.base64 && repeatResult.body.contentType.startsWith('image/')
                "
                class="body-image"
                :src="bodyDataUrl(repeatResult.body)"
                alt="响应图片预览"
              />
              <pre v-else-if="repeatResult.body.text !== null" class="body-pre">{{
                bodyText(repeatResult.body, repeatResultPretty)
              }}</pre>
              <div v-else class="body-empty">
                二进制内容（{{ formatBytes(repeatResult.body.size) }}），暂不预览
              </div>
            </div>
          </a-tab-pane>
          <a-tab-pane key="headers" tab="响应头">
            <table v-if="repeatResult.headers.length" class="kv-table">
              <thead><tr><th>名称</th><th>值</th></tr></thead>
              <tbody>
                <tr v-for="(header, index) in repeatResult.headers" :key="index">
                  <td class="mono">{{ header.name }}</td>
                  <td class="mono">{{ header.value }}</td>
                </tr>
              </tbody>
            </table>
            <p v-else class="section-empty">没有响应头</p>
          </a-tab-pane>
        </a-tabs>
      </div>
    </a-modal>

    <CaptureInterceptDrawer
      v-model:open="interceptOpen"
      @changed="onInterceptChanged"
    />
    <CaptureBreakpointModal
      :pending="pendingBreakpoints"
      :timeout-seconds="interceptView.timeoutSeconds"
      :max-pending="interceptView.maxPending"
      @resolved="onInterceptChanged"
    />
  </div>
</template>

<style scoped>
.capture-page {
  display: flex;
  flex-direction: column;
  gap: 10px;
  height: 100%;
  min-height: 0;
}

.capture-head {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
  flex: none;
}

.head-copy {
  min-width: 0;
}

.head-eyebrow {
  font-family: var(--fm-font-mono);
  font-size: 9.5px;
  letter-spacing: 0.22em;
  text-transform: uppercase;
  color: var(--fm-brass-text);
}

.head-title-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-top: 6px;
}

.head-title-row .page-title {
  margin: 0;
}

.head-sub {
  margin: 6px 0 0;
  font-size: 12px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}

.record-btn {
  min-width: 84px;
  font-weight: 600;
}

.rec-dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
}

.rec-square {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: var(--fm-radius-sm);
  background: currentColor;
}

.state-pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 2px 9px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  font-size: 10.5px;
  color: var(--fm-text-2);
  white-space: nowrap;
}

.state-pill.running {
  color: var(--fm-success);
  border-color: color-mix(in srgb, var(--fm-success) 35%, var(--fm-border));
  background: var(--fm-success-soft);
}

.state-pill.starting,
.state-pill.stopping {
  color: var(--fm-warning);
  border-color: color-mix(in srgb, var(--fm-warning) 35%, var(--fm-border));
  background: var(--fm-warning-soft);
}

.state-pill.error {
  color: var(--fm-danger);
  border-color: color-mix(in srgb, var(--fm-danger) 35%, var(--fm-border));
  background: var(--fm-danger-soft);
}

.head-flag {
  padding: 2px 8px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-warning-soft);
  font-size: 10px;
  color: var(--fm-warning);
}

.capture-control {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px 14px;
  flex-wrap: wrap;
  flex: none;
  padding: 7px 10px;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
}

.control-group {
  display: flex;
  align-items: center;
  gap: 7px;
  flex-wrap: wrap;
  min-width: 0;
}

.control-right {
  justify-content: flex-end;
}

.control-sep {
  width: 1px;
  height: 18px;
  background: var(--fm-border);
}

.proxy-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 9px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  font-size: 10.5px;
  color: var(--fm-text-2);
}

.proxy-chip .anticon {
  font-size: 11px;
  color: var(--fm-primary);
}

/* 自动捕获开关：开启时用主色描边，避免和「录制」按钮的红色语义混在一起 */
.auto-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 0 9px;
  height: 26px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  font-size: 11.5px;
  color: var(--fm-muted);
  cursor: pointer;
  user-select: none;
}

.auto-chip.is-on {
  color: var(--fm-text);
  border-color: var(--fm-primary);
  background: var(--fm-primary-soft);
}

/* 经上游：抓包代理把原来的系统代理当出口，用警示色提示「不是直连」 */
.auto-hold {
  padding: 0 4px;
  border-radius: var(--fm-radius-sm);
  background: var(--fm-brass);
  color: var(--fm-brass-text);
  font-size: 9.5px;
  line-height: 14px;
}

.state-dot {
  width: 6px;
  height: 6px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-muted);
}

.state-dot.running {
  background: var(--fm-success);
  box-shadow: 0 0 0 3px var(--fm-success-soft);
  animation: capture-pulse 1.6s ease-in-out infinite;
}

.state-dot.starting,
.state-dot.stopping {
  background: var(--fm-warning);
}

.state-dot.error {
  background: var(--fm-danger);
}

@keyframes capture-pulse {
  0%,
  100% {
    opacity: 1;
  }
  50% {
    opacity: 0.4;
  }
}

.toolbar-warn {
  font-size: 11px;
  color: var(--fm-warning);
}

.ca-btn.trusted {
  color: var(--fm-success);
  border-color: color-mix(in srgb, var(--fm-success) 35%, var(--fm-border));
}

.intercept-btn.is-on {
  color: var(--fm-primary);
  border-color: color-mix(in srgb, var(--fm-primary) 45%, var(--fm-border));
}

.intercept-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 16px;
  height: 16px;
  margin-left: 2px;
  padding: 0 4px;
  font-size: 10px;
  color: var(--fm-surface);
  background: var(--fm-warning);
  border-radius: var(--fm-radius-sm);
}

.intercept-dot {
  width: 6px;
  height: 6px;
  margin-left: 2px;
  background: var(--fm-primary);
  border-radius: 50%;
}

.icon-btn {
  width: 32px;
  padding: 0;
}

.capture-alert {
  margin: 0;
  flex: none;
}

.capture-workspace {
  display: flex;
  flex: 1;
  min-height: 0;
  align-items: stretch;
}

.capture-workspace.resizing {
  user-select: none;
  cursor: col-resize;
}

.flow-pane {
  display: flex;
  flex-direction: column;
  flex: none;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.pane-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px 10px;
  flex: none;
  min-height: 42px;
  padding: 5px 10px;
  border-bottom: 1px solid var(--fm-border);
}

.pane-title {
  display: flex;
  align-items: baseline;
  gap: 7px;
  min-width: 0;
  font-size: 13px;
  font-weight: 650;
  white-space: nowrap;
}

.pane-title .count {
  font-size: 12px;
  font-weight: 500;
  color: var(--fm-muted);
}

.pane-title .sub {
  font-size: 11px;
  font-weight: 400;
  color: var(--fm-muted);
}

.pane-title .error-count {
  font-size: 11px;
  font-weight: 500;
  color: var(--fm-danger);
}

.pane-tools {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.tree-filter {
  width: 180px;
  max-width: 46vw;
}

.err-check,
.auto-check,
.pretty-check {
  font-size: 11px;
  white-space: nowrap;
}

.err-check :deep(.ant-checkbox-wrapper),
.auto-check :deep(.ant-checkbox-wrapper) {
  font-size: 11px;
}

.tree-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex: none;
  height: 30px;
  padding: 0 10px;
  font-size: 10.5px;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
}

.tree-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.filter-toggle {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 21px;
  padding: 0 6px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  background: var(--fm-surface);
  font-family: inherit;
  font-size: 10px;
  color: var(--fm-text-2);
  cursor: pointer;
  transition: border-color var(--fm-dur-fast) var(--fm-ease),
    color var(--fm-dur-fast) var(--fm-ease);
}

.filter-toggle:hover,
.filter-toggle.active {
  border-color: var(--fm-primary);
  color: var(--fm-primary);
}

.filter-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 14px;
  height: 14px;
  padding: 0 3px;
  border-radius: var(--fm-radius-pill);
  background: var(--fm-primary);
  color: var(--fm-on-accent);
  font-size: 9px;
  line-height: 1;
}

.tree-actions {
  display: flex;
  align-items: center;
  gap: 2px;
}

.flow-filters {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  flex: none;
  padding: 8px 10px 10px;
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
}

.flow-filters .filter-select {
  flex: 1 1 96px;
  min-width: 96px;
}

.flow-filters .host-select {
  flex-basis: 100%;
}

.flow-filters .filter-duration {
  width: 108px;
}

.flow-filters .unit {
  font-size: 10px;
  color: var(--fm-muted);
}

.tree-actions :deep(.ant-btn) {
  height: 22px;
  padding: 0 5px;
  font-size: 10.5px;
}

.tree {
  flex: 1;
  min-height: 0;
  overflow: auto;
  /* 虚拟滚动窗口会随滚动替换 DOM，关掉滚动锚定避免浏览器反向拉扯 scrollTop */
  overflow-anchor: none;
}

/* 虚拟滚动：外层只负责撑出滚动条，内层按 translateY 平铺当前窗口 */
.tree-space {
  position: relative;
  width: 100%;
}

.tree-window {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  will-change: transform;
}

.host-group {
  border-bottom: 1px solid color-mix(in srgb, var(--fm-border) 70%, transparent);
}

.host-row {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  height: 28px;
  padding: 0 9px;
  border: 0;
  background: var(--fm-surface-alt);
  text-align: left;
  font-family: inherit;
  font-size: 11.5px;
  font-weight: 650;
  color: var(--fm-text-2);
  cursor: pointer;
}

.host-row:hover {
  background: color-mix(in srgb, var(--fm-text) 6%, var(--fm-surface-alt));
}

/* 域名下的路径目录：比域名行轻，比请求行略重，形成层级 */
.folder-row {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  height: 25px;
  padding: 0 9px;
  border: 0;
  background: transparent;
  text-align: left;
  font-family: inherit;
  font-size: 11px;
  color: var(--fm-text-2);
  cursor: pointer;
}

.folder-row:hover {
  background: color-mix(in srgb, var(--fm-text) 6%, var(--fm-surface-alt));
}

.folder-icon {
  flex: none;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.folder-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 550;
}

.capture-context-menu {
  position: fixed;
  z-index: 4000;
  width: 230px;
  padding: 5px;
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
  box-shadow: var(--fm-shadow);
  color: var(--fm-text);
  animation: fm-fade-in 0.12s ease;
}

.context-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
  padding: 5px 8px 7px;
  border-bottom: 1px solid var(--fm-border);
}

.context-host {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 11.5px;
  font-weight: 650;
}

.context-count {
  flex: none;
  font-size: 10px;
  color: var(--fm-muted);
}

.capture-context-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 30px;
  padding: 0 8px;
  border: 0;
  border-radius: var(--fm-radius-sm);
  background: transparent;
  font-family: inherit;
  font-size: 12px;
  color: var(--fm-text-2);
  text-align: left;
  cursor: pointer;
}

.capture-context-menu button:hover {
  background: color-mix(in srgb, var(--fm-text) 6%, var(--fm-surface-alt));
  color: var(--fm-text);
}

.capture-context-menu button:disabled {
  opacity: 0.6;
  cursor: default;
}

.context-sep {
  height: 1px;
  margin: 4px 6px;
  background: var(--fm-border);
}

.caret {
  width: 10px;
  font-size: 9px;
  color: var(--fm-muted);
  flex: none;
}

.host-icon {
  font-size: 11px;
  color: var(--fm-primary);
  flex: none;
}

.host-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.host-count {
  flex: none;
  min-width: 18px;
  padding: 0 5px;
  font-size: 9.5px;
  font-weight: 600;
  line-height: 14px;
  text-align: center;
  color: var(--fm-muted);
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.host-errors {
  flex: none;
  font-size: 9.5px;
  font-weight: 500;
  color: var(--fm-danger);
}

.host-last {
  margin-left: auto;
  flex: none;
  font-size: 10.5px;
  font-variant-numeric: tabular-nums;
}

.flow-row {
  display: grid;
  grid-template-columns: 46px minmax(0, 1fr) 64px 54px 58px;
  gap: 6px;
  align-items: center;
  width: 100%;
  height: 28px;
  padding: 0 8px 0 24px;
  border: 0;
  border-left: 2px solid transparent;
  background: transparent;
  text-align: left;
  font-family: inherit;
  font-size: 11px;
  color: var(--fm-text-2);
  cursor: pointer;
  /* 上千条流量时让浏览器跳过视口外行的布局与绘制 */
  content-visibility: auto;
  contain-intrinsic-size: auto 28px;
}

.flow-row:hover {
  background: color-mix(in srgb, var(--fm-text) 6%, var(--fm-surface-alt));
}

.flow-row.active {
  background: var(--fm-primary-soft);
  border-left-color: var(--fm-primary);
}

.flow-row.failed {
  background: color-mix(in srgb, var(--fm-danger) 5%, transparent);
}

.flow-method {
  justify-self: start;
  min-width: 44px;
  height: 18px;
  padding: 0 5px;
  font-size: 9.5px;
}

.flow-path {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.flow-status {
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}

.flow-state {
  display: flex;
  align-items: center;
  gap: 3px;
  min-width: 0;
}

.flow-flag {
  flex: none;
  padding: 0 3px;
  font-size: 8.5px;
  line-height: 14px;
  color: var(--fm-method-put);
  background: color-mix(in srgb, var(--fm-method-put) 12%, transparent);
  border-radius: var(--fm-radius-sm);
}

.flow-flag.modified {
  color: var(--fm-warning);
  background: color-mix(in srgb, var(--fm-warning) 14%, transparent);
}

.flow-flag.remote {
  color: var(--fm-primary);
  background: color-mix(in srgb, var(--fm-primary) 14%, transparent);
}

.flow-time,
.flow-size {
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
  text-align: right;
}

.st-2xx {
  color: var(--fm-success);
}

.st-3xx {
  color: var(--fm-method-put);
}

.st-4xx {
  color: var(--fm-warning);
}

.st-5xx,
.st-error {
  color: var(--fm-danger);
}

.splitter {
  position: relative;
  width: 10px;
  flex: none;
  cursor: col-resize;
}

.splitter::after {
  content: '';
  position: absolute;
  left: 4px;
  top: 0;
  bottom: 0;
  width: 2px;
  border-radius: var(--fm-radius-sm);
  background: transparent;
}

.splitter:hover::after,
.splitter.active::after {
  background: var(--fm-primary);
}

.pane-foot {
  display: flex;
  align-items: center;
  gap: 14px;
  flex: none;
  height: 28px;
  padding: 0 10px;
  font-size: 10.5px;
  color: var(--fm-muted);
  border-top: 1px solid var(--fm-border);
}

.foot-proxy {
  margin-left: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.empty-state {
  flex: 1;
  min-height: 220px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 22px;
  text-align: center;
}

.empty-icon {
  width: 44px;
  height: 44px;
  display: flex;
  align-items: center;
  justify-content: center;
  margin-bottom: 10px;
  font-size: 21px;
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
  border-radius: var(--fm-radius-lg);
}

.empty-icon.small {
  width: 38px;
  height: 38px;
  font-size: 18px;
}

.empty-state h2 {
  margin: 0 0 5px;
  font-size: 14px;
  font-weight: 650;
}

.empty-state p {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.65;
  color: var(--fm-muted);
}

.capture-guide {
  align-items: stretch;
}

.guide {
  align-items: stretch;
  justify-content: flex-start;
  gap: 12px;
  text-align: left;
  padding: 16px;
  overflow: auto;
}

.guide-hero {
  display: flex;
  align-items: flex-start;
  gap: 12px;
  padding: 12px;
  background: linear-gradient(135deg, var(--fm-surface), var(--fm-surface-alt));
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius);
}

.guide-hero .empty-icon {
  flex: none;
  margin-bottom: 0;
}

.guide-copy {
  min-width: 0;
}

.guide-eyebrow {
  font-family: var(--fm-font-mono);
  font-size: 9px;
  letter-spacing: 0.12em;
  color: var(--fm-brass-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.guide-hero h2 {
  margin: 4px 0 4px;
  font-size: 14px;
  font-weight: 650;
}

.guide-actions {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
}

.mini-steps {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.mini-steps li {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 7px 9px;
  font-size: 11px;
  color: var(--fm-muted);
  background: var(--fm-surface);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.mini-steps li b {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 19px;
  height: 19px;
  flex: none;
  font-size: 9.5px;
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
  border-radius: var(--fm-radius-pill);
}

.mini-steps li div {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.mini-steps li strong {
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.mini-steps li span {
  font-size: 10px;
  color: var(--fm-muted);
}

.mini-steps li.done {
  border-color: color-mix(in srgb, var(--fm-success) 30%, var(--fm-border));
}

.mini-steps li.done b {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.mini-steps li.done strong {
  color: var(--fm-success);
}

.code-block {
  position: relative;
  margin: 0;
  padding: 18px 9px 8px;
  font-size: 10.5px;
  line-height: 1.5;
  color: var(--fm-text-2);
  background: var(--fm-code-bg);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  word-break: break-all;
}

.code-label {
  position: absolute;
  top: 4px;
  left: 9px;
  font-size: 8.5px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--fm-muted);
}

.empty-hint {
  margin-top: 10px;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
  opacity: 0.85;
}

.detail-pane {
  flex: 1;
  min-width: 320px;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 11px 13px 13px;
  overflow: hidden;
}

.detail-pane.detail-empty {
  align-items: center;
  justify-content: center;
  text-align: center;
}

.detail-empty-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  max-width: 360px;
  padding: 22px 20px;
  background: linear-gradient(160deg, var(--fm-surface), var(--fm-surface-alt));
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-lg);
}

.detail-empty h3 {
  margin: 0 0 5px;
  font-size: 13px;
  font-weight: 650;
}

.detail-empty p {
  max-width: 320px;
  margin: 0;
  font-size: 11.5px;
  line-height: 1.7;
  color: var(--fm-muted);
}

.detail-empty-tags {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 5px;
  margin-top: 12px;
}

.detail-empty-tags span {
  padding: 2px 8px;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-pill);
  background: var(--fm-surface);
  font-size: 10px;
  color: var(--fm-muted);
}

.detail-head {
  flex: none;
}

.detail-line {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.detail-method {
  min-width: 48px;
  height: 20px;
  font-size: 10px;
}

.detail-status {
  font-size: 12px;
}

.detail-duration {
  font-size: 11px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.detail-clock {
  font-size: 10.5px;
  color: var(--fm-muted);
  font-variant-numeric: tabular-nums;
}

.detail-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-left: auto;
}

.detail-actions :deep(.ant-btn) {
  height: 24px;
  padding: 0 7px;
  font-size: 11px;
}

.detail-url {
  margin: 7px 0 6px;
  padding: 5px 7px;
  font-size: 10.5px;
  line-height: 1.5;
  color: var(--fm-text-2);
  background: var(--fm-code-bg);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
  word-break: break-all;
}

.detail-error {
  margin: 4px 0 6px;
  flex: none;
}

.detail-tabs {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.detail-tabs :deep(.ant-tabs-nav) {
  margin-bottom: 6px;
  flex: none;
}

.detail-tabs :deep(.ant-tabs-nav .ant-tabs-tab) {
  padding: 5px 0;
  font-size: 11.5px;
}

.detail-tabs :deep(.ant-tabs-content-holder) {
  flex: 1;
  min-height: 0;
  overflow: auto;
}

.detail-tabs :deep(.ant-tabs-tabpane) {
  padding-right: 2px;
}

.meta-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 1px;
  overflow: hidden;
  background: var(--fm-border);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.meta-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
  padding: 6px 9px;
  background: var(--fm-surface);
}

.meta-item span {
  font-size: 10px;
  color: var(--fm-muted);
}

.meta-item b {
  font-size: 11px;
  font-weight: 600;
  word-break: break-all;
}

.meta-item.wide {
  grid-column: 1 / -1;
}

.overview-hint {
  margin: 8px 0 0;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.detail-section {
  margin-bottom: 13px;
}

.detail-section h4 {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0 0 5px;
  font-size: 11.5px;
  font-weight: 650;
}

.section-count {
  font-size: 10px;
  font-weight: 500;
  color: var(--fm-muted);
}

.section-empty {
  margin: 0;
  padding: 7px 9px;
  font-size: 10.5px;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.kv-table {
  width: 100%;
  border-collapse: collapse;
  table-layout: fixed;
  font-size: 10.5px;
}

.kv-table th {
  padding: 4px 7px;
  text-align: left;
  font-size: 10px;
  font-weight: 600;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
}

.kv-table td {
  padding: 4px 7px;
  vertical-align: top;
  color: var(--fm-text-2);
  border: 1px solid var(--fm-border);
  word-break: break-all;
}

.kv-table td:first-child {
  width: 33%;
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}

.body-block {
  overflow: hidden;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.body-bar {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  padding: 4px 7px;
  font-size: 10px;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
}

.body-bar .spacer {
  margin-left: auto;
}

.body-bar :deep(.ant-btn) {
  height: 20px;
  padding: 0 4px;
}

.body-tag {
  margin: 0;
  font-size: 9.5px;
  line-height: 15px;
}

.pretty-check :deep(.ant-checkbox-wrapper) {
  font-size: 10px;
}

.body-pre,
.raw-pre {
  margin: 0;
  padding: 8px 9px;
  max-height: 430px;
  overflow: auto;
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 10.5px;
  line-height: 1.55;
  color: var(--fm-text-2);
  background: var(--fm-code-bg);
  white-space: pre-wrap;
  word-break: break-word;
}

.body-empty {
  padding: 14px;
  font-size: 10.5px;
  text-align: center;
  color: var(--fm-muted);
}

.body-image {
  display: block;
  max-width: 100%;
  max-height: 430px;
  margin: 8px auto;
  background: var(--fm-surface-alt);
}

.raw-block {
  margin-bottom: 10px;
  overflow: hidden;
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.raw-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 2px 4px 2px 9px;
  font-size: 10.5px;
  font-weight: 600;
  color: var(--fm-muted);
  background: var(--fm-surface-alt);
  border-bottom: 1px solid var(--fm-border);
}

.raw-head :deep(.ant-btn) {
  height: 20px;
  padding: 0 4px;
}

.raw-pre {
  max-height: 300px;
}

.capture-statusbar {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 16px;
  flex: none;
  padding: 0 4px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.status-ok {
  color: var(--fm-success);
}

.status-bad {
  color: var(--fm-warning);
}

.status-warn {
  color: var(--fm-warning);
}

.status-info {
  color: var(--fm-primary);
}

.detail-flag {
  font-size: 10px;
  line-height: 16px;
}

.settings-body {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.settings-section {
  padding-bottom: 14px;
  border-bottom: 1px solid var(--fm-border);
}

.settings-section:last-child {
  border-bottom: 0;
  padding-bottom: 0;
}

.settings-section h4 {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin: 0 0 8px;
  font-size: 12px;
  font-weight: 650;
}

.settings-tag {
  margin: 0;
  font-size: 10px;
}

.settings-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 7px;
  font-size: 11.5px;
  color: var(--fm-text-2);
}

.settings-port {
  width: 130px;
}

.settings-select {
  width: 190px;
}

.settings-line {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 8px;
  margin: 6px 0;
  font-size: 11px;
  background: var(--fm-code-bg);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.settings-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 7px;
  margin-top: 8px;
}

.settings-hint {
  margin: 8px 0 0;
  font-size: 10.5px;
  line-height: 1.65;
  color: var(--fm-muted);
}

.phone-line {
  gap: 6px;
}

.phone-line .mono {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}

.phone-label {
  flex: none;
  color: var(--fm-muted);
}

.phone-warn {
  color: var(--fm-warning);
}

.cert-meta {
  margin: 0;
}

.cert-meta dt {
  margin-top: 5px;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.cert-meta dd {
  display: flex;
  align-items: flex-start;
  gap: 3px;
  margin: 2px 0 0;
  font-size: 11px;
  color: var(--fm-text-2);
}

.fingerprint {
  font-size: 10.5px;
  line-height: 1.5;
  word-break: break-all;
}

.copy-btn {
  flex: none;
  height: 18px;
  padding: 0 3px;
  margin-top: -2px;
}

.cert-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 9px;
}

.card-hint {
  margin: 7px 0 0;
  font-size: 10.5px;
  line-height: 1.6;
  color: var(--fm-muted);
}

.card-hint.hint-ok {
  color: var(--fm-success);
}

.card-hint .anticon {
  margin-right: 3px;
}

.regen-btn {
  height: 22px;
  padding: 0 3px;
  margin-top: 3px;
  font-size: 10.5px;
}

.settings-steps {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.settings-steps li {
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 7px 9px;
  background: var(--fm-surface-alt);
  border: 1px solid var(--fm-border);
  border-radius: var(--fm-radius-sm);
}

.settings-steps li.done {
  border-color: color-mix(in srgb, var(--fm-success) 30%, var(--fm-border));
}

.settings-steps li > b {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  flex: none;
  font-size: 9.5px;
  color: var(--fm-primary);
  background: var(--fm-primary-soft);
  border-radius: 50%;
}

.settings-steps li.done > b {
  color: var(--fm-success);
  background: var(--fm-success-soft);
}

.settings-steps div {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.settings-steps strong {
  font-size: 11px;
  font-weight: 600;
}

.settings-steps span {
  font-size: 10px;
  color: var(--fm-muted);
}

.tip-list {
  margin: 0;
  padding-left: 15px;
  font-size: 10.5px;
  line-height: 1.7;
  color: var(--fm-muted);
}

@media (max-width: 1280px) {
  .pane-title .sub {
    display: none;
  }
}

@media (max-width: 1120px) {
  .capture-workspace {
    flex-direction: column;
    gap: 8px;
  }

  .flow-pane {
    width: 100% !important;
    height: 44vh;
    flex: none;
  }

  .splitter {
    display: none;
  }

  .detail-pane {
    flex: 1;
    min-width: 0;
  }
}

@media (max-width: 820px) {
  .capture-head {
    flex-direction: column;
    align-items: flex-start;
    gap: 12px;
  }

  .head-actions {
    flex-wrap: wrap;
  }

  .control-right {
    width: 100%;
    justify-content: flex-start;
  }

  .tree-filter {
    width: 150px;
    max-width: 44vw;
  }

  .meta-grid {
    grid-template-columns: minmax(0, 1fr);
  }

  .flow-row {
    grid-template-columns: 46px minmax(0, 1fr) 38px 52px;
  }

  .flow-size {
    display: none;
  }

  .detail-actions {
    width: 100%;
    margin-left: 0;
  }
}

.repeat-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.repeat-line {
  display: flex;
  gap: 8px;
}

.repeat-method {
  width: 104px;
  flex: none;
}

.repeat-sect-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: 4px;
  font-size: 11px;
  font-weight: 600;
  color: var(--fm-text-2);
}

.repeat-sect-head em {
  font-style: normal;
  font-weight: 400;
  color: var(--fm-muted);
}

.repeat-headers {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 200px;
  overflow: auto;
  padding-right: 2px;
}

.repeat-header-row {
  display: grid;
  grid-template-columns: 180px minmax(0, 1fr) 30px;
  gap: 6px;
  align-items: center;
}

.repeat-empty {
  margin: 0;
  padding: 8px 0;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.repeat-body {
  font-size: 11px;
}

.repeat-hint,
.repeat-locked {
  margin: 0;
  font-size: 10.5px;
  color: var(--fm-muted);
}

.repeat-locked {
  color: var(--fm-warning);
}

.repeat-actions {
  display: flex;
}

.repeat-result {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.repeat-result-meta {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  font-size: 11px;
}

.repeat-result-url {
  margin: 0;
  font-size: 10.5px;
  color: var(--fm-muted);
  word-break: break-all;
}

.repeat-result .body-pre {
  max-height: 52vh;
}
</style>
